//! I1 (split of `install_phases.rs`, S3): union of payload trees + merge
//! `mcp.servers` (with `MODEL_DIR` before I2). Orchestrated by
//! `run_phases_stages`; the five milestone bar is still yours.

use tepochcalli::adapters::ReleasePayload;
use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, redact_url, LocalPayload,
};
use tepochcalli::application::{compensate_phase3, mark_phase_done, merge_mcp_config, run_phase3};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::{emit_log, Ui};

use super::install_phases::{
    finish_step, phase_failed, resume_skip, run_phase_step, PayloadArgs, RunFlags,
};
use super::report::{report_failure, report_usage_failure, Usage};

/// L4-2: http mirror consent gate without TLS. `Ok(true)` = authorized mirror
/// (client goes with `https_only = false`); `Err(code)` = output already
/// reported (use in `--non-interactive` or untrusted rejection).
fn consent_mirror_http(
    ui: &dyn Ui,
    path: &VaultPath,
    _stderr: &mut dyn std::io::Write,
    url: Option<&str>,
    non_interactive: bool,
) -> Result<bool, u8> {
    let mirror = url.filter(|url| mirror_http_non_loopback(url));
    if let Some(base) = mirror {
        if non_interactive {
            emit_log(&format!(
                "install: non-loopback http mirror ({}) requires a non-TLS transport; \
                 in --non-interactive there is no possible confirmation",
                redact_url(base)
            ));
            return Err(report_usage_failure(
                ui,
                &Usage {
                    command: "install",
                    phase: Some(Stage::I1),
                    context: "http mirror without consent",
                    missing: "a TLS transport or accepting the mirror interactively",
                    usage: "re-run without --non-interactive or use --payload/--payload-url https",
                },
                WizardError::UserAborted,
                Some(path.as_path()),
            ));
        }
        // No clear answer (Esc/Ctrl-C): abort — never trust.
        let choice = ui
            .select(
                "Http mirror (no TLS) detected",
                &[
                    "Abort (recommended)",
                    "Trust this mirror for this installation",
                ],
                0,
            )
            .unwrap_or_default();
        if choice != 1 {
            emit_log("install: the non-loopback http mirror was rejected");
            return Err(report_failure(
                ui,
                Some(Stage::I1),
                "install: http mirror rejected by the user",
                WizardError::UserAborted,
                Some(path.as_path()),
            ));
        }
        emit_log(&format!(
            "payload: http mirror authorized by the user: {}",
            redact_url(base)
        ));
    }
    Ok(mirror.is_some())
}

/// I1: join payload trees (user extras survive: `models/`, `db/`, own
/// skills) + merge `mcp.servers` defining `MODEL_DIR` before I2 (merge
/// relocated to I1). Source priority: `--payload` (local tree) →
/// `--payload-url` + sha (override, SHA-gated) → the tree embedded in the
/// wheel (default, no network). Returns whether the http override was
/// authorized (⇒ `https_only = false`) and the files already present (the
/// V-5 announcement is painted by the orchestrator after the milestone, as
/// before).
pub(crate) fn run_i1(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> Result<(bool, Vec<std::path::PathBuf>), u8> {
    // L4-2: the mirror consent gate applies ONLY to the `--payload-url`
    // override and returns whether it was authorized (⇒ `https_only = false`).
    let mirror_http = consent_mirror_http(
        ui,
        path,
        &mut *stderr,
        payload.url.as_deref(),
        flags.non_interactive,
    )?;
    let skip_i1 = flags.resume && resume_skip(stderr, path, Stage::I1, "");
    // Outside the alternative screen: it is named BEFORE I1, so the failure
    // path (corrupted embedded payload, dropped override) also shows it.
    let announced = if skip_i1 {
        None
    } else {
        match (&payload.dir, &payload.url) {
            (None, Some(url)) => Some(format!("asset {} (override)", redact_url(url))),
            (None, None) => embedded_payload_dir()
                .ok()
                .map(|dir| format!("embedded directory: {}", dir.display())),
            _ => None,
        }
    };
    if let Some(what) = &announced {
        emit_log(&format!("payload: {what}"));
    }
    let skipped = if skip_i1 {
        Vec::new()
    } else {
        finish_step(
            run_phase_step(ui, path, Stage::I1, cancel, || {
                // All arms are local except the override with URL: the
                // cancellation token only applies to that download.
                let report = match (&payload.dir, &payload.url, &payload.sha) {
                    (_, Some(url), Some(sha)) => {
                        let release = ReleasePayload::new(url, sha).with_cancel(cancel);
                        run_phase3(&release, path.as_path())
                    }
                    (Some(dir), None, None) => run_phase3(
                        &LocalPayload::new(std::path::Path::new(dir)),
                        path.as_path(),
                    ),
                    (None, None, None) => embedded_payload_dir()
                        .and_then(|dir| run_phase3(&LocalPayload::new(&dir), path.as_path())),
                    // Unreachable: `run_install` rejects half/conflicting overrides.
                    _ => Err(WizardError::Internal),
                };
                // The `mcp.servers` merge lives on I1 (relocated to I1):
                // defines `MODEL_DIR` before the first model write to I2.
                let merged = report.and_then(|report| {
                    merge_mcp_config(path.as_path(), Some(ui)).map(|_| report.skipped)
                });
                // I1 marks within the job, before polling (this is how it was
                // before).
                merged.inspect(|_| mark_phase_done(path.as_path(), Stage::I1))
            }),
            |_| {},
            |err| {
                // L3-2: wiring of the compensator before the panel — an I1
                // that failed halfway leaves the vault as when entering,
                // without intent.
                compensate_phase3(path.as_path());
                phase_failed(ui, path, Stage::I1, err)
            },
        )?
    };
    // V-5 contraction: the announcement is painted by the orchestrator
    // after the milestone.
    Ok((mirror_http, skipped))
}
