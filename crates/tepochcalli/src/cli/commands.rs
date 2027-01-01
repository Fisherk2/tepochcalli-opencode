//! `config embedder` (T16), `remove` (T17/H8) and `update` (H7): the
//! non-install commands, flag parsing and typed exits.
//!
//! Threshold 501-700 justified (CODE_STYLE): single issue — CLI border of
//! no-install commands (flags, vault resolution, and typed exits); Separating
//! each command would duplicate the flag parser and its guards.

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, path_dirs, HeadlessUi, LocalPayload, ReleasePayload, StdCommandRunner,
    SysHostProbe, TtyUi, UreqHttpClient,
};
use tepochcalli::application::model_download::resolve_uvx as resolve_host_uvx;
use tepochcalli::application::text::or_fallback;
use tepochcalli::application::{
    embedder_menu::preselect_model, installed_version, resolve_vault_dir, run_embedder_change,
    run_uninstall_with_cancel, run_update_with_cancel, ChangeDeps, ChangeOptions, ChangeOutcome,
    UpdateDeps,
};
use tepochcalli::domain::{error::stash_phase_detail, CancelToken, WizardError};
use tepochcalli::ports::{HttpClient, PayloadSource, Ui};
use tepochcalli::{OPENCODE_JSON, RUNTIME_DIR, UNINSTALL_SCOPES};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install::{validate_model_flags, validate_payload_flags};
use super::report::{report_cancel, report_maintenance_failure, report_usage_failure, Usage};

const SWAP_SPEC: FlagSpec = FlagSpec {
    prefix: "config embedder",
    help_command: "config embedder",
    takes_value: &["--vault", "--model", "--revision"],
    boolean: &["--non-interactive", "--confirm"],
};

const REMOVE_SPEC: FlagSpec = FlagSpec {
    prefix: "remove",
    help_command: "remove",
    takes_value: &["--vault"],
    boolean: &["--non-interactive", "--confirm"],
};

const UPDATE_SPEC: FlagSpec = FlagSpec {
    prefix: "update",
    help_command: "update",
    takes_value: &["--vault", "--payload", "--payload-url", "--payload-sha256"],
    boolean: &["--non-interactive"],
};

/// One vault resolver for every non-install command: `--vault` wins, absent
/// means the process cwd. Only a genuine abort is a usage failure; a typed
/// filesystem failure (an unreadable cwd) is a maintenance failure.
pub(crate) fn resolve_vault_or_report(
    ui: &dyn Ui,
    vault: Option<&str>,
    command: &str,
    usage: &str,
) -> Result<String, u8> {
    let context = format!("{command}: vault selection failed");
    match resolve_vault_dir(ui, vault) {
        Ok(raw) => Ok(raw),
        Err(WizardError::UserAborted) => Err(report_usage_failure(
            ui,
            &Usage {
                command,
                phase: None,
                context: "vault selection failed",
                missing: "--vault <directory>",
                usage,
            },
            WizardError::UserAborted,
            None,
        )),
        Err(err) => Err(report_maintenance_failure(ui, command, &context, err, None)),
    }
}

/// `config embedder` (C1–C3/D1–D3, ADR-023 §4.5): change the model (download
/// the new snapshot and update `[embedding]`, without re-index) or delete
/// the active model snapshot and flush the config. Models accumulate in
/// `MODEL_DIR`: there is no auto-GC.
pub(crate) fn run_config_embedder(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &SWAP_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let confirm = flags.is_set("--confirm");
    let vault = flags.value("--vault").map(str::to_string);
    let model = flags.value("--model").map(str::to_string);
    let revision = flags.value("--revision").map(str::to_string);
    // Edge validates `--model`/`--revision` before network: an invalid
    // value is use(2), not a gate model error.
    if let Err(code) = validate_model_flags(
        "config embedder",
        model.as_deref(),
        revision.as_deref(),
        None,
        false,
        stderr,
    ) {
        return code;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "config embedder") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        // Without TTY row 0 of V-10 (CPU) responds; V-11 ID is not
        // invented: no response change aborts typing (41) without writing.
        Box::new(HeadlessUi::new(
            vec![0].into(),
            std::collections::VecDeque::new(),
        ))
    } else {
        Box::new(TtyUi)
    };
    // An absent `--confirm` is use (2), not cancellation: without it
    // nothing is written or downloaded (same contract as
    // install/update/remove).
    if non_interactive && !confirm {
        let _ = report_usage_failure(
            &*ui,
            &Usage {
                command: "config embedder",
                phase: None,
                context: "missing change consent",
                missing: "--confirm",
                usage:
                    "uvx tepochcalli config embedder --vault <directory> --non-interactive --confirm",
            },
            WizardError::UserAborted,
            None,
        );
        // `--confirm` is a USE gate (such as remove = 2); missing
        // `--vault` remains at 41 for #10b.
        return 2;
    }
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "config embedder",
        "uvx tepochcalli config embedder --vault <directory> --non-interactive --confirm",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // `--model`: the change receives the choice already decided (read-only
    // mailbox), with the configured device or `cpu`; no menu or ID prompt.
    if let Some(model) = model.as_deref() {
        preselect_model(path, model, revision.as_deref(), None, &SysHostProbe);
    }
    // The host's `uvx` is resolved in the root composition (the
    // application only receives the already resolved one, testable with
    // fake).
    let uvx = match resolve_host_uvx(&path_dirs()) {
        Some(uvx) => uvx,
        None => {
            stash_phase_detail(
                "uvx not found".to_string(),
                "the `uvx` host prerequisite is missing from PATH (channel `uvx tepochcalli`)",
            );
            return report_maintenance_failure(
                &*ui,
                "config embedder",
                "config embedder: uvx not found",
                WizardError::PhaseFailed,
                Some(path),
            );
        }
    };
    let http = UreqHttpClient::new();
    let proc = StdCommandRunner;
    // Own SIGINT scope: the guard translates the signal into the change
    // token.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    // Same wiring as update (I5): the gate runs under the sub-milestones
    // of `CancelAwareProc` (GateStages) instead of silently after C2.
    let aware_proc = CancelAwareProc {
        inner: &proc,
        cancel: &cancel,
        vault: path,
    };
    let deps = ChangeDeps {
        ui: &*ui,
        host: &SysHostProbe,
        proc: &aware_proc,
        http: &http,
        cancel: cancel.clone(),
        uvx,
        non_interactive,
    };
    let opts = ChangeOptions { confirm };
    match run_embedder_change(&deps, path, &opts) {
        Ok(ChangeOutcome::Changed(report)) => {
            let _ = writeln!(
                stdout,
                "embedder: {} @ {} ({})",
                report.model,
                report.revision.as_deref().unwrap_or("(external)"),
                if report.downloaded {
                    "downloaded"
                } else {
                    "reused"
                },
            );
            if report.unverified {
                let _ = writeln!(
                    stdout,
                    "warning: model unverified — V-20 gate omitted; \
                     the embedder was applied without testing it."
                );
            }
            0
        }
        Ok(ChangeOutcome::Deleted(report)) => {
            let _ = writeln!(
                stdout,
                "embedder: deleted {} snapshot(s), {} remaining ({})",
                report.deleted.len(),
                report.remaining.len(),
                or_fallback(
                    report
                        .deleted
                        .first()
                        .map(|path| path.display().to_string())
                ),
            );
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "config embedder"),
        Err(err) => report_maintenance_failure(
            &*ui,
            "config embedder",
            "config embedder failed",
            err,
            Some(path),
        ),
    }
}

/// Tepochcalli vault flag: own runtime or the registered MCP server. A
/// loose `.opencode/` in `$HOME` is never enough to delete.
fn is_tepochcalli_vault(vault: &Path) -> bool {
    vault.join(RUNTIME_DIR).exists()
        || std::fs::read_to_string(vault.join(OPENCODE_JSON))
            .is_ok_and(|body| body.contains("\"tepochcalli-rag\""))
}

/// `remove` (H8): remove `.opencode/`, `.tepochcalli/` and `opencode.json` —
/// nothing else (`AGENTS.md`, the notes, the trays, `10-templates/` and
/// `.obsidian/` survive by construction). The managed entries are renamed into
/// `.tepochcalli-staging/` and deleted from there; there is no backup.
/// Idempotent: missing scopes are a no-op `Ok`.
pub(crate) fn run_uninstall_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &REMOVE_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let confirm = flags.is_set("--confirm");
    let vault = flags.value("--vault").map(str::to_string);
    // Gate `--confirm` (L4-3): without the flag nothing is resolved or
    // deleted — remove removes the harness payload and runtime.
    if !confirm {
        let _ = writeln!(
            stderr,
            "remove: nothing to do without --confirm — remove deletes .opencode/, .tepochcalli/ \
             (venv, bin, db, models, tepochcalli.toml) and opencode.json. Re-run with \
             `--confirm` to proceed."
        );
        return 2;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "remove") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        // Same contract as the other commands: the flag overrides, absence uses cwd.
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(TtyUi)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "remove",
        "uvx tepochcalli remove --vault <directory> --non-interactive --confirm",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // Q1: `~` with a foreign `.opencode/` is not a vault. Before deleting
    // anything, require `.tepochcalli/` or the `tepochcalli-rag` record in
    // `opencode.json`; without managed inputs it remains the usual idempotent
    // no-op.
    let managed: Vec<std::path::PathBuf> = UNINSTALL_SCOPES
        .iter()
        .map(|scope| path.join(scope))
        .filter(|candidate| candidate.exists())
        .collect();
    if !managed.is_empty() && !is_tepochcalli_vault(path) {
        let _ = writeln!(
            stderr,
            "remove: refusing to delete managed entries in {} — no `.tepochcalli/` and no \
             `tepochcalli-rag` registration. It would have removed:\n{}",
            path.display(),
            managed
                .iter()
                .map(|entry| format!("  {}", entry.display()))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let _ = writeln!(
            stderr,
            "Re-run with `--vault <directory>` pointing at your Tepochcalli vault."
        );
        return 2;
    }
    // SIGINT scope of remove: rename staging and delete poll this token; A
    // Ctrl+C outputs 41 and leaves the staging for the next run.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    match run_uninstall_with_cancel(&*ui, path, &cancel) {
        Ok(report) => {
            if report.removed {
                let _ = writeln!(
                    stdout,
                    "remove: removed .opencode/, .tepochcalli/ and opencode.json from {} \
                     (no backup; AGENTS.md and your notes were not touched)",
                    path.display()
                );
            } else {
                let _ = writeln!(
                    stdout,
                    "remove: nothing to remove (no .opencode/, .tepochcalli/ or opencode.json)"
                );
            }
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "remove"),
        Err(err) => report_maintenance_failure(&*ui, "remove", "remove failed", err, Some(path)),
    }
}

/// `update` (H7): backup the 2 configs (U1), merge opencode.json (U2),
/// publish the 2 managed trees by `rename` (U3), repair the venv behind the
/// V-19 gate (U4) and sync deps (U5). The payload is
/// resolved like `install` (`--payload` → `--payload-url`+sha → the payload
/// embedded in the wheel).
pub(crate) fn run_update_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &UPDATE_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let vault = flags.value("--vault").map(str::to_string);
    let payload = flags.value("--payload").map(str::to_string);
    let payload_url = flags.value("--payload-url").map(str::to_string);
    let payload_sha256 = flags.value("--payload-sha256").map(str::to_string);
    if let Err(code) = validate_payload_flags(
        "update",
        payload.as_deref(),
        payload_url.as_deref(),
        payload_sha256.as_deref(),
        stderr,
    ) {
        return code;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "update") {
        return WizardError::UserAborted.exit_code();
    }
    let ui: Box<dyn Ui> = if non_interactive {
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(TtyUi)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "update",
        "uvx tepochcalli update --vault <directory> --non-interactive",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    // H7 updates an already installed workspace (same truth as the H5 menu:
    // `.tepochcalli/pyproject.toml` with `[project] version`); without it there
    // is nothing to update and the update does NOT plant payload (that is
    // `install`).
    if installed_version(path).is_none() {
        let _ = writeln!(
            stderr,
            "update: no installation in {} — run `uvx tepochcalli install` first \
             (update only upgrades an installed workspace).",
            path.display()
        );
        return 2;
    }
    let source: Box<dyn PayloadSource> = match (payload, payload_url, payload_sha256) {
        (Some(dir), None, None) => Box::new(LocalPayload::new(Path::new(&dir))),
        (None, Some(url), Some(sha)) => {
            // R-offline-1 (T13): the override is the only path that would reach
            // the write without a probe; the embedded default and `--payload`
            // are local.
            if let Err(err) = UreqHttpClient::new().probe(&url) {
                return report_maintenance_failure(
                    &*ui,
                    "update",
                    "update: no network (preflight)",
                    err,
                    Some(path),
                );
            }
            Box::new(ReleasePayload::new(&url, &sha))
        }
        (None, None, None) => match embedded_payload_dir() {
            Ok(dir) => Box::new(LocalPayload::new(&dir)),
            Err(err) => {
                return report_maintenance_failure(
                    &*ui,
                    "update",
                    "update: embedded payload corrupt",
                    err,
                    Some(path),
                );
            }
        },
        // Unreachable: `validate_payload_flags` rejects half/conflicting sets.
        _ => return 2,
    };
    // Update SIGINT scope: Staging and publishing poll this token; Ctrl+C
    // discards the staging, restores the 2 configs from the U1 backup and
    // outputs 41.
    let cancel = CancelToken::new();
    let _sigint = SigintGuard::new(&cancel);
    // U4/U5 run `uv` with the shared token (cut with kill, pattern I5).
    let runner = StdCommandRunner;
    let http = UreqHttpClient::new();
    let aware_proc = CancelAwareProc {
        inner: &runner,
        cancel: &cancel,
        vault: path,
    };
    let aware_http = CancelAwareHttp {
        inner: &http,
        cancel: &cancel,
    };
    let deps = UpdateDeps {
        proc: &aware_proc,
        http: &aware_http,
        host: &SysHostProbe,
        non_interactive,
    };
    match run_update_with_cancel(&*source, &*ui, path, &deps, &cancel) {
        Ok(report) => {
            let backup = report
                .backup
                .as_ref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|| "(no previous configurations)".to_string());
            let _ = writeln!(
                stdout,
                "update: {} files published by staging + rename in {} (backup: {})",
                report.written,
                path.display(),
                backup
            );
            0
        }
        Err(WizardError::UserAborted) => report_cancel(&*ui, "update"),
        Err(err) => report_maintenance_failure(&*ui, "update", "update failed", err, Some(path)),
    }
}
