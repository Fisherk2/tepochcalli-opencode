//! I2/I3 (split of `install_phases.rs`, S3): download snapshot with HF CLI
//! (S2) + write `tepochcalli.toml`. Orchestrated by `run_phases_stages`; the
//! pin resolved at I2 travels to I3 with the plan.

use std::path::Path;

use tepochcalli::adapters::path_dirs;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::model_dir;
use tepochcalli::application::model_download::{
    dry_run_total_bytes, resolve_head_sha, resolve_uvx, run_download, snapshot_dir,
    snapshot_is_materialized, snapshot_prefix, DownloadSpec,
};
use tepochcalli::application::{
    mark_phase_done, take_install_plan, write_install_config, InstallPlan, Phase6Report,
};
use tepochcalli::domain::{
    error::stash_phase_detail, is_sha40_revision, CancelToken, Stage, VaultPath, WizardError,
};
use tepochcalli::ports::{emit_log, Ui};

use super::cancel_aware::CancelAwareProc;
use super::install_phases::{resume_skip, stage_failed, RunFlags};

/// Download job already resolved for I2 - the pin that travels to
/// I3.
struct ModelWork {
    revision: String,
}

/// I2 with mailbox plan: Resolves the pin and downloads the snapshot with
/// the HF CLI (S2), or reuses it if it is already materialized. `Ok(None)`
/// = no download stage (path 5 or external API).
fn resolve_and_download(
    proc: &dyn tepochcalli::ports::CommandRunner,
    vault: &VaultPath,
    plan: &InstallPlan,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    offline: bool,
) -> Result<Option<ModelWork>, WizardError> {
    let (model, preset_revision) = match plan {
        InstallPlan::Later | InstallPlan::External { .. } => return Ok(None),
        InstallPlan::Local {
            model, revision, ..
        } => (model.clone(), revision.clone()),
    };
    let models_base = model_dir::resolve(vault.as_path())?;
    // Explicit pin wins; without it, the SHA of the HEAD via the CLI (S2).
    // shortcut: `gated` repos need a token, but the runner does `env_clear`
    // and none is passed here: pin resolution doesn't ask (re-enter with
    // `--revision` if the API doesn't respond).
    let revision = match preset_revision {
        Some(sha) => sha,
        None => match resolve_head_sha(proc, &model, None, Some(cancel)) {
            Ok(sha) => sha,
            // Without a network and with the snapshot already
            // materialized, the pin comes from the directory name (same
            // `<slug>@<sha>` as flow).
            Err(err) if offline => reuse_materialized_revision(&models_base, &model).ok_or(err)?,
            Err(err) => return Err(err),
        },
    };
    let dest = snapshot_dir(&models_base, &model, &revision);
    if snapshot_is_materialized(&dest) {
        let _ = stderr;
        emit_log(&format!(
            "I2 model {model} already downloaded, reusing {}",
            dest.display()
        ));
        log_milestone(&format!("I2 model {model} already downloaded"));
        return Ok(Some(ModelWork { revision }));
    }
    // The total comes out of the dry-run; without network the bar shows
    // status without `%` (never a made up percentage, R-offline-1).
    match dry_run_total_bytes(proc, &model, &revision, &dest, None, Some(cancel)) {
        Ok(Some(total)) => {
            emit_log(&format!("model: downloading {model} ({total} bytes)"));
        }
        Ok(None) => {
            emit_log(&format!("model: downloading {model} (size unknown)"));
        }
        Err(err) => return Err(err),
    }
    let uvx = resolve_uvx(&path_dirs()).ok_or_else(|| {
        stash_phase_detail(
            "uvx not found".to_string(),
            "the `uvx` host prerequisite is missing from PATH (channel `uvx tepochcalli`)",
        );
        WizardError::PhaseFailed
    })?;
    run_download(
        proc,
        &DownloadSpec {
            uvx: &uvx,
            models_base: &models_base,
            model_id: &model,
            revision: &revision,
            token: None,
        },
        cancel,
    )?;
    emit_log(&format!(
        "model: downloaded {} @ {}",
        model,
        &revision[..8.min(revision.len())]
    ));
    let _ = stderr;
    log_milestone(&format!("I2 model {model} downloaded"));
    Ok(Some(ModelWork { revision }))
}

/// Offline reuse: the materialized snapshot of the same slug already sets
/// the pin (`<slug>@<sha>`, the SAME flow formula, D59).
fn reuse_materialized_revision(models_base: &Path, model: &str) -> Option<String> {
    let prefix = snapshot_prefix(model);
    let mut best: Option<String> = None;
    let entries = std::fs::read_dir(models_base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(sha) = name.strip_prefix(&prefix) else {
            continue;
        };
        if !is_sha40_revision(sha) {
            continue;
        }
        if !snapshot_is_materialized(&entry.path()) {
            continue;
        }
        // Deterministic before several snapshots: the largest (lexicographic
        // order).
        if best.as_deref().is_none_or(|current| sha > current) {
            best = Some(sha.to_string());
        }
    }
    best
}

/// Report from I3 to I5: what the config already says (summarize) or what
/// the plan decided (fresh run).
fn carried_report(plan: &InstallPlan) -> Phase6Report {
    match plan {
        InstallPlan::Local {
            model,
            revision,
            device,
            vendor,
        } => {
            let mut report =
                Phase6Report::pending_local(model.clone(), revision.clone(), Some(device.clone()));
            report.vendor = *vendor;
            report
        }
        InstallPlan::External {
            model,
            api_base,
            last_probe,
            ..
        } => Phase6Report {
            provider: "litellm".to_string(),
            model: Some(model.clone()),
            revision: None,
            device: None,
            vendor: None,
            dims: None,
            rss_peak_bytes: None,
            api_base: api_base.clone(),
            last_probe: *last_probe,
        },
        InstallPlan::Later => Phase6Report::configure_later(),
    }
}

/// I2: Download model with HF CLI (S2) or skip (`--skip-model` / "configure
/// later" / External API: no local weights). Returns the plan with the pin
/// resolved (`None` = stage skipped by `--resume`).
pub(crate) fn run_i2(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
) -> Result<Option<InstallPlan>, u8> {
    let skip_i2 = flags.resume && resume_skip(stderr, path, Stage::I2, "");
    let mut plan: Option<InstallPlan> = None;
    if !skip_i2 {
        let mut selected = if flags.skip_model {
            Some(InstallPlan::Later)
        } else {
            take_install_plan()
        };
        let Some(ref inner) = selected else {
            // Without mailbox there is no model decided: use, never silent
            // degradation (equivalent to the headless `input` that failed
            // before).
            return Err(stage_failed(
                ui,
                path,
                Stage::I2,
                flags,
                WizardError::UserAborted,
            ));
        };
        match resolve_and_download(aware, path, inner, stderr, cancel, flags.offline) {
            Ok(work) => {
                // The resolved pin (HEAD) travels to I3 with the
                // plan.
                if let (Some(work), Some(InstallPlan::Local { revision, .. })) =
                    (work, selected.as_mut())
                {
                    *revision = Some(work.revision);
                }
                plan = selected;
                mark_phase_done(path.as_path(), Stage::I2);
            }
            Err(WizardError::UserAborted) => {
                return Err(stage_failed(
                    ui,
                    path,
                    Stage::I2,
                    flags,
                    WizardError::UserAborted,
                ));
            }
            Err(err) => {
                return Err(stage_failed(ui, path, Stage::I2, flags, err));
            }
        }
    }
    Ok(plan)
}

/// I3: write ONLY `tepochcalli.toml` (model + `device`). Returns the
/// report that I5 will consume (`None` = stage skipped by `--resume`).
pub(crate) fn run_i3(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    plan: Option<InstallPlan>,
) -> Result<Option<Phase6Report>, u8> {
    let skip_i3 = flags.resume && resume_skip(stderr, path, Stage::I3, "");
    let mut carried: Option<Phase6Report> = None;
    if !skip_i3 {
        // I2 skipped (resume with snapshot) and empty mailbox: the plan
        // exits the re-questioned preamble; without it there is no config
        // to write.
        let Some(selected) = plan.or_else(take_install_plan) else {
            return Err(stage_failed(
                ui,
                path,
                Stage::I3,
                flags,
                WizardError::UserAborted,
            ));
        };
        // With `--skip-model` the embedder branch is skipped: config
        // `none`.
        let selected = if flags.skip_model {
            InstallPlan::Later
        } else {
            selected
        };
        if let Err(err) = write_install_config(path.as_path(), &selected) {
            return Err(stage_failed(ui, path, Stage::I3, flags, err));
        }
        mark_phase_done(path.as_path(), Stage::I3);
        carried = Some(carried_report(&selected));
    }
    Ok(carried)
}
