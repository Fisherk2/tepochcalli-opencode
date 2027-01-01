//! `install` flag parsing (T6) + preamble (gates, vault dir selection) +
//! hand-off to `run_phases` (I1–I5), `--model`/`--revision` validation and
//! offline mapping. Postlifecycle (first write, V-18 offset, rollback
//! report): `install_lifecycle.rs`.
//!
//! Threshold 501-700 justified (CODE_STYLE): a single issue — the
//! `install` CLI edge (flags, pre-write gates, target and hand-off to
//! phases).

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, path_dirs, HeadlessUi, SysHostProbe, TtyUi,
    UreqHttpClient,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    check_prereqs_on, embedder_menu::has_preselected, embedder_menu::preselect_choice,
    embedder_presence, embedder_rows, guard_offline_before_touch, is_phase_done,
    litellm_config_present, payload_endpoint, payload_local_ready, resolve_vault_dir,
    EmbedderPresence,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, Stage, VaultPath, WizardError};
use tepochcalli::ports::{HostProbe, Ui};

use super::flags::{parse_flags, tty_ok, FlagSpec, ParsedFlags};
use super::install_lifecycle::{capture_and_ensure, run_phases_and_rollback};
use super::install_phases::{PayloadArgs, RunFlags};
use super::report::{report_failure, report_usage_failure, Usage};

const INSTALL_SPEC: FlagSpec = FlagSpec {
    prefix: "install",
    help_command: "install",
    takes_value: &[
        "--vault",
        "--payload",
        "--payload-url",
        "--payload-sha256",
        "--model",
        "--revision",
        "--device",
    ],
    boolean: &["--non-interactive", "--skip-model", "--resume", "--offline"],
};

/// Composition root · PROMPT scope = preparation (flags, gates and
/// destination). V-05 is the confirmation of `cli/home.rs`, BEFORE
/// dispatching; the embedder selection (V-14/V-11) does live in `run_stages`,
/// but before I1. The guard translates SIGINT into its own token that is NOT
/// shared with the phases: a Ctrl+C here outputs 41 immediately, without
/// entering offset.
pub(crate) fn run_install(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let prompt = CancelToken::new();
    let mut prompt_guard = SigintGuard::new(&prompt);
    let prepared = prepare_install(args, stdout, stderr, &prompt, &mut prompt_guard);
    drop(prompt_guard);
    if prompt.is_cancelled() {
        return WizardError::UserAborted.exit_code();
    }
    match prepared {
        Ok(prepared) => run_phases_and_rollback(&prepared, stdout, stderr),
        Err(code) => code,
    }
}

/// State that the preparation delivers to the phases. The phase token is
/// created inside `run_phases_and_rollback`: no outside scope observes it.
pub(crate) struct PreparedInstall {
    pub(crate) vault: VaultPath,
    pub(crate) payload: PayloadArgs,
    pub(crate) flags: RunFlags,
    pub(crate) ui: Box<dyn Ui>,
    pub(crate) snapshot: tepochcalli::application::InstallSnapshot,
}

/// V-14 → V-11/V-12: asks the embedder BEFORE the first write
/// (interactive only, without `--model` and with the mailbox empty).
/// `--skip-model` choose “Configure later” directly.
fn plan_embedder(
    ui: &dyn Ui,
    raw: &str,
    non_interactive: bool,
    skip_model: bool,
    flags: &RunFlags,
) -> Result<(), u8> {
    if non_interactive || has_preselected() || flags.model.is_some() {
        return Ok(());
    }
    if flags.resume && is_phase_done(Path::new(raw), Stage::I3) {
        return Ok(());
    }
    let planned = if skip_model {
        preselect_choice(EmbedderChoice::ConfigureLater, &SysHostProbe);
        Ok(true)
    } else {
        tepochcalli::adapters::ui_wizard::plan_embedder_interactively(ui, Path::new(raw))
    };
    if planned.unwrap_or(false) {
        Ok(())
    } else {
        Err(WizardError::UserAborted.exit_code())
    }
}

/// Flag parsing, gates and destination
/// (`--non-interactive`/`--skip-model`/`--vault`/ `--payload` choose
/// [`HeadlessUi`] vs [`TtyUi`]); everything BEFORE the first stage milestone
/// and the first write in `capture_and_ensure`.
fn prepare_install(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    prompt: &CancelToken,
    prompt_guard: &mut Option<SigintGuard>,
) -> Result<PreparedInstall, u8> {
    let flags = match parse_flags(&args, &INSTALL_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return Err(0),
        Err(code) => return Err(code),
    };
    let non_interactive = flags.is_set("--non-interactive");
    let skip_model = flags.is_set("--skip-model");
    let payload = PayloadArgs {
        dir: flags.value("--payload").map(str::to_string),
        url: flags.value("--payload-url").map(str::to_string),
        sha: flags.value("--payload-sha256").map(str::to_string),
    };
    validate_flags(&flags, &payload, skip_model, stderr)?;
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "install") {
        return Err(WizardError::UserAborted.exit_code());
    }
    let ui = install_ui(non_interactive, skip_model).map_err(|err| {
        report_failure(
            &TtyUi,
            None,
            "install: embedder row table (V-10) is missing ConfigureLater",
            err,
            None,
        )
    })?;
    // Incremental log from startup: the fault panel reuses this same path,
    // so the file contains the milestones and not just the diagnosis.
    let log = tepochcalli::application::failure::begin_run_log();
    log_milestone(&format!("install start — log {}", log.display()));
    let (raw, run_flags) = preamble(&*ui, &flags, stderr)?;
    plan_embedder(&*ui, &raw, non_interactive, skip_model, &run_flags)?;
    // R-offline-3 (T15): read-only fingerprint of the vault BEFORE the
    // first write.
    let (vault_path, snapshot) = capture_and_ensure(&*ui, &raw, stderr, prompt, prompt_guard)?;
    note_run_secrets(&raw);
    Ok(PreparedInstall {
        vault: vault_path,
        payload,
        flags: run_flags,
        ui,
        snapshot,
    })
}

/// Validation of use of `install` (exit 2, without network): payload
/// and model.
fn validate_flags(
    flags: &ParsedFlags,
    payload: &PayloadArgs,
    skip_model: bool,
    stderr: &mut dyn std::io::Write,
) -> Result<(), u8> {
    validate_payload_flags(
        "install",
        payload.dir.as_deref(),
        payload.url.as_deref(),
        payload.sha.as_deref(),
        stderr,
    )?;
    validate_model_flags(
        "install",
        flags.value("--model"),
        flags.value("--revision"),
        flags.value("--device"),
        skip_model,
        stderr,
    )
}

/// S7: the live key of the vault is written down for the log writer (the
/// file and the trail write it even if it travels in the child's stderr).
fn note_run_secrets(raw: &str) {
    let noted = tepochcalli::application::failure::secrets_from_vault(Path::new(raw));
    tepochcalli::adapters::logging::note_secrets(
        &noted.iter().map(String::as_str).collect::<Vec<_>>(),
    );
}

/// Gates pre-write (prerequisites → destination → offline → preflight);
/// returns the raw vault and stage flags. The V-14 menu and the snapshot are
/// still in `prepare_install` (their order is contract).
fn preamble(
    ui: &dyn Ui,
    flags: &ParsedFlags,
    stderr: &mut dyn std::io::Write,
) -> Result<(String, RunFlags), u8> {
    let run_flags = RunFlags {
        resume: flags.is_set("--resume"),
        offline: flags.is_set("--offline"),
        non_interactive: flags.is_set("--non-interactive"),
        skip_model: flags.is_set("--skip-model"),
        model: flags.value("--model").map(str::to_string),
        revision: flags.value("--revision").map(str::to_string),
        device: flags.value("--device").map(str::to_string),
    };
    prereqs_gate(ui, stderr)?;
    log_milestone("preamble: prerequisites ok");
    // Destination: `--vault` wins; if not, the cwd of the
    // process.
    let raw = resolve_vault_for_install(ui, flags.value("--vault"))?;
    // One line naming the absolute target before the first write (destino).
    let target =
        std::path::absolute(Path::new(&raw)).unwrap_or_else(|_| Path::new(&raw).to_path_buf());
    let _ = writeln!(stderr, "install: target: {}", target.display());
    log_milestone(&format!("preamble: target {}", target.display()));
    let payload_dir = flags.value("--payload");
    offline_guard(ui, &raw, &run_flags, payload_dir)?;
    network_preflight(
        ui,
        run_flags.offline,
        payload_dir,
        flags.value("--payload-url"),
    )?;
    Ok((raw, run_flags))
}

/// The installer `Ui`: [`HeadlessUi`] with current V-10 rows in
/// `--non-interactive`, [`TtyUi`] in interactive. Without "Configure After"
/// `--skip-model` fails typing, never drops to LocalCpu (~470 MB without
/// warning).
fn install_ui(non_interactive: bool, skip_model: bool) -> Result<Box<dyn Ui>, WizardError> {
    if non_interactive {
        // The V-10 rows are GPU dependent: the same list that the menu sees is
        // resolved here (the probe snapshot is memoized per run), so
        // `--skip-model` points to the "Configure later" row for real and
        // reordering the menu breaks this search instead of remapping the
        // flag.
        let rows = embedder_rows(&SysHostProbe.snapshot());
        let skip_row = rows
            .iter()
            .position(|(choice, _)| *choice == EmbedderChoice::ConfigureLater)
            .ok_or(WizardError::Internal)?;
        let default_row = 0; // V-10[0] == LocalCpu (no preset, ADR-020)
        Ok(Box::new(HeadlessUi::for_install(
            skip_row,
            default_row,
            skip_model,
        )))
    } else {
        Ok(Box::new(TtyUi))
    }
}

/// Prerrequisitos (RAM/disco/plataforma) — missing tools only warn.
/// `Err(code)` is the panel already emitted, on both failures.
fn prereqs_gate(ui: &dyn Ui, stderr: &mut dyn std::io::Write) -> Result<(), u8> {
    // L4-5 (S-4): the current path_dirs arrive from the adapter — main is the
    // composition-edge caller; the GPU probe shares the same `PATH` source.
    let disk_cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(_) => {
            return Err(report_failure(
                ui,
                None,
                "install: prerequisites failed",
                WizardError::PermissionDenied,
                None,
            ))
        }
    };
    let report =
        match check_prereqs_on(&SysHostProbe, std::env::consts::OS, &disk_cwd, &path_dirs()) {
            Ok(report) => report,
            Err(err) => {
                return Err(report_failure(
                    ui,
                    None,
                    "install: prerequisites failed",
                    err,
                    None,
                ));
            }
        };
    for (tool, found) in [
        ("obsidian", report.obsidian_found),
        ("opencode", report.opencode_found),
    ] {
        if !found {
            let _ = writeln!(
                stderr,
                "warning: `{tool}` not found in PATH (optional; continuing)"
            );
        }
    }
    Ok(())
}

/// Destino: `--vault` wins, otherwise the process cwd. `Err(code)` is the
/// panel already emitted; an unreadable cwd is a typed fs failure (usage only on abort).
fn resolve_vault_for_install(ui: &dyn Ui, vault: Option<&str>) -> Result<String, u8> {
    match resolve_vault_dir(ui, vault) {
        Ok(raw) => Ok(raw),
        Err(WizardError::UserAborted) => Err(report_usage_failure(
            ui,
            &Usage {
                command: "install",
                phase: None,
                context: "vault selection failed",
                missing: "--vault <directory>",
                usage: "uvx tepochcalli install --vault <directory> --non-interactive",
            },
            WizardError::UserAborted,
            None,
        )),
        Err(err) => Err(report_failure(
            ui,
            None,
            "install: vault selection failed",
            err,
            None,
        )),
    }
}

/// T14: offline pre-check BEFORE the vault is touched (exit 21, no writes).
/// Valid: local payload + cache (or litellm), or a summary with I1 per
/// artifact.
fn offline_guard(
    ui: &dyn Ui,
    raw: &str,
    flags: &RunFlags,
    payload_dir: Option<&str>,
) -> Result<(), u8> {
    if !flags.offline {
        return Ok(());
    }
    let vault = Path::new(raw);
    let local_model_cached = embedder_presence(vault) == EmbedderPresence::LocalModel;
    let cache_ready = flags.skip_model || local_model_cached || litellm_config_present(vault);
    let resume_payload_local = flags.resume && is_phase_done(vault, Stage::I1);
    // The payload embedded in the wheel is local: `--offline` works without
    // `--payload` as long as it is complete (validated by `embedded_payload_dir`).
    let payload_ready = payload_local_ready(payload_dir) || embedded_payload_dir().is_ok();
    guard_offline_before_touch(true, payload_ready, cache_ready, resume_payload_local).map_err(
        |err| {
            report_failure(
                ui,
                None,
                "install: offline without local payload/cache",
                err,
                None,
            )
        },
    )
}

/// R-offline-1 (T13): without network the vault is not touched — zero files.
/// Only the `--payload-url` override polls: the default payload travels in
/// the wheel.
fn network_preflight(
    ui: &dyn Ui,
    offline: bool,
    payload_dir: Option<&str>,
    url_override: Option<&str>,
) -> Result<(), u8> {
    if !offline {
        if let Some(url) = payload_endpoint(payload_dir, url_override) {
            // With an http mirror without TLS the probe waits for the consent
            // of `run_phases` (trying http before consenting would skip the
            // gate).
            if mirror_http_non_loopback(&url) {
                return Ok(());
            }
            // HEAD status-aware: a 404 is said in ~ms instead of exhausting the
            // GET.
            match UreqHttpClient::new().probe_asset(&url) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(report_failure(
                        ui,
                        None,
                        &format!("install: preflight: no asset exists for this version: {url}"),
                        WizardError::NetDownload,
                        None,
                    ));
                }
                Err(err) => {
                    return Err(report_failure(
                        ui,
                        None,
                        &format!("install: no network (preflight): {url}"),
                        err,
                        None,
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Shared `--payload*` usage validation (`install` + `update`, exit 2, no
/// network touched). An EMPTY value is a typo (it used to become a silent
/// release download), never an absent flag.
pub(crate) fn validate_payload_flags(
    command: &str,
    payload: Option<&str>,
    url: Option<&str>,
    sha: Option<&str>,
    stderr: &mut dyn std::io::Write,
) -> Result<(), u8> {
    for (flag, value) in [
        ("--payload", payload),
        ("--payload-url", url),
        ("--payload-sha256", sha),
    ] {
        if value.is_some_and(|v| v.trim().is_empty()) {
            let _ = writeln!(
                stderr,
                "{command}: {flag} got an empty value (a shell variable that expanded to \
                 nothing?); pass a real value, or drop the flag"
            );
            return Err(2);
        }
    }
    if payload.is_some() && (url.is_some() || sha.is_some()) {
        let _ = writeln!(
            stderr,
            "{command}: --payload conflicts with --payload-url/--payload-sha256 \
             (local tree or release asset, not both)"
        );
        return Err(2);
    }
    if url.is_some() != sha.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --payload-url needs --payload-sha256 (and vice versa)"
        );
        return Err(2);
    }
    Ok(())
}

/// `--model`/`--revision`/`--device` usage validation (install + `config
/// embedder`, exit 2, no network touched): same wizard rules
/// (`is_plausible_hf_id`, `is_sha40_revision`, `is_valid_device`), and
/// `--device` requires `--model` and clashes with `--skip-model`.
pub(crate) fn validate_model_flags(
    command: &str,
    model: Option<&str>,
    revision: Option<&str>,
    device: Option<&str>,
    skip_model: bool,
    stderr: &mut dyn std::io::Write,
) -> Result<(), u8> {
    if model.is_none() && revision.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --revision needs --model (a pin without a model names nothing)"
        );
        return Err(2);
    }
    if model.is_none() && device.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --device needs --model (a device without a model names nothing)"
        );
        return Err(2);
    }
    if let Some(model) = model {
        if !tepochcalli::application::text::is_plausible_hf_id(model) {
            let _ = writeln!(
                stderr,
                "{command}: --model is not a HuggingFace id (org/model, no URL or spaces): {model:?}"
            );
            return Err(2);
        }
        if skip_model {
            let _ = writeln!(
                stderr,
                "{command}: --model conflicts with --skip-model (local model or degraded install, not both)"
            );
            return Err(2);
        }
    }
    if skip_model && device.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --device conflicts with --skip-model (degraded install has no device)"
        );
        return Err(2);
    }
    if let Some(device) = device {
        if !tepochcalli::domain::is_valid_device(device) {
            let _ = writeln!(
                stderr,
                "{command}: --device must be cpu, cuda or cuda:N, got: {device:?}"
            );
            return Err(2);
        }
    }
    if let Some(revision) = revision {
        if !tepochcalli::domain::is_sha40_revision(revision) {
            let _ = writeln!(
                stderr,
                "{command}: --revision must be a 40-hex commit SHA, got: {revision:?}"
            );
            return Err(2);
        }
    }
    Ok(())
}

/// Offline mapping: a network failure under `--offline` is the typed offline
/// error (exit 21), never a generic download failure.
pub(crate) fn offline_map(offline: bool, err: WizardError) -> WizardError {
    if offline && err == WizardError::NetDownload {
        WizardError::OfflineNoCache
    } else {
        err
    }
}
