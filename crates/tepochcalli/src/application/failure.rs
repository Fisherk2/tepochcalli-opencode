//! Failure-log location + best-effort writer + vault-secret collector (T15).
//!
//! Logs live under the OS state dir (`$XDG_STATE_HOME/tepochcalli` on POSIX,
//! `%LOCALAPPDATA%/tepochcalli` on Windows) — never inside the vault. Reads
//! the vault config only to scrub the path-4 key from failure output.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::embedder_menu::config_path;

/// State-dir base scoped to the installer (never the vault). Per USER, not
/// per vault: every vault of the same user shares it.
#[must_use]
pub fn state_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        state_dir_from(None, local.as_deref(), &std::env::temp_dir())
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let xdg = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
        state_dir_from(home.as_deref(), xdg.as_deref(), &std::env::temp_dir())
    }
}

/// Pure state-dir decision (no env reads): `xdg` (`XDG_STATE_HOME` on Unix,
/// `LOCALAPPDATA` on Windows) → `home` (`~/.local/state`, Unix only) →
/// `tmp/tepochcalli-<pid>`. The tmp fallback is per process so two users
/// sharing a tmp can never collide; callers create it `0o700`, repair a
/// legacy `0755` dir and reject a symlink/non-dir.
#[must_use]
pub fn state_dir_from(home: Option<&Path>, xdg: Option<&Path>, tmp: &Path) -> PathBuf {
    if let Some(base) = xdg.filter(|path| !path.as_os_str().is_empty()) {
        return base.join("tepochcalli");
    }
    #[cfg(not(windows))]
    {
        if let Some(base) = home.filter(|path| !path.as_os_str().is_empty()) {
            return base.join(".local/state/tepochcalli");
        }
    }
    #[cfg(windows)]
    {
        let _ = home;
    }
    tmp.join(format!("tepochcalli-{}", std::process::id()))
}

/// Ensure `dir` is a user-private directory: create it `0700` on Unix
/// (default ACLs elsewhere), or repair a legacy `0755` dir to `0700` —
/// beta.1 created the state dir that way for its failure logs. A symlink or
/// a non-directory is refused (never chmod through a link); a chmod the
/// caller does not own surfaces as its own error.
pub(crate) fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "state dir is a symlink or not a directory",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                if meta.permissions().mode() & 0o077 != 0 {
                    // Repair, don't reject: the user's own beta.1 dir.
                    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(dir)
            }
            #[cfg(not(unix))]
            {
                std::fs::create_dir_all(dir)
            }
        }
        Err(e) => Err(e),
    }
}

/// Timestamped log path under `base`: `run-<pid>.log` (S7: a single log
/// per run for the leveled + trail log, also for maintenance).
#[must_use]
pub fn run_log_path_in(base: &Path, pid: u32) -> PathBuf {
    base.join(format!("run-{pid}.log"))
}

/// Current Unix time in seconds; `0` when the clock is unavailable.
#[must_use]
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Best-effort append of one failure entry; never fails the install further.
///
/// Unique append-to-disk seam of milestones and reports: the content goes
/// through the SAME editor as the trail writer
/// ([`crate::domain::failure::scrub_line`]) BEFORE the `writeln`, because
/// the S7 gate requires zero `hf_`/`sk-` in the file and `log_milestone`
/// puts raw vault paths (`preamble: target <path>`). It also writes with the
/// annotated secrets (`note_secrets`): the `report` covers its own, but a
/// secret without a prefix that arrives through the child's stderr only
/// deletes the annotated ones.
pub fn write_failure_log(path: &Path, entry: &str) {
    if let Some(parent) = path.parent() {
        let _ = ensure_private_dir(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write as _;
        let noted = crate::domain::failure::snapshot_secrets();
        let leaked: Vec<&str> = noted.iter().map(String::as_str).collect();
        let clean = crate::domain::failure::scrub_line(entry, &leaked);
        let _ = writeln!(file, "{clean}");
    }
}

thread_local! {
    /// Run log opened at startup: `(path, opening time)`. It is the SAME file
    /// that the bug panel publishes, so the measured milestones survive the
    /// bug instead of being born with it.
    static RUN_LOG: RefCell<Option<(PathBuf, std::time::Instant)>> = const { RefCell::new(None) };
}

/// Opens (only once per run) the log under the state dir:
/// `run-<pid>.log`.
#[must_use]
pub fn begin_run_log() -> PathBuf {
    begin_run_log_in(&state_dir(), std::process::id())
}

/// Same as [`begin_run_log`] with explicit base and id (tests without
/// touching the current state dir). Opening twice returns the same path and
/// does not truncate.
pub fn begin_run_log_in(base: &Path, pid: u32) -> PathBuf {
    RUN_LOG.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((path, _)) = slot.as_ref() {
            return path.clone();
        }
        let path = run_log_path_in(base, pid);
        if let Some(parent) = path.parent() {
            let _ = ensure_private_dir(parent);
        }
        // The file exists since startup: the panel does not announce a log
        // that has not yet been written. Append (never truncate): The same
        // `run-<pid>.log` that `init_logging` already opened retains its
        // lines.
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path);
        *slot = Some((path.clone(), std::time::Instant::now()));
        path
    })
}

/// `[{HH:MM:SS.mmm} +{elapsed}ms] {line}` in the run log: the trail
/// clock (UTC of `domain::clock`, S2) plus the accumulated elapsed.
/// Without log open it is a no-op (commands without `install`).
pub fn log_milestone(line: &str) {
    RUN_LOG.with(|cell| {
        if let Some((path, started)) = cell.borrow().as_ref() {
            let (secs, millis) = crate::domain::clock::unix_now();
            let (hours, minutes, seconds, millis) = crate::domain::clock::hms_millis(secs, millis);
            write_failure_log(
                path,
                &format!(
                    "[{hours:02}:{minutes:02}:{seconds:02}.{millis:03} +{}ms] {line}",
                    started.elapsed().as_millis()
                ),
            );
        }
    });
}

/// Log path for this run; The bug panel publishes exactly this.
#[must_use]
pub fn current_run_log() -> Option<PathBuf> {
    RUN_LOG.with(|cell| cell.borrow().as_ref().map(|(path, _)| path.clone()))
}

/// Closes the run log (tests only: production lives until exit).
pub fn end_run_log() {
    RUN_LOG.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// Secrets to scrub: the path-4 `api_key` when the vault config holds one.
/// Best-effort: a missing/unreadable config yields no secrets.
#[must_use]
pub fn secrets_from_vault(vault: &Path) -> Vec<String> {
    // Same file `embedder_menu::config_path` names (written by `write_config`).
    let body = match std::fs::read_to_string(config_path(vault)) {
        Ok(body) => body,
        Err(_) => return Vec::new(),
    };
    config_value(&body, "api_key").into_iter().collect()
}

/// The shared reader with the secret-specific contract on top: a blank value
/// is not a secret to redact (`domain::failure::redact` rightly refuses it),
/// so the `Some("")` the canonical reader returns becomes `None` here.
fn config_value(body: &str, key: &str) -> Option<String> {
    super::text::config_value(body, key).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_value_unescapes_what_the_writer_escaped() {
        // Forma que `embedder_menu::external_config` produce para una clave
        // con comilla y barra: el secreto tiene que leerse exacto para que el
        // redactor pueda borrarlo entero (un fragmento sobrevive al log).
        let body = "[embedding]\nprovider = \"litellm\"\n\
                    model = \"openai/text-embedding-3-small\"\n\
                    api_key = \"sk-\\\"a\\\\b\"\n";
        assert_eq!(
            config_value(body, "api_key").as_deref(),
            Some("sk-\"a\\b"),
            "leer la clave debe devolver el valor original"
        );
    }

    /// El log nace al arrancar y acumula una línea por hito con su
    /// timestamp y el tiempo transcurrido desde la apertura.
    #[test]
    fn the_run_log_records_each_milestone_with_timestamp_and_elapsed() {
        end_run_log();
        let dir = tempfile::tempdir().expect("base del state dir");
        let path = begin_run_log_in(dir.path(), 42);
        assert_eq!(current_run_log().as_deref(), Some(path.as_path()));
        log_milestone("I1 workspace files");
        log_milestone("I5 deps + index-meta");
        // Abrir de nuevo no trunca ni cambia de fichero.
        assert_eq!(begin_run_log_in(dir.path(), 42), path);
        end_run_log();
        assert_eq!(current_run_log(), None, "cerrado tras end_run_log");

        let name = path.file_name().unwrap_or_default().to_string_lossy();
        assert_eq!(name, "run-42.log");
        let body = std::fs::read_to_string(&path).expect("log escrito");
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines.len(), 2, "una línea por hito: {body}");
        for (line, expected) in lines
            .iter()
            .zip(["I1 workspace files", "I5 deps + index-meta"])
        {
            assert!(line.starts_with('['), "timestamp: {line}");
            assert!(line.contains(" +"), "elapsed acumulado: {line}");
            assert!(line.contains("ms] "), "milisegundos: {line}");
            assert!(line.ends_with(expected), "{line}");
        }
        // Sin log abierto, escribir un hito es un no-op.
        log_milestone("sin log");
    }

    /// S7 (regresión TDD 2026-12-08): el gate `grep -E 'hf_[A-Za-z]|sk-'` = 0
    /// es sobre el `.log`, y `preamble: target <ruta del vault>` viaja por
    /// `log_milestone` — una ruta con componente `hf_…` no puede aterrizar
    /// en crudo en el archivo aunque la capa del trail sí redactaría.
    #[test]
    fn los_hitos_se_escriben_redactados_en_el_log_de_la_corrida() {
        end_run_log();
        let dir = tempfile::tempdir().expect("base del state dir");
        begin_run_log_in(dir.path(), 43);
        log_milestone("preamble: target /tmp/vaults/hf_A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6");
        log_milestone("preamble: target /tmp/vaults/sk-live-3f8a/path4");
        end_run_log();

        let body = std::fs::read_to_string(run_log_path_in(dir.path(), 43)).expect("log escrito");
        assert!(
            body.contains("[redacted]"),
            "evidencia de que la redacción corrió: {body}"
        );
        assert!(!body.contains("hf_"), "hf_ crudo en el log: {body}");
        assert!(!body.contains("sk-"), "sk- crudo en el log: {body}");
    }

    /// P1 (regresión TDD 2026-12-08): un secreto SIN prefijo (`sk-`/`hf_`) que
    /// solo se conoce por `note_secrets` (la clave viva del vault) no puede
    /// quedar en claro en el `.log`: `write_failure_log` redacta con la lista
    /// anotada, no con `&[]`.
    #[test]
    fn los_secretos_anotados_se_redactan_en_el_log_de_la_corrida() {
        use crate::domain::failure::note_secrets;

        end_run_log();
        let dir = tempfile::tempdir().expect("base del state dir");
        begin_run_log_in(dir.path(), 45);
        note_secrets(&["S3cr3t-sin-prefijo"]);
        log_milestone("preamble: api S3cr3t-sin-prefijo fin");
        end_run_log();

        let body = std::fs::read_to_string(run_log_path_in(dir.path(), 45)).expect("log escrito");
        assert!(
            !body.contains("S3cr3t-sin-prefijo"),
            "secreto anotado sin prefijo en claro: {body}"
        );
        assert!(
            body.contains("[redacted]"),
            "evidencia de que la redacción corrió: {body}"
        );
    }

    /// P1-3 (fiel del no-truncado): `begin_run_log_in` abre el MISMO
    /// `run-<pid>.log` en append, así que lo que `init_logging` ya escribió
    /// no se pierde al abrir el log de la corrida.
    #[test]
    fn begin_run_log_in_no_trunca_un_log_ya_escrito() {
        end_run_log();
        let dir = tempfile::tempdir().expect("base del state dir");
        let path = run_log_path_in(dir.path(), 46);
        std::fs::write(&path, "antes\n").expect("log previo");
        begin_run_log_in(dir.path(), 46);
        log_milestone("después");
        end_run_log();

        let body = std::fs::read_to_string(&path).expect("log escrito");
        assert!(body.contains("antes"), "línea previa truncada: {body}");
        assert!(body.contains("después"), "hito no escrito: {body}");
    }

    #[test]
    fn config_value_returns_none_for_an_empty_secret() {
        // Divergencia deliberada con las otras tres copias (que devuelven
        // `Some("")`): una clave vacía no es un secreto que borrar.
        assert_eq!(config_value("api_key = \"\"\n", "api_key"), None);
        assert_eq!(config_value("provider = \"none\"\n", "api_key"), None);
    }
}
