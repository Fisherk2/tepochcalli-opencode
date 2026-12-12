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

/// [`CommandRunner`] over [`std::process::Command`] (no shell wrapping).
#[derive(Debug, Default, Clone, Copy)]
pub struct StdCommandRunner;

/// Guardiana de SIGINT instalada por el composition root: convierte la señal
/// en `CancelToken::cancel()` en un hilo propio. Es el MISMO token que observa
/// la UI y el watcher de procesos (D-009). `Drop` detiene y junta el hilo.
#[must_use]
pub struct SigintGuard {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SigintGuard {
    /// Registra el handler; `None` si el sistema no permite instalarlo.
    ///
    /// Windows: `signal_hook::iterator` es Unix-only
    /// (`cfg(all(not(windows), feature = "iterator"))`) y std no ofrece un
    /// handler de SIGINT portable — el contrato ya contempla `None` y todos
    /// los llamadores lo manejan como `Option`, así que allí el wizard
    /// opera sin conversión de señal.
    #[cfg(windows)]
    #[must_use]
    pub fn new(_cancel: &CancelToken) -> Option<Self> {
        None
    }

    /// Registra el handler; `None` si el sistema no permite instalarlo.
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

/// Env del padre que un subproceso NO puede arrastrar por herencia (4b-B):
/// fuera PYTHONPATH hostil, tokens de fondo, vars de CI... El allowlist
/// re-añade lo benigno que el toolchain necesita, y NINGÚN par explícito
/// del caller se pierde (se aplican después, con override).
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

/// Plazo acotado para recoger los buffers una vez el kill cerró los pipes.
const DRAIN_AFTER_KILL: Duration = Duration::from_secs(1);

/// Máximo de líneas de stdout del hijo que se vuelcan al log al terminar
/// una corrida (S2): el stdout del gate es pequeño; el resto se omite con
/// marcador, nunca silenciosamente.
const MAX_STDOUT_LOG_LINES: usize = 200;

/// Líneas de stdout tal como viajan al log (prefijo `stdout: `, acotadas).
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

/// Vuelca el stdout recogido al log (archivo + trail) al cerrar la corrida.
fn log_stdout(stdout: &str) {
    for line in stdout_log_lines(stdout) {
        crate::adapters::logging::trail_event(&line);
    }
}

/// Línea DEBUG de spawn (S2): programa, argv, cwd y solo CLAVES del env
/// (jamás valores: `HF_TOKEN` viaja ahí). Pura para pinar el contrato.
fn spawn_debug_line(program: &str, args: &[&str], cwd: &Path, env_keys: &[String]) -> String {
    format!(
        "spawn program={program} args={args:?} cwd={} env_keys={env_keys:?}",
        cwd.display()
    )
}

/// Aplica env_clear + allowlist del padre sobre `child` (los pares del
/// caller los pone el caller después, ganando cualquier allowlist).
fn build_command(program: &str, args: &[&str], cwd: &Path, env: &[(&str, &str)]) -> Command {
    let mut child = Command::new(program);
    child.args(args).current_dir(cwd).env_clear();
    let mut env_keys: Vec<String> = Vec::new();
    // D-009: el hijo es líder de grupo, así que matar al grupo alcanza también
    // a uv/python y a cualquier descendiente que retenga los pipes.
    #[cfg(unix)]
    child.process_group(0);
    for (key, value) in std::env::vars_os() {
        let Some(key_str) = key.to_str() else {
            continue;
        };
        // Allowlist exact + prefijos: en Windows las claves son
        // case-insensitive, y la tabla ya lista ambas grafías para las
        // variables de tarea (lower y upper en ENV_KEEP_EXACT).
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
    // S2: un DEBUG por spawn, central para `run` y `run_inner` (uv sync,
    // import-check, gate…); solo nombres de claves, nunca valores.
    tracing::debug!("{}", spawn_debug_line(program, args, cwd, &env_keys));
    child
}

/// Mata al hijo y a todos sus descendientes (D-009): un `kill` al hijo directo
/// deja vivos los `uv`/`python` que heredaron los pipes y se vuelven huérfanos.
/// `&mut` en ambos targets: `Child::kill` exige `&mut self` (E0596 en Windows).
#[cfg(unix)]
fn kill_group(child: &mut Child) {
    // `process_group(0)` (build_command) iguala el PGID al PID del hijo.
    let pid = child.id() as libc::pid_t;
    // SAFETY: `kill` no es memory-unsafe; `ESRCH` se ignora porque el watcher
    // puede ganar la carrera con una salida natural del hijo.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
}

#[cfg(windows)]
fn kill_group(child: &mut Child) {
    // Windows no ofrece aquí el grupo: se conserva el kill del hijo directo.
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
            // `.output()` dejaba stdin en null: un hijo nunca espera por nuestro TTY.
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
        // Con salida viva el stdout ya viajó en vivo línea a línea: el volcado
        // final (S2) es solo para corridas sin pantalla (sin duplicar).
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
    /// child polled by a watcher; past the plazo the parent KILLS the
    /// child (no orphan writes) and returns `PhaseFailed`. Los demas spawns
    /// sin hang plausible quedan en `run` (default del port).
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

    /// Variante cancelable (R-offline-2): el mismo watcher sondea el token y,
    /// disparado, mata al hijo y devuelve `UserAborted`. La descarga del
    /// modelo ocurre en el hijo del flow, así que matarlo ES detenerla.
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

/// Veredicto del watcher: muerte natural (status) o cancelación del token.
enum Verdict {
    Exited(i32),
    Cancelled,
}

/// Lector: stdout y stderr en hilos PARALELOS (el orden anterior —stdout
/// entero y después stderr— dejaba la barra tqdm muda hasta el EOF).
/// Ambos pipes se entregan EN VIVO a la salida activa (stdout ya no espera
/// al EOF); al cerrarse se publica el `(stdout, stderr)` completo. Sin
/// salida viva no se imprime nada en vivo: el volcado final de stdout (S2)
/// cubre ese camino sin duplicar líneas.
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

/// Drena un pipe del hijo sin esperar al EOF: separa por `\r`/`\n` (tqdm usa
/// `\r`), sanea cada línea y la entrega a la salida viva. Devuelve el texto
/// COMPLETO tal cual llegó, que es lo que recibe el llamador en
/// `CommandOutput`. Vale para stdout y stderr (ambos `Read`).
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

/// Una línea ya separada: tqdm ⇒ mensaje de la barra (una sola vez por texto);
/// el resto ⇒ log. Sin salida viva no se imprime nada (el texto ya viaja en el
/// `CommandOutput`). S2: la línea de log viaja COMPLETA (`log_full`); la
/// detección tqdm y la barra siguen viendo la copia truncada de pantalla.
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

/// Watcher: sondea el status con el lock tomado en ráfagas (así el padre
/// puede tomar el lock para el kill pasado el plazo). Con token, primero
/// mira la cancelación: disparada ⇒ kill + veredicto `Cancelled`. El token
/// es un `Arc`: llega clonado (la UI conserva el suyo).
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
            // El padre pudo vencer el plazo y soltar el canal: send(si llega)
            // falla y salimos — ningun thread queda eterno.
            let _ = status_tx.send(Verdict::Exited(status.code().unwrap_or(-1)));
            return;
        }
    });
    status_rx
}

/// Trunk único de `run_with_timeout`/`run_cancellable` (mismo lector y
/// watcher); `cancel: None` es el comportamiento byte-idéntico anterior.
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
            // El plazo del text_rx no re-verdicta: sin texto, vacíos.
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
            // El watcher ya hizo kill + wait; los buffers del lector se
            // descartan (la salida de una descarga cancelada no es dato).
            Err(WizardError::UserAborted)
        }
        Err(_) => {
            // Plazo vencido: matar al GRUPO (D-009) cierra los pipes y permite
            // que el lector publique el stderr vivo del gate (I-1). Drenar
            // ANTES del kill solo lee un canal aún abierto ⇒ stderr vacío.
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
