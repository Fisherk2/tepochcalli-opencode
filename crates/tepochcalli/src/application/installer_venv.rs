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
use super::HomeView;
use crate::ports::{
    clear_screen, current_live_output, CommandOutput, CommandRunner, HttpClient, Ui,
};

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

/// Extra de torch por device persistido + vendor/CC sonda (ADR-026/027/028):
/// `cuda`/`cuda:N` con vendor AMD → `rocm714` (la fila ROCm persiste el
/// mismo device `cuda` vía el shim HIP; solo cambia la rueda); con
/// vendor NVIDIA o desconocido, CC en [5.0, 7.5) → `cu126`, el resto de
/// CUDA (CC ≥ 7.5, desconocido o < 5.0) → `cu130`; todo lo demás (`cpu`,
/// `mps`, `auto` y los providers sin device —api/none—) → `cpu`. Forma de
/// venv uniforme: el import-check y los imports del flow asumen torch
/// presente siempre; el coste en disco de una rueda CPU donde no se usa es
/// el precio aceptado.
pub(crate) fn sync_extra(
    device: Option<&str>,
    vendor: Option<crate::ports::GpuVendor>,
    cc: Option<(u8, u8)>,
) -> &'static str {
    match device {
        Some(d) if d == "cuda" || d.starts_with("cuda:") => match vendor {
            Some(crate::ports::GpuVendor::Amd) => "rocm714",
            _ => match cc {
                Some((major, minor))
                    if (50..75).contains(&(u16::from(major) * 10 + u16::from(minor))) =>
                {
                    "cu126"
                }
                _ => "cu130",
            },
        },
        _ => "cpu",
    }
}

/// Argv puro del sync de usuario (ADR-026): lock congelado, SIN el grupo dev
/// (dev es del repo, no de quien recibe el vault) y con exactamente un extra.
fn sync_args(
    device: Option<&str>,
    vendor: Option<crate::ports::GpuVendor>,
    cc: Option<(u8, u8)>,
) -> Vec<String> {
    [
        "sync",
        "--frozen",
        "--no-dev",
        "--extra",
        sync_extra(device, vendor, cc),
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
    vendor: Option<crate::ports::GpuVendor>,
    cc: Option<(u8, u8)>,
) -> Result<(), WizardError> {
    let uv = uv_binary_path(vault);
    if !uv.is_file() {
        return Err(WizardError::Internal);
    }
    let program = uv.to_str().ok_or(WizardError::Internal)?;
    let project = runtime_dir(vault);
    let args_owned = sync_args(device, vendor, cc);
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

/// Escanea los paquetes del `uv.lock` SIN parser TOML nuevo (spec: scan de
/// `[[package]]`): por bloque, el primer `name =` y el primer `version =`.
/// El paquete raíz del proyecto (`tepochcalli-flow`, editable) no es una
/// descarga: se excluye. Pura para pinar con fixtures.
fn parse_lock_packages(text: &str) -> Vec<(String, String)> {
    fn field(segment: &str, key: &str) -> Option<String> {
        let prefix = format!("{key} = \"");
        segment
            .lines()
            .find_map(|line| line.strip_prefix(&prefix)?.strip_suffix('"'))
            .map(str::to_string)
    }
    text.split("[[package]]")
        .skip(1)
        .filter_map(
            |segment| match (field(segment, "name"), field(segment, "version")) {
                (Some(name), Some(version)) if name != "tepochcalli-flow" => Some((name, version)),
                _ => None,
            },
        )
        .collect()
}

/// Filtra el lock universal (210 entradas con las cuatro variantes de
/// torch, ADR-028) a la del extra elegido, reusando el mapeo `sync_extra`
/// del sync real. Discriminación derivada del lock regenerado (2026-12-11):
/// - torch por sufijo de versión (`+cpu`/`+cu126`/`+cu130`/`+rocm7.14`; el
///   `2.14.1` pelón es la entrada darwin del extra cpu);
/// - `nvidia-*-cu12` → cu126; `nvidia-*-cu13` y los `nvidia-*` pelones
///   (ruedas cu13 sin sufijo en este lock) → cu130;
/// - `cuda-toolkit`/`cuda-bindings` comparten nombre entre forks: manda la
///   versión (`12.*` → cu126, `13.*` → cu130);
/// - `rocm`, `rocm-sdk-*` (core/libraries + 25× device-gfx) y
///   `triton-rocm` → rocm714.
///
/// shortcut: el lock es universal/multiplataforma; la lista APROXIMA las
/// descargas de la variante elegida (sin resolver markers por plataforma ni
/// por SO). `triton` (3.8.0, una sola entrada que usan AMBAS ruedas CUDA) y
/// `cuda-pathfinder` aparecen en las dos listas CUDA: aproximación declarada.
fn filter_lock_packages(packages: &[(String, String)], extra: &str) -> Vec<(String, String)> {
    /// Fork dueño de la entrada; `None` = compartida por todos los extras,
    /// `Some("cuda")` = compartida solo por las dos ruedas CUDA.
    fn fork(name: &str, version: &str) -> Option<&'static str> {
        if name == "torch" {
            return Some(match version.rsplit_once('+').map(|(_, s)| s) {
                Some("cu126") => "cu126",
                Some("cu130") => "cu130",
                Some("rocm7.14") => "rocm714",
                _ => "cpu",
            });
        }
        if name.ends_with("-cu12") {
            return Some("cu126");
        }
        if name.ends_with("-cu13") || name.starts_with("nvidia-") {
            return Some("cu130");
        }
        if name == "cuda-toolkit" || name == "cuda-bindings" {
            return Some(if version.starts_with("12.") {
                "cu126"
            } else {
                "cu130"
            });
        }
        if name == "rocm" || name.starts_with("rocm-sdk-") || name == "triton-rocm" {
            return Some("rocm714");
        }
        if name == "triton" || name.starts_with("cuda-") {
            return Some("cuda");
        }
        None
    }
    packages
        .iter()
        .filter(|(name, version)| match fork(name, version) {
            None => true,
            Some("cuda") => extra == "cu126" || extra == "cu130",
            Some(owner) => owner == extra,
        })
        .cloned()
        .collect()
}

/// Paquetes a listar en V‑19 para este vault+device: lee el `uv.lock` ya
/// publicado en el runtime y lo filtra por el extra del sync. `None` =
/// lock ilegible o vacío ⇒ el panel cae al texto genérico histórico
/// (nunca nombres inventados).
fn locked_packages(
    vault: &Path,
    device: Option<&str>,
    vendor: Option<crate::ports::GpuVendor>,
    cc: Option<(u8, u8)>,
) -> Option<Vec<(String, String)>> {
    let text = std::fs::read_to_string(runtime_dir(vault).join("uv.lock")).ok()?;
    let packages =
        filter_lock_packages(&parse_lock_packages(&text), sync_extra(device, vendor, cc));
    (!packages.is_empty()).then_some(packages)
}

/// Secuencia obligatoria de una gate dentro de la barra (F9): suspender
/// sostenido (target oculto + watcher en pausa) → clear → panel Screen →
/// select → al salir, clear de nuevo y repintado de la cabecera de la
/// operación → reanudar. Durante la gate no se dibuja barra ni logs; al
/// volver, la pantalla es cabecera + barra, sin restos de la gate. Sin
/// salida viva (sin barra) todo se degrada a panel+select directos.
fn gate_select(
    ui: &dyn Ui,
    text: &str,
    prompt: &str,
    options: &[&str],
    default: usize,
) -> Result<usize, WizardError> {
    let live = current_live_output();
    if let Some(live) = &live {
        live.set_suspended(true);
    }
    clear_screen();
    ui.screen_panel(text);
    let picked = ui.select(prompt, options, default);
    if let Some(live) = live {
        clear_screen();
        live.repaint_header();
        live.set_suspended(false);
    }
    picked
}

/// V‑19 (I4 y U4): la puerta de dependencias es un solo texto y un solo
/// contrato. `Ok(true)` = aceptada; `Ok(false)` = rechazada (el caller decide
/// su diagnóstico); `Err` = el prompt falló (Esc/IO). Una pantalla Screen
/// con bloque común, una pregunta: I4 y U4 ya no pueden divergir. Con lista:
/// TODAS las dependencias del lock (filtradas por variante) ANTES del
/// consentimiento; sin lock legible, el texto genérico de siempre.
pub fn confirm_dependencies(
    ui: &dyn Ui,
    view: &HomeView,
    packages: Option<&[(String, String)]>,
    extra: &str,
) -> Result<bool, WizardError> {
    let screen = crate::adapters::ui_wizard::v19_screen(view, packages, extra);
    let picked = gate_select(
        ui,
        &screen.render(),
        "Do you accept installing these dependencies?",
        &["Yes", "No"],
        0,
    )?;
    Ok(picked == 0)
}

/// V‑19 completa (I4 + U4): pregunta compartida, aceptación implícita sin TTY
/// y rechazo tipado. `command` nombra el flujo («install»/«update») y `stage`
/// el hito («I4»/«U4») del log. Aviso y rechazo salen por `ui.panel` en ambos
/// caminos (en I4 el aviso era stderr): un solo canal y una sola decisión.
/// La lista sale del `uv.lock` del vault, filtrada por el `device` persistido
/// (el mismo que usará el sync); sin TTY se anuncia solo el conteo.
#[allow(clippy::too_many_arguments)] // I4/U4 comparten puerta; bundle nuevo por dos callers no compensa
pub fn v19_gate(
    ui: &dyn Ui,
    non_interactive: bool,
    command: &str,
    stage: &str,
    vault: &Path,
    device: Option<&str>,
    vendor: Option<crate::ports::GpuVendor>,
    cc: Option<(u8, u8)>,
    view: &HomeView,
) -> Result<(), WizardError> {
    let extra = sync_extra(device, vendor, cc);
    let packages = locked_packages(vault, device, vendor, cc);
    if non_interactive {
        let count = packages
            .as_ref()
            .map(|packages| format!(" ({} locked packages)", packages.len()))
            .unwrap_or_default();
        ui.panel(
            "Dependencies",
            &format!(
                "warning: {command}: dependency gate (V-19) accepted implicitly \
                 (--non-interactive){count}"
            ),
        );
        super::failure::log_milestone(&format!(
            "{stage} V-19 accepted implicitly (--non-interactive)"
        ));
        return Ok(());
    }
    if confirm_dependencies(ui, view, packages.as_deref(), extra)? {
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

/// V‑20: puerta OPT-IN del gate `embed-check` (Install I5 y Change C2-post).
/// Default = `Saltar` (índice 0): omitir el gate NO es un fallo — el caller
/// sigue con el reporte sin evidencia (dims `None`). `Ok(true)` = el usuario
/// pidió ejecutar las pruebas. Sin TTY: omitido siempre, con el hito exacto
/// `gate omitted: non-interactive` en el log. Esc ⇒ `Err(UserAborted)`: el
/// lifecycle de la operación lo convierte en rollback (nunca en skip).
/// La duración anunciada sale del presupuesto real del gate
/// (`gate_timeout()`, 1800 s por defecto = 30 min), nunca de un literal.
pub fn v20_gate(
    ui: &dyn Ui,
    non_interactive: bool,
    stage: &str,
    view: &HomeView,
    model: &str,
) -> Result<bool, WizardError> {
    if non_interactive {
        super::failure::log_milestone("gate omitted: non-interactive");
        return Ok(false);
    }
    let minutes = super::flow_cli::gate_timeout().as_secs().div_ceil(60);
    let screen = crate::adapters::ui_wizard::v20_screen(view, model, minutes);
    let run = gate_select(
        ui,
        &screen.render(),
        "Do you want to run these tests?",
        &["Skip", "Test embedded model"],
        0,
    )? == 1;
    super::failure::log_milestone(&format!(
        "{stage} V-20 gate {}",
        if run { "accepted" } else { "skipped by user" }
    ));
    Ok(run)
}

/// ¿El device persistido admite el reintento CPU del gate (ADR-027 §6)?
/// Solo `cuda`/`cuda:N`: con `cpu` un segundo intento idéntico no cambia
/// nada, y api/none ni llegan al gate. Decisión pura, sin UI.
#[must_use]
pub fn should_offer_cpu_retry(device: Option<&str>) -> bool {
    matches!(device, Some(d) if d == "cuda" || d.starts_with("cuda:"))
}

/// Reintento del gate en CPU tras un fallo en GPU (Install, ADR-027 §6):
/// pregunta explícita con la causa del gate; default = reintentar (0).
/// `Ok(true)` = reintentar; `Ok(false)` u `Err` (Esc) = abortar — el caller
/// restaura el error ORIGINAL del gate en ambos casos (nunca el aborto).
pub fn offer_cpu_retry(ui: &dyn Ui, cause: &str) -> Result<bool, WizardError> {
    let text = format!(
        "The embedder gate failed on the GPU.\nCause: {cause}\n\n\
         Retry on CPU? No files will be re-downloaded; the embedder device \
         will be changed to cpu."
    );
    let picked = gate_select(
        ui,
        &text,
        "Retry the gate on CPU?",
        &["Retry on CPU", "Abort install"],
        0,
    )?;
    Ok(picked == 0)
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
    use super::{
        confirm_dependencies, filter_lock_packages, offer_cpu_retry, parse_lock_packages,
        should_offer_cpu_retry, sync_args, sync_env, sync_extra, v20_gate,
    };
    use crate::application::{EmbedderPresence, HomeView};
    use crate::domain::{menu_spec, InstalledState, MenuAction, WizardError};
    use crate::ports::{LiveOutput, MenuView, Ui};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// Vista mínima para las pantallas-gate (bloque común real).
    fn gate_view() -> HomeView {
        HomeView {
            spec: menu_spec(InstalledState::NotInstalled),
            wizard: "0.1.0-beta.14".to_string(),
            installed: None,
            embedder: EmbedderPresence::None,
            embedder_detail: "not configured".to_string(),
            vault: "/vault".to_string(),
        }
    }

    /// Ui que captura la puerta V-19 y contesta con `answer` (0 = Yes).
    /// Con `probe` registra el estado de suspensión de la salida viva en
    /// el momento de cada `panel`/`select` (F9).
    struct Capture {
        panel: RefCell<Option<(String, String)>>,
        select: RefCell<Option<(String, Vec<String>, usize)>>,
        answer: usize,
        fail: bool,
        probe: Option<Arc<AtomicBool>>,
        suspended_at: RefCell<Vec<bool>>,
    }

    impl Default for Capture {
        fn default() -> Self {
            Self {
                panel: RefCell::new(None),
                select: RefCell::new(None),
                answer: 0,
                fail: false,
                probe: None,
                suspended_at: RefCell::new(Vec::new()),
            }
        }
    }

    impl Capture {
        fn note_probe(&self) {
            if let Some(probe) = &self.probe {
                self.suspended_at
                    .borrow_mut()
                    .push(probe.load(Ordering::SeqCst));
            }
        }
    }

    /// Salida viva de prueba para las gates: solo registra suspensión y
    /// repintados de cabecera.
    #[derive(Default)]
    struct SuspendSink {
        suspended: Arc<AtomicBool>,
        events: std::sync::Mutex<Vec<String>>,
    }

    impl LiveOutput for SuspendSink {
        fn log(&self, _line: &str) {}
        fn progress(&self, _line: &str) {}
        fn stage(&self, _label: Option<&str>) {}
        fn milestone(&self, _label: &str, _elapsed: std::time::Duration) {}
        fn set_suspended(&self, suspended: bool) {
            self.suspended.store(suspended, Ordering::SeqCst);
            self.events
                .lock()
                .expect("eventos")
                .push(format!("suspend:{suspended}"));
        }
        fn repaint_header(&self) {
            self.events
                .lock()
                .expect("eventos")
                .push("repaint".to_string());
        }
    }

    impl Ui for Capture {
        fn select(
            &self,
            prompt: &str,
            options: &[&str],
            default_index: usize,
        ) -> Result<usize, WizardError> {
            self.note_probe();
            *self.select.borrow_mut() = Some((
                prompt.to_string(),
                options.iter().map(|o| (*o).to_string()).collect(),
                default_index,
            ));
            if self.fail {
                return Err(WizardError::UserAborted);
            }
            Ok(self.answer)
        }

        fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
            Err(WizardError::UserAborted)
        }

        fn panel(&self, title: &str, body: &str) {
            self.note_probe();
            *self.panel.borrow_mut() = Some((title.to_string(), body.to_string()));
        }

        fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
            Err(WizardError::UserAborted)
        }
    }

    /// ADR-026/027/028: matriz device+vendor+CC→extra del sync de usuario,
    /// siempre con `--no-dev` (el grupo dev no viaja al venv del usuario).
    /// AMD manda sobre el CC (device `cuda` compartido vía HIP); NVIDIA o
    /// desconocido: CC <7.5 (y ≥5.0) → cu126, resto de CUDA → cu130.
    #[test]
    fn sync_args_map_the_persisted_device_to_one_torch_extra() {
        use crate::ports::GpuVendor;
        let cases = [
            (Some("cpu"), None, None, "cpu"),
            (Some("cuda"), None, None, "cu130"),
            (Some("cuda:2"), None, None, "cu130"),
            (Some("cuda"), None, Some((6, 1)), "cu126"),
            (Some("cuda:2"), None, Some((7, 0)), "cu126"),
            (Some("cuda"), None, Some((5, 0)), "cu126"),
            (Some("cuda"), None, Some((7, 5)), "cu130"),
            (Some("cuda"), None, Some((12, 0)), "cu130"),
            (Some("cuda"), None, Some((4, 0)), "cu130"), // ninguna rueda lo compila: gate tipado
            (Some("cpu"), None, Some((6, 1)), "cpu"),
            (None, None, None, "cpu"), // api/none: forma de venv uniforme (ver sync_extra)
            (Some("mps"), None, None, "cpu"),
            (Some("auto"), None, None, "cpu"),
            (Some("cuda"), Some(GpuVendor::Amd), None, "rocm714"),
            (Some("cuda:1"), Some(GpuVendor::Amd), None, "rocm714"),
            // El vendor AMD gana al CC: en un host AMD no hay CC NVIDIA que valga.
            (Some("cuda"), Some(GpuVendor::Amd), Some((8, 6)), "rocm714"),
            (Some("cuda"), Some(GpuVendor::Nvidia), Some((6, 1)), "cu126"),
            (Some("cpu"), Some(GpuVendor::Amd), None, "cpu"),
        ];
        for (device, vendor, cc, extra) in cases {
            assert_eq!(
                sync_extra(device, vendor, cc),
                extra,
                "device {device:?} vendor {vendor:?} cc {cc:?}"
            );
            assert_eq!(
                sync_args(device, vendor, cc),
                ["sync", "--frozen", "--no-dev", "--extra", extra],
                "device {device:?} vendor {vendor:?} cc {cc:?} ⇒ un solo extra, sin dev"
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
        assert_eq!(
            confirm_dependencies(&accept, &gate_view(), None, "cpu"),
            Ok(true)
        );
        let (title, body) = accept.panel.borrow().clone().expect("panel V-19");
        // screen_panel: título vacío; el marco va dentro del render.
        assert_eq!(title, "");
        assert!(body.contains("⎡ 📦 Dependencies 📦 ⎦"), "got:\n{body}");
        assert!(
            body.contains("`uv sync --frozen --no-dev --extra cpu`"),
            "got:\n{body}"
        );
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
        assert_eq!(
            confirm_dependencies(&reject, &gate_view(), None, "cpu"),
            Ok(false),
            "«No» = rechazo"
        );
    }

    /// Lock universal (cantidad real 210 con las cuatro variantes de torch,
    /// ADR-028): el scan salta el raíz editable y el filtro deja UNA variante
    /// de torch segun el extra, con su subarbol (cu12/cu13/rocm por nombre o
    /// por version donde el nombre colisiona, p.ej. `cuda-toolkit`).
    #[test]
    fn parse_y_filtro_del_lock_dejan_solo_la_variante_elegida() {
        let lock = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0b11\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.14.1+cpu\"\nsource = { registry = \"https://download.pytorch.org/whl/cpu\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.14.1+cu126\"\nsource = { registry = \"https://download.pytorch.org/whl/cu126\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.14.1+cu130\"\nsource = { registry = \"https://download.pytorch.org/whl/cu130\" }\n\n[[package]]\nname = \"torch\"\nversion = \"2.14.1+rocm7.14\"\nsource = { registry = \"https://download.pytorch.org/whl/rocm7.14\" }\n\n[[package]]\nname = \"nvidia-cublas\"\nversion = \"13.1.0.3\"\n\n[[package]]\nname = \"nvidia-cublas-cu12\"\nversion = \"12.6.4.1\"\n\n[[package]]\nname = \"nvidia-cudnn-cu13\"\nversion = \"9.24.0.43\"\n\n[[package]]\nname = \"triton\"\nversion = \"3.8.0\"\n\n[[package]]\nname = \"cuda-toolkit\"\nversion = \"12.6.3\"\n\n[[package]]\nname = \"cuda-toolkit\"\nversion = \"13.0.3.0\"\n\n[[package]]\nname = \"cuda-bindings\"\nversion = \"12.9.11\"\n\n[[package]]\nname = \"cuda-bindings\"\nversion = \"13.5.1\"\n\n[[package]]\nname = \"rocm\"\nversion = \"7.14.1\"\n\n[[package]]\nname = \"rocm-sdk-core\"\nversion = \"7.14.1\"\n\n[[package]]\nname = \"rocm-sdk-device-gfx1100\"\nversion = \"7.14.1\"\n\n[[package]]\nname = \"rocm-sdk-libraries\"\nversion = \"7.14.1\"\n\n[[package]]\nname = \"triton-rocm\"\nversion = \"3.8.0\"\n\n[[package]]\nname = \"tqdm\"\nversion = \"4.67.1\"\ndependencies = [\n    { name = \"colorama\", marker = \"sys_platform == 'win32'\" },\n]\n";
        let parsed = parse_lock_packages(lock);
        assert_eq!(parsed.len(), 18, "sin raíz editable: {parsed:?}");
        assert!(
            !parsed.iter().any(|(name, _)| name == "tepochcalli-flow"),
            "{parsed:?}"
        );

        let cpu = filter_lock_packages(&parsed, "cpu");
        assert!(
            cpu.contains(&("torch".into(), "2.14.1+cpu".into())),
            "{cpu:?}"
        );
        assert!(
            !cpu.iter().any(|(_, version)| version.ends_with("+cu130")
                || version.ends_with("+cu126")
                || version.ends_with("+rocm7.14")),
            "cpu jamás lista ninguna variante GPU: {cpu:?}"
        );
        assert!(
            !cpu.iter().any(|(name, _)| name.starts_with("nvidia-")
                || name == "triton"
                || name == "triton-rocm"
                || name == "rocm"
                || name.starts_with("rocm-sdk-")
                || name.starts_with("cuda-")),
            "cpu jamás lista subárboles GPU (CUDA ni ROCm): {cpu:?}"
        );

        let cu = filter_lock_packages(&parsed, "cu130");
        assert!(
            cu.contains(&("torch".into(), "2.14.1+cu130".into())),
            "{cu:?}"
        );
        assert!(
            !cu.iter().any(|(_, version)| version.ends_with("+cpu")),
            "cu130 jamás lista la variante CPU: {cu:?}"
        );
        assert!(
            !cu.iter().any(|(_, version)| version.ends_with("+cu126")),
            "cu130 jamás lista la variante cu126: {cu:?}"
        );
        assert!(
            cu.iter().any(|(name, _)| name == "nvidia-cublas"),
            "cu130 sí lista su subárbol: {cu:?}"
        );

        // ADR-027: el fork cu126 lleva su torch y su subárbol cu12, y ningún
        // resto de las otras dos variantes.
        let cu126 = filter_lock_packages(&parsed, "cu126");
        assert!(
            cu126.contains(&("torch".into(), "2.14.1+cu126".into())),
            "{cu126:?}"
        );
        assert!(
            !cu126
                .iter()
                .any(|(_, version)| version.ends_with("+cpu") || version.ends_with("+cu130")),
            "cu126 jamás lista torch cpu/cu130: {cu126:?}"
        );
        assert!(
            cu126.contains(&("nvidia-cublas-cu12".into(), "12.6.4.1".into())),
            "cu126 sí lista su subárbol por nombre: {cu126:?}"
        );
        assert!(
            cu126.contains(&("cuda-toolkit".into(), "12.6.3".into()))
                && cu126.contains(&("cuda-bindings".into(), "12.9.11".into()))
                && !cu126.iter().any(|(name, version)| {
                    (name == "cuda-toolkit" && version.starts_with("13."))
                        || (name == "cuda-bindings" && version.starts_with("13."))
                }),
            "cu126 discrimina cuda-toolkit/bindings por versión: {cu126:?}"
        );
        assert!(
            !cu126.iter().any(|(name, _)| name == "nvidia-cublas"
                || name == "nvidia-cudnn-cu13"
                || name.ends_with("-cu13")),
            "cu126 jamás lista el subárbol cu13: {cu126:?}"
        );
        assert!(
            cu126.iter().any(|(name, _)| name == "triton"),
            "triton (entrada única compartida) va en ambas listas CUDA: {cu126:?}"
        );

        // ADR-028: el fork rocm714 lleva su torch y su subárbol rocm-sdk,
        // y ningún resto de los otros tres forks (ni el triton CUDA pelón).
        let rocm = filter_lock_packages(&parsed, "rocm714");
        assert!(
            rocm.contains(&("torch".into(), "2.14.1+rocm7.14".into())),
            "{rocm:?}"
        );
        assert!(
            !rocm.iter().any(|(_, version)| version.ends_with("+cpu")
                || version.ends_with("+cu126")
                || version.ends_with("+cu130")),
            "rocm714 jamás lista torch de otro fork: {rocm:?}"
        );
        assert!(
            rocm.contains(&("rocm-sdk-device-gfx1100".into(), "7.14.1".into()))
                && rocm.contains(&("rocm-sdk-core".into(), "7.14.1".into()))
                && rocm.contains(&("triton-rocm".into(), "3.8.0".into())),
            "rocm714 sí lista su subárbol: {rocm:?}"
        );
        assert!(
            !rocm.iter().any(|(name, _)| name.starts_with("nvidia-")
                || name == "triton"
                || name.starts_with("cuda-")),
            "rocm714 jamás lista subárboles CUDA (triton pelón incluido): {rocm:?}"
        );
        assert!(
            !cu.iter().any(|(_, version)| version.ends_with("+rocm7.14"))
                && !cu126
                    .iter()
                    .any(|(_, version)| version.ends_with("+rocm7.14")),
            "las listas CUDA jamás listan torch ROCm"
        );
    }

    /// V‑19 con lista: el panel enumera TODAS las dependencias (ya filtradas
    /// por el caller) ANTES de la pregunta de consentimiento.
    #[test]
    fn v19_con_lista_enumera_dependencias_antes_del_si() {
        let packages = vec![
            ("torch".to_string(), "2.14.1+cpu".to_string()),
            ("tqdm".to_string(), "4.67.1".to_string()),
        ];
        let accept = Capture::default();
        assert_eq!(
            confirm_dependencies(&accept, &gate_view(), Some(&packages), "cpu"),
            Ok(true)
        );
        let (_, body) = accept.panel.borrow().clone().expect("panel V-19");
        assert!(
            body.contains("Dependencies that will be downloaded: (2)"),
            "{body}"
        );
        assert!(body.contains(" - torch 2.14.1+cpu\n"), "{body}");
        assert!(body.contains(" - tqdm 4.67.1\n"), "{body}");
        assert!(
            body.contains("Nothing is installed on your host."),
            "{body}"
        );
    }

    /// V‑20: default Saltar (índice 0), Probar en 1, Esc aborta tipado y sin
    /// TTY se omite SIN preguntar (ninguna respuesta scripteada consumida).
    #[test]
    fn v20_por_defecto_salta_y_sin_tty_omite_sin_preguntar() {
        let view = gate_view();

        let skip = Capture::default();
        assert_eq!(
            v20_gate(&skip, false, "I5", &view, "BAAI/bge-m3"),
            Ok(false),
            "fila 0 = Saltar"
        );
        let (title, body) = skip.panel.borrow().clone().expect("panel V-20");
        assert_eq!(title, "", "screen_panel sin envoltura ==: {title:?}");
        assert!(
            body.contains("⎡ 🧪 Test Model Embedder 🧪 ⎦"),
            "got:\n{body}"
        );
        assert!(
            body.contains("The model BAAI/bge-m3 will be checked"),
            "got:\n{body}"
        );
        assert!(body.contains("up to 30 minutes"), "got:\n{body}");
        let (prompt, options, default) = skip.select.borrow().clone().expect("prompt V-20");
        assert_eq!(
            options,
            vec!["Skip".to_string(), "Test embedded model".to_string()]
        );
        assert_eq!(default, 0, "«Saltar» preseleccionado (opt-in)");
        assert!(
            prompt.contains("Do you want to run these tests?"),
            "got:\n{prompt}"
        );

        let run = Capture {
            answer: 1,
            ..Capture::default()
        };
        assert_eq!(v20_gate(&run, false, "I5", &view, "m"), Ok(true));

        let esc = Capture {
            fail: true,
            ..Capture::default()
        };
        assert_eq!(
            v20_gate(&esc, false, "I5", &view, "m"),
            Err(WizardError::UserAborted),
            "Esc propaga el aborto (rollback del lifecycle, nunca skip)"
        );

        let headless = Capture::default();
        assert_eq!(v20_gate(&headless, true, "I5", &view, "m"), Ok(false));
        assert!(
            headless.select.borrow().is_none(),
            "sin TTY no se pregunta jamás"
        );
    }

    /// ADR-027 §6: el reintento CPU solo se ofrece con device CUDA, y el
    /// prompt declara causa + «sin re-descargar» con reintentar por defecto.
    /// Esc propaga el aborto (el caller restaura el error original del gate).
    #[test]
    fn cpu_retry_prompt_only_for_cuda_and_defaults_to_retry() {
        assert!(should_offer_cpu_retry(Some("cuda")));
        assert!(should_offer_cpu_retry(Some("cuda:2")));
        assert!(!should_offer_cpu_retry(Some("cpu")));
        assert!(!should_offer_cpu_retry(Some("mps")));
        assert!(!should_offer_cpu_retry(None));

        let retry = Capture::default();
        assert_eq!(
            offer_cpu_retry(&retry, "E_DEVICE_UNSUPPORTED: GPU cc 6.1"),
            Ok(true)
        );
        let (title, body) = retry.panel.borrow().clone().expect("panel reintento");
        assert_eq!(title, "");
        assert!(body.contains("gate failed on the GPU"), "got:\n{body}");
        assert!(
            body.contains("E_DEVICE_UNSUPPORTED: GPU cc 6.1"),
            "la causa viaja al panel: {body}"
        );
        assert!(
            body.contains(
                "No files will be re-downloaded; the embedder device will be \
                 changed to cpu."
            ),
            "got:\n{body}"
        );
        let (prompt, options, default) = retry.select.borrow().clone().expect("prompt");
        assert_eq!(prompt, "Retry the gate on CPU?");
        assert_eq!(
            options,
            vec!["Retry on CPU".to_string(), "Abort install".to_string()]
        );
        assert_eq!(default, 0, "«Retry on CPU» preseleccionado");

        let abort = Capture {
            answer: 1,
            ..Capture::default()
        };
        assert_eq!(offer_cpu_retry(&abort, "cause"), Ok(false));

        let esc = Capture {
            fail: true,
            ..Capture::default()
        };
        assert_eq!(
            offer_cpu_retry(&esc, "cause"),
            Err(WizardError::UserAborted),
            "Esc aborta tipado (el caller restaura el error original)"
        );
    }

    /// F9: con salida viva instalada, la gate sostiene la suspensión
    /// durante panel y select, repinta la cabecera al salir y reanuda —
    /// también cuando el select falla (Esc).
    #[test]
    fn las_gates_suspenden_durante_panel_y_select_y_repintan_al_salir() {
        let sink = Arc::new(SuspendSink::default());
        crate::ports::set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));
        let ui = Capture {
            probe: Some(Arc::clone(&sink.suspended)),
            ..Capture::default()
        };
        let view = gate_view();
        let outcome = v20_gate(&ui, false, "I5", &view, "m");
        crate::ports::set_live_output(None);

        assert_eq!(outcome, Ok(false), "fila 0 = Saltar");
        assert!(
            ui.suspended_at.borrow().iter().all(|s| *s),
            "panel y select ocurren con la barra suspendida: {:?}",
            ui.suspended_at.borrow()
        );
        assert!(
            !sink.suspended.load(Ordering::SeqCst),
            "al salir se reanuda"
        );
        let events = sink.events.lock().expect("eventos").clone();
        assert_eq!(
            events,
            vec!["suspend:true", "repaint", "suspend:false"],
            "secuencia F9: suspender → repintar cabecera → reanudar"
        );

        // Esc en el select: la suspensión se libera igual (nunca queda
        // la barra pausada tras abortar la gate).
        let sink = Arc::new(SuspendSink::default());
        crate::ports::set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));
        let esc = Capture {
            fail: true,
            probe: Some(Arc::clone(&sink.suspended)),
            ..Capture::default()
        };
        let outcome = v20_gate(&esc, false, "I5", &view, "m");
        crate::ports::set_live_output(None);
        assert_eq!(outcome, Err(WizardError::UserAborted));
        assert!(
            !sink.suspended.load(Ordering::SeqCst),
            "tras Esc la barra no queda suspendida"
        );
    }
}
