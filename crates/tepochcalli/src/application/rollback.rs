//! R-offline-3: Undo a failed or canceled installation.
//!
//! Inverse order of execution: first what lives OUTSIDE the runtime
//! (`opencode.json` of I1, payload and placeholders of I1) and then the
//! runtime. Within it, only the stages that THIS run added beyond the
//! snapshot are compensated; What has been done before is respected. I3 is
//! restored with the snapshot bytes: rewriting `provider = "none"`
//! (degraded installation) is prohibited by R-offline-4. After
//! compensating, the rollback MEASURES the result against the snapshot and
//! declares it in a [`RollbackReport`]: the caller no longer states "the
//! vault was left as it was" without having verified it.
//!
//! Exception P2 (ADR-023 §4.6): MATERIALIZED model snapshots are
//! preserved (rollup D-015); only partials are purged.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

#[cfg(unix)]
use crate::domain::CancelToken;
use crate::domain::{Stage, WizardError};

#[cfg(unix)]
use super::removal::deleting_line;

use super::embedder_menu::config_path;
use super::installer::{
    compensate_phase3, compensate_phase4, compensate_phase5, completed_phases, AGENTS_MD,
    GITIGNORE, INSTALL_STATE_PATH, OPENCODE_DIR, RESOURCES_DIR, RUNTIME_DIR, TEMPLATES_DIR,
};
use super::model_dir;
use super::model_download::{retain_complete_purge_new, snapshot_names};
use super::phase7::{compensate_phase7, index_meta_path};
use super::phase8::OPENCODE_JSON;
use super::rollback_verify::{bytes_match, prune_empty_ancestors_of, relative, verify};
use super::staging;

/// State of the vault just BEFORE the first write of an install run.
#[derive(Debug)]
pub struct InstallSnapshot {
    pub(super) vault_existed: bool,
    pub(super) runtime_existed: bool,
    pub(super) resources_existed: bool,
    /// Roots that I1 writes OUTSIDE the runtime, with its previous
    /// existence.
    pub(super) scopes: Vec<(&'static str, bool)>,
    pub(super) config: Option<Vec<u8>>,
    pub(super) opencode_json: Option<Vec<u8>>,
    pub(super) index_meta: Option<Vec<u8>>,
    pub(super) state: Option<Vec<u8>>,
    pub(super) completed: Vec<Stage>,
    pub(super) models: BTreeSet<String>,
}

impl InstallSnapshot {
    /// Captures read-only (never creates anything). Called BEFORE
    /// `ensure_vault_dir`: a non-existent vault is a valid state.
    ///
    /// A file that exists and cannot be read (EACCES, EISDIR, EMFILE, EIO) is
    /// a typed error, it never "did not exist": registering it as absent
    /// would cause the rollback to delete it, with the model/device/API key
    /// inside.
    pub fn capture(vault: &Path) -> Result<Self, WizardError> {
        Ok(Self {
            vault_existed: vault.is_dir(),
            runtime_existed: vault.join(RUNTIME_DIR).is_dir(),
            resources_existed: vault.join(RESOURCES_DIR).is_dir(),
            scopes: [OPENCODE_DIR, TEMPLATES_DIR, AGENTS_MD, GITIGNORE]
                .into_iter()
                .map(|scope| (scope, vault.join(scope).exists()))
                .collect(),
            config: read_optional(&config_path(vault))?,
            opencode_json: read_optional(&vault.join(OPENCODE_JSON))?,
            index_meta: read_optional(&index_meta_path(vault))?,
            state: read_optional(&vault.join(INSTALL_STATE_PATH))?,
            completed: completed_phases(vault),
            models: snapshot_names(&model_dir::resolve_silent(vault)?),
        })
    }

    /// Evidence of writing THIS run: a stage (the preamble does not mark)
    /// that the snapshot did not have. Decide if a 41 pays off: an Esc at
    /// a prompt before I1 leaves nothing to undo; an Esc after I1 yes.
    #[must_use]
    pub fn wrote_phases(&self, vault: &Path) -> bool {
        completed_phases(vault)
            .into_iter()
            .any(|stage| !self.completed.contains(&stage))
    }

    /// PREDICTED restore plan for V‑18 header (shown BEFORE compensating):
    /// the same stages that `compensate()` undoes (the ones this run added on
    /// top of the snapshot), in their reverse order of execution. It is
    /// honest prediction for the header; the measured truth arrives in the
    /// `RollbackReport` and is announced upon completion.
    #[must_use]
    pub fn restore_plan(&self, vault: &Path) -> Vec<String> {
        use super::model_download::snapshot_is_materialized;
        let executed: Vec<Stage> = completed_phases(vault)
            .into_iter()
            .filter(|stage| !self.completed.contains(stage))
            .collect();
        let mut plan: Vec<String> = Vec::new();
        if vault.join(staging::STAGING_DIR).exists() {
            plan.push(staging::STAGING_DIR.to_string());
        }
        if executed.contains(&Stage::I1) {
            plan.push(OPENCODE_JSON.to_string());
            plan.push(OPENCODE_DIR.to_string());
        }
        if executed.contains(&Stage::I5) {
            plan.push(relative(vault, &index_meta_path(vault)));
        }
        if executed.contains(&Stage::I4) {
            plan.push(format!("{RUNTIME_DIR}/venv"));
            plan.push(format!("{RUNTIME_DIR}/bin"));
        }
        let models =
            model_dir::resolve_silent(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
        let has_partial = snapshot_names(&models)
            .difference(&self.models)
            .any(|name| !snapshot_is_materialized(&models.join(name)));
        if has_partial {
            plan.push("models (partials purged)".to_string());
        }
        if !self.runtime_existed {
            if let Ok(entries) = std::fs::read_dir(vault.join(RUNTIME_DIR)) {
                for entry in entries.flatten() {
                    // `models/` was already announced above (preserved
                    // P2).
                    if entry.path() == models {
                        continue;
                    }
                    plan.push(relative(vault, &entry.path()));
                }
            }
        } else if !executed.is_empty() {
            plan.push(relative(vault, &config_path(vault)));
            plan.push(relative(vault, &index_meta_path(vault)));
            plan.push(INSTALL_STATE_PATH.to_string());
        }
        if !self.resources_existed && vault.join(RESOURCES_DIR).is_dir() {
            plan.push(RESOURCES_DIR.to_string());
        }
        plan
    }
}

/// Read a live file for the snapshot: `Ok(None)` ONLY if it does not exist. An
/// unreadable file is a type error (never "absent"), and `NotFound` is the only type
/// that can mean "did not exist." Shared with the Update rollback.
pub(super) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, WizardError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(super::maintenance::map_fs(err)),
    }
}

/// Restores the snapshotted bytes or removes the file the run created; shared
/// with the Update rollback (`update_backup`).
pub(super) fn restore_or_remove(target: &Path, before: Option<&[u8]>) {
    // A target that is a link is not touched: writing through it would
    // contaminate its destination outside the vault (L2-8). The link is left
    // and the `bytes_match` check will report it as remainder.
    if std::fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    match before {
        Some(bytes) => {
            let _ = std::fs::write(target, bytes);
        }
        None => {
            let _ = std::fs::remove_file(target);
        }
    }
}

/// Restores a tracked file: the tag enters only if the bytes change.
fn restore_tracked(path: &Path, before: Option<&[u8]>, label: &str, compensated: &mut Vec<String>) {
    if !bytes_match(path, before) {
        compensated.push(label.to_string());
    }
    restore_or_remove(path, before);
}

/// MEASURED result of the rollback against the snapshot: what was
/// undone, what survived without being from the installer and what was
/// left without being able to compensate.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RollbackReport {
    /// Labels of what this bullfight undid (emptiness = there was
    /// nothing).
    pub compensated: Vec<String>,
    /// Relative paths that are still present and should
    /// not be.
    pub leftovers: Vec<String>,
    /// User content that was purposefully preserved (not a remainder).
    pub preserved: Vec<String>,
    /// Milliseconds it took to close; is published to explain the wait.
    pub elapsed_ms: u128,
    /// Erase error during compensation, in its own key: it is not an
    /// undone phase or a measured remainder.
    pub error: Option<String>,
}

impl RollbackReport {
    /// `true` when no remnants of the installer remained.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.leftovers.is_empty()
    }
}

/// R-offline-3: Undo a failed or canceled installation and MEASURE the result. In reverse
/// order: first what you write outside of runtime (I1: merge + payload), then runtime. A
/// `--resume` does NOT revert what was already there: only the phases this run added
/// beyond `snapshot.completed`.
///
/// Post your progress by `emit_progress`: clearing the entire runtime (51k
/// measured entries) takes minutes and a dumb offset looks like a crash.
pub fn rollback_install(vault: &Path, snapshot: &InstallSnapshot) -> RollbackReport {
    rollback_install_with_progress(vault, snapshot, &mut crate::ports::emit_progress)
}

/// Same as [`rollback_install`] with an explicit rollback sink (tests
/// capture the lines; production uses the port's stderr).
pub fn rollback_install_with_progress(
    vault: &Path,
    snapshot: &InstallSnapshot,
    on_progress: &mut dyn FnMut(&str),
) -> RollbackReport {
    let started = Instant::now();
    let mut compensated = Vec::new();
    let error = compensate(vault, snapshot, &mut compensated, on_progress).err();
    // A deletion error CANNOT silence the measurement: `verify` runs the same
    // and declares the remainders; the error travels in its own report key.
    let (leftovers, preserved) = verify(vault, snapshot);
    RollbackReport {
        compensated,
        leftovers,
        preserved,
        elapsed_ms: started.elapsed().as_millis(),
        error,
    }
}

/// Undoes what this run added beyond the snapshot and accumulates the labels
/// of what was actually undone. Delete failures are propagated with path and
/// reason (`<path>: <cause>`): the measured report publishes them as is. `Err`
/// is a `String`: the `WizardError` is `Copy` and cannot name which path
/// failed.
fn compensate(
    vault: &Path,
    snapshot: &InstallSnapshot,
    compensated: &mut Vec<String>,
    on_progress: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let executed: Vec<Stage> = completed_phases(vault)
        .into_iter()
        .filter(|stage| !snapshot.completed.contains(stage))
        .collect();
    // A fault does not cut off subsequent offsets (the reverse order and
    // measured remainders are preserved): it is saved and propagated to
    // the end.
    let mut failure: Option<String> = None;
    // ADR-022: a staging is never user content; a canceled installation
    // can leave one and the rollback deletes it and reports it.
    match staging::clear_stale(vault) {
        Ok(true) => compensated.push("staging".to_string()),
        Ok(false) => {}
        Err(err) => failure = Some(format!("{}: {err}", staging::STAGING_DIR)),
    }
    crate::ports::advance_active_stage();
    // I1 leaves trace outside (and before) runtime: compensate first. I5
    // leaves the index sidecar.
    if executed.contains(&Stage::I1) {
        // The snapshot holds the pre-merge bytes.
        restore_or_remove(
            &vault.join(OPENCODE_JSON),
            snapshot.opencode_json.as_deref(),
        );
        compensate_phase3(vault);
        compensated.push("I1".to_string());
        crate::ports::advance_active_stage();
    }
    if executed.contains(&Stage::I5) {
        compensate_phase7(vault);
        compensated.push("I5".to_string());
        crate::ports::advance_active_stage();
    }
    if executed.contains(&Stage::I4) {
        if let Err(err) = compensate_phase5(vault) {
            failure = Some(format!("{RUNTIME_DIR}/venv: {err}"));
        }
        compensate_phase4(vault);
        compensated.push("I4".to_string());
        crate::ports::advance_active_stage();
    }
    // P2 (ADR-023 §4.6): materialized snapshots are preserved; only
    // partials are purged. `true` = something was purged.
    let models = model_dir::resolve_silent(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
    if retain_complete_purge_new(&models, &snapshot.models) {
        compensated.push("models (partials purged)".to_string());
        crate::ports::advance_active_stage();
    }
    if !snapshot.runtime_existed {
        // The entire runtime (`bin/`, `venv/`, `db/`,
        // `tepochcalli.toml`, markers) was created by this run: it goes
        // in its entirety MINUS the preserved models from above.
        let runtime = vault.join(RUNTIME_DIR);
        if runtime.exists() && !runtime.is_dir() {
            // `.tepochcalli` as file: `remove_scope` rejects it without
            // touching permissions (deterministic also as root).
            let rel = relative(vault, &runtime);
            failure = Some(format!("{rel}: {}", WizardError::PermissionDenied));
        }
        if let Some(err) =
            remove_runtime_except_models(&runtime, &models, vault, compensated, on_progress)
        {
            failure = Some(err);
        }
        crate::ports::advance_active_stage();
    } else {
        // Config/meta/state ALWAYS go to the snapshot bytes: writing them the
        // same is not a change (`completed_phases` does not distinguish a
        // re-executed stage from one that was already there).
        let config = config_path(vault);
        let index_meta = index_meta_path(vault);
        let state = vault.join(INSTALL_STATE_PATH);
        let meta = snapshot.index_meta.as_deref();
        restore_tracked(&config, snapshot.config.as_deref(), "config", compensated);
        restore_tracked(&index_meta, meta, "index-meta", compensated);
        restore_tracked(&state, snapshot.state.as_deref(), "state", compensated);
        crate::ports::advance_active_stage();
    }
    if !snapshot.resources_existed {
        // `remove_dir` is denied if anything: user content rules.
        let resources = vault.join(RESOURCES_DIR);
        if resources.is_dir() && std::fs::remove_dir(&resources).is_ok() {
            compensated.push("resources".to_string());
        }
    }
    failure.map_or(Ok(()), Err)
}

/// Clear the runtime of this run LESS `models/`; one mistake does not cut the
/// rest.
fn remove_runtime_except_models(
    runtime: &Path,
    models: &Path,
    vault: &Path,
    compensated: &mut Vec<String>,
    on_progress: &mut dyn FnMut(&str),
) -> Option<String> {
    let mut failure = None;
    if let Ok(entries) = std::fs::read_dir(runtime) {
        for entry in entries.flatten() {
            // shortcut: `models/` was already preserved/purged above.
            let path = entry.path();
            if path == models {
                continue;
            }
            match remove_runtime_entry(vault, &path, on_progress) {
                Ok(()) => compensated.push(relative(vault, &path)),
                Err(err) => failure = Some(format!("{}: {err}", relative(vault, &path))),
            }
        }
    }
    prune_empty_ancestors_of(models, runtime, vault, compensated);
    failure
}

/// A runtime entry; the FRESH token avoids reaborting the delete.
#[cfg(unix)]
fn remove_runtime_entry(
    vault: &Path,
    path: &Path,
    on_progress: &mut dyn FnMut(&str),
) -> Result<(), WizardError> {
    // Links are unlinked without following them; the dirs go for closing with
    // advance (the bar has already closed: a silent deletion of minutes seems
    // to hang).
    let is_dir = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir());
    if !is_dir {
        return std::fs::remove_file(path).map_err(super::maintenance::map_fs);
    }
    let deleting = format!("rollback: removing {}", relative(vault, path));
    super::removal::remove_scope_with_progress(vault, path, &CancelToken::new(), &mut |advance| {
        on_progress(&deleting_line(&deleting, advance))
    })
    .map(|_| ())
}

#[cfg(windows)]
fn remove_runtime_entry(
    _vault: &Path,
    path: &Path,
    _on_progress: &mut dyn FnMut(&str),
) -> Result<(), WizardError> {
    std::fs::remove_dir_all(path)
        .or_else(|_| std::fs::remove_file(path))
        .map_err(super::maintenance::map_fs)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn read_optional_solo_es_none_cuando_el_fichero_no_existe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("no-existe");
        assert_eq!(
            super::read_optional(&missing),
            Ok(None),
            "ausente es el ÚNICO caso que vale None"
        );
        let legible = dir.path().join("legible");
        std::fs::write(&legible, b"vivo").expect("fixture");
        assert_eq!(super::read_optional(&legible), Ok(Some(b"vivo".to_vec())));
        // EISDIR (Linux): existe y no se puede leer ⇒ error tipado, no `None`.
        assert_eq!(
            super::read_optional(dir.path()),
            Err(crate::domain::WizardError::PermissionDenied),
            "un directorio no es un fichero ausente"
        );
    }
}
