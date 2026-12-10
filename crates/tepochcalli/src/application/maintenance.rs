//! T17: `reindex --confirm` (destructive full re-index) + `uninstall`.
//!
//! Single-responsibility orchestrators over ports only — never `adapters/`.
//! `reindex` rebuilds the live index through the venv `refresh` CLI (the same
//! T12 contract I5 uses) and rewrites `{model, dims}` atomically; it never
//! clears the index first — the replacement pass completes before the sidecar
//! goes live, so the old index stays servable until the new one is proven. A
//! config/index model drift surfaces as an `E_MODEL_MISMATCH` panel, never a
//! silent rebuild. `remove` (legacy aliases `uninstall`/`desinstall`) removes
//! `.opencode/`, `MODEL_DIR` and `.tepochcalli/` in R order (S6), backing up
//! nothing, and is idempotent.

use std::path::Path;

use crate::domain::{CancelToken, Provider, WizardError};
use crate::ports::{CommandRunner, Ui};

use super::embedder_gate::run_gate;
use super::embedder_menu::config_path;
use super::flow_contract::{parse_refresh, spawn_refresh_with_cancel, Refreshed};
use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};
use super::phase7::{index_meta_path, write_index_meta};
use super::phase8::OPENCODE_JSON;
use super::remove_stages::run_remove_stages;
use super::text::{
    config_value, json_string, json_u32, or_fallback, provider_is_none, provider_of,
};

pub use super::remove_stages::UninstallReport;

/// What the confirmed rebuild established: the counts plus the embedder the
/// fresh sidecar now describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReindexReport {
    /// HF id or external model name the rebuilt index belongs to.
    pub model: String,
    /// Its vector width (`None` for the external-API path, I5 parity).
    pub dims: Option<u32>,
    /// Entries visited by the replacement pass.
    pub scanned: u64,
    /// Files whose chunks were (re)written by this pass.
    pub indexed: u64,
    /// Visited entries that needed no rewrite.
    pub skipped: u64,
    /// Pass duration in milliseconds, measured inside the flow CLI.
    pub elapsed_ms: u64,
    /// `true` when the pass cured a config/index drift (`E_MODEL_MISMATCH`).
    pub mismatch: bool,
}

/// `.tepochcalli/` (runtime) is one of the three H8 scopes; the two others
/// are the harness root and its registration file.
pub const UNINSTALL_SCOPES: [&str; 3] = [".opencode", RUNTIME_DIR, OPENCODE_JSON];

/// Confirmed rebuild: mismatch check → gate (only when the dims are unknown)
/// → live `refresh` → atomic sidecar rewrite. Any failure leaves the old
/// sidecar byte-identical; the index itself is only ever touched by the
/// replacement `refresh`, never cleared beforehand.
pub fn run_reindex(
    proc: &dyn CommandRunner,
    ui: &dyn Ui,
    vault: &Path,
) -> Result<ReindexReport, WizardError> {
    run_reindex_with_cancel(proc, ui, vault, &CancelToken::new())
}

/// Igual que [`run_reindex`], con el token del composition root: el gate y el
/// `refresh` corren cancelables, así un SIGINT mata al hijo y sale 41 sin
/// reescribir el sidecar.
pub fn run_reindex_with_cancel(
    proc: &dyn CommandRunner,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<ReindexReport, WizardError> {
    let raw_config = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let configured = provider_of(&raw_config);
    let model = match (
        config_value(&raw_config, "provider"),
        config_value(&raw_config, "model"),
    ) {
        (Some(_), Some(model)) if configured != Some(Provider::None) => model,
        _ => {
            if provider_is_none(&raw_config) {
                ui.panel(
                    "No embedder",
                    "This vault has no embedder configured (degraded install: provider = \"none\"). \
                     Run `tepochcalli config embedder` to pick one before reindexing; \
                     without a model there is nothing to rebuild.",
                );
            } else {
                ui.panel(
                    "No installation",
                    "This vault has no `.tepochcalli/tepochcalli.toml` (it was never installed). \
                     Run `tepochcalli install` first; reindexing nothing rebuilds nothing.",
                );
            }
            return Err(WizardError::PhaseFailed);
        }
    };
    let raw_meta = std::fs::read_to_string(index_meta_path(vault)).unwrap_or_default();
    let meta_model = json_string(&raw_meta, "model");
    // Drift manual (spec-embeddings §edge table): la config cambió sin
    // reindexar. Se explica con su código y el rebuild lo cura.
    let mismatch = meta_model.as_deref().is_some_and(|meta| meta != model);
    if mismatch {
        ui.panel(
            "E_MODEL_MISMATCH",
            &format!(
                "The config asks for `{model}` but the index was built with `{}` \
                 (dims {}). LanceDB never mixes dimensions: the full re-index \
                 rebuilds it with the current model.",
                meta_model.as_deref().unwrap_or("(unknown)"),
                or_fallback(json_u32(&raw_meta, "dims")),
            ),
        );
    }
    // shortcut: a vault without the venv interpreter means I4 never ran;
    // same class as I4's missing-`uv` check (typed, never a spawn attempt).
    let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
    if !python.is_file() {
        return Err(WizardError::Internal);
    }
    // Dims conocidas del sidecar cuando el modelo no cambió: el gate se
    // omite (no re-descarga lo ya medido). En otro caso el gate las mide.
    let gate_device = config_value(&raw_config, "device");
    let dims = match (
        meta_model.as_deref() == Some(model.as_str()),
        json_u32(&raw_meta, "dims"),
    ) {
        (true, Some(dims)) => Some(dims),
        _ if configured == Some(Provider::Local) => Some(
            run_gate(
                proc,
                vault,
                &model,
                None,
                gate_device.as_deref(),
                None,
                Some(cancel),
            )?
            .dims,
        ),
        _ => None,
    };
    let refreshed = run_refresh(proc, vault, cancel)?;
    // Una señal justo tras el refresh no se disfraza de éxito: el sidecar
    // viejo sigue sirviendo (mismo modelo) y el proceso sale 41.
    if cancel.is_cancelled() {
        return Err(WizardError::UserAborted);
    }
    write_index_meta(
        vault,
        Some(&model),
        dims,
        config_value(&raw_config, "revision").as_deref(),
    )?;
    ui.panel(
        "Reindex complete",
        &format!(
            "model {model} · dims {} · scanned {} · indexed {} ({} ms){}",
            or_fallback(dims),
            refreshed.scanned,
            refreshed.indexed,
            refreshed.elapsed_ms,
            if mismatch {
                " · E_MODEL_MISMATCH resolved: the index now matches the config"
            } else {
                ""
            },
        ),
    );
    Ok(ReindexReport {
        model,
        dims,
        scanned: refreshed.scanned,
        indexed: refreshed.indexed,
        skipped: refreshed.skipped,
        elapsed_ms: refreshed.elapsed_ms,
        mismatch,
    })
}

/// H8 scope: remove `.opencode/`, `opencode.json`, `MODEL_DIR` and the rest
/// of `.tepochcalli/` in R order (R1 lista, R2 harness, R3 modelos, R4
/// runtime) — and NOTHING else (`AGENTS.md`, the notes, the trays, `10-templates/` and
/// `.obsidian/` survive by construction: they are never enumerated). Each
/// managed entry is renamed into `<vault>/.tepochcalli-staging/` (O(1), no
/// copy) and the staging is deleted. Absent scopes ⇒ no-op `Ok`
/// (idempotencia). There is no backup: V-18 never promises a restore.
pub fn run_uninstall(ui: &dyn Ui, vault: &Path) -> Result<UninstallReport, WizardError> {
    run_uninstall_with_cancel(ui, vault, &CancelToken::new())
}

/// Igual que [`run_uninstall`], con el token del composition root (SIGINT):
/// cancelar antes de renombrar no toca nada; a mitad del borrado el staging
/// queda para la corrida siguiente (ADR-022 §2), que lo termina con
/// «Finish removal» (R3–R4).
pub fn run_uninstall_with_cancel(
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UninstallReport, WizardError> {
    run_remove_stages(ui, vault, cancel)
}

/// ENOSPC es `DiskFull` (30), no `PermissionDenied` (31): la convención T7
/// mapeaba todo io error a permiso y mentía sobre un disco lleno. El helper de
/// borrado de T19 reutiliza este mismo mapeo. Un `EXDEV` (p. ej. `MODEL_DIR`
/// en otro device) tampoco es permiso: viaja como `PhaseFailed` con el detalle
/// «otro sistema de ficheros».
pub(crate) fn map_fs(err: std::io::Error) -> WizardError {
    match err.kind() {
        std::io::ErrorKind::StorageFull => WizardError::DiskFull,
        std::io::ErrorKind::CrossesDevices => {
            crate::domain::error::stash_phase_detail(
                "EXDEV".to_string(),
                "rename cannot cross filesystems: the destination is on another filesystem \
                 (otro sistema de ficheros)",
            );
            WizardError::PhaseFailed
        }
        _ => WizardError::PermissionDenied,
    }
}

/// Replacement `refresh` (T12 contract, parser compartido). `ok:false` maps
/// to `ModelInvalid`, matching the I5 portero parity; anything else
/// unparseable is `PhaseFailed`. La variante cancelable mata al hijo si el
/// token dispara.
fn run_refresh(
    proc: &dyn CommandRunner,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<Refreshed, WizardError> {
    let out = spawn_refresh_with_cancel(proc, vault, cancel)?;
    parse_refresh(&out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_errors_map_disk_full_apart_from_permission() {
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::StorageFull)),
            WizardError::DiskFull
        );
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            WizardError::PermissionDenied
        );
    }

    #[test]
    fn fs_cross_device_is_not_reported_as_permission() {
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::CrossesDevices)),
            WizardError::PhaseFailed
        );
        let detail = crate::domain::error::take_phase_detail().expect("EXDEV deja detalle");
        assert!(detail.tail.contains("filesystem"), "{detail:?}");
    }

    #[test]
    fn config_value_returns_some_empty_for_an_empty_value() {
        // Divergencia deliberada con `failure::config_value` (que devuelve
        // `None` via filter): aquí el valor es el modelo/provider, no un
        // secreto a borrar.
        assert_eq!(config_value("model = \"\"\n", "model").as_deref(), Some(""));
    }

    #[test]
    fn parse_refresh_keeps_all_four_counters() {
        match parse_refresh(
            "{\"ok\":true,\"scanned\":10,\"indexed\":3,\"skipped\":7,\"elapsed_ms\":120}",
        ) {
            Ok(refreshed) => {
                assert_eq!(refreshed.scanned, 10);
                assert_eq!(refreshed.indexed, 3);
                assert_eq!(refreshed.skipped, 7);
                assert_eq!(refreshed.elapsed_ms, 120);
            }
            Err(err) => panic!("refresh válido debe parsear, got: {err:?}"),
        }
    }

    #[test]
    fn parse_refresh_types_refusals_and_garbage() {
        assert_eq!(
            parse_refresh("{\"ok\":false,\"code\":\"E_MODEL_INVALID\"}"),
            Err(WizardError::ModelInvalid)
        );
        let _ = crate::domain::error::take_phase_detail();
        assert_eq!(parse_refresh("garabato"), Err(WizardError::PhaseFailed));
        // El stdout ilegible no muere mudo: su snippet llega al panel.
        let detail = crate::domain::error::take_phase_detail()
            .expect("el snippet del stdout se guarda para el panel");
        assert!(detail.tail.contains("garabato"), "{detail:?}");
        assert_eq!(
            parse_refresh("{\"ok\":true,\"scanned\":1}"),
            Err(WizardError::PhaseFailed),
            "un contador ausente no se inventa"
        );
    }
}
