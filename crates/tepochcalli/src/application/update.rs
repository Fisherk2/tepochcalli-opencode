//! H7 `update`: stage the 5 payload scopes and publish them by `rename`.
//!
//! Nothing in the vault is touched until the staged tree validates. Runtime
//! artifacts (`venv/`, `db/`, `models/`, `bin/`, `tepochcalli.toml`) never
//! travel in an update, and a cancelled or failed run discards the staging
//! (ADR-022) instead of restoring from a backup copy.

use std::path::Path;

use crate::domain::{CancelToken, WizardError};
use crate::ports::{PayloadSource, ProgressSpec, Ui};

use super::installer::{AGENTS_MD, GITIGNORE, OPENCODE_DIR, RUNTIME_DIR};
use super::phase8::OPENCODE_JSON;
use super::staging::{self, PublishMode};

/// The only vault paths `update` may overwrite (H7): the payload files plus
/// the two harness roots. Notes, trays, templates and `.obsidian/` are not
/// listed, so they are never visited.
pub const UPDATE_SCOPES: [&str; 5] = [
    OPENCODE_DIR,
    RUNTIME_DIR,
    GITIGNORE,
    OPENCODE_JSON,
    AGENTS_MD,
];

/// Regenerable runtime artifacts never staged by an update (ADR-022).
pub const UPDATE_EXCLUDES: [&str; 5] = [
    ".tepochcalli/venv",
    ".tepochcalli/db",
    ".tepochcalli/models",
    ".tepochcalli/bin",
    ".tepochcalli/tepochcalli.toml",
];

/// What the update established (basis of the closing panel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateReport {
    /// Files published (created or replaced); `0` on a no-op second run.
    pub written: usize,
}

/// H7: warn (5 paths + target dir) → stage + validate → publish by `rename` →
/// panel. Any failure discards the staging, leaving the destination untouched
/// up to the last completed rename (ADR-022 §2.1).
pub fn run_update(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
) -> Result<UpdateReport, WizardError> {
    run_update_with_cancel(payload, ui, vault, &CancelToken::new())
}

/// Igual que [`run_update`], con el token del composition root (SIGINT): el
/// staging y la publicación lo sondean por entrada.
pub fn run_update_with_cancel(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UpdateReport, WizardError> {
    ui.panel(
        "Update (H7)",
        &format!(
            "Updating 5 managed paths of {}: .opencode/, .tepochcalli/, .gitignore, \
             opencode.json and AGENTS.md. The new tree is materialized and validated in \
             .tepochcalli-staging/ and published by rename, so no per-file backup copy is made. \
             Your notes (00-resources/, 01-…05-), 10-templates/, .obsidian/ and the runtime \
             (venv/, db/, models/, bin/, tepochcalli.toml) are never touched.",
            vault.display()
        ),
    );
    let cancel = cancel.clone();
    let mut outcome: Option<Result<UpdateReport, WizardError>> = None;
    let spec = ProgressSpec {
        title: "Updating (H7)".to_string(),
        steps: 1,
        eta: None,
    };
    ui.run_stages(&spec, &cancel, &mut |progress| {
        update_stages(ui, payload, vault, cancel.clone(), &mut outcome);
        if outcome.as_ref().is_some_and(Result::is_ok) {
            progress.advance();
        }
    });
    let report = match outcome {
        Some(result) => result?,
        None => return Err(WizardError::Internal),
    };
    ui.panel(
        "Update complete",
        &format!(
            "{} files published by staging + rename in {}",
            report.written,
            vault.display()
        ),
    );
    Ok(report)
}

/// Stage + validate + publish under the cancel screen; the single milestone is
/// marked by `run_update_with_cancel` only when the work finished.
fn update_stages(
    ui: &dyn Ui,
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: CancelToken,
    slot: &mut Option<Result<UpdateReport, WizardError>>,
) {
    let mut outcome: Option<Result<UpdateReport, WizardError>> = None;
    ui.run_cancellable("Updating (H7)", &cancel, &mut || {
        outcome = Some(update_once(payload, vault, &cancel));
    });
    *slot = outcome;
}

fn update_once(
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UpdateReport, WizardError> {
    let staging = staging::open(vault)?;
    let outcome = stage_and_publish(payload, vault, &staging, cancel);
    let closed = staging::close(&staging);
    let report = outcome?;
    closed?;
    Ok(report)
}

fn stage_and_publish(
    payload: &dyn PayloadSource,
    vault: &Path,
    staging: &Path,
    cancel: &CancelToken,
) -> Result<UpdateReport, WizardError> {
    payload.stage_scopes(staging, &UPDATE_SCOPES, &UPDATE_EXCLUDES, Some(cancel))?;
    staging::validate(staging)?;
    let published = staging::publish(staging, vault, PublishMode::Replace, Some(cancel))?;
    Ok(UpdateReport {
        written: published.written.len(),
    })
}
