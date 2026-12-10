//! Remove por etapas R1–R4 (S6, ADR-023 §4.1 + P6 del dueño).
//!
//! R1 lista `MODEL_DIR` con badge `delete` (reusa el listado de C1/D1, solo
//! metadata: <3 s); R2 mueve y borra el harness (`.opencode/` +
//! `opencode.json`); R3 mueve y borra `MODEL_DIR`; R4 mueve y borra el resto
//! de `.tepochcalli/`. El orden R2→R4 evita la config-rota (P6).
//!
//! Sin backup (ADR-022): V-18 no promete restore en ninguna forma. Un SIGINT
//! en R3 deja el staging pendiente y la siguiente corrida lo termina
//! («Finish removal», R3–R4) en vez de descartarlo.
//!
//! Umbral 501-700 justificado (CODE_STYLE): un solo tema — el remove por
//! etapas (plan, heurística de staging pendiente, put-back y borrado); los
//! helpers viven aquí porque comparten la tabla `MANAGED_ENTRIES`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Stage, WizardError};
use crate::ports::{
    emit_milestone, emit_progress, progress_header, run_stage, Progress, ProgressSpec, Ui,
    ESC_ROLLBACK_WARNING,
};

use super::embedder_snapshots::{active_model, list_snapshots, scan_panel, SnapshotEntry};
use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;
use super::maintenance::map_fs;
use super::model_dir;
use super::phase8::OPENCODE_JSON;
#[cfg(unix)]
use super::removal::{deleting_line, remove_scope_with_progress, RemovalProgress};
use super::staging;

/// Evidencia determinista del borrado de un scope (T19): entradas reales
/// desvinculadas y workers simultáneos, sin aseveraciones de tiempo.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Removal {
    /// Entradas borradas, incluidos directorios y la raíz del scope.
    pub entries_removed: u64,
    /// Workers lanzados en la fase con más trabajo (`min(8, entradas)`).
    pub workers_used: usize,
}

impl Removal {
    /// Acumula el borrado de otra fase: suma entradas y conserva el máximo de
    /// workers (la fase con más trabajo simultáneo).
    pub(crate) fn merge(&mut self, other: Self) {
        self.entries_removed += other.entries_removed;
        self.workers_used = self.workers_used.max(other.workers_used);
    }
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

impl UninstallReport {
    /// Reporte con el acumulado del borrado (`removed` decide el no-op).
    fn from_removal(removed: bool, total: Removal) -> Self {
        Self {
            removed,
            entries_removed: total.entries_removed,
            workers_used: total.workers_used,
        }
    }
}

/// Un movimiento del remove: qué etapa lo borra, dónde vive en el vault y con
/// qué nombre entra al staging (R3 usa `models`, no la ruta completa).
struct RemoveMove {
    stage: Stage,
    vault_path: PathBuf,
    staged_name: &'static str,
}

/// De dónde sale una entrada gestionada en el vault.
#[derive(Clone, Copy)]
enum EntryRoot {
    /// `vault/<name>`.
    Vault,
    /// `MODEL_DIR` resuelto del `opencode.json` (ADR-023 §4.3); en el staging
    /// se llama `models`.
    Models,
}

/// Tabla de las cuatro entradas que el Remove mueve (P6): etapa, nombre en el
/// staging y raíz en el vault. Plan, detección de remove pendiente y finish
/// derivan de aquí.
///
/// `UNINSTALL_SCOPES` (`maintenance.rs`) e `is_managed_root`
/// (`rollback_verify.rs`) son COPIAS más amplias, no derivables de esta: la UI
/// nombra 3 scopes (sin `MODEL_DIR`) y el rollback protege además
/// `00-resources/`, `10-templates/`, `AGENTS.md` y `.gitignore`.
const MANAGED_ENTRIES: [(Stage, &str, EntryRoot); 4] = [
    (Stage::R2, ".opencode", EntryRoot::Vault),
    (Stage::R2, OPENCODE_JSON, EntryRoot::Vault),
    (Stage::R3, MODELS_DIR, EntryRoot::Models),
    (Stage::R4, RUNTIME_DIR, EntryRoot::Vault),
];

impl EntryRoot {
    /// Ruta de la entrada en el vault (la del staging es `vault <name>`).
    fn vault_path(self, vault: &Path, models: &Path, name: &str) -> PathBuf {
        match self {
            Self::Vault => vault.join(name),
            Self::Models => models.to_path_buf(),
        }
    }
}

/// Entradas gestionadas que existen, en orden P6: R2 (harness), R3 (modelos),
/// R4 (resto del runtime). `exists` sigue la convención del remove (igual que
/// el `present` anterior a S6).
fn plan_remove_moves(vault: &Path, models: &Path) -> Vec<RemoveMove> {
    MANAGED_ENTRIES
        .iter()
        .filter_map(|&(stage, name, root)| {
            let vault_path = root.vault_path(vault, models, name);
            vault_path.exists().then_some(RemoveMove {
                stage,
                vault_path,
                staged_name: name,
            })
        })
        .collect()
}

/// `true` cuando el staging guarda un remove interrumpido: alguna entrada
/// gestionada vive en el staging, el vault la perdió y al vault le queda
/// todavía otra entrada gestionada. Un staging de install/update cancelado en
/// un vault fresco deja el vault sin entradas gestionadas y se descarta en
/// silencio.
///
/// shortcut: un Update a medias sobre un vault que ya perdió `.opencode` pero
/// conserva `.tepochcalli/` se lee como remove pendiente; el peor caso es
/// terminar ese remove (el staging se borra igual), nunca tocar notas.
fn is_pending_remove(vault: &Path, staging: &Path, models: &Path) -> bool {
    let vault_has_managed = MANAGED_ENTRIES
        .iter()
        .any(|&(_, name, root)| root.vault_path(vault, models, name).exists());
    vault_has_managed
        && MANAGED_ENTRIES.iter().any(|&(_, name, root)| {
            staging.join(name).exists() && !root.vault_path(vault, models, name).exists()
        })
}

/// Stagings con un remove interrumpido, en orden. Vault inexistente ⇒ vacío.
fn pending_remove_stagings(vault: &Path, models: &Path) -> Result<Vec<PathBuf>, WizardError> {
    Ok(staging::list_stale(vault)?
        .into_iter()
        .filter(|staging| is_pending_remove(vault, staging, models))
        .collect())
}

/// R1–R4 bajo la barra de hitos (el token es el del composition root: SIGINT
/// sale 41 y deja el staging para la corrida siguiente, ADR-022 §2).
pub(crate) fn run_remove_stages(
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UninstallReport, WizardError> {
    let models = model_dir::resolve(vault)?;
    let pending = pending_remove_stagings(vault, &models)?;
    if pending.is_empty() {
        staging::clear_stale(vault)?;
    }
    let moves = plan_remove_moves(vault, &models);
    if moves.is_empty() && pending.is_empty() {
        return Ok(UninstallReport {
            removed: false,
            entries_removed: 0,
            workers_used: 0,
        });
    }
    ui.panel(
        "Remove (H8)",
        &format!(
            "Removing from {} in R order (P6): R2 harness (.opencode/, opencode.json), \
             then R3 models (.tepochcalli/models/), then R4 runtime (.tepochcalli/). \
             AGENTS.md, 00-resources/, your notes, 10-templates/ and .obsidian/ are NOT touched. \
             There is no backup: a cancelled run leaves .tepochcalli-staging/ pending and \
             rerunning `tepochcalli remove` finishes it.",
            vault.display()
        ),
    );
    let cleaning = usize::from(!moves.is_empty());
    let spec = ProgressSpec {
        title: "Removing (H8)".to_string(),
        steps: pending.len() + 1 + moves.len() + cleaning,
        eta: None,
        stage: Some("R"),
        header: Some(progress_header(
            &vault.display().to_string(),
            &super::UNINSTALL_SCOPES,
            ESC_ROLLBACK_WARNING,
        )),
    };
    let mut outcome: Option<Result<UninstallReport, WizardError>> = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        let mut slot: Option<Result<UninstallReport, WizardError>> = None;
        ui.run_cancellable("Removing (H8)", cancel, &mut || {
            slot = Some(remove_inner(
                ui, vault, &models, &pending, &moves, cancel, progress,
            ));
        });
        outcome = slot;
    });
    match outcome {
        Some(result) => result,
        None => Err(WizardError::Internal),
    }
}

/// R1 (lista) → movimientos R2→R4 → borrado por staging en el mismo orden.
/// Fallar al renombrar devuelve lo ya movido; si ese put-back falla, el staging
/// NO se cierra y la corrida siguiente lo termina. Fallar o cancelar al borrar
/// también deja el staging pendiente (ADR-022).
fn remove_inner(
    ui: &dyn Ui,
    vault: &Path,
    models: &Path,
    pending: &[PathBuf],
    moves: &[RemoveMove],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<UninstallReport, WizardError> {
    if cancel.is_cancelled() {
        return Err(WizardError::UserAborted);
    }
    // Lo pendiente primero: un remove interrumpido (R3–R4) se termina antes de
    // mover nada nuevo.
    let (mut total, mut removed) = finish_pending_all(ui, vault, pending, cancel, progress)?;
    // R1: lista `MODEL_DIR` (nombre, directorio, peso) con badge `delete`.
    let entries = list_snapshots(models);
    ui.panel(
        Stage::R1.ui_label(),
        &scan_panel(&entries, active_model(vault).as_ref(), "delete"),
    );
    progress.advance();
    if moves.is_empty() {
        // Finiquitar un staging pendiente no es «quitar» nada del vault.
        return Ok(UninstallReport::from_removal(false, total));
    }
    let staging = staging::open(vault)?;
    let moved = move_into_staging(ui, &staging, moves, cancel)?;
    // Borrado en el mismo orden P6: cada scope borrado cierra su hito.
    let discarded = discard_moved(vault, &staging, &moved, cancel, progress)
        .inspect_err(|_| announce_discard_interrupted(ui, &staging))?;
    total.merge(discarded.0);
    removed.extend(discarded.1);
    total.entries_removed += u64::from(close_staging(&staging, progress)?);
    ui.panel("Remove complete", &finish_body(&removed, &entries));
    Ok(UninstallReport::from_removal(true, total))
}

/// Un borrado interrumpido deja lo movido en el staging: la corrida siguiente
/// lo termina (ADR-022). No hay backup.
fn announce_discard_interrupted(ui: &dyn Ui, staging: &Path) {
    ui.panel(
        "Remove interrupted",
        &format!(
            "The managed entries moved so far are in {}; rerun `tepochcalli remove` \
             to finish. There is no backup.",
            staging.display()
        ),
    );
}

/// Termina los stagings pendientes (R3–R4), en orden, antes de mover nada
/// nuevo: cada uno avanza un hito.
fn finish_pending_all(
    ui: &dyn Ui,
    vault: &Path,
    pending: &[PathBuf],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(Removal, Vec<(Stage, String)>), WizardError> {
    let mut total = Removal::default();
    let mut removed = Vec::new();
    for staging in pending {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        let (removal, labels) = finish_pending(ui, vault, staging, cancel)?;
        total.merge(removal);
        removed.extend(labels);
        progress.advance();
    }
    Ok((total, removed))
}

/// Renombra cada entrada al staging en orden P6. Si un rename falla, devuelve
/// lo ya movido y propaga el error tipado.
fn move_into_staging<'m>(
    ui: &dyn Ui,
    staging: &Path,
    moves: &'m [RemoveMove],
    cancel: &CancelToken,
) -> Result<Vec<&'m RemoveMove>, WizardError> {
    let mut moved: Vec<&RemoveMove> = Vec::new();
    for step in moves {
        if cancel.is_cancelled() {
            // ADR-022: el staging queda para la corrida siguiente.
            return Err(WizardError::UserAborted);
        }
        if let Err(err) = staging::rename_into(&step.vault_path, &staging.join(step.staged_name)) {
            put_back(ui, staging, &moved, step);
            return Err(err);
        }
        moved.push(step);
    }
    Ok(moved)
}

/// Devuelve al vault TODO lo movido (orden inverso). Si todo vuelve se cierra
/// el staging; si algo no vuelve, se deja — cerrarlo borraría lo staged.
fn put_back(ui: &dyn Ui, staging: &Path, moved: &[&RemoveMove], failed: &RemoveMove) {
    let mut restored = true;
    for done in moved.iter().rev() {
        if std::fs::rename(staging.join(done.staged_name), &done.vault_path).is_err() {
            restored = false;
        }
    }
    if restored {
        let _ = staging::close(staging);
        ui.panel(
            "Remove interrupted",
            &format!(
                "Could not move `{}` into the staging directory. The entries already \
                 moved were put back; the vault is unchanged.",
                failed.vault_path.display()
            ),
        );
    } else {
        ui.panel(
            "Remove interrupted",
            &format!(
                "Could not move `{}` into the staging directory, and some entries \
                 could not be put back. They remain in {}; rerun `tepochcalli remove` \
                 to finish. There is no backup.",
                failed.vault_path.display(),
                staging.display()
            ),
        );
    }
}

/// Completa un staging pendiente (orden P6 fijo): borra lo que quede, cuenta
/// lo desvinculado y cierra la raíz. Solo toca el staging, nunca el vault.
fn finish_pending(
    ui: &dyn Ui,
    vault: &Path,
    staging: &Path,
    cancel: &CancelToken,
) -> Result<(Removal, Vec<(Stage, String)>), WizardError> {
    ui.panel(
        "Finish removal",
        &format!(
            "The previous run left its managed entries in {}. Completing the pending \
             deletion (R3–R4) before anything else. There is no backup.",
            staging.display()
        ),
    );
    let entries: Vec<(Stage, &str)> = MANAGED_ENTRIES
        .iter()
        .map(|&(stage, name, _)| (stage, name))
        .collect();
    let (mut total, removed) = delete_staged_entries(vault, staging, &entries, cancel, None)?;
    let present = staging.exists();
    staging::close(staging)?;
    if present {
        total.entries_removed += 1;
    }
    Ok((total, removed))
}

/// Borra los scopes recién movidos en orden P6, un hito por entrada, y
/// devuelve el conteo más las etiquetas para V-17.
fn discard_moved(
    vault: &Path,
    staging: &Path,
    moved: &[&RemoveMove],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(Removal, Vec<(Stage, String)>), WizardError> {
    let entries: Vec<(Stage, &str)> = moved
        .iter()
        .map(|step| (step.stage, step.staged_name))
        .collect();
    delete_staged_entries(vault, staging, &entries, cancel, Some(progress))
}

/// Borra del staging las entradas presentes (un hito por entrada) y devuelve
/// el conteo más las etiquetas; tolera cualquier subconjunto. `progress`, si
/// existe, avanza una vez por entrada borrada.
fn delete_staged_entries(
    vault: &Path,
    staging: &Path,
    entries: &[(Stage, &str)],
    cancel: &CancelToken,
    progress: Option<&Progress>,
) -> Result<(Removal, Vec<(Stage, String)>), WizardError> {
    let mut total = Removal::default();
    let mut removed = Vec::new();
    for &(stage, name) in entries {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        let staged = staging.join(name);
        let kind = match std::fs::symlink_metadata(&staged) {
            Ok(meta) => meta.file_type(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(map_fs(err)),
        };
        let label = if kind.is_dir() {
            format!("{name}/")
        } else {
            name.to_string()
        };
        let started = Instant::now();
        let removal = delete_staged_scope(vault, &staged, kind.is_dir(), cancel, &label)?;
        emit_milestone(&format!("Removed {label}"), started.elapsed());
        if let Some(progress) = progress {
            progress.advance();
        }
        total.merge(removal);
        removed.push((stage, label));
    }
    Ok((total, removed))
}

/// Cierra la raíz del staging y dice si desvinculó una entrada (el contador
/// determinista de H8 sigue contando TODO lo que desaparece).
fn close_staging(staging: &Path, progress: &Progress) -> Result<bool, WizardError> {
    let present = staging.exists();
    run_stage(progress, "Cleaning staging", || staging::close(staging))?;
    Ok(present)
}

/// Borra un scope del staging: un directorio va por el helper acotado con
/// avance real; un fichero es una entrada. Cancela tipado y deja el resto del
/// staging para la corrida siguiente.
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
        let _ = (vault, cancel);
        std::fs::remove_dir_all(staged)
            .map_err(map_fs)
            .map(|()| Removal::default())
    }
}

/// V-17 del remove: lo borrado por etapa R y lo conservado (notas del
/// usuario, `00-resources/`). Sin promesa de restore: no existe backup.
fn finish_body(removed: &[(Stage, String)], entries: &[SnapshotEntry]) -> String {
    fn stage_line(removed: &[(Stage, String)], stage: Stage, what: &str) -> String {
        let mut names: Vec<&str> = removed
            .iter()
            .filter(|(at, _)| *at == stage)
            .map(|(_, label)| label.as_str())
            .collect();
        names.sort();
        if names.is_empty() {
            format!("{what}: nothing to remove (already gone)")
        } else {
            format!("{what}: {}", names.join(", "))
        }
    }
    let snapshots = if entries.is_empty() {
        "(no model snapshots)".to_string()
    } else {
        format!(
            "{} snapshot(s): {}",
            entries.len(),
            entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!(
        "Removed in R order.\n{}.\nR3 (models): {snapshots}.\n{}.\n\
         Kept: AGENTS.md, 00-resources/, your notes, 10-templates/ and .obsidian/ were not touched.\n\
         There is no backup: the entries were deleted, not archived — rerun `tepochcalli install` \
         to set up again.",
        stage_line(removed, Stage::R2, "R2 (harness)"),
        stage_line(removed, Stage::R4, "R4 (runtime)")
    )
}
