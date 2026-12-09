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

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Stage, WizardError};
use crate::ports::{emit_milestone, emit_progress, run_stage, Progress, ProgressSpec, Ui};

use super::embedder_snapshots::{active_model, list_snapshots, scan_panel, SnapshotEntry};
use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;
use super::maintenance::{map_fs, Removal, UninstallReport};
use super::model_download::models_base_dir;
use super::phase8::OPENCODE_JSON;
#[cfg(unix)]
use super::removal::{deleting_line, remove_scope_with_progress, RemovalProgress};
use super::staging;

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
    /// `models_base_dir(vault)`; en el staging se llama `models`.
    Models,
}

/// Tabla ÚNICA de entradas gestionadas (P6): etapa, nombre en el staging y
/// raíz en el vault. Plan, detección de remove pendiente y finish derivan de
/// aquí, así que añadir una entrada no exige tocar tres listas.
const MANAGED_ENTRIES: [(Stage, &str, EntryRoot); 4] = [
    (Stage::R2, ".opencode", EntryRoot::Vault),
    (Stage::R2, OPENCODE_JSON, EntryRoot::Vault),
    (Stage::R3, MODELS_DIR, EntryRoot::Models),
    (Stage::R4, RUNTIME_DIR, EntryRoot::Vault),
];

impl EntryRoot {
    /// Ruta de la entrada en el vault (la del staging es `vault <name>`).
    fn vault_path(self, vault: &Path, name: &str) -> PathBuf {
        match self {
            Self::Vault => vault.join(name),
            Self::Models => models_base_dir(vault),
        }
    }
}

/// Entradas gestionadas que existen, en orden P6: R2 (harness), R3 (modelos),
/// R4 (resto del runtime). `exists` sigue la convención del remove (igual que
/// el `present` anterior a S6).
fn plan_remove_moves(vault: &Path) -> Vec<RemoveMove> {
    MANAGED_ENTRIES
        .iter()
        .filter_map(|&(stage, name, root)| {
            let vault_path = root.vault_path(vault, name);
            vault_path.exists().then_some(RemoveMove {
                stage,
                vault_path,
                staged_name: name,
            })
        })
        .collect()
}

/// `true` cuando el staging guarda un remove interrumpido: alguna entrada
/// gestionada vive en el staging y el vault la perdió. Un staging de
/// install/update cancelado deja el vault intacto y se descarta en silencio.
fn is_pending_remove(vault: &Path, staging: &Path) -> bool {
    MANAGED_ENTRIES.iter().any(|&(_, name, root)| {
        staging.join(name).exists() && !root.vault_path(vault, name).exists()
    })
}

/// Stagings con un remove interrumpido, en orden. Vault inexistente ⇒ vacío.
fn pending_remove_stagings(vault: &Path) -> Result<Vec<PathBuf>, WizardError> {
    let entries = match std::fs::read_dir(vault) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(map_fs(err)),
    };
    let mut pending = Vec::new();
    for entry in entries {
        let entry = entry.map_err(map_fs)?;
        if !entry.file_type().map_err(map_fs)?.is_dir()
            || !staging::is_staging_name(&entry.file_name())
        {
            continue;
        }
        if is_pending_remove(vault, &entry.path()) {
            pending.push(entry.path());
        }
    }
    pending.sort();
    Ok(pending)
}

/// R1–R4 bajo la barra de hitos (el token es el del composition root: SIGINT
/// sale 41 y deja el staging para la corrida siguiente, ADR-022 §2).
pub(crate) fn run_remove_stages(
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UninstallReport, WizardError> {
    let pending = pending_remove_stagings(vault)?;
    if pending.is_empty() {
        staging::clear_stale(vault)?;
    }
    let moves = plan_remove_moves(vault);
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
    };
    let mut outcome: Option<Result<UninstallReport, WizardError>> = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        let mut slot: Option<Result<UninstallReport, WizardError>> = None;
        ui.run_cancellable("Removing (H8)", cancel, &mut || {
            slot = Some(remove_inner(ui, vault, &pending, &moves, cancel, progress));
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
#[allow(clippy::too_many_arguments)]
fn remove_inner(
    ui: &dyn Ui,
    vault: &Path,
    pending: &[PathBuf],
    moves: &[RemoveMove],
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<UninstallReport, WizardError> {
    if cancel.is_cancelled() {
        return Err(WizardError::UserAborted);
    }
    let mut removed: Vec<(Stage, String)> = Vec::new();
    let mut total = Removal::default();
    // Lo pendiente primero: terminar un remove interrumpido (R3–R4) antes de
    // mover nada nuevo.
    for staging in pending {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        let (removal, labels) = finish_pending(ui, vault, staging, cancel)?;
        total.entries_removed += removal.entries_removed;
        total.workers_used = total.workers_used.max(removal.workers_used);
        removed.extend(labels);
        progress.advance();
    }
    // R1: lista `MODEL_DIR` (nombre, directorio, peso) con badge `delete`.
    let models_base = models_base_dir(vault);
    let entries = list_snapshots(&models_base);
    let active = active_model(vault);
    ui.panel(
        Stage::R1.ui_label(),
        &scan_panel(&entries, active.as_ref(), "delete"),
    );
    progress.advance();
    if moves.is_empty() {
        // Nada gestionado en el vault: finiquitar un staging pendiente no es
        // «quitar» nada del vault (el mensaje del CLI habla del vault).
        return Ok(UninstallReport {
            removed: false,
            entries_removed: total.entries_removed,
            workers_used: total.workers_used,
        });
    }
    let staging = staging::open(vault)?;
    let mut moved: Vec<&RemoveMove> = Vec::new();
    for step in moves {
        if cancel.is_cancelled() {
            // ADR-022: el staging queda para la corrida siguiente.
            return Err(WizardError::UserAborted);
        }
        let staged = staging.join(step.staged_name);
        if let Err(err) = staging::rename_into(&step.vault_path, &staged) {
            // Se intenta devolver TODO lo movido; `close` solo si no falló nada.
            let mut restored = true;
            for done in moved.iter().rev() {
                if std::fs::rename(staging.join(done.staged_name), &done.vault_path).is_err() {
                    restored = false;
                }
            }
            if restored {
                let _ = staging::close(&staging);
                ui.panel(
                    "Remove interrupted",
                    &format!(
                        "Could not move `{}` into the staging directory. The entries already \
                         moved were put back; the vault is unchanged.",
                        step.vault_path.display()
                    ),
                );
            } else {
                // Cerrar el staging aquí borraría lo que el put-back no devolvió.
                ui.panel(
                    "Remove interrupted",
                    &format!(
                        "Could not move `{}` into the staging directory, and some entries \
                         could not be put back. They remain in {}; rerun `tepochcalli remove` \
                         to finish. There is no backup.",
                        step.vault_path.display(),
                        staging.display()
                    ),
                );
            }
            return Err(err);
        }
        moved.push(step);
    }
    // El borrado sigue el mismo orden P6: cada scope borrado cierra su hito.
    match discard_moved(vault, &staging, &moved, cancel, progress) {
        Ok((removal, labels)) => {
            removed.extend(labels);
            total.entries_removed += removal.entries_removed;
            total.workers_used = total.workers_used.max(removal.workers_used);
        }
        Err(err) => {
            ui.panel(
                "Remove interrupted",
                &format!(
                    "The managed entries moved so far are in {}; rerun `tepochcalli remove` \
                     to finish. There is no backup.",
                    staging.display()
                ),
            );
            return Err(err);
        }
    }
    total.entries_removed += u64::from(close_staging(&staging, progress)?);
    ui.panel("Remove complete", &finish_body(&removed, &entries));
    Ok(UninstallReport {
        removed: true,
        entries_removed: total.entries_removed,
        workers_used: total.workers_used,
    })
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
    match std::fs::remove_dir_all(staging) {
        Ok(()) => total.entries_removed += 1,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(map_fs(err)),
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
        total.entries_removed += removal.entries_removed;
        total.workers_used = total.workers_used.max(removal.workers_used);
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
