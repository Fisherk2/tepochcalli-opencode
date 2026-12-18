//! Real [`crate::ports::CommandRunner`]: direct `std::process` spawn.
//!
//! Never `sh -c`: `program` is the executed binary itself. A caller that
//! needs a shell passes it explicitly as `program` (e.g. `sh`, `-c`, …).

use std::io::Read;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdout, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use crate::domain::error::stash_timeout_stderr;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{
    current_live_output, full_line, is_progress_line, normalize_line, CommandOutput, CommandRunner,
    LiveOutput,
};

/// [`CommandRunner`] over [`std::process::Command`] (not shell
/// wrapping).
#[derive(Debug, Default, Clone, Copy)]
pub struct StdCommandRunner;

/// SIGINT watchdog installed by composition root: converts the signal in
/// `CancelToken::cancel()` into its own thread. It is the SAME token that the
/// UI and the process watcher watch (D-009). `Drop` stops and bundles the
/// thread.
#[must_use]
pub struct SigintGuard {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SigintGuard {
    /// Register the handler; `None` if the system does not allow it to
    /// be installed.
    ///
    /// Windows: `signal_hook::iterator` is Unix-only
    /// (`cfg(all(not(windows), feature = "iterator"))`) and std does not
    /// offer a portable SIGINT handler — the contract already includes
    /// `None` and all callers handle it as `Option`, so there the wizard
    /// operates without signal conversion.
    #[cfg(windows)]
    #[must_use]
    pub fn new(_cancel: &CancelToken) -> Option<Self> {
        None
    }

    /// Register the handler; `None` if the system does not allow it to
    /// be installed.
    #[cfg(unix)]
    #[must_use]
    pub fn new(cancel: &CancelToken) -> Option<Self> {
        let mut signals =
            signal_hook::iterator::Signals::new([signal_hook::consts::SIGINT]).ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread_cancel = cancel.clone();
        let handle = std::thread::spawn(move || loop {
            for _ in signals.pending() {
                thread_cancel.cancel();
            }
            if thread_stop.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        });
        Some(Self {
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for SigintGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Env of the parent that a thread CANNOT drag by inheritance (4b-B): out
/// hostile PYTHONPATH, background tokens, CI vars... The allowlist re-adds
/// the benign that the toolchain needs, and NO explicit caller pairs are
/// lost (they are applied later, with override).
const ENV_KEEP_EXACT: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "COMSPEC",
    "TMP",
    "TEMP",
    "APPDATA",
    "LOCALAPPDATA",
    "LANG",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "http_proxy",
    "https_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "no_proxy",
    "NO_PROXY",
];
const ENV_KEEP_PREFIX: &[&str] = &["LC_", "XDG_"];

/// Limited period to collect the buffers once the kill closed the pipes.
const DRAIN_AFTER_KILL: Duration = Duration::from_secs(1);

/// Maximum number of child stdout lines that are dumped to the log at the
/// end of a run (S2): the gate stdout is small; the rest is omitted with
/// a marker, never silently.
const MAX_STDOUT_LOG_LINES: usize = 200;

/// Stdout lines as they travel to the log (prefix `stdout: `, bounded).
fn stdout_log_lines(stdout: &str) -> Vec<String> {
    let total = stdout.lines().count();
    let mut lines: Vec<String> = stdout
        .lines()
        .take(MAX_STDOUT_LOG_LINES)
        .map(|line| format!("stdout: {line}"))
        .collect();
    if total > MAX_STDOUT_LOG_LINES {
        lines.push(format!(
            "stdout: … ({total} lines, showing first {MAX_STDOUT_LOG_LINES})"
        ));
    }
    lines
}

/// Dumps the collected stdout to the log (file + trail) when closing the
/// run.
fn log_stdout(stdout: &str) {
    for line in stdout_log_lines(stdout) {
        crate::adapters::logging::trail_event(&line);
    }
}

/// DEBUG spawn line (S2): program, argv, cwd and only KEYS of the env
/// (never values: `HF_TOKEN` travel there). Pure to finalize the
/// contract.
fn spawn_debug_line(program: &str, args: &[&str], cwd: &Path, env_keys: &[String]) -> String {
    format!(
        "spawn program={program} args={args:?} cwd={} env_keys={env_keys:?}",
        cwd.display()
    )
}

/// Applies env_clear + parent's allowlist on `child` (the caller's
/// peers are set by the caller afterwards, winning any allowlist).
fn build_command(program: &str, args: &[&str], cwd: &Path, env: &[(&str, &str)]) -> Command {
    let mut child = Command::new(program);
    child.args(args).current_dir(cwd).env_clear();
    let mut env_keys: Vec<String> = Vec::new();
    // D-009: The child is a group leader, so killing the group also affects
    // uv/python and any descendants who retain the pipes.
    #[cfg(unix)]
    child.process_group(0);
    for (key, value) in std::env::vars_os() {
        let Some(key_str) = key.to_str() else {
            continue;
        };
        // Allowlist exact + prefixes: on Windows the keys are
        // case-insensitive, and the table already lists both spellings
        // for the task variables (lower and upper in ENV_KEEP_EXACT).
        let kept = ENV_KEEP_EXACT.contains(&key_str)
            || ENV_KEEP_PREFIX.iter().any(|p| key_str.starts_with(p));
        if kept {
            env_keys.push(key_str.to_string());
            child.env(key, value);
        }
    }
    child.envs(env.iter().copied());
    env_keys.sort();
    env_keys.extend(env.iter().map(|(key, _)| (*key).to_string()));
    // S2: a DEBUG per spawn, central for `run` and `run_inner` (uv sync,
    // import-check, gate…); only key names, never values.
    tracing::debug!("{}", spawn_debug_line(program, args, cwd, &env_keys));
    child
}

/// Kill the child and all its descendants (D-009): a `kill` to the direct child
/// leaves the `uv`/`python` that the pipes inherited alive and they become
/// orphans. `&mut` on both targets: `Child::kill` requires `&mut self` (E0596
/// on Windows).
#[cfg(unix)]
fn kill_group(child: &mut Child) {
    // `process_group(0)` (build_command) sets the PGID equal to the
    // child's PID.
    let pid = child.id() as libc::pid_t;
    // SAFETY: `kill` is not memory-unsafe; `ESRCH` is ignored because the
    // watcher can win the race with a natural start of the child.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
}

#[cfg(windows)]
fn kill_group(child: &mut Child) {
    // Windows does not offer the group here: the kill of the direct child is
    // preserved.
    let _ = child.kill();
}

impl CommandRunner for StdCommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        let mut child = build_command(program, args, cwd, env)
            // `.output()` left stdin null: a child never waits for our TTY.
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|_| WizardError::PhaseFailed)?;
        let live = current_live_output();
        let had_live = live.is_some();
        let text_rx = spawn_reader(child.stdout.take(), child.stderr.take(), live);
        let status = child.wait().map_err(|_| WizardError::PhaseFailed)?;
        let (stdout, stderr) = text_rx.recv().unwrap_or_default();
        // With live output the stdout has already traveled live line by line:
        // the final dump (S2) is only for non-screen (unduplicated) runs.
        if !had_live {
            log_stdout(&stdout);
        }
        Ok(CommandOutput {
            // `code()` is `None` on Unix signal death; keep it numeric.
            status: status.code().unwrap_or(-1),
            stdout,
            stderr,
        })
    }

    /// Run with deadline (L3-6): pipes drained by a dedicated reader, the
    /// child polled by a watcher; past the term the parent KILLS the child
    /// (no orphan writes) and returns `PhaseFailed`. The other spawns
    /// without plausible hang remain in `run` (default of the port).
    fn run_with_timeout(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
        timeout: std::time::Duration,
    ) -> Result<CommandOutput, WizardError> {
        run_inner(program, args, cwd, env, timeout, None)
    }

    /// Cancelable variant (R-offline-2): the same watcher polls the token
    /// and, triggered, kills the child and returns `UserAborted`. The model
    /// download occurs in the child of the flow, so killing it IS stopping
    /// it.
    fn run_cancellable(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
        timeout: std::time::Duration,
        cancel: &CancelToken,
    ) -> Result<CommandOutput, WizardError> {
        run_inner(program, args, cwd, env, timeout, Some(cancel))
    }
}

/// Watcher's verdict: natural death (status) or cancellation of the token.
enum Verdict {
    Exited(i32),
    Cancelled,
}

/// Reader: stdout and stderr in PARALLEL threads (the previous
/// order—integer stdout and then stderr—left the tqdm bar silent until the
/// EOF). Both pipes are delivered LIVE to the active output (stdout no
/// longer waits for the EOF); upon closing the entire `(stdout, stderr)`
/// is published. Without live output nothing is printed live: the final
/// stdout dump (S2) covers that path without duplicating lines.
fn spawn_reader(
    stdout_pipe: Option<ChildStdout>,
    stderr_pipe: Option<ChildStderr>,
    live: Option<Arc<dyn LiveOutput>>,
) -> Receiver<(String, String)> {
    let (text_tx, text_rx) = mpsc::channel::<(String, String)>();
    let (out_tx, out_rx) = mpsc::channel::<String>();
    let (err_tx, err_rx) = mpsc::channel::<String>();
    let live_out = live.clone();
    std::thread::spawn(move || {
        let out = drain_pipe(stdout_pipe, live_out.as_deref());
        let _ = out_tx.send(out);
    });
    std::thread::spawn(move || {
        let err = drain_pipe(stderr_pipe, live.as_deref());
        let _ = err_tx.send(err);
    });
    std::thread::spawn(move || {
        let out = out_rx.recv().unwrap_or_default();
        let err = err_rx.recv().unwrap_or_default();
        let _ = text_tx.send((out, err));
    });
    text_rx
}

/// Drains a pipe from the child without waiting for the EOF: separates by
/// `\r`/`\n` (tqdm uses `\r`), sanitizes each line and delivers it to the
/// live output. Returns the FULL text as it arrived, which is what the
/// caller receives in `CommandOutput`. Valid for stdout and stderr (both
/// `Read`).
fn drain_pipe<R: Read>(pipe: Option<R>, live: Option<&dyn LiveOutput>) -> String {
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let mut full = String::new();
    let mut pending = String::new();
    let mut last_progress = String::new();
    let mut buf = [0u8; 4096];
    loop {
        let read = match pipe.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        let chunk = String::from_utf8_lossy(&buf[..read]);
        full.push_str(&chunk);
        pending.push_str(&chunk);
        let mut from = 0;
        for (at, ch) in pending.char_indices() {
            if ch == '\n' || ch == '\r' {
                emit_line(&pending[from..at], live, &mut last_progress);
                from = at + 1;
            }
        }
        pending.drain(..from);
    }
    emit_line(&pending, live, &mut last_progress);
    full
}

/// A separate line: tqdm ⇒ bar message (once per text); the rest ⇒ log.
/// Without live output nothing is printed (the text already travels in the
/// `CommandOutput`). S2: log line travels FULL (`log_full`); tqdm detection
/// and bar still see the truncated copy of screen.
fn emit_line(raw: &str, live: Option<&dyn LiveOutput>, last_progress: &mut String) {
    let Some(live) = live else {
        return;
    };
    let Some(full) = full_line(raw) else {
        return;
    };
    let Some(line) = normalize_line(&full) else {
        return;
    };
    if !is_progress_line(&line) {
        live.log_full(&full);
    } else if line != *last_progress {
        *last_progress = line.clone();
        live.progress(&line);
    }
}

/// Watcher: polls the status with the lock taken in bursts (so the parent
/// can take the lock for the kill after the deadline). With token, first
/// look at the cancellation: triggered ⇒ kill + verdict `Cancelled`. The
/// token is an `Arc`: it arrives cloned (the UI keeps its own).
fn spawn_watcher(child: Arc<Mutex<Child>>, cancel: Option<CancelToken>) -> Receiver<Verdict> {
    let (status_tx, status_rx) = mpsc::channel::<Verdict>();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if cancel.as_ref().is_some_and(CancelToken::is_cancelled) {
            if let Ok(mut guard) = child.lock() {
                kill_group(&mut guard);
                let _ = guard.wait();
            }
            let _ = status_tx.send(Verdict::Cancelled);
            return;
        }
        let verdict = match child.lock() {
            Ok(mut guard) => guard.try_wait().unwrap_or_default(),
            Err(_) => return,
        };
        if let Some(status) = verdict {
            // The father was able to beat the deadline and drop the channel:
            // send (if it arrives) fails and we exit — no thread remains
            // eternal.
            let _ = status_tx.send(Verdict::Exited(status.code().unwrap_or(-1)));
            return;
        }
    });
    status_rx
}

/// Single trunk of `run_with_timeout`/`run_cancellable` (same reader and
/// watcher); `cancel: None` is the byte-identical behavior above.
fn run_inner(
    program: &str,
    args: &[&str],
    cwd: &Path,
    env: &[(&str, &str)],
    timeout: std::time::Duration,
    cancel: Option<&CancelToken>,
) -> Result<CommandOutput, WizardError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(WizardError::UserAborted);
    }
    let mut child = build_command(program, args, cwd, env)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|_| WizardError::PhaseFailed)?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let child = Arc::new(Mutex::new(child));

    let live = current_live_output();
    let had_live = live.is_some();
    let text_rx = spawn_reader(stdout_pipe, stderr_pipe, live);
    let status_rx = spawn_watcher(Arc::clone(&child), cancel.cloned());

    match status_rx.recv_timeout(timeout) {
        Ok(Verdict::Exited(status)) => {
            // The text_rx term does not re-verdict: no text, empty.
            let (stdout, stderr) = text_rx
                .recv_timeout(timeout)
                .unwrap_or_else(|_| (String::new(), String::new()));
            if !had_live {
                log_stdout(&stdout);
            }
            Ok(CommandOutput {
                status,
                stdout,
                stderr,
            })
        }
        Ok(Verdict::Cancelled) => {
            // The watcher already did kill + wait; reader buffers are
            // discarded (the output of a canceled download is not data).
            Err(WizardError::UserAborted)
        }
        Err(_) => {
            // Deadline: Kill GROUP (D-009) closes the pipes and allows the
            // reader to publish the live stderr of the gate (I-1). Drain
            // BEFORE kill only reads a still open channel ⇒ empty stderr.
            if let Ok(mut guard) = child.lock() {
                kill_group(&mut guard);
                let _ = guard.wait();
            }
            let (stdout, stderr) = text_rx.recv_timeout(DRAIN_AFTER_KILL).unwrap_or_default();
            if !had_live {
                log_stdout(&stdout);
            }
            let timed_out = CommandOutput {
                status: -1,
                stdout,
                stderr,
            };
            stash_timeout_stderr(timed_out.stderr.clone());
            Err(WizardError::Timeout)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// S2: el DEBUG de spawn lleva programa/argv/cwd y solo claves del env.
    #[test]
    fn el_debug_de_spawn_no_lleva_valores_del_env() {
        let line = spawn_debug_line(
            "uv",
            &["sync", "--frozen"],
            Path::new("/vault"),
            &["HF_TOKEN".to_string(), "PATH".to_string()],
        );
        assert!(line.contains("program=uv"), "{line}");
        assert!(line.contains("sync"), "{line}");
        assert!(line.contains("/vault"), "{line}");
        assert!(line.contains("HF_TOKEN"), "la clave sí se nombra: {line}");
    }

    /// El volcado de stdout va acotado y avisa cuando omite líneas.
    #[test]
    fn el_stdout_al_log_va_acotado_con_marcador() {
        let many = (0..205)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let lines = stdout_log_lines(&many);
        assert_eq!(lines.len(), MAX_STDOUT_LOG_LINES + 1, "200 + marcador");
        assert_eq!(lines[0], "stdout: 0");
        assert!(lines.last().expect("marcador").contains("205"), "{lines:?}");
        assert_eq!(stdout_log_lines("{\"ok\":true}"), ["stdout: {\"ok\":true}"]);
        assert!(stdout_log_lines("").is_empty());
    }

    /// S2: una línea larga de stderr llega a `log_full` entera (archivo);
    /// la copia de pantalla truncada la deriva la propia salida viva.
    #[test]
    fn una_linea_larga_llega_completa_a_log_full() {
        #[derive(Default)]
        struct Capture {
            full: Mutex<Vec<String>>,
            screen: Mutex<Vec<String>>,
        }
        impl LiveOutput for Capture {
            fn log(&self, line: &str) {
                self.screen.lock().expect("pantalla").push(line.to_string());
            }
            fn log_full(&self, full: &str) {
                self.full.lock().expect("completa").push(full.to_string());
            }
            fn progress(&self, _line: &str) {}
            fn stage(&self, _label: Option<&str>) {}
            fn milestone(&self, _label: &str, _elapsed: Duration) {}
        }
        let capture = Capture::default();
        let long = "x".repeat(150);
        emit_line(&long, Some(&capture), &mut String::new());
        let full = capture.full.lock().expect("completa");
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].chars().count(), 150, "sin corte de 100 columnas");
        assert!(
            capture.screen.lock().expect("pantalla").is_empty(),
            "la pantalla no recibe la completa por esta costura"
        );
    }
}
