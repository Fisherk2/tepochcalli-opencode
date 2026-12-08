//! T17: `reindex --confirm` (destructive full re-index) + `uninstall`.
//!
//! Single-responsibility orchestrators over ports only — never `adapters/`.
//! `reindex` rebuilds the live index through the venv `refresh` CLI (the same
//! T12 contract I5 uses) and rewrites `{model, dims}` atomically; it never
//! clears the index first — the replacement pass completes before the sidecar
//! goes live, so the old index stays servable until the new one is proven. A
//! config/index model drift surfaces as an `E_MODEL_MISMATCH` panel, never a
//! silent rebuild. `remove` (legacy aliases `uninstall`/`desinstall`) removes
//! `.opencode/`, `.tepochcalli/` and `opencode.json` (H8), backing them up
//! first, and is idempotent.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Provider, WizardError};
use crate::ports::{
    emit_milestone, emit_progress, run_stage, CommandRunner, Progress, ProgressSpec, Ui,
};

use super::embedder_gate::run_gate;
use super::embedder_menu::config_path;
use super::flow_contract::{parse_refresh, spawn_refresh_with_cancel, Refreshed};
use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};
use super::phase7::{index_meta_path, write_index_meta};
use super::phase8::OPENCODE_JSON;
#[cfg(unix)]
use super::removal::{deleting_line, remove_scope_with_progress, RemovalProgress};
use super::staging;
use super::text::{
    config_value, json_string, json_u32, or_fallback, provider_is_none, provider_of,
};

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

/// Evidencia determinista del borrado de un scope (T19): entradas reales
/// desvinculadas y workers simultáneos, sin aseveraciones de tiempo.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Removal {
    /// Entradas borradas, incluidos directorios y la raíz del scope.
    pub entries_removed: u64,
    /// Workers lanzados en la fase con más trabajo (`min(8, entradas)`).
    pub workers_used: usize,
}

/// What the removal established: whether there was a runtime to remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallReport {
    /// `true` when at least one of the three scopes existed and is now gone;
    /// `false` is the idempotent no-op (nothing that was there could be lost).
    pub removed: bool,
    /// Entradas borradas por el helper (Unix; `0` en no-op y en Windows).
    pub entries_removed: u64,
    /// Workers simultáneos usados por el helper (`0` cuando no hubo trabajo).
    pub workers_used: usize,
}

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
    let dims = match (
        meta_model.as_deref() == Some(model.as_str()),
        json_u32(&raw_meta, "dims"),
    ) {
        (true, Some(dims)) => Some(dims),
        _ if configured == Some(Provider::Local) => {
            Some(run_gate(proc, vault, &model, None, None, Some(cancel))?.dims)
        }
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

/// H8 scope: remove `.opencode/`, `.tepochcalli/` and `opencode.json` — and
/// NOTHING else (`AGENTS.md`, the notes, the trays, `10-templates/` and
/// `.obsidian/` survive by construction: they are never enumerated). Each
/// scope is renamed into `<vault>/.tepochcalli-staging/` (O(1), no copy) and
/// the staging is deleted. Absent scopes ⇒ no-op `Ok` (idempotencia).
pub fn run_uninstall(ui: &dyn Ui, vault: &Path) -> Result<UninstallReport, WizardError> {
    run_uninstall_with_cancel(ui, vault, &CancelToken::new())
}

/// Igual que [`run_uninstall`], con el token del composition root (SIGINT):
/// cancelar antes de renombrar no toca nada; a mitad del borrado el staging
/// queda para la corrida siguiente (ADR-022 §2).
pub fn run_uninstall_with_cancel(
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UninstallReport, WizardError> {
    // A staging left by a cancelled remove is discarded before anything else.
    staging::clear_stale(vault)?;
    let present: Vec<(&str, PathBuf)> = UNINSTALL_SCOPES
        .iter()
        .map(|scope| (*scope, vault.join(scope)))
        .filter(|(_, path)| path.exists())
        .collect();
    if present.is_empty() {
        return Ok(UninstallReport {
            removed: false,
            entries_removed: 0,
            workers_used: 0,
        });
    }
    ui.panel(
        "Remove (H8)",
        &format!(
            "Removing .opencode/, .tepochcalli/ and opencode.json from {}. AGENTS.md and your \
             notes (00-resources/, 01-…05-, 10-templates/, .obsidian/) are NOT touched. There \
             is no backup: the managed entries are renamed into .tepochcalli-staging/ and \
             deleted from there.",
            vault.display()
        ),
    );
    let cancel = cancel.clone();
    let spec = ProgressSpec {
        title: "Removing (H8)".to_string(),
        steps: present.len() + 1,
        eta: None,
    };
    let mut outcome: Option<Result<UninstallReport, WizardError>> = None;
    ui.run_stages(&spec, &cancel, &mut |progress| {
        uninstall_stages(
            ui,
            vault,
            present.clone(),
            cancel.clone(),
            progress,
            &mut outcome,
        );
    });
    match outcome {
        Some(result) => result,
        None => Err(WizardError::Internal),
    }
}

/// Pantalla de cancelación de H8 con la barra exterior ya activa (contrato
/// `run_cancellable` intacto): cada scope borrado cierra su sub-hito.
fn uninstall_stages(
    ui: &dyn Ui,
    vault: &Path,
    present: Vec<(&str, PathBuf)>,
    cancel: CancelToken,
    progress: &Progress,
    slot: &mut Option<Result<UninstallReport, WizardError>>,
) {
    let mut outcome: Option<Result<UninstallReport, WizardError>> = None;
    ui.run_cancellable("Removing (H8)", &cancel, &mut || {
        outcome = Some(uninstall_inner(ui, vault, &present, &cancel, progress));
    });
    *slot = outcome;
}

/// H8 under the cancel token: rename each present scope into the staging dir,
/// then delete each staged scope (by real batches, one named milestone per
/// scope) and finally the staging root. A failed rename restores what was
/// already moved so the destination stays whole; a cancel leaves the remaining
/// staging for the next run (ADR-022).
fn uninstall_inner(
    ui: &dyn Ui,
    vault: &Path,
    present: &[(&str, PathBuf)],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<UninstallReport, WizardError> {
    if cancel.is_cancelled() {
        return Err(WizardError::UserAborted);
    }
    let staging = staging::open(vault)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (scope, path) in present {
        if cancel.is_cancelled() {
            // ADR-022: the staging stays for the next run; do not unlink it.
            return Err(WizardError::UserAborted);
        }
        let staged = staging.join(scope);
        if let Err(err) = staging::rename_into(path, &staged) {
            // Put back what this run already moved: the vault stays whole.
            for (original, staged) in moved.iter().rev() {
                let _ = std::fs::rename(staged, original);
            }
            let _ = staging::close(&staging);
            ui.panel(
                "Remove interrupted",
                &format!(
                    "Could not move `{scope}` into the staging directory. The entries already \
                     moved were put back; the vault is unchanged."
                ),
            );
            return Err(err);
        }
        moved.push((path.clone(), staged));
    }
    // The staging now holds every managed scope: delete them one by one so the
    // bar names the scope and reports real entries as they disappear.
    let removal = match discard_staging(vault, &staging, present, cancel, progress) {
        Ok(removal) => removal,
        Err(err) => {
            ui.panel(
                "Remove interrupted",
                &format!(
                    "The managed entries are in {}; rerun `tepochcalli remove` to finish.",
                    staging.display()
                ),
            );
            return Err(err);
        }
    };
    ui.panel(
        "Remove complete",
        &format!(
            "Removed .opencode/, .tepochcalli/ and opencode.json from {}. AGENTS.md, your notes \
             and 10-templates/ were not touched.",
            vault.display()
        ),
    );
    Ok(UninstallReport {
        removed: true,
        entries_removed: removal.entries_removed,
        workers_used: removal.workers_used,
    })
}

/// Delete each staged scope with `✔ Removed <scope> (Ns)` and real batch
/// progress, then the (now empty) staging root. Cancelling keeps whatever is
/// left of the staging for the next run, as ADR-022 requires.
fn discard_staging(
    vault: &Path,
    staging: &Path,
    present: &[(&str, PathBuf)],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<Removal, WizardError> {
    let mut total = Removal::default();
    for (scope, _) in present {
        let staged = staging.join(scope);
        let kind = match std::fs::symlink_metadata(&staged) {
            Ok(meta) => meta.file_type(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(map_fs(err)),
        };
        // Mismo nombre en el avance y en el cierre: `Deleting .tepochcalli/` →
        // `✔ Removed .tepochcalli/`.
        let label = if kind.is_dir() {
            format!("{scope}/")
        } else {
            (*scope).to_string()
        };
        let started = Instant::now();
        let removal = delete_staged_scope(vault, &staged, kind.is_dir(), cancel, &label)?;
        emit_milestone(&format!("Removed {label}"), started.elapsed());
        progress.advance();
        total.entries_removed += removal.entries_removed;
        total.workers_used = total.workers_used.max(removal.workers_used);
    }
    // La raíz del staging también es una entrada desvinculada: el contador
    // determinista de H8 sigue contando TODO lo que desaparece.
    let staging_present = staging.exists();
    run_stage(progress, "Cleaning staging", || staging::close(staging))?;
    if staging_present {
        total.entries_removed += 1;
    }
    Ok(total)
}

/// Delete one staged scope: a directory goes through the batched,
/// progress-reporting helper; a plain file is one entry.
fn delete_staged_scope(
    vault: &Path,
    staged: &Path,
    is_dir: bool,
    cancel: &CancelToken,
    label: &str,
) -> Result<Removal, WizardError> {
    if !is_dir {
        return match std::fs::remove_file(staged) {
            Ok(()) => Ok(Removal {
                entries_removed: 1,
                workers_used: 0,
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Removal::default()),
            Err(err) => Err(map_fs(err)),
        };
    }
    #[cfg(unix)]
    {
        let deleting = format!("Deleting {label}");
        remove_scope_with_progress(vault, staged, cancel, &mut |advance: &RemovalProgress| {
            emit_progress(&deleting_line(&deleting, advance));
        })
    }
    #[cfg(windows)]
    {
        // Windows: el helper paralelo es Unix-only; se respeta el mismo
        // contrato de cancelación y el staging queda para la corrida siguiente.
        let _ = cancel;
        std::fs::remove_dir_all(staged)
            .map_err(map_fs)
            .map(|()| Removal::default())
    }
}

/// ENOSPC es `DiskFull` (30), no `PermissionDenied` (31): la convención T7
/// mapeaba todo io error a permiso y mentía sobre un disco lleno. El helper de
/// borrado de T19 reutiliza este mismo mapeo.
pub(crate) fn map_fs(err: std::io::Error) -> WizardError {
    if err.kind() == std::io::ErrorKind::StorageFull {
        WizardError::DiskFull
    } else {
        WizardError::PermissionDenied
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
