//! Update in stages U1–U5 (ADR-024 §4.1, ADR-023 §4.1): backup of the 2
//! configs, managed refresh, copy of the 3 managed entries, port V-19 +
//! venv and dependencies.
//!
//! U1 copies `.tepochcalli/tepochcalli.toml` + `opencode.json` to
//! `.tepochcalli-backup-<UTC>/` (exactly those 2 files, mode 600: the TOML
//! carries the `api_key`). U2 merges `opencode.json` with I1 seam
//! (`merge_mcp_config`, just `mcp.servers.tepochcalli-rag`) and migrates the
//! current TOML in a bounded way (ADR-031: dead key rename + commented
//! `[extraction]` block; values and `api_key` intact); U3 excludes it
//! (`UPDATE_EXCLUDES`) so as not to step on it with the payload, and the
//! `.example` travels in U3. U3 publishes by staging + `rename` only
//! `.tepochcalli/` and `.opencode/` (the `opencode.json` was already merged
//! in U2; its payload `permissions` are propagated from the staged file
//! wholesale, S5b) and adds the 2 lines P5 to the `.gitignore` only if
//! they are missing. U4 opens door V-19 and repairs the venv; U5 sync deps if the
//! `uv.lock` changed and check the installation; after a successful U5 a
//! best-effort `compileall` pre-warm (S4c) runs outside the rollback.
//! `MODEL_DIR` and `AGENTS.md`
//! are untouchable. In case of failure or cancellation, the rollback
//! restores the 2 configs byte-by-byte from the backup and purges the
//! staging (old backups are never purged: two Updates ⇒ two directories).
//!
//! Each stage is a sub-milestone named in the active bar.
//!
//! Threshold 501-700 justified (CODE_STYLE): the Update orchestration
//! (U1-U5, backup and rollback) and its S5b/S4c seams (staged permissions,
//! bytecode pre-warm) are one cohesive flow; splitting them would scatter
//! the guard/rollback boundary.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Stage, WizardError};
use crate::ports::{
    emit_log, run_stage, CommandRunner, HostProbe, HttpClient, PayloadSource, Progress,
    ProgressSpec, Ui,
};

use super::installed_extra::{
    derived_from_venv, effective_extra, extra_for_sync, params_for_extra, read_marker, record_sync,
};
use super::installer::{venv_python, GITIGNORE, OPENCODE_DIR, RUNTIME_DIR, VENV_DIR_NAME};
use super::phase8::{
    merge_mcp_config, propagate_payload_permissions, verify_installation, OPENCODE_JSON,
    PERMISSIONS_KEY,
};
use super::staging::{self, PublishMode, PublishReport};
use super::update_backup::{backup_configs, rollback_update};

/// The managed scope of the Update (ADR-024 §4.1): the only thing that the
/// Update can touch. `opencode.json` is merged by U2 (merge by key); U3 only
/// publishes the two directories. Neither `AGENTS.md` nor `MODEL_DIR` appear
/// here.
pub const UPDATE_SCOPES: [&str; 3] = [OPENCODE_DIR, RUNTIME_DIR, OPENCODE_JSON];

/// What U3 publishes by staging + `rename` (subset of [`UPDATE_SCOPES`]: the
/// `opencode.json` was already merged into U2 and is never touched by the
/// raw payload bytes).
const PUBLISH_SCOPES: [&str; 2] = [OPENCODE_DIR, RUNTIME_DIR];

/// Regenerable artifacts that U3 never publishes: the venv, index,
/// models (untouchable `MODEL_DIR`, D-015), and the user's current TOML.
pub const UPDATE_EXCLUDES: [&str; 5] = [
    ".tepochcalli/venv",
    ".tepochcalli/db",
    ".tepochcalli/models",
    ".tepochcalli/bin",
    ".tepochcalli/tepochcalli.toml",
];

/// U1 backup prefix at the root of the vault (the only code path that can
/// name `tepochcalli-backup`, ADR-024 §4.3).
pub const UPDATE_BACKUP_PREFIX: &str = ".tepochcalli-backup-";

/// The payload's `uv.lock` versus the vault's `uv.lock` decides whether
/// U5 synchronizes.
const UV_LOCK_REL: &str = ".tepochcalli/uv.lock";

/// Subdirs of the runtime the S4c pre-warm compiles (payload sources only;
/// `db`/`models`/`venv`/`bin` are never touched).
const PREWARM_SUBDIRS: [&str; 2] = ["mcp", "flow"];
/// Hard bound of the pre-warm child (compileall over the payload sources:
/// seconds of work, killed past this — the failure is ignored anyway).
const PREWARM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// U3 pre-release capture for V‑19/U5 delta (beta.22, Fix 1): the live lock
/// and the extra effective BEFORE the staging steps into the runtime.
struct PrePublish {
    old_lock_text: Option<String>,
    old_extra: Option<&'static str>,
}

/// What U4 decides and U5 charges (beta.22): the delta rules over the
/// byte-diff.
struct U4Outcome {
    target: &'static str,
    force_sync: bool,
    delta_empty: bool,
    venv_ok: bool,
}

/// P5 lines that U3 adds to the vault's `.gitignore` only if they
/// are missing.
const GITIGNORE_MANAGED: [&str; 2] = [".tepochcalli-staging*/", ".tepochcalli-backup-*/"];

/// What the Update needs from the outside: runners with cancellation (the
/// CLI wraps them) and if it can ask (gate V-19).
pub struct UpdateDeps<'a> {
    /// `uv` / venv (`run_venv_setup`, `run_deps_sync`, `run_phase4`).
    pub proc: &'a dyn CommandRunner,
    /// Bootstrap of `uv` when missing (U4-repair only).
    pub http: &'a dyn HttpClient,
    /// Host Probe: Your DC choose sync wheel cu126/cu130 (ADR-027).
    pub host: &'a dyn HostProbe,
    /// V-19 without TTY is accepted implicitly with notice, never with
    /// a question.
    pub non_interactive: bool,
}

/// What the Update established (base of panel V-17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReport {
    /// Files published by staging + `rename`; `0` on a re-run without changes.
    pub written: usize,
    /// U1 backup directory (`None` when there were no configs to save).
    pub backup: Option<PathBuf>,
}

/// H7: U1→U5 with rollback to configs on any failure or cancellation.
pub fn run_update(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
) -> Result<UpdateReport, WizardError> {
    run_update_with_cancel(payload, ui, vault, deps, &CancelToken::new())
}

/// Same as [`run_update`], with composition root token (SIGINT): Staging
/// and publishing polls by input.
pub fn run_update_with_cancel(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
    cancel: &CancelToken,
) -> Result<UpdateReport, WizardError> {
    // Without previous panel: the `run_stages` operation screen is the
    // first screen (the previous panel was deleted by its clear upon
    // entering).
    let cancel = cancel.clone();
    let mut outcome: Option<Result<UpdateReport, WizardError>> = None;
    // One sub-milestone per current step: U1, U2, staging, validation, one
    // publish per entry, U4, U5 and Done.
    let spec = ProgressSpec {
        title: "Updating (H7)".to_string(),
        steps: 2 + 2 + PUBLISH_SCOPES.len() + 2 + 1,
        eta: None,
        stage: Some("U"),
        header: Some(super::installed::operation_header(
            vault,
            "🟢 Update 🟢",
            "The following files/directories will be replaced and updated:",
            &UPDATE_SCOPES,
        )),
        banner: "Updating",
    };
    let (ui_ref, vault_ref, deps_ref) = (ui, vault, deps);
    ui.run_stages(&spec, &cancel, &mut |progress| {
        ui.run_cancellable("Updating (H7)", &cancel, &mut || {
            outcome = Some(update_once(
                payload, ui_ref, vault_ref, &cancel, deps_ref, progress,
            ));
        });
    });
    let report = match outcome {
        Some(result) => result?,
        None => return Err(WizardError::Internal),
    };
    // F8: no internal “Update complete” panel — the visible closure is the
    // stdout line of the subcommand (with the backup path) and V-17 in the
    // menu.
    Ok(report)
}

/// U1 and if all else fails or cancels, rollback to the 2 configs. Any
/// remaining staging is purged by the rollback itself.
fn update_once(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
    deps: &UpdateDeps,
    progress: &Progress,
) -> Result<UpdateReport, WizardError> {
    let backup = run_stage(progress, Stage::U1.ui_label(), || backup_configs(vault))?;
    match update_guarded(payload, ui, vault, cancel, deps, progress) {
        Ok(written) => {
            // S4c: after U5 succeeded and OUTSIDE `update_guarded` — a
            // pre-warm failure can never reach `rollback_update` below.
            // A no-op Update published nothing (`written == 0`): no new
            // source to warm, so `compileall` is never spawned.
            if written > 0 {
                prewarm_bytecode(vault, deps.proc);
            }
            Ok(UpdateReport {
                written,
                backup: backup.map(|saved| saved.dir),
            })
        }
        Err(err) => {
            rollback_update(vault, backup.as_ref());
            if err == WizardError::UserAborted {
                // Destination V-19 (No/Esc) and cancellation: the V-18
                // screen with the restored is painted after
                // compensating, before propagating (corrector
                // 2026-12-10, item 8).
                let restored: Vec<String> = if backup.is_some() {
                    vec![
                        ".tepochcalli/tepochcalli.toml".to_string(),
                        "opencode.json".to_string(),
                    ]
                } else {
                    Vec::new()
                };
                let installed = super::installed::installed_version(vault);
                let absolute = std::path::absolute(vault)
                    .unwrap_or_else(|_| vault.to_path_buf())
                    .to_string_lossy()
                    .into_owned();
                let text = crate::ports::rollback_screen(
                    super::installed::wizard_version(),
                    installed.as_deref(),
                    &super::installed::embedder_header(vault),
                    &absolute,
                    &restored,
                )
                .render();
                crate::ports::clear_screen();
                ui.screen_panel(&text);
            }
            Err(err)
        }
    }
}

fn update_guarded(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
    deps: &UpdateDeps,
    progress: &Progress,
) -> Result<usize, WizardError> {
    run_stage(progress, Stage::U2.ui_label(), || {
        refresh_managed_config(ui, vault)
    })?;
    let (written, pre) = run_u3(payload, vault, cancel, progress)?;
    let outcome = run_u4(ui, vault, deps, progress, &pre)?;
    run_u5(vault, deps, progress, &outcome)?;
    run_stage(progress, "Done", || Ok(()))?;
    Ok(written)
}

/// Extra of the U4/U5 sync and flip to be announced: with no local device
/// (API/none) the effective value is kept without probing; with a local
/// device it is re-probed only if the marker is missing or does not match the
/// `torch` of the venv (ordinary Update reuses the marker). `flip =
/// (effective, desired)` when both differ.
fn resolve_extra(
    vault: &Path,
    deps: &UpdateDeps,
) -> (&'static str, Option<(&'static str, &'static str)>) {
    let device = super::read_completed_report(vault)
        .filter(|report| report.provider == crate::domain::Provider::Local.as_str())
        .and_then(|report| report.device);
    let Some(device) = device else {
        return (effective_extra(vault).unwrap_or("cpu"), None);
    };
    let marker = read_marker(vault);
    let derived = derived_from_venv(vault);
    if let (Some(marker), Some(derived)) = (marker, derived) {
        if marker == derived {
            return (marker, None);
        }
    }
    let facts = deps.host.snapshot();
    let desired = extra_for_sync(
        Some(&device),
        facts.primary_vendor(),
        facts.compute_capability(),
    );
    let effective = derived.or(marker);
    let flip = effective
        .filter(|eff| *eff != desired)
        .map(|eff| (eff, desired));
    (desired, flip)
}

/// Sub-milestone with start/end INFO and `elapsed_ms` marks in the trail
/// (D-018).
fn timed_stage<T>(
    progress: &Progress,
    stage: &str,
    label: &str,
    work: impl FnOnce() -> Result<T, WizardError>,
) -> Result<T, WizardError> {
    emit_log(&format!("{stage} start"));
    let started = Instant::now();
    let outcome = run_stage(progress, label, work);
    let status = if outcome.is_ok() { "done" } else { "failed" };
    emit_log(&format!(
        "{stage} {status} elapsed_ms={}",
        started.elapsed().as_millis()
    ));
    outcome
}

/// U2 (ADR-024 + ADR-031): merge of `opencode.json` with I1 stitching (only
/// `mcp.servers.tepochcalli-rag`; the rest of the user file is preserved
/// byte-to-value — the payload `permissions` propagation is U3's, S5b) and
/// bounded migration of the current TOML
/// (`config_migration::migrate_live_config`: rename `api_key_env` →
/// `env_name_api_key` and `[extraction]` block commented out if missing;
/// values and `api_key` intact, write 0600 atomic only if changed). U1
/// already backed up both configs: a write error here results in rollback
/// to U1 bytes, and an unrecognizable TOML is left intact with a warning
/// (Update continues).
fn refresh_managed_config(ui: &dyn Ui, vault: &Path) -> Result<(), WizardError> {
    merge_mcp_config(vault, Some(ui))?;
    super::config_migration::migrate_live_config(vault).map(|_| ())
}

/// S5b: the `permissions` of the STAGED payload `opencode.json`. U3 stages
/// the payload before publishing, so this file is the payload of THIS run
/// whatever its source (embedded, `--payload` or `--payload-url`) — no
/// second download or path knowledge is needed. `None` when the staged
/// file is missing, unparseable or carries no `permissions` key: the raw
/// payload file was never consumed as JSON before S5b, so a payload
/// without the key leaves the vault untouched instead of inventing a new
/// failure mode for it — the skip is logged once (never silent).
fn staged_payload_permissions(staging: &Path) -> Option<serde_json::Value> {
    let permissions = std::fs::read(staging.join(OPENCODE_JSON))
        .ok()
        .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok())
        .and_then(|doc| doc.get(PERMISSIONS_KEY).cloned());
    if permissions.is_none() {
        emit_log(
            "U3 permissions propagation skipped: staged opencode.json missing or without permissions",
        );
    }
    permissions
}

/// S5b seam: propagate the staged payload's `permissions` into the vault
/// file (payload wins wholesale; see
/// [`propagate_payload_permissions`]). No payload key ⇒ no-op.
fn refresh_permissions_from_staged(staging: &Path, vault: &Path) -> Result<(), WizardError> {
    match staged_payload_permissions(staging) {
        Some(permissions) => propagate_payload_permissions(vault, &permissions).map(|_| ()),
        None => Ok(()),
    }
}

/// U3: staging + validation + publication by `rename` of the 2 entries,
/// plus lines P5 of `.gitignore`. Returns what was published and the
/// pre-publishing capture of the live lock/extra (U4/U5 decide with the
/// delta).
fn run_u3(
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(usize, PrePublish), WizardError> {
    let staging = staging::open(vault)?;
    let outcome = stage_publish_and_tidy(payload, vault, &staging, cancel, progress);
    let _ = staging::close(&staging);
    outcome
}

fn stage_publish_and_tidy(
    payload: &dyn PayloadSource,
    vault: &Path,
    staging: &Path,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(usize, PrePublish), WizardError> {
    run_stage(progress, "Staging payload", || {
        payload.stage_scopes(staging, &UPDATE_SCOPES, &UPDATE_EXCLUDES, Some(cancel))
    })?;
    run_stage(progress, "Validating staging", || {
        staging::validate(staging)?;
        // S5b: propagate the staged payload's `permissions` (payload wins)
        // into the vault file U2 already merged by key. Kept inside this
        // pinned stage label (`e2e_progress_h7_h8` pins the visible stage
        // sequence) and inside the U1 rollback region: a failure here
        // reaches `rollback_update`, which restores both configs
        // byte-for-byte.
        refresh_permissions_from_staged(staging, vault)
    })?;
    // Live and extra effective lock, BEFORE publishing: after the
    // `rename` the vault lock is already the new one and the V‑19/U5
    // delta needs it.
    let pre = PrePublish {
        old_lock_text: std::fs::read_to_string(vault.join(UV_LOCK_REL)).ok(),
        old_extra: effective_extra(vault),
    };
    let mut published = PublishReport::default();
    for (scope, is_dir) in staged_scopes(staging) {
        let label = format!("Publishing {scope}{}", if is_dir { "/" } else { "" });
        let report = run_stage(progress, &label, || {
            staging::publish_scope(staging, vault, scope, PublishMode::Replace, Some(cancel))
        })?;
        published.written.extend(report.written);
        published.skipped.extend(report.skipped);
    }
    run_stage(progress, "Tidying .gitignore", || ensure_gitignore(vault))?;
    Ok((published.written.len(), pre))
}

/// U3 only publishes the 2 directory/file entries; The `opencode.json` has
/// already been merged into U2 and is never touched with the raw payload.
fn staged_scopes(staging: &Path) -> Vec<(&'static str, bool)> {
    PUBLISH_SCOPES
        .iter()
        .copied()
        .filter_map(|scope| {
            // `symlink_metadata` does not follow links: `validate` already
            // rejected symlinks and a missing staged is simply an empty
            // scope.
            let meta = staging.join(scope).symlink_metadata().ok()?;
            (!meta.file_type().is_symlink()).then(|| (scope, meta.is_dir()))
        })
        .collect()
}

/// Single exception Q5: the 2 staging/backup lines in the vault's
/// `.gitignore`, only if they are missing (old vaults do not accumulate
/// garbage in git).
pub(crate) fn ensure_gitignore(vault: &Path) -> Result<(), WizardError> {
    let path = vault.join(GITIGNORE);
    let body = match std::fs::read_to_string(&path) {
        Ok(body) => body,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err(WizardError::PermissionDenied),
    };
    let mut missing: Vec<&str> = GITIGNORE_MANAGED
        .iter()
        .copied()
        .filter(|line| !body.lines().any(|owned| owned.trim() == *line))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut out = body;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    missing.sort();
    for line in missing {
        out.push_str(line);
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|_| WizardError::PermissionDenied)
}

/// U4: V-19 door and venv repair. With `--non-interactive` the gate is
/// implicitly accepted with warning (P3); with “No” or Esc ⇒ 41. A healthy
/// venv is left intact (the door already covers the consent to re-install).
/// The total no-op (beta.22, Fix 1) requires EVERYTHING: empty delta
/// (decided by the flagged gate here), explicit `old_extra` == destination,
/// the `torch` of the venv in the destination, I4+I5 done, green
/// `verify_installation` in pure FS (no subprocess or import-check) and no
/// venv recreated in this run (with I4 done there is no recreation). If in
/// doubt, conservative sync.
fn run_u4(
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
    progress: &Progress,
    pre: &PrePublish,
) -> Result<U4Outcome, WizardError> {
    timed_stage(progress, "U4", Stage::U4.ui_label(), || {
        // The V‑19 delta comes out of the `uv.lock` already published by U3
        // versus the pre-publish capture, filtered by the U5 sync extra.
        let (target, flip) = resolve_extra(vault, deps);
        if let Some((effective, desired)) = flip {
            emit_log(&format!(
                "U4 dependency extra change: {effective} -> {desired}: venv reinstalled"
            ));
        }
        let params = params_for_extra(target).ok_or(WizardError::Internal)?;
        let view = super::home_view(vault);
        let i4_done = super::is_phase_done(vault, Stage::I4);
        let venv_recreated = !i4_done;
        let cheap_ok = pre.old_extra == Some(target)
            && derived_from_venv(vault) == Some(target)
            && i4_done
            && super::is_phase_done(vault, Stage::I5);
        let venv_ok = cheap_ok && verify_installation(vault).is_ok();
        let delta = super::installer_venv::v19_gate(
            ui,
            deps.non_interactive,
            "update",
            "U4",
            vault,
            params.0,
            params.1,
            params.2,
            flip,
            &view,
            pre.old_lock_text.as_deref(),
            pre.old_extra,
            venv_ok && !venv_recreated,
        )?;
        let force_sync = flip.is_some();
        let delta_empty = delta.as_ref().is_some_and(Vec::is_empty);
        if delta_empty && venv_ok && !venv_recreated {
            emit_log("U4 dependencies unchanged: sync skipped");
        }
        if i4_done {
            // F7: informational notice as log line, without titled screen.
            emit_log("The venv is already present (U4): nothing to repair.");
            return Ok(U4Outcome {
                target,
                force_sync,
                delta_empty,
                venv_ok,
            });
        }
        if !super::installer_venv::uv_binary_path(vault).is_file() {
            super::installer_venv::run_phase4(deps.http, deps.proc, vault)?;
        }
        super::installer_venv::run_venv_setup(deps.proc, vault)?;
        Ok(U4Outcome {
            target,
            force_sync,
            delta_empty,
            venv_ok: false,
        })
    })
}

/// U5: synchronizes deps when there is delta, flip, I5 not done or venv does
/// not verify (beta.22: replaces the byte-diff of the lock), and verifies the
/// installation. The `test-embed` gate is not repeated: neither the model nor
/// the TOML values change in an Update (U2 only renames the dead key and
/// appends the commented block, ADR-031), so its verdict still stands.
fn run_u5(
    vault: &Path,
    deps: &UpdateDeps,
    progress: &Progress,
    outcome: &U4Outcome,
) -> Result<(), WizardError> {
    timed_stage(progress, "U5", Stage::U5.ui_label(), || {
        if outcome.delta_empty
            && !outcome.force_sync
            && super::is_phase_done(vault, Stage::I5)
            && outcome.venv_ok
        {
            return Ok(());
        }
        // ADR-026/027/028: U5 reuses the extra already resolved in U4
        // instead of re-derivating it from the TOML/probe (same variant
        // announced by V-19).
        let (device, vendor, cc) = params_for_extra(outcome.target).ok_or(WizardError::Internal)?;
        super::installer_venv::run_deps_sync(deps.proc, vault, device, vendor, cc)?;
        verify_installation(vault)?;
        record_sync(vault, outcome.target);
        Ok(())
    })
}

/// S4c (plan §S4c): best-effort bytecode pre-warm after U5 published the
/// payload, so the first MCP spawn does not pay cold `.pyc` for the changed
/// sources. Runs `python -P -m compileall -q` over `.tepochcalli/{mcp,flow}`
/// with the vault venv interpreter (resolved exactly like the U5
/// import-check): `-P` precedes `-m` (53a1f9a ordering — after `-m` it is
/// inert). `compileall` only compiles to `__pycache__` (the location the
/// Python 3 importer actually loads); it executes no payload code, so
/// `torch`/`cocoindex` are never imported. Spawn failure, timeout and
/// non-zero exit are logged and ignored, and the caller runs this outside
/// the rollback compensation: the update never fails because of it. No
/// cancel token is wired — the child is bounded by [`PREWARM_TIMEOUT`].
/// Trail lines go through `emit_log`, quiet under the default
/// `tepochcalli=warn` filter on stable `0.1.0` (house-wide, not pre-warm
/// specific).
fn prewarm_bytecode(vault: &Path, proc: &dyn CommandRunner) {
    let dirs: Vec<PathBuf> = PREWARM_SUBDIRS
        .iter()
        .map(|sub| vault.join(RUNTIME_DIR).join(sub))
        .filter(|dir| dir.is_dir())
        .collect();
    if dirs.is_empty() {
        return;
    }
    let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
    if !python.is_file() {
        emit_log("U5 bytecode pre-warm skipped: venv python missing");
        return;
    }
    let Some(program) = python.to_str() else {
        emit_log("U5 bytecode pre-warm skipped: venv python path is not UTF-8");
        return;
    };
    const FLAGS: [&str; 4] = ["-P", "-m", "compileall", "-q"];
    let mut args: Vec<&str> = FLAGS.to_vec();
    for dir in &dirs {
        let Some(path) = dir.to_str() else {
            emit_log("U5 bytecode pre-warm skipped: subdir path is not UTF-8");
            continue;
        };
        args.push(path);
    }
    if args.len() == FLAGS.len() {
        return;
    }
    match proc.run_with_timeout(program, &args, vault, &[], PREWARM_TIMEOUT) {
        Ok(out) if out.status == 0 => emit_log("U5 bytecode pre-warm done"),
        Ok(out) => emit_log(&format!(
            "U5 bytecode pre-warm failed (ignored): compileall exit {}",
            out.status
        )),
        Err(err) => emit_log(&format!("U5 bytecode pre-warm failed (ignored): {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// gap14: the missing-venv-python skip is a defensive guard (a successful
    /// Update always verified the interpreter in U5), so it is covered
    /// directly here instead of through `run_update`.
    #[test]
    fn prewarm_skips_without_venv_python_and_never_spawns() {
        struct RecordProc(Mutex<Vec<String>>);
        impl CommandRunner for RecordProc {
            fn run(
                &self,
                program: &str,
                args: &[&str],
                _cwd: &Path,
                _env: &[(&str, &str)],
            ) -> Result<crate::ports::CommandOutput, WizardError> {
                self.0
                    .lock()
                    .expect("calls")
                    .push(format!("{program} {}", args.join(" ")));
                Err(WizardError::Internal)
            }
        }
        struct Capture(Mutex<Vec<String>>);
        impl crate::ports::LiveOutput for Capture {
            fn log(&self, line: &str) {
                self.0.lock().expect("log").push(line.to_string());
            }
            fn progress(&self, _line: &str) {}
            fn stage(&self, _label: Option<&str>) {}
            fn milestone(&self, _label: &str, _elapsed: std::time::Duration) {}
        }

        let vault = tempfile::tempdir().expect("vault");
        std::fs::create_dir_all(vault.path().join(".tepochcalli/mcp")).expect("mcp dir");
        let capture = Arc::new(Capture(Mutex::new(Vec::new())));
        crate::ports::set_live_output(Some(capture.clone()));
        let proc = RecordProc(Mutex::new(Vec::new()));
        prewarm_bytecode(vault.path(), &proc);
        crate::ports::set_live_output(None);

        assert!(
            proc.0.lock().expect("calls").is_empty(),
            "no spawn without the venv interpreter"
        );
        let log = capture.0.lock().expect("log").join("\n");
        assert!(
            log.contains("U5 bytecode pre-warm skipped: venv python missing"),
            "the skip is logged:\n{log}"
        );
    }
}
