//! I1 (T8): merge the payload without overwrite, create `00-resources/`
//! with 2 placeholders, write `.install-intent` (basis of I1 compensation
//! in T14). Depends on `domain` + `ports`; `installer_venv.rs` hereda la
//! excepción de composition root documentada en `int_architecture.rs`.
//!
//! I4 (`uv` bootstrap + venv/deps) vive en `installer_venv.rs` y se
//! re-exporta aquí para conservar los caminos públicos.
//!
//! The preamble prereqs live in `prereqs.rs` and the T14 resume state
//! in `resume.rs`; both are re-exported here so the historical public
//! paths (`application::installer::…`) stay valid.

use std::path::{Path, PathBuf};

use crate::domain::WizardError;

use super::staging::{self, PublishMode};
use crate::ports::{MergeReport, PayloadSource};

pub use super::installer_venv::{
    compensate_phase4, compensate_phase5, confirm_dependencies, offer_cpu_retry, run_deps_sync,
    run_phase4, run_phase4_with, run_phase4_with_state, run_venv_setup, should_offer_cpu_retry,
    v19_gate, v20_gate,
};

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
/// Harness root I1 merges and Update U3 replaces by staging + rename
/// (R-offline-3 verification).
pub const OPENCODE_DIR: &str = ".opencode";
/// Template tray I1 merges; Update never publishes it.
pub const TEMPLATES_DIR: &str = "10-templates";
/// Vault instructions file I1 merges; Update never overwrites it (ADR-024).
pub const AGENTS_MD: &str = "AGENTS.md";
/// Vault gitignore I1 merges; Update only appends its 2 lines if missing.
pub const GITIGNORE: &str = ".gitignore";
/// I1 compensation basis (T14): exactly the files I1 wrote, one vault-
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

/// What I1 merged: payload files + placeholders, written vs. left intact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Phase3Report {
    /// Files I1 newly wrote (payload + placeholders), absolute under vault.
    pub written: Vec<PathBuf>,
    /// Files left byte-intact ("ya estaba") or skipped by policy.
    pub skipped: Vec<PathBuf>,
}

/// Runtime dir (D2: `.tepochcalli/` engine-neutral).
pub const RUNTIME_DIR: &str = ".tepochcalli";
/// I4 writes only here; its compensation removes exactly this dir.
pub const UV_BIN_DIR: &str = "bin";
/// I4 writes only here; its compensation removes exactly this dir.
pub const VENV_DIR_NAME: &str = "venv";
/// Scratch dir prefix under the OS state root; each `install_uv` invocation
/// appends pid+seq and removes its own stage on success and failure alike.
pub const UV_STAGE_DIR: &str = ".uv-stage";
/// Quirk uv 0.13.16: the project venv location is ONLY honored via env var
/// (same quirk the repo's own Justfile + `ci.yml` work around).
pub const UV_PROJECT_ENVIRONMENT: (&str, &str) = ("UV_PROJECT_ENVIRONMENT", "venv");
/// ADR-026/N0: sin esto, un target en NTFS/fuseblk obliga a uv a copiar cada
/// wheel (fallback de hardlink entre filesystems) y el sync se dispara.
pub const UV_LINK_MODE: (&str, &str) = ("UV_LINK_MODE", "copy");
/// Managed CPython the installer boots (repo canonical: pyproject + workflow
/// pin the 3.12 series).
pub const UV_MANAGED_PYTHON: &str = "3.12";
/// R6 import check: the tools subpackage must import from the fresh venv, and
/// `markitdown` must be importable (the flow extracts documents with it, T4/D53).
pub const IMPORT_CHECK: &str = "import markitdown, tepochcalli_mcp.tools.search";

/// What I4 established: where `uv` lives plus its reported version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase4Report {
    /// Absolute path of the vault entry (`.tepochcalli/bin/uv`); on Unix it
    /// is a symlink to the real binary in the OS state dir. This path stays
    /// stable for the public report and the resume artifact.
    pub uv: PathBuf,
    /// First line of `uv --version` (proves the binary executes).
    pub version: String,
}

/// What I4 established: where the project venv lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase5Report {
    /// Absolute path of the project environment (`.tepochcalli/venv/`).
    pub venv: PathBuf,
}

pub(crate) fn runtime_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR)
}

/// Vault `bin/` entry name for the pinned `uv` (D20: platform layout).
#[must_use]
pub fn uv_binary_name() -> &'static str {
    if cfg!(windows) {
        "uv.exe"
    } else {
        "uv"
    }
}

/// Venv interpreter for gate subprocesses (I4 import check, I5 embed-check).
/// Platform layout mirrors the MCP command I1 will register (D20).
#[must_use]
pub fn venv_python(venv: &Path) -> PathBuf {
    venv.join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

/// `0o600` (usuario-privado) en unix; no-op donde no existen POSIX perms.
/// Los artefactos que llevan modelo/clave en claro (`tepochcalli.toml`,
/// sidecar meta y sus stages `.tmp`) no pueden heredar umask abierto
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

/// I1: materialize the payload + placeholders in `<vault>/.tepochcalli-staging/`,
/// validate the staged tree, then publish it by `rename`: the payload repairs
/// the managed entries (`.tepochcalli/`, `.opencode/`) and every other file is
/// created only when absent (ADR-024 §3).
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
    // `publish` recorre el staging una vez: ese `collect_files` rechaza los
    // symlinks (lo que hacía `staging::validate`) ANTES de cualquier `rename`.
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
