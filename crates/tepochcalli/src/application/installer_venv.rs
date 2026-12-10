//! I4 (split de `installer.rs`, S3): bootstrap del `uv` pineado + venv + deps.
//!
//! El `uv` real vive en el OS state dir y el vault solo recibe un symlink en
//! Unix (invariante de Codice, ADR-011); `models/`, `db/` y
//! `tepochcalli.toml` nunca se tocan aquí (el deshacer total es T14).
//! Re-exportado por `installer.rs` para conservar sus caminos públicos.
//!
//! shortcut: TODA falla de `std::fs` en este módulo se mapea a
//! `WizardError::PermissionDenied` (convención T7); un `ENOSPC`/`ENOENT`
//! llega al panel como permiso. Sube a diagnósticos por `ErrorKind` cuando
//! T7/T15 los pida — hasta entonces la deuda está declarada aquí una vez.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::adapters::archive::{extract_tar_gz, extract_zip};
use crate::adapters::fetch::{self, UvAsset};
#[cfg(unix)]
use crate::domain::CancelToken;
use crate::domain::WizardError;

use super::failure::{ensure_private_dir, state_dir};
use super::installer::{
    runtime_dir, uv_binary_name, venv_python, Phase4Report, Phase5Report, IMPORT_CHECK, UV_BIN_DIR,
    UV_LINK_MODE, UV_MANAGED_PYTHON, UV_PROJECT_ENVIRONMENT, UV_STAGE_DIR, VENV_DIR_NAME,
};
use crate::ports::{CommandOutput, CommandRunner, HttpClient, Ui};

/// I4 (ex-I4): managed Python + empty venv — `uv python install` + `uv venv
/// --clear`. Failure compensates `venv/` only; `bin/` (uv) stays.
pub fn run_venv_setup(proc: &dyn CommandRunner, vault: &Path) -> Result<Phase5Report, WizardError> {
    let uv = uv_binary_path(vault);
    if !uv.is_file() {
        return Err(WizardError::Internal);
    }
    let program = uv.to_str().ok_or(WizardError::Internal)?;
    let project = runtime_dir(vault);
    std::fs::create_dir_all(&project).map_err(|_| WizardError::PermissionDenied)?;
    let venv = project.join(VENV_DIR_NAME);
    std::fs::create_dir_all(&venv).map_err(|_| WizardError::PermissionDenied)?;
    let env = [UV_PROJECT_ENVIRONMENT];
    let outcome = (|| {
        run_checked(
            proc,
            program,
            &["python", "install", UV_MANAGED_PYTHON],
            &project,
            &env,
            INSTALL_SYNC_TIMEOUT,
        )?;
        // El venv es estado derivado: `--clear` hace la reinstalación idempotente.
        run_checked(
            proc,
            program,
            &["venv", "--clear", VENV_DIR_NAME],
            &project,
            &env,
            INSTALL_SYNC_TIMEOUT,
        )?;
        Ok(())
    })();
    if outcome.is_err() {
        // La causa original manda: un fallo al compensar no la sustituye.
        let _ = compensate_phase5(vault);
    }
    outcome?;
    Ok(Phase5Report {
        venv: runtime_dir(vault).join(VENV_DIR_NAME),
    })
}

/// Extra de torch por device persistido (ADR-026): `cuda`/`cuda:N` → la
/// variante CUDA del lock único; todo lo demás (`cpu`, `mps`, `auto` y los
/// providers sin device —api/none—) → `cpu`. Forma de venv uniforme: el
/// import-check y los imports del flow asumen torch presente siempre; el
/// coste en disco de una rueda CPU donde no se usa es el precio aceptado.
pub(crate) fn sync_extra(device: Option<&str>) -> &'static str {
    match device {
        Some(d) if d == "cuda" || d.starts_with("cuda:") => "cu130",
        _ => "cpu",
    }
}

/// Argv puro del sync de usuario (ADR-026): lock congelado, SIN el grupo dev
/// (dev es del repo, no de quien recibe el vault) y con exactamente un extra.
fn sync_args(device: Option<&str>) -> Vec<String> {
    [
        "sync",
        "--frozen",
        "--no-dev",
        "--extra",
        sync_extra(device),
    ]
    .iter()
    .map(|arg| arg.to_string())
    .collect()
}

/// Entorno del sync: venv del proyecto + copia explícita (N0/NTFS).
fn sync_env() -> [(&'static str, &'static str); 2] {
    [UV_PROJECT_ENVIRONMENT, UV_LINK_MODE]
}

/// I5 (ex-I4): `uv sync --frozen --no-dev --extra <device>` + import check.
/// Failure compensates `venv/` only — `bin/` stays (the total unwind is
/// T14, not here).
pub fn run_deps_sync(
    proc: &dyn CommandRunner,
    vault: &Path,
    device: Option<&str>,
) -> Result<(), WizardError> {
    let uv = uv_binary_path(vault);
    if !uv.is_file() {
        return Err(WizardError::Internal);
    }
    let program = uv.to_str().ok_or(WizardError::Internal)?;
    let project = runtime_dir(vault);
    let args_owned = sync_args(device);
    let args: Vec<&str> = args_owned.iter().map(String::as_str).collect();
    let env = sync_env();
    let outcome = (|| {
        run_checked(proc, program, &args, &project, &env, INSTALL_SYNC_TIMEOUT)?;
        let python = venv_python(&project.join(VENV_DIR_NAME));
        let interpreter = python.to_str().ok_or(WizardError::Internal)?;
        run_checked(
            proc,
            interpreter,
            &["-c", IMPORT_CHECK],
            &project,
            &[],
            INSTALL_SYNC_TIMEOUT,
        )?;
        Ok(())
    })();
    if outcome.is_err() {
        // La causa original manda: un fallo al compensar no la sustituye.
        let _ = compensate_phase5(vault);
    }
    outcome
}

pub(super) fn uv_binary_path(vault: &Path) -> PathBuf {
    runtime_dir(vault).join(UV_BIN_DIR).join(uv_binary_name())
}

/// V-19 (I4 y U4): la puerta de dependencias es un solo texto y un solo
/// contrato. `Ok(true)` = aceptada; `Ok(false)` = rechazada (el caller decide
/// su diagnóstico); `Err` = el prompt falló (Esc/IO). Un panel, una pregunta:
/// I4 y U4 ya no pueden divergir.
pub fn confirm_dependencies(ui: &dyn Ui) -> Result<bool, WizardError> {
    ui.panel(
        "Dependencies",
        "Locked project dependencies will be installed with `uv sync --frozen` \
         into `.tepochcalli/venv/`.\n\
         Nothing is installed on your host.",
    );
    Ok(ui.select(
        "Do you accept installing these dependencies?",
        &["Yes", "No"],
        0,
    )? == 0)
}

/// V-19 completa (I4 + U4): pregunta compartida, aceptación implícita sin TTY
/// y rechazo tipado. `command` nombra el flujo («install»/«update») y `stage`
/// el hito («I4»/«U4») del log. Aviso y rechazo salen por `ui.panel` en ambos
/// caminos (en I4 el aviso era stderr): un solo canal y una sola decisión.
pub fn v19_gate(
    ui: &dyn Ui,
    non_interactive: bool,
    command: &str,
    stage: &str,
) -> Result<(), WizardError> {
    if non_interactive {
        ui.panel(
            "Dependencies",
            &format!(
                "warning: {command}: dependency gate (V-19) accepted implicitly \
                 (--non-interactive)"
            ),
        );
        super::failure::log_milestone(&format!(
            "{stage} V-19 accepted implicitly (--non-interactive)"
        ));
        return Ok(());
    }
    if confirm_dependencies(ui)? {
        super::failure::log_milestone(&format!("{stage} V-19 accepted"));
        Ok(())
    } else {
        ui.panel(
            "Dependencies",
            &format!("{command}: the dependency gate (V-19) was rejected"),
        );
        Err(WizardError::UserAborted)
    }
}

/// Empty `dir`, creating it (an interrupted I4 may leave a stale stage).
fn clear_dir(dir: &Path) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention;
    // T15 refines the panel).
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(WizardError::PermissionDenied),
    }
    std::fs::create_dir_all(dir).map_err(|_| WizardError::PermissionDenied)
}

/// Remove a stale file/symlink without following it; a real FS failure is
/// reported instead of masking the phase error.
fn remove_file_if_present(path: &Path) -> Result<(), WizardError> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(WizardError::PermissionDenied),
    }
    Ok(())
}

/// Unpack the verified release asset (tar.gz on Unix, zip on Windows).
fn extract_uv_asset(archive: &Path, stage: &Path) -> Result<(), WizardError> {
    let is_zip = archive
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".zip"));
    let file = std::fs::File::open(archive).map_err(|_| WizardError::PayloadCorrupt)?;
    if is_zip {
        extract_zip(file, stage).map_err(|_| WizardError::PayloadCorrupt)
    } else {
        extract_tar_gz(file, stage).map_err(|_| WizardError::PayloadCorrupt)
    }
}

/// Locate the `uv` binary inside the extracted stage: either at the stage
/// root or one level deep (the released layout nests it as `<stem>/uv`).
fn find_uv_binary(stage: &Path) -> Option<PathBuf> {
    let want = uv_binary_name();
    let direct = stage.join(want);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(stage).ok()?;
    for entry in entries.flatten() {
        let nested = entry.path().join(want);
        if nested.is_file() {
            return Some(nested);
        }
    }
    None
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), WizardError> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut perms = std::fs::metadata(path)
        .map_err(|_| WizardError::PermissionDenied)?
        .permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).map_err(|_| WizardError::PermissionDenied)
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), WizardError> {
    Ok(())
}

/// Run `program` with explicit argv + cwd + env; any non-zero status is a
/// compensated phase failure (exit codes, never text, cross the boundary).
/// Plazo de los spawns de I4 (L3-6): `uv python install` / `venv` /
/// `sync --frozen` son red + despaquete; 600 s los guarda de colgados
/// (kill typed `PhaseFailed`, un instalación que no deja de colgar).
const INSTALL_SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

fn run_checked(
    proc: &dyn CommandRunner,
    program: &str,
    args: &[&str],
    cwd: &Path,
    env: &[(&str, &str)],
    timeout: std::time::Duration,
) -> Result<CommandOutput, WizardError> {
    let out = proc.run_with_timeout(program, args, cwd, env, timeout)?;
    if out.status == 0 {
        Ok(out)
    } else {
        Err(WizardError::PhaseFailed)
    }
}

/// Sequence for per-invocation scratch names: the pid alone is not unique
/// inside one process, and two concurrent installs must never share a stage.
static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// The state root is per user (shared by every vault): it must be a real
/// directory and end up private. A legacy `0755` dir from beta.1 is repaired
/// to `0700`, not rejected; a symlink, a non-dir or a chmod the user does not
/// own is `PermissionDenied`.
fn ensure_state_root(state_root: &Path) -> Result<(), WizardError> {
    ensure_private_dir(state_root).map_err(|_| WizardError::PermissionDenied)?;
    let meta = std::fs::symlink_metadata(state_root).map_err(|_| WizardError::PermissionDenied)?;
    if meta.file_type().is_symlink() {
        return Err(WizardError::PermissionDenied);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(WizardError::PermissionDenied);
        }
    }
    Ok(())
}

fn install_uv(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    asset: &UvAsset,
    state_root: &Path,
) -> Result<Phase4Report, WizardError> {
    ensure_state_root(state_root)?;
    // Codice invariant: bytes + exec bit stay outside the vault; the target
    // receives only a link (no chmod on a mode-bit-discarding filesystem).
    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let stage = state_root.join(format!("{UV_STAGE_DIR}-{}-{seq}", std::process::id()));
    let external = state_root.join(UV_BIN_DIR).join(uv_binary_name());
    let tmp = state_root.join(UV_BIN_DIR).join(format!(
        "{}.tmp-{}-{seq}",
        uv_binary_name(),
        std::process::id()
    ));
    let outcome = install_uv_staged(http, proc, vault, asset, &stage, &external, &tmp);
    // Per-invocation scratch: gone on success and failure alike.
    let _ = std::fs::remove_dir_all(&stage);
    // No-op after a successful rename; cleans a half copy otherwise.
    let _ = std::fs::remove_file(&tmp);
    outcome
}

fn install_uv_staged(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    asset: &UvAsset,
    stage: &Path,
    external: &Path,
    tmp: &Path,
) -> Result<Phase4Report, WizardError> {
    clear_dir(stage)?;
    let archive = stage.join(asset.filename);
    // SHA-256 verified BEFORE anything is trusted (the adapter enforces it).
    http.download(&fetch::uv_download_url(asset), &archive, asset.sha256_hex)?;
    extract_uv_asset(&archive, stage)?;
    let staged = find_uv_binary(stage).ok_or(WizardError::PayloadCorrupt)?;
    if let Some(parent) = external.parent() {
        std::fs::create_dir_all(parent).map_err(|_| WizardError::PermissionDenied)?;
    }
    // Private temp + chmod, then rename onto the shared name: no reader ever
    // sees a truncated executable. Unix rename replaces atomically; Windows
    // refuses an existing target, so remove it first.
    std::fs::copy(&staged, tmp).map_err(|_| WizardError::PermissionDenied)?;
    set_executable(tmp)?;
    #[cfg(windows)]
    remove_file_if_present(external)?;
    std::fs::rename(tmp, external).map_err(|_| WizardError::PermissionDenied)?;
    let program = external.to_str().ok_or(WizardError::Internal)?.to_string();
    let out = proc.run_with_timeout(
        &program,
        &["--version"],
        vault,
        &[],
        std::time::Duration::from_secs(120),
    )?;
    if out.status != 0 {
        return Err(WizardError::PayloadCorrupt);
    }
    let version = out
        .stdout
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();

    // The documented vault path stays in the report/resume artifact; I4
    // resolves it through the link.
    let target = uv_binary_path(vault);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|_| WizardError::PermissionDenied)?;
    }
    remove_file_if_present(&target)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(external, &target).map_err(|_| WizardError::PermissionDenied)?;
    #[cfg(not(unix))]
    std::fs::copy(external, &target).map_err(|_| WizardError::PermissionDenied)?;

    Ok(Phase4Report {
        uv: target,
        version,
    })
}

/// I4: download the pinned `uv` asset, verify, install it in the state dir,
/// link it at `.tepochcalli/bin/uv` and prove it runs. Failure compensates
/// both `bin/` dirs + stage.
pub fn run_phase4(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
) -> Result<Phase4Report, WizardError> {
    let asset = fetch::uv_asset_for_current_platform().ok_or(WizardError::PrereqPlatform)?;
    run_phase4_with(http, proc, vault, asset)
}

/// I4 with an explicit asset (test seam: the table pins the official
/// release, so fakes carry their fixture's own hash — T7 precedent).
pub fn run_phase4_with(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    asset: &UvAsset,
) -> Result<Phase4Report, WizardError> {
    run_phase4_with_state(http, proc, vault, asset, &state_dir())
}

/// I4 with an explicit asset and state root (test seam: keeps the real
/// `$HOME`/`$XDG_STATE_HOME` out of fixtures).
pub fn run_phase4_with_state(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    asset: &UvAsset,
    state_root: &Path,
) -> Result<Phase4Report, WizardError> {
    let outcome = install_uv(http, proc, vault, asset, state_root);
    if outcome.is_err() {
        compensate_phase4(vault);
    }
    outcome
}

/// I4 compensation: remove the vault `bin/` only. `<state>/bin` is shared by
/// every vault of this user and each stage belongs to the running
/// `install_uv`, so neither is removed here. NEVER the whole state root
/// (failure logs live there), nor `models/`, `db/` or `tepochcalli.toml`; missing
/// dirs are a no-op.
pub fn compensate_phase4(vault: &Path) {
    let _ = std::fs::remove_dir_all(runtime_dir(vault).join(UV_BIN_DIR));
}

/// I4 compensation (ex-I4): remove `venv/` only. `bin/` stays; `models/`,
/// `db/` and `tepochcalli.toml` are never touched; missing dirs are a no-op. The failure is
/// returned so the caller never reports a half-removed venv as success.
pub fn compensate_phase5(vault: &Path) -> Result<(), WizardError> {
    let venv = runtime_dir(vault).join(VENV_DIR_NAME);
    // Token fresco: la compensación corre tras el disparo de cancelación.
    #[cfg(unix)]
    let cancel = CancelToken::new();
    #[cfg(unix)]
    let outcome = super::removal::remove_scope(vault, &venv, &cancel).map(|_| ());
    #[cfg(windows)]
    let outcome = std::fs::remove_dir_all(&venv).map_err(super::maintenance::map_fs);
    outcome
}

#[cfg(test)]
mod tests {
    use super::{confirm_dependencies, sync_args, sync_env, sync_extra};
    use crate::domain::{MenuAction, WizardError};
    use crate::ports::{MenuView, Ui};
    use std::cell::RefCell;

    /// Ui que captura la puerta V-19 y contesta con `answer` (0 = Yes).
    struct Capture {
        panel: RefCell<Option<(String, String)>>,
        select: RefCell<Option<(String, Vec<String>, usize)>>,
        answer: usize,
    }

    impl Default for Capture {
        fn default() -> Self {
            Self {
                panel: RefCell::new(None),
                select: RefCell::new(None),
                answer: 0,
            }
        }
    }

    impl Ui for Capture {
        fn select(
            &self,
            prompt: &str,
            options: &[&str],
            default_index: usize,
        ) -> Result<usize, WizardError> {
            *self.select.borrow_mut() = Some((
                prompt.to_string(),
                options.iter().map(|o| (*o).to_string()).collect(),
                default_index,
            ));
            Ok(self.answer)
        }

        fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn panel(&self, title: &str, body: &str) {
            *self.panel.borrow_mut() = Some((title.to_string(), body.to_string()));
        }

        fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
            Err(WizardError::UserAborted)
        }
    }

    /// ADR-026: matriz device→extra del sync de usuario, siempre con
    /// `--no-dev` (el grupo dev no viaja al venv del usuario).
    #[test]
    fn sync_args_map_the_persisted_device_to_one_torch_extra() {
        let cases = [
            (Some("cpu"), "cpu"),
            (Some("cuda"), "cu130"),
            (Some("cuda:2"), "cu130"),
            (None, "cpu"), // api/none: forma de venv uniforme (ver sync_extra)
            (Some("mps"), "cpu"),
            (Some("auto"), "cpu"),
        ];
        for (device, extra) in cases {
            assert_eq!(sync_extra(device), extra, "device {device:?}");
            assert_eq!(
                sync_args(device),
                ["sync", "--frozen", "--no-dev", "--extra", extra],
                "device {device:?} ⇒ un solo extra, sin dev"
            );
        }
        assert!(
            sync_env().contains(&("UV_LINK_MODE", "copy")),
            "N0: copia explícita, sin fallback de hardlink entre filesystems"
        );
        assert!(sync_env().contains(&("UV_PROJECT_ENVIRONMENT", "venv")));
    }

    /// V-19 (I4 = U4): un único panel y una única pregunta. El caller decide
    /// el diagnóstico del «No», pero el texto no puede volver a divergir.
    #[test]
    fn v19_panel_and_prompt_are_one_shared_text() {
        let accept = Capture::default();
        assert_eq!(confirm_dependencies(&accept), Ok(true));
        let (title, body) = accept.panel.borrow().clone().expect("panel V-19");
        assert_eq!(title, "Dependencies");
        assert!(body.contains("`uv sync --frozen`"), "got:\n{body}");
        assert!(body.contains("`.tepochcalli/venv/`"), "got:\n{body}");
        assert!(
            body.contains("Nothing is installed on your host."),
            "got:\n{body}"
        );
        let (prompt, options, default) = accept.select.borrow().clone().expect("prompt V-19");
        assert_eq!(prompt, "Do you accept installing these dependencies?");
        assert_eq!(options, vec!["Yes".to_string(), "No".to_string()]);
        assert_eq!(default, 0, "«Yes» preseleccionado");

        let reject = Capture {
            answer: 1,
            ..Capture::default()
        };
        assert_eq!(confirm_dependencies(&reject), Ok(false), "«No» = rechazo");
    }
}
