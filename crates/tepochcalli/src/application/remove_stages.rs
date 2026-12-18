//! Remove in stages R1–R4 (S6, ADR-023 §4.1 + owner's P6).
//!
//! R1 list `MODEL_DIR` with badge `delete` (reuse C1/D1 listing, metadata
//! only: <3 s); R2 move and delete the harness (`.opencode/` +
//! `opencode.json`); R3 moves and deletes `MODEL_DIR`; R4 moves and deletes
//! the rest of `.tepochcalli/`. The order R2→R4 avoids broken-config (P6).
//!
//! No backup (ADR-022): V-18 does not promise restore in any way. A SIGINT
//! on R3 leaves the staging pending and the next run finishes it (“Finish
//! removal”, R3–R4) instead of discarding it.
//!
//! Threshold 501-700 justified (CODE_STYLE): single topic — staged remove
//! (plan, pending staging heuristics, put-back and delete); helpers live
//! here because they share the `MANAGED_ENTRIES` table.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Stage, WizardError};
use crate::ports::{
    emit_log, emit_milestone, emit_progress, run_stage, Progress, ProgressSpec, Ui,
};

use super::embedder_snapshots::{active_model, list_snapshots, scan_panel};
use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;
use super::maintenance::map_fs;
use super::model_dir;
use super::phase8::OPENCODE_JSON;
#[cfg(unix)]
use super::removal::{deleting_line, remove_scope_with_progress, RemovalProgress};
use super::staging;

/// Deterministic evidence of scope deletion (T19): unlinked real entries
/// and simultaneous workers, without time assertions.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Removal {
    /// Deleted entries, including directories and the scope root.
    pub entries_removed: u64,
    /// Workers launched in the busiest phase (`min(8, entries)`).
    pub workers_used: usize,
}

impl Removal {
    /// Accumulates the deletion of another phase: adds entries and keeps the
    /// maximum number of workers (the phase with the most simultaneous work).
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
    /// Entries deleted by the helper (Unix; `0` in no-op and in Windows).
    pub entries_removed: u64,
    /// Simultaneous Workers used by the helper (`0` when there was no work).
    pub workers_used: usize,
}

impl UninstallReport {
    /// Report with the accumulated deletion (`removed` decides the
    /// no-op).
    fn from_removal(removed: bool, total: Removal) -> Self {
        Self {
            removed,
            entries_removed: total.entries_removed,
            workers_used: total.workers_used,
        }
    }
}

/// A remove movement: which stage deletes it, where it lives in the vault and
/// with what name it enters the staging (R3 uses `models`, not the full
/// path).
struct RemoveMove {
    stage: Stage,
    vault_path: PathBuf,
    staged_name: &'static str,
}

/// Where does a managed entry come from in the
/// vault.
#[derive(Clone, Copy)]
enum EntryRoot {
    /// `vault/<name>`.
    Vault,
    /// resolved `MODEL_DIR` from `opencode.json` (ADR-023 §4.3); in staging
    /// it is called `models`.
    Models,
}

/// Table of the four entries that Remove moves (P6): stage, name in the
/// staging and root in the vault. Plan, remove pending detection and finish
/// derive from here.
///
/// `UNINSTALL_SCOPES` (`maintenance.rs`) and `is_managed_root`
/// (`rollback_verify.rs`) are broader COPIES, not derivable from this: the UI
/// names 3 scopes (without `MODEL_DIR`) and the rollback also protects
/// `00-resources/`, `10-templates/`, `AGENTS.md` and `.gitignore`.
const MANAGED_ENTRIES: [(Stage, &str, EntryRoot); 4] = [
    (Stage::R2, ".opencode", EntryRoot::Vault),
    (Stage::R2, OPENCODE_JSON, EntryRoot::Vault),
    (Stage::R3, MODELS_DIR, EntryRoot::Models),
    (Stage::R4, RUNTIME_DIR, EntryRoot::Vault),
];

impl EntryRoot {
    /// Path of the entry in the vault (the staging one is `vault
    /// <name>`).
    fn vault_path(self, vault: &Path, models: &Path, name: &str) -> PathBuf {
        match self {
            Self::Vault => vault.join(name),
            Self::Models => models.to_path_buf(),
        }
    }
}

/// Managed entries that exist, in P6 order: R2 (harness), R3 (models), R4
/// (rest of runtime). `exists` follows the remove convention (same as
/// `present` before S6).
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

/// `true` when the staging saves an interrupted remove: some managed entry
/// lives in the staging, the vault lost it and the vault still has another
/// managed entry left. An aborted install/update staging on a fresh vault
/// leaves the vault with no managed entries and is silently discarded.
///
/// shortcut: A half-baked Update on a vault that already lost `.opencode` but
/// keeps `.tepochcalli/` is read as pending remove; The worst case is to
/// finish that remove (the staging is deleted anyway), never play notes.
fn is_pending_remove(vault: &Path, staging: &Path, models: &Path) -> bool {
    let vault_has_managed = MANAGED_ENTRIES
        .iter()
        .any(|&(_, name, root)| root.vault_path(vault, models, name).exists());
    vault_has_managed
        && MANAGED_ENTRIES.iter().any(|&(_, name, root)| {
            staging.join(name).exists() && !root.vault_path(vault, models, name).exists()
        })
}

/// Stagings with an interrupted remove, in order. Vault non-existent ⇒
/// empty.
fn pending_remove_stagings(vault: &Path, models: &Path) -> Result<Vec<PathBuf>, WizardError> {
    Ok(staging::list_stale(vault)?
        .into_iter()
        .filter(|staging| is_pending_remove(vault, staging, models))
        .collect())
}

/// R1–R4 under the milestone bar (the token is that of the composition root:
/// SIGINT outputs 41 and leaves the staging for the next run, ADR-022 §2).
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
    // Without previous panel: the `run_stages` operation screen is the
    // first screen (the previous panel was deleted by its clear upon
    // entering).
    let cleaning = usize::from(!moves.is_empty());
    let spec = ProgressSpec {
        title: "Removing (H8)".to_string(),
        steps: pending.len() + 1 + moves.len() + cleaning,
        eta: None,
        stage: Some("R"),
        header: Some(super::installed::operation_header(
            vault,
            "🔴 Remove 🔴",
            "The following files/directories will be deleted from your vault:",
            &super::UNINSTALL_SCOPES,
        )),
        banner: "Uninstalling",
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

/// R1 (list) → moves R2→R4 → deleted by staging in the same order. Failing to
/// rename returns what has already been moved; If that put-back fails, the
/// staging is NOT closed and the next run ends it. Failing or canceling on
/// erase also leaves the staging pending (ADR-022).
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
    // What's pending first: an interrupted remove (R3–R4) is finished before
    // moving anything new.
    let (mut total, mut removed) = finish_pending_all(ui, vault, pending, cancel, progress)?;
    // R1: list `MODEL_DIR` (name, directory, weight) with badge `delete`.
    // F7: the scan is the log of the operation, not a titled screen.
    let entries = list_snapshots(models);
    for line in scan_panel(&entries, active_model(vault).as_ref(), "delete").lines() {
        emit_log(line);
    }
    progress.advance();
    if moves.is_empty() {
        // Finalizing a pending staging is not "removing" anything from
        // the vault.
        return Ok(UninstallReport::from_removal(false, total));
    }
    let staging = staging::open(vault)?;
    let moved = move_into_staging(ui, &staging, moves, cancel)?;
    // Deletion in the same order P6: each deleted scope closes its
    // milestone.
    let discarded = discard_moved(vault, &staging, &moved, cancel, progress)
        .inspect_err(|_| announce_discard_interrupted(ui, &staging))?;
    total.merge(discarded.0);
    removed.extend(discarded.1);
    total.entries_removed += u64::from(close_staging(&staging, progress)?);
    // F8: no internal “Remove complete” panel — the visible closure is
    // the stdout line of the subcommand and V-17 in the menu.
    Ok(UninstallReport::from_removal(true, total))
}

/// An interrupted erase leaves what was moved in the staging: the next run
/// finishes it (ADR-022). There is no backup.
fn announce_discard_interrupted(ui: &dyn Ui, staging: &Path) {
    ui.panel(
        "Remove interrupted",
        &format!(
            "The managed entries moved so far are in {}; rerun `uvx tepochcalli remove` \
             to finish. There is no backup.",
            staging.display()
        ),
    );
}

/// Finish pending stagings (R3–R4), in order, before moving anything new:
/// each advances one milestone.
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

/// Renames each entry to the staging in order P6. If a rename fails, it
/// returns what has already been moved and propagates the type error.
fn move_into_staging<'m>(
    ui: &dyn Ui,
    staging: &Path,
    moves: &'m [RemoveMove],
    cancel: &CancelToken,
) -> Result<Vec<&'m RemoveMove>, WizardError> {
    let mut moved: Vec<&RemoveMove> = Vec::new();
    for step in moves {
        if cancel.is_cancelled() {
            // ADR-022: staging is left for the next run.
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

/// Returns EVERYTHING moved to the vault (reverse order). If everything
/// returns, the staging is closed; If something doesn't come back, it's left
/// — closing it would delete the staged.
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
                 could not be put back. They remain in {}; rerun `uvx tepochcalli remove` \
                 to finish. There is no backup.",
                failed.vault_path.display(),
                staging.display()
            ),
        );
    }
}

/// Completes a pending staging (fixed P6 order): delete what's left, count
/// what's unlinked, and close the root. Only play the staging, never the
/// vault.
fn finish_pending(
    _ui: &dyn Ui,
    vault: &Path,
    staging: &Path,
    cancel: &CancelToken,
) -> Result<(Removal, Vec<(Stage, String)>), WizardError> {
    // F7: informational notice as log line, without titled screen.
    emit_log(&format!(
        "The previous run left its managed entries in {}. Completing the pending \
         deletion (R3–R4) before anything else. There is no backup.",
        staging.display()
    ));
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

/// Deletes the newly moved scopes in P6 order, one landmark per entry,
/// and returns the count plus labels for V-17.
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

/// Deletes the present entries from staging (one milestone per entry) and
/// returns the count plus the labels; tolerates any subset. `progress`, if
/// it exists, advances once per deleted entry.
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

/// Closes the staging root and tells whether it unbinds an entry (H8's
/// deterministic counter still counts EVERYTHING that disappears).
fn close_staging(staging: &Path, progress: &Progress) -> Result<bool, WizardError> {
    let present = staging.exists();
    run_stage(progress, "Cleaning staging", || staging::close(staging))?;
    Ok(present)
}

/// Delete a staging scope: a directory goes through the bounded helper with
/// real progress; a file is an entry. Cancel typing and leave the rest of the
/// staging for the next run.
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
        // Windows: the parallel helper is Unix-only; The same cancellation
        // contract is respected and the staging is left for the next run.
        let _ = (vault, cancel);
        std::fs::remove_dir_all(staged)
            .map_err(map_fs)
            .map(|()| Removal::default())
    }
}

// F8: “Remove complete” body (finish_body) is removed with its panel;
// V-17 and the stdout subcommand line are the visible closure.
