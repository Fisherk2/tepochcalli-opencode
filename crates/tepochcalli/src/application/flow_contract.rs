//! Shared flow CLI contract (T11/T12): `embed-check` consumed by
//! gate I2/I5.
//!
//! The three orchestrators repeated the same spawn trunk and the same
//! almost byte-identical parsers (S5); This module defines them ONCE: the
//! contract literals (`FLOW_MODULE`, `GATE_SUBCOMMAND`, the typed payloads
//! and the parsers. The callers make up `spawn_*` + its parser — the trunk
//! and verdict logic are no longer copied.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::error::stash_phase_detail;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{CommandOutput, CommandRunner};

use super::flow_cli::{gate_timeout, probe_timeout, run_flow_cli};
use super::text::{json_bool, json_string, json_u32, json_u64};

/// Flow CLI module invoked through the venv interpreter (D24).
pub(super) const FLOW_MODULE: &str = "tepochcalli_flow";
/// `embed-check` measures the dims of a freshly configured model (T11 gate).
pub(super) const GATE_SUBCOMMAND: &str = "embed-check";
/// Metadata-only probe of a candidate repo: no weights, no model import. C6
/// contract: `{ok,custom_code,py_files,repo,revision}` on one stdout line.
pub const PROBE_SUBCOMMAND: &str = "probe-custom-code";
/// Optional gate flag, only after explicit interactive consent (ADR-020 §4.4).
const TRUST_REMOTE_CODE_ARG: &str = "--trust-remote-code";

/// Gate success payload (T12 programs the flow CLI against this shape).
#[derive(Debug, PartialEq, Eq)]
pub struct GateOk {
    pub(super) model: String,
    pub(super) dims: u32,
    pub(super) rss_peak_bytes: u64,
}

/// Real cause of a rejected gate (T18). `WizardError` is `Copy` and cannot
/// carry `String`: the `error_code`/`detail` JSON travels here, untruncated, to
/// the downgraded install panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateCause {
    pub error: WizardError,
    pub error_code: Option<String>,
    pub detail: Option<String>,
}

impl From<WizardError> for GateCause {
    /// Errors without gate verdict (spawn, fs, cancellation): the cause is
    /// the typed error itself, without invented code or detail.
    fn from(error: WizardError) -> Self {
        Self {
            error,
            error_code: None,
            detail: None,
        }
    }
}

/// Metadata probe result (ADR-020 §4.4): Determines if the repo declares
/// third-party code BEFORE the gate downloads or imports anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOk {
    pub custom_code: bool,
    pub py_files: Vec<String>,
    pub repo: String,
    pub revision: String,
}

impl GateCause {
    /// Cause for the panel and the log: code and detail of the flow, without
    /// cuts.
    #[must_use]
    pub fn context(&self) -> String {
        let mut out = String::new();
        if let Some(code) = &self.error_code {
            out.push_str(code);
            out.push_str(": ");
        }
        if let Some(detail) = &self.detail {
            out.push_str(detail);
        }
        if out.is_empty() {
            out.push_str(&self.error.to_string());
        }
        out
    }
}

thread_local! {
    /// Read-only mailbox for gate verdict: middle layers are typed to
    /// `WizardError` (`Copy`) and cannot carry `detail`; `install_phases`
    /// takes it right after I5.
    static LAST_GATE_CAUSE: RefCell<Option<GateCause>> = const { RefCell::new(None) };
}

/// Takes and empties the cause of the last `embed-check` of this
/// thread.
#[must_use]
pub fn take_gate_cause() -> Option<GateCause> {
    LAST_GATE_CAUSE.with(|cell| cell.borrow_mut().take())
}

pub(super) fn stash_gate_cause(cause: Option<GateCause>) {
    LAST_GATE_CAUSE.with(|cell| {
        *cell.borrow_mut() = cause;
    });
}

/// Spawn trunk of gate (T11): `venv python -P -m tepochcalli_flow embed-check
/// --model <id> [--revision <sha>]`; The trust flag travels ONLY when the user
/// has already confirmed interactively (ADR-020 §4.4). The boolean is
/// explicit: non-grant callers retain their previous argv.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_gate_with_trust(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    trust_remote_code: bool,
    device: Option<&str>,
    extra_env: &[(&str, &str)],
) -> Result<CommandOutput, WizardError> {
    let mut args: Vec<&str> = vec![
        "-P",
        "-m",
        FLOW_MODULE,
        GATE_SUBCOMMAND,
        "--model",
        model_id,
    ];
    if let Some(sha) = revision {
        args.push("--revision");
        args.push(sha);
    }
    // ADR-026: the gate loads the model ON the persisted device; Without
    // device (callers without local provider) none are invented.
    if let Some(device) = device {
        args.push("--device");
        args.push(device);
    }
    if trust_remote_code {
        args.push(TRUST_REMOTE_CODE_ARG);
    }
    run_flow_cli(proc, vault, &args, extra_env, token, cancel, gate_timeout())
}

/// Repo metadata probe (C6): `venv python -P -m tepochcalli_flow
/// probe-custom-code --model <id> --revision <sha40>`. Requires pinned SHA;
/// It doesn't download weights or care about the model, so it can run BEFORE
/// any consent.
pub(super) fn spawn_probe(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: &str,
    token: Option<&str>,
    cancel: &CancelToken,
) -> Result<CommandOutput, WizardError> {
    run_flow_cli(
        proc,
        vault,
        &[
            "-P",
            "-m",
            FLOW_MODULE,
            PROBE_SUBCOMMAND,
            "--model",
            model_id,
            "--revision",
            revision,
        ],
        &[],
        token,
        Some(cancel),
        probe_timeout(),
    )
}

/// Full gate (T12/T18): `ok:false` is a model loading failure
/// (`ModelLoadFailed`, with its current cause in [`take_gate_cause`]); a
/// broken or unreadable gate is `PhaseFailed`; an absent field is not invented
/// (`Internal`).
pub fn parse_gate(body: &str) -> Result<GateOk, WizardError> {
    verdict(body, WizardError::ModelLoadFailed, "error_code")?;
    Ok(GateOk {
        model: json_string(body, "model").ok_or(WizardError::Internal)?,
        dims: json_u32(body, "dims").ok_or(WizardError::Internal)?,
        rss_peak_bytes: json_u64(body, "rss_peak_bytes").ok_or(WizardError::Internal)?,
    })
}

/// Common `ok` verdict (T18): `Some(true)` clears the bearer and gives the
/// turn to the parser; `Some(false)` saves the cause with `err` and the code
/// key used by each shape (`error_code` in the gate, `error` in the probe);
/// without `ok` the phase is broken.
fn verdict(body: &str, err: WizardError, code_key: &str) -> Result<(), WizardError> {
    match json_bool(body, "ok") {
        Some(true) => {
            stash_gate_cause(None);
            Ok(())
        }
        Some(false) => {
            stash_gate_cause(Some(GateCause {
                error: err,
                error_code: json_string(body, code_key),
                detail: json_string(body, "detail"),
            }));
            Err(err)
        }
        None => {
            stash_gate_cause(None);
            // unreadable stdout: the snippet is the only clue as to what the
            // flow said.
            stash_phase_detail("exit 0 (unparseable output)".to_string(), body);
            Err(WizardError::PhaseFailed)
        }
    }
}

/// Probe C6: strict metadata-only contract parser. `ok:false` ⇒
/// `ModelInvalid` (cannot attest if the repo runs third-party code); lack of
/// `ok` ⇒ `PhaseFailed`; field missing or incorrect type ⇒ `Internal` — never
/// a made-up default (`custom_code: false` by default would be a silent
/// grant, ADR-020 §4.4).
pub fn parse_probe(body: &str) -> Result<ProbeOk, WizardError> {
    verdict(body, WizardError::ModelInvalid, "error")?;
    Ok(ProbeOk {
        custom_code: json_bool(body, "custom_code").ok_or(WizardError::Internal)?,
        py_files: json_string_array(body, "py_files").ok_or(WizardError::Internal)?,
        repo: non_empty_string(body, "repo").ok_or(WizardError::Internal)?,
        revision: non_empty_string(body, "revision").ok_or(WizardError::Internal)?,
    })
}

fn non_empty_string(body: &str, key: &str) -> Option<String> {
    json_string(body, key).filter(|value| !value.is_empty())
}

/// Minimum reader of `["a.py", "b.py"]` in the contract flatline. Rejects an
/// empty array of text, a non-string element, and an unclosed square bracket;
/// paths with escaped quotes are unescaped as `json_string`.
fn json_string_array(body: &str, key: &str) -> Option<Vec<String>> {
    let marker = format!("\"{key}\"");
    let after_key = body.find(&marker).map(|i| &body[i + marker.len()..])?;
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let inner = after_colon.strip_prefix('[')?.split_once(']')?.0;
    if inner.trim().is_empty() {
        return Some(Vec::new());
    }
    inner
        .split(',')
        .map(|item| {
            let quoted = item.trim();
            let raw = quoted.strip_prefix('"')?.strip_suffix('"')?;
            if raw.is_empty() {
                return None;
            }
            Some(raw.replace("\\\"", "\"").replace("\\\\", "\\"))
        })
        .collect()
}
