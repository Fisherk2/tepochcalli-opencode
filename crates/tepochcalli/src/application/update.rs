//! H7 `update`: stage the 5 payload scopes and publish them by `rename`.
//!
//! Nothing in the vault is touched until the staged tree validates. Runtime
//! artifacts (`venv/`, `db/`, `models/`, `bin/`, `tepochcalli.toml`) never
//! travel in an update, and a cancelled or failed run discards the staging
//! (ADR-022) instead of restoring from a backup copy.
//!
//! Each step is a named sub-milestone on the active bar (`Staging payload`,
//! `Validating staging`, one `Publishing <scope>` per staged scope and
//! `Done`), closed with `✔ label (Ns)` and its real elapsed time.

use std::path::Path;

use crate::domain::{CancelToken, WizardError};
use crate::ports::{run_stage, PayloadSource, Progress, ProgressSpec, Ui};

use super::installer::{AGENTS_MD, GITIGNORE, OPENCODE_DIR, RUNTIME_DIR};
use super::phase8::OPENCODE_JSON;
use super::staging::{self, PublishMode, PublishReport};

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
    // Un sub-hito por paso real: staging, validación, un scope publicado y Done.
    let spec = ProgressSpec {
        title: "Updating (H7)".to_string(),
        steps: 2 + UPDATE_SCOPES.len() + 1,
        eta: None,
    };
    ui.run_stages(&spec, &cancel, &mut |progress| {
        update_stages(ui, payload, vault, cancel.clone(), progress, &mut outcome);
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

/// Stage + validate + publish under the cancel screen; each step advances the
/// bar and closes its own named sub-milestone.
fn update_stages(
    ui: &dyn Ui,
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: CancelToken,
    progress: &Progress,
    slot: &mut Option<Result<UpdateReport, WizardError>>,
) {
    let mut outcome: Option<Result<UpdateReport, WizardError>> = None;
    ui.run_cancellable("Updating (H7)", &cancel, &mut || {
        outcome = Some(update_once(payload, vault, &cancel, progress));
    });
    *slot = outcome;
}

fn update_once(
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<UpdateReport, WizardError> {
    let staging = staging::open(vault)?;
    let outcome = stage_and_publish(payload, vault, &staging, cancel, progress);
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
    progress: &Progress,
) -> Result<UpdateReport, WizardError> {
    run_stage(progress, "Staging payload", || {
        payload.stage_scopes(staging, &UPDATE_SCOPES, &UPDATE_EXCLUDES, Some(cancel))
    })?;
    run_stage(progress, "Validating staging", || {
        staging::validate(staging)
    })?;
    let mut published = PublishReport::default();
    for (scope, is_dir) in staged_scopes(staging) {
        let label = format!("Publishing {scope}{}", if is_dir { "/" } else { "" });
        let report = run_stage(progress, &label, || {
            staging::publish_scope(staging, vault, scope, PublishMode::Replace, Some(cancel))
        })?;
        published.written.extend(report.written);
        published.skipped.extend(report.skipped);
    }
    run_stage(progress, "Done", || Ok(()))?;
    Ok(UpdateReport {
        written: published.written.len(),
    })
}

/// The managed scopes the payload actually staged, in publish order. A scope
/// missing from the staging is skipped instead of claiming a publish.
fn staged_scopes(staging: &Path) -> Vec<(&'static str, bool)> {
    UPDATE_SCOPES
        .iter()
        .copied()
        .filter_map(|scope| {
            // `symlink_metadata` no sigue enlaces: `validate` ya rechazó los
            // symlinks y un staged ausente es simplemente un scope vacío.
            let meta = staging.join(scope).symlink_metadata().ok()?;
            (!meta.file_type().is_symlink()).then(|| (scope, meta.is_dir()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::ports::{milestone_line, set_live_output, LiveOutput, MergeReport};

    /// Salida viva de test: guarda cada sub-hito ya formateado.
    #[derive(Default)]
    struct Collector {
        milestones: Mutex<Vec<String>>,
    }

    impl LiveOutput for Collector {
        fn log(&self, _line: &str) {}
        fn progress(&self, _line: &str) {}
        fn stage(&self, _label: Option<&str>) {}
        fn milestone(&self, label: &str, elapsed: Duration) {
            self.milestones
                .lock()
                .expect("sub-hitos")
                .push(milestone_line(label, elapsed));
        }
    }

    /// Payload de test: los 5 scopes, dos como directorios y tres como fichero.
    struct FakePayload;

    impl PayloadSource for FakePayload {
        fn materialize_report(&self, _dest: &Path) -> Result<MergeReport, WizardError> {
            Err(WizardError::Internal)
        }

        fn stage_scopes(
            &self,
            dest: &Path,
            scopes: &[&str],
            _excludes: &[&str],
            _cancel: Option<&CancelToken>,
        ) -> Result<(), WizardError> {
            for scope in scopes {
                let staged = dest.join(scope);
                let write = |path: &Path| {
                    std::fs::write(path, b"x").map_err(|_| WizardError::PermissionDenied)
                };
                if *scope == ".opencode" || *scope == ".tepochcalli" {
                    std::fs::create_dir_all(staged.join("sub"))
                        .map_err(|_| WizardError::PermissionDenied)?;
                    write(&staged.join("sub/file.md"))?;
                } else {
                    write(&staged)?;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn cada_sub_hito_de_update_se_cierra_una_vez_con_tiempo() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("vault");
        };
        let sink = Arc::new(Collector::default());
        set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));
        let staging = staging::open(vault.path()).expect("staging");
        let progress = Progress::new(2 + UPDATE_SCOPES.len() + 1);
        let cancel = CancelToken::new();

        let report = stage_and_publish(&FakePayload, vault.path(), &staging, &cancel, &progress)
            .expect("stage + publish");
        set_live_output(None);

        assert!(report.written > 0, "el payload falso escribe");
        let milestones = sink.milestones.lock().expect("sub-hitos");
        let labels: Vec<&str> = milestones
            .iter()
            .map(|line| line.split(" (").next().unwrap_or_default())
            .collect();
        assert_eq!(
            labels,
            [
                "✔ Staging payload",
                "✔ Validating staging",
                "✔ Publishing .opencode/",
                "✔ Publishing .tepochcalli/",
                "✔ Publishing .gitignore",
                "✔ Publishing opencode.json",
                "✔ Publishing AGENTS.md",
                "✔ Done",
            ],
            "cada sub-hito una sola vez y en orden"
        );
        assert!(
            milestones.iter().all(|line| line.ends_with("s)")),
            "todos llevan su tiempo: {milestones:?}"
        );
        assert_eq!(
            progress.done(),
            2 + UPDATE_SCOPES.len() + 1,
            "la barra cierra llena"
        );
    }
}
