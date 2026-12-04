//! F3 (T8): merge the payload without overwrite, create `00-resources/`
//! with 2 placeholders, write `.install-intent` (basis of F3 compensation
//! in T14). Depends on `domain` + `ports` only — never on `adapters/`.
//!
//! F4 (T9): bootstrap the pinned `uv` release binary (SHA-256 verified,
//! executable bit, `uv --version` proves it runs). Following Codice's
//! invariant (ADR-011 / `InstallUseCaseBase.ts:59-105`), the real binary lives
//! in the OS state dir and the vault receives only a symlink on Unix — no
//! exec bit is required inside the target (NTFS-3G discards mode bits).
//! F5 (T9): `uv python
//! install`, `uv venv`, `uv sync --frozen` and the R6 import check — all via
//! the `CommandRunner` port with explicit argv + cwd + env (never `sh -c`,
//! never `std::env` globals). Compensations remove only what the phase
//! wrote (`bin/` in the vault for F4 — the per-user state `bin/` is shared
//! by every vault and is never removed here —, `venv/` for F5); `models/`,
//! `db/` and `tepochcalli.toml` are never touched (the full unwind is T14, not here).
//!
//! The F1/F2 prerequisites live in `prereqs.rs` and the T14 resume state
//! in `resume.rs`; both are re-exported here so the historical public
//! paths (`application::installer::…`) stay valid.
//!
//! Umbral 501-700 justificado (CODE_STYLE): las fases F3/F4/F5 y sus
//! compensaciones viven juntas para conservar el orden de deshacer.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::adapters::archive::{extract_tar_gz, extract_zip};
use crate::adapters::fetch::{self, UvAsset};
#[cfg(unix)]
use crate::domain::CancelToken;
use crate::domain::WizardError;

use super::failure::{ensure_private_dir, state_dir};
use super::staging::{self, PublishMode};
use crate::ports::{CommandOutput, CommandRunner, HttpClient, MergeReport, PayloadSource};

pub use super::prereqs::{
    check_prereqs_on, ensure_vault_dir, is_supported_os, resolve_vault_dir, tool_present_in,
    PrereqReport, DEFAULT_VAULT_DIR, MIN_DISK_FREE_GB, MIN_RAM_GB, SUPPORTED_OS,
};
pub use super::resume::{
    compensate_phase3, completed_phases, guard_offline_before_touch, is_phase_done,
    mark_phase_done, payload_local_ready, INSTALL_STATE_PATH,
};

/// Canonical resources dir (exact case the flow indexes:
/// `citation.py: RESOURCES_DIR = "00-resources"`).
pub const RESOURCES_DIR: &str = "00-resources";
/// Harness root F3 merges and H7 overwrites (R-offline-3 verification).
pub const OPENCODE_DIR: &str = ".opencode";
/// Template tray F3 merges (never overwritten by H7).
pub const TEMPLATES_DIR: &str = "10-templates";
/// Vault instructions file F3 merges and H7 overwrites.
pub const AGENTS_MD: &str = "AGENTS.md";
/// Vault gitignore F3 merges and H7 overwrites.
pub const GITIGNORE: &str = ".gitignore";
/// F3 compensation basis (T14): exactly the files F3 wrote, one vault-
/// relative path per line. The intent file itself is NOT listed (its path
/// is this constant, so compensation removes it alongside the listing).
pub const INSTALL_INTENT_PATH: &str = ".tepochcalli/.install-intent";
/// Placeholder names: 1 `.md` + 1 `.pdf` (D22). Trays (`02-drafts/`…)
/// are Phase 5 scope (TD-8) and must NOT be created here.
pub const PLACEHOLDER_MD_NAME: &str = "ejemplo.md";
pub const PLACEHOLDER_PDF_NAME: &str = "ejemplo.pdf";
/// Placeholder markdown body (Spanish, like the payload docs).
const PLACEHOLDER_MD_BODY: &str = "# Ejemplo\n\
\n\
Este archivo es un marcador de posición creado por `tepochcalli install`.\n\
Escribe tus notas de investigación en `00-resources/`; el índice RAG las\n\
recogerá en la próxima indexación.\n";
/// Placeholder PDF bytes, embedded in the crate (AC-e: NOT in the payload
/// repo). Hand-written minimal PDF (catalog/pages/page/contents/helvetica);
/// xref offsets computed by `gen_ejemplo_pdf.py`, verified parseable by
/// Docling (venv) in T8 — re-verify if the asset is ever regenerated.
const EJEMPLO_PDF: &[u8] = include_bytes!("../../assets/ejemplo.pdf");

/// What F3 merged: payload files + placeholders, written vs. left intact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Phase3Report {
    /// Files F3 newly wrote (payload + placeholders), absolute under vault.
    pub written: Vec<PathBuf>,
    /// Files left byte-intact ("ya estaba") or skipped by policy.
    pub skipped: Vec<PathBuf>,
}

/// Ensure `00-resources/` + the 2 placeholders (D22): pre-existing files
/// are never overwritten, only recorded as skipped.
fn ensure_placeholders(vault: &Path) -> Result<MergeReport, WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention;
    // T15 refines the panel).
    let root = vault
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
    let dir = root.join(RESOURCES_DIR);
    std::fs::create_dir_all(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let mut report = MergeReport::default();
    let md = dir.join(PLACEHOLDER_MD_NAME);
    if md.exists() {
        report.skipped.push(md);
    } else {
        std::fs::write(&md, PLACEHOLDER_MD_BODY).map_err(|_| WizardError::PermissionDenied)?;
        report.written.push(md);
    }
    let pdf = dir.join(PLACEHOLDER_PDF_NAME);
    if pdf.exists() {
        report.skipped.push(pdf);
    } else {
        std::fs::write(&pdf, EJEMPLO_PDF).map_err(|_| WizardError::PermissionDenied)?;
        report.written.push(pdf);
    }
    Ok(report)
}

/// Vault-relative path with `/` separators for the intent file.
fn intent_line(root: &Path, path: &Path) -> Result<String, WizardError> {
    let rel = path.strip_prefix(root).map_err(|_| WizardError::Internal)?;
    Ok(rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/"))
}

fn write_intent(vault: &Path, written: &[PathBuf]) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention).
    let root = vault
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
    let mut lines: Vec<String> = written
        .iter()
        .map(|p| intent_line(&root, p))
        .collect::<Result<_, _>>()?;
    // Idempotence (T14): a rerun writes nothing new, but the intent must
    // stay the cumulative record — union with the previous listing so a
    // second pass never blanks what the first pass wrote.
    if let Ok(previous) = std::fs::read_to_string(vault.join(INSTALL_INTENT_PATH)) {
        for line in previous.lines() {
            let trimmed = line.trim().to_string();
            if !trimmed.is_empty() && !lines.contains(&trimmed) {
                lines.push(trimmed);
            }
        }
    }
    lines.sort();
    let dir = vault.join(".tepochcalli");
    std::fs::create_dir_all(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let mut body = lines.join("\n");
    body.push('\n');
    std::fs::write(vault.join(INSTALL_INTENT_PATH), body).map_err(|_| WizardError::PermissionDenied)
}

/// F3: materialize the payload + placeholders in `<vault>/.tepochcalli-staging/`,
/// validate the staged tree, then publish it by `rename` without replacing a
/// single pre-existing user file. Pre-existing user files stay byte-intact.
pub fn run_phase3(payload: &dyn PayloadSource, vault: &Path) -> Result<Phase3Report, WizardError> {
    let staging = staging::open(vault)?;
    let outcome = stage_and_publish(payload, vault, &staging);
    let closed = staging::close(&staging);
    let report = outcome?;
    closed?;
    Ok(report)
}

fn stage_and_publish(
    payload: &dyn PayloadSource,
    vault: &Path,
    staging: &Path,
) -> Result<Phase3Report, WizardError> {
    let merge = payload.materialize_report(staging)?;
    ensure_placeholders(staging)?;
    staging::validate(staging)?;
    let published = staging::publish(staging, vault, PublishMode::Merge, None)?;
    // Policy skips (`.obsidian/`, symlinks) were recorded under staging:
    // report them with their vault-relative destination.
    let mut skipped = published.skipped;
    for path in merge.skipped {
        if let Ok(rel) = path.strip_prefix(staging) {
            skipped.push(vault.join(rel));
        }
    }
    skipped.sort();
    skipped.dedup();
    write_intent(vault, &published.written)?;
    Ok(Phase3Report {
        written: published.written,
        skipped,
    })
}

// --- F4: `uv` bootstrap + F5: venv/`sync` (T9) ---

/// Runtime dir (D2: `.tepochcalli/` engine-neutral).
pub const RUNTIME_DIR: &str = ".tepochcalli";
/// F4 writes only here; its compensation removes exactly this dir.
pub const UV_BIN_DIR: &str = "bin";
/// F5 writes only here; its compensation removes exactly this dir.
pub const VENV_DIR_NAME: &str = "venv";
/// Scratch dir prefix under the OS state root; each `install_uv` invocation
/// appends pid+seq and removes its own stage on success and failure alike.
pub const UV_STAGE_DIR: &str = ".uv-stage";
/// Quirk uv 0.12.9: the project venv location is ONLY honored via env var
/// (same quirk the repo's own Justfile + `ci.yml` work around).
pub const UV_PROJECT_ENVIRONMENT: (&str, &str) = ("UV_PROJECT_ENVIRONMENT", "venv");
/// Managed CPython the installer boots (repo canonical: pyproject + workflow
/// pin the 3.12 series).
pub const UV_MANAGED_PYTHON: &str = "3.12";
/// R6 import check: the tools subpackage must import from the fresh venv, and
/// `markitdown` must be importable (the flow extracts documents with it, T4/D53).
pub const IMPORT_CHECK: &str = "import markitdown, tepochcalli_mcp.tools.search";

/// What F4 established: where `uv` lives plus its reported version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase4Report {
    /// Absolute path of the vault entry (`.tepochcalli/bin/uv`); on Unix it
    /// is a symlink to the real binary in the OS state dir. This path stays
    /// stable for the public report and the resume artifact.
    pub uv: PathBuf,
    /// First line of `uv --version` (proves the binary executes).
    pub version: String,
}

/// What F5 established: where the project venv lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase5Report {
    /// Absolute path of the project environment (`.tepochcalli/venv/`).
    pub venv: PathBuf,
}

pub(super) fn runtime_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR)
}

fn uv_binary_name() -> &'static str {
    if cfg!(windows) {
        "uv.exe"
    } else {
        "uv"
    }
}

fn uv_binary_path(vault: &Path) -> PathBuf {
    runtime_dir(vault).join(UV_BIN_DIR).join(uv_binary_name())
}

/// Venv interpreter for gate subprocesses (F5 import check, F6 embed-check).
/// Platform layout mirrors the MCP command F8 will register (D20).
#[must_use]
pub fn venv_python(venv: &Path) -> PathBuf {
    venv.join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

/// Empty `dir`, creating it (an interrupted F4 may leave a stale stage).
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

/// `0o600` (usuario-privado) en unix; no-op donde no existen POSIX perms.
/// Los artefactos que llevan modelo/clave en claro (`tepochcalli.toml`,
/// sidecar meta y sus stages `.tmp`/`.swap`) no pueden heredar umask abierto
/// (`0644` expondría la clave a grupo/otros).
pub(super) fn set_user_private(path: &Path) -> Result<(), WizardError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = std::fs::metadata(path)
            .map_err(|_| WizardError::PermissionDenied)?
            .permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(path, perms).map_err(|_| WizardError::PermissionDenied)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Run `program` with explicit argv + cwd + env; any non-zero status is a
/// compensated phase failure (exit codes, never text, cross the boundary).
/// Plazo de los spawns de F5 (L3-6): `uv python install` / `venv` /
/// `sync --frozen` son red + despaíquete; 600 s los guarda de colgados
/// (kill typed `PhaseFailed`, un instalación que no deja de colgar).
const F5_SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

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

    // The documented vault path stays in the report/resume artifact; F5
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

/// F4: download the pinned `uv` asset, verify, install it in the state dir,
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

/// F4 with an explicit asset (test seam: the table pins the official
/// release, so fakes carry their fixture's own hash — T7 precedent).
pub fn run_phase4_with(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    asset: &UvAsset,
) -> Result<Phase4Report, WizardError> {
    run_phase4_with_state(http, proc, vault, asset, &state_dir())
}

/// F4 with an explicit asset and state root (test seam: keeps the real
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
        compensate_phase4_in(vault, state_root);
    }
    outcome
}

/// F4 compensation: remove the vault `bin/` only. `<state>/bin` is shared by
/// every vault of this user and each stage belongs to the running
/// `install_uv`, so neither is removed here. NEVER the whole state root
/// (failure logs live there), nor `models/`, `db/` or `tepochcalli.toml`; missing
/// dirs are a no-op.
pub fn compensate_phase4(vault: &Path) {
    compensate_phase4_in(vault, &state_dir());
}

/// `compensate_phase4` with an injected state root (test seam). The state
/// root is deliberately left untouched: it is per user, not per vault.
pub fn compensate_phase4_in(vault: &Path, _state_root: &Path) {
    let _ = std::fs::remove_dir_all(runtime_dir(vault).join(UV_BIN_DIR));
}

fn sync_project(
    proc: &dyn CommandRunner,
    uv: &Path,
    project: &Path,
    venv: &Path,
) -> Result<Phase5Report, WizardError> {
    let program = uv.to_str().ok_or(WizardError::Internal)?;
    let env = [UV_PROJECT_ENVIRONMENT];
    run_checked(
        proc,
        program,
        &["python", "install", UV_MANAGED_PYTHON],
        project,
        &env,
        F5_SYNC_TIMEOUT,
    )?;
    // El venv es estado derivado: `--clear` hace la reinstalación idempotente
    // (la compensación F5 ya lo borra en fallo).
    run_checked(
        proc,
        program,
        &["venv", "--clear", VENV_DIR_NAME],
        project,
        &env,
        F5_SYNC_TIMEOUT,
    )?;
    run_checked(
        proc,
        program,
        &["sync", "--frozen"],
        project,
        &env,
        F5_SYNC_TIMEOUT,
    )?;
    let python = venv_python(venv);
    let interpreter = python.to_str().ok_or(WizardError::Internal)?;
    run_checked(
        proc,
        interpreter,
        &["-c", IMPORT_CHECK],
        project,
        &[],
        F5_SYNC_TIMEOUT,
    )?;
    Ok(Phase5Report {
        venv: venv.to_path_buf(),
    })
}

/// F5: managed Python + venv + frozen sync + R6 import check, all with
/// `UV_PROJECT_ENVIRONMENT=venv` in the project dir. Failure compensates
/// `venv/` only — `bin/` (F4) stays (the total unwind is T14, not here).
pub fn run_phase5(proc: &dyn CommandRunner, vault: &Path) -> Result<Phase5Report, WizardError> {
    let uv = uv_binary_path(vault);
    if !uv.is_file() {
        return Err(WizardError::Internal);
    }
    let project = runtime_dir(vault);
    std::fs::create_dir_all(&project).map_err(|_| WizardError::PermissionDenied)?;
    let venv = project.join(VENV_DIR_NAME);
    std::fs::create_dir_all(&venv).map_err(|_| WizardError::PermissionDenied)?;
    let outcome = sync_project(proc, &uv, &project, &venv);
    if outcome.is_err() {
        // La causa original manda: un fallo al compensar no la sustituye.
        let _ = compensate_phase5(vault);
    }
    outcome
}

/// F5 compensation: remove `venv/` only. `bin/` stays; `models/`, `db/` and
/// `tepochcalli.toml` are never touched; missing dirs are a no-op. The failure is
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
