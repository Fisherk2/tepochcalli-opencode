//! Downloading models via HuggingFace CLI (S2, ADR-023 §4.4).
//!
//! Replaces the download in process (within the venv, via the library) with
//! the subprocess `uvx --from "huggingface_hub==2.7.0" hf download …` with
//! cwd in `state_dir()` (ADR-017) and the `uvx` of the host (never the
//! pinning of the venv, which is born in I4). The `test-embed` gate
//! (`embedder_gate`) does not change its semantics: after downloading it
//! verifies the materialized snapshot.
//!
//! The `%` bar consumes the `tqdm` of the child stderr (pattern b9,
//! already in `adapters::std_proc`); the total comes out of `hf download …
//! --dry-run` and without network there is no `%` (never a made-up
//! percentage, R-offline-1).
//!
//! This module is just the CLI: pin, argv of the three threads (`models
//! info`, dry-run and download), their parsers and the runner. The
//! snapshot layout lives in `application::snapshots`.

use std::path::{Path, PathBuf};

use crate::domain::error::{stash_phase_detail, status_label};
use crate::domain::{is_sha40_revision, CancelToken, WizardError};
use crate::ports::CommandRunner;

use super::flow_cli::{GATE_TIMEOUT, PROBE_TIMEOUT};
use super::prereqs::find_tool_path_in;
use super::snapshots::{purge_new_snapshots, snapshot_dir, snapshot_names};
use super::text::is_plausible_hf_id;

/// HuggingFace CLI Pin (ADR-023 §4.4; `click` is core dependency, documented
/// errata: `huggingface_hub[cli]` extra does not exist in v2.7.0).
pub const HF_PIN: &str = "huggingface_hub==2.7.0";
/// Snapshot exclusion globs (a single `--exclude`, ADR-023 §4.4).
pub const EXCLUDE_GLOBS: &str = "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack";
/// Program launched: the host's `uvx` (channel prerequisite `uvx tepochcalli`).
const UVX_PROGRAM: &str = "uvx";

/// `uvx --from <pin> hf` prefix shared by all three threads.
fn uvx_prefix() -> Vec<String> {
    vec!["--from".to_string(), HF_PIN.to_string(), "hf".to_string()]
}

/// Common gate of all three builders: a hostile id (`--local-dir=/tmp`) or a
/// non-SHA-40 revision (`../x`) are rejected BEFORE spawning, even if the
/// caller has already validated them (V-11 does not go through
/// `validate_model_flags`).
fn check_model_and_revision(model_id: &str, revision: &str) -> Result<(), WizardError> {
    if !is_plausible_hf_id(model_id) {
        return Err(WizardError::ModelInvalid);
    }
    if !is_sha40_revision(revision) {
        return Err(WizardError::Internal);
    }
    Ok(())
}

/// `--` in front of the positional: an id starting with `-` is never
/// interpreted as a flag (the gate already rejects it; the `--` is the second
/// barrier).
fn download_argv_parts(model_id: &str, revision: &str, dest: &Path, dry_run: bool) -> Vec<String> {
    let mut argv = uvx_prefix();
    argv.extend(
        [
            "download",
            "--revision",
            revision,
            "--exclude",
            EXCLUDE_GLOBS,
            "--local-dir",
            &dest.to_string_lossy(),
        ]
        .map(str::to_string),
    );
    if dry_run {
        argv.extend(["--dry-run", "--format", "json"].map(str::to_string));
    }
    argv.extend(["--", model_id].map(str::to_string));
    argv
}

/// Exact download command (ADR-023 §4.4): `uvx --from
/// "huggingface_hub==2.7.0" hf download --revision <sha-40> --exclude
/// <globs> --local-dir <MODEL_DIR>/<slug>@<sha> -- <id>`.
pub fn download_argv(
    model_id: &str,
    revision: &str,
    dest: &Path,
) -> Result<Vec<String>, WizardError> {
    check_model_and_revision(model_id, revision)?;
    Ok(download_argv_parts(model_id, revision, dest, false))
}

/// `hf models info --format json -- <id>`: The SHA of the HEAD (there is no `hf
/// repo info` or `hf rev-parse` in v2.7.0; the global `--format` is consumed by
/// the group at any position, `_cli_utils._consume_format_flags_for_leaf`).
pub fn models_info_argv(model_id: &str) -> Result<Vec<String>, WizardError> {
    if !is_plausible_hf_id(model_id) {
        return Err(WizardError::ModelInvalid);
    }
    let mut argv = uvx_prefix();
    argv.extend(["models", "info", "--format", "json", "--", model_id].map(str::to_string));
    Ok(argv)
}

/// Bar total exits dry-run with JSON output (same download + `--dry-run
/// --format json` BEFORE `--`); without network the child fails and there is
/// NO total.
pub fn dry_run_argv(
    model_id: &str,
    revision: &str,
    dest: &Path,
) -> Result<Vec<String>, WizardError> {
    check_model_and_revision(model_id, revision)?;
    Ok(download_argv_parts(model_id, revision, dest, true))
}

/// host `uvx` resolved to `PATH` dirs (never venv pinning). `None` =
/// absent prerequisite (diagnosed by the caller, S3).
#[must_use]
pub fn resolve_uvx(path_dirs: &[PathBuf]) -> Option<PathBuf> {
    find_tool_path_in(UVX_PROGRAM, path_dirs)
}

/// Download parameters that travel together: `uvx` already resolved, model
/// base, pinned id, SHA-40 revision and optional token (only to child
/// env). Avoids signing 8 arguments and the error of exchanging `model_id`
/// for `revision` (same pattern as `GateRequest`).
#[derive(Debug, Clone, Copy)]
pub struct DownloadSpec<'a> {
    /// Host `uvx` already resolved
    /// (`resolve_uvx`).
    pub uvx: &'a Path,
    /// Model base directory (vault's MODEL_DIR, resolved by S3).
    pub models_base: &'a Path,
    /// Id of the model in the Hub
    /// (`BAAI/bge-m3`).
    pub model_id: &'a str,
    /// Pinned revision (40 hex SHA, comes out of
    /// `resolve_head_sha`).
    pub revision: &'a str,
    /// Token for `gated` repos (only to child env, never to argv).
    pub token: Option<&'a str>,
}

/// The token travels ONLY in the child env (`flow_cli` pattern). `HF_HOME`
/// points to `models` (ADR-023 §4.4) so that the HF cache does not fall on
/// the user's home; the runner does `env_clear`, so nothing else is
/// inherited.
fn child_env(models: Option<&Path>, token: Option<&str>) -> Vec<(&'static str, String)> {
    let mut env = Vec::with_capacity(2);
    if let Some(models) = models {
        env.push(("HF_HOME", models.to_string_lossy().into_owned()));
    }
    if let Some(secret) = token {
        // shortcut: without token there is no pair to scrub
        // (T11g).
        env.push(("HF_TOKEN", secret.to_string()));
    }
    env
}

/// Pairs loaned to the port (the owner 'Vec' lives in the caller).
fn env_refs<'a>(env: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    env.iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect()
}

/// SHA of the HEAD via `hf models info <id> --format json`. A non-zero status
/// or absent/non-hex `sha` is `PhaseFailed` with the child detail in the
/// bearer (never a made-up SHA); `UserAborted`/`Timeout` are propagated as
/// is.
pub fn resolve_head_sha(
    proc: &dyn CommandRunner,
    model_id: &str,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<String, WizardError> {
    let argv = models_info_argv(model_id)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(None, token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    let out = match cancel {
        Some(cancel) => proc.run_cancellable(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
            cancel,
        ),
        None => proc.run_with_timeout(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
        ),
    }?;
    if out.status != 0 {
        stash_phase_detail(status_label(out.status), &out.stderr);
        return Err(WizardError::PhaseFailed);
    }
    parse_head_sha(&out.stdout)
}

/// Trim the first `open`..=`close` block from `body` (CLI subcommands prepend
/// prose to JSON); `None` if any of the delimiters are missing.
fn slice_delimited(body: &str, open: char, close: char) -> Option<&str> {
    let start = body.find(open)?;
    let end = body.rfind(close)?;
    Some(&body[start..=end])
}

/// Extracts the `sha` from the `models info` (always JSON in stdout,
/// `out.dict`). No JSON object or no 40 hex SHA: `PhaseFailed`, never a
/// default.
fn parse_head_sha(body: &str) -> Result<String, WizardError> {
    let Some(json) = slice_delimited(body, '{', '}') else {
        stash_phase_detail("exit 0 (unparseable output)".to_string(), body);
        return Err(WizardError::PhaseFailed);
    };
    let sha = serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|root| root.get("sha")?.as_str().map(str::to_string));
    match sha {
        Some(sha) if is_sha40_revision(&sha) => Ok(sha),
        _ => {
            stash_phase_detail("exit 0 (unparseable output)".to_string(), body);
            Err(WizardError::PhaseFailed)
        }
    }
}

/// Total in bytes of the dry-run for the bar, or `None` without network /
/// without real sizes (never a made-up percentage). A failed dry-run is NOT
/// an error: the current download is the judge.
pub fn dry_run_total_bytes(
    proc: &dyn CommandRunner,
    model_id: &str,
    revision: &str,
    dest: &Path,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<Option<u64>, WizardError> {
    let argv = dry_run_argv(model_id, revision, dest)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(dest.parent(), token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    let out = match cancel {
        Some(cancel) => proc.run_cancellable(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
            cancel,
        ),
        None => proc.run_with_timeout(
            UVX_PROGRAM,
            &args,
            &super::failure::state_dir(),
            &env,
            PROBE_TIMEOUT,
        ),
    }?;
    if out.status != 0 {
        // No network (`DryRunError`) or other child failure: status
        // without `%`.
        return Ok(None);
    }
    Ok(parse_dry_run_total(&out.stdout))
}

/// Adds the `size` of the dry-run JSON array; a null or non-numeric `size`
/// (or non-JSON output) ⇒ `None`: the total is real or does not exist.
fn parse_dry_run_total(body: &str) -> Option<u64> {
    let json = slice_delimited(body, '[', ']')?;
    let items = serde_json::from_str::<Vec<serde_json::Value>>(json).ok()?;
    let mut total = 0u64;
    for item in &items {
        total += item.get("size")?.as_u64()?;
    }
    Some(total)
}

/// Download the snapshot with the exact command, cwd in `state_dir()` and
/// the `uvx` ALREADY resolved (`resolve_uvx`). The stderr `tqdm` feeds the
/// live bar that the caller installed (pattern b9 in the adapter).
///
/// Cancellation (R-offline-2/P2): purges ONLY the partial and keeps the
/// previous full snapshot; the dead child or non-zero status is `PhaseFailed`
/// with its stderr in the bearer. Written exception to R-offline-3:
/// “documents in their original state” does not cover accumulated models.
pub fn run_download(
    proc: &dyn CommandRunner,
    spec: &DownloadSpec<'_>,
    cancel: &CancelToken,
) -> Result<PathBuf, WizardError> {
    run_download_in(proc, spec, cancel, &super::failure::state_dir())
}

/// Same as [`run_download`] with explicit cwd (tests without touching the
/// real state dir: the cwd is only REGISTERED in the fake, it is never
/// written).
fn run_download_in(
    proc: &dyn CommandRunner,
    spec: &DownloadSpec<'_>,
    cancel: &CancelToken,
    cwd: &Path,
) -> Result<PathBuf, WizardError> {
    let program = spec.uvx.to_str().ok_or(WizardError::Internal)?;
    let dest = snapshot_dir(spec.models_base, spec.model_id, spec.revision);
    let before = snapshot_names(spec.models_base);
    let argv = download_argv(spec.model_id, spec.revision, &dest)?;
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    let env = child_env(Some(spec.models_base), spec.token);
    let env: Vec<(&str, &str)> = env_refs(&env);
    match proc.run_cancellable(program, &args, cwd, &env, GATE_TIMEOUT, cancel) {
        Ok(out) => {
            if out.status != 0 {
                stash_phase_detail(status_label(out.status), &out.stderr);
                return Err(WizardError::PhaseFailed);
            }
            Ok(dest)
        }
        Err(WizardError::UserAborted) => {
            purge_new_snapshots(spec.models_base, &before);
            Err(WizardError::UserAborted)
        }
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "abcdef1234567890abcdef1234567890abcdef12";

    /// El comando de descarga es el exacto de ADR-023 §4.4 (orden y flags).
    #[test]
    fn download_argv_is_the_exact_adr_command() {
        let dest = Path::new("/m/BAAI__bge-m3@abc");
        assert_eq!(
            download_argv("BAAI/bge-m3", SHA, dest).expect("argv válido"),
            [
                "--from",
                "huggingface_hub==2.7.0",
                "hf",
                "download",
                "--revision",
                SHA,
                "--exclude",
                "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack",
                "--local-dir",
                "/m/BAAI__bge-m3@abc",
                "--",
                "BAAI/bge-m3",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn models_info_pregunta_el_sha_del_head_en_json() {
        assert_eq!(
            models_info_argv("BAAI/bge-m3").expect("argv válido"),
            [
                "--from",
                "huggingface_hub==2.7.0",
                "hf",
                "models",
                "info",
                "--format",
                "json",
                "--",
                "BAAI/bge-m3",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn dry_run_es_la_descarga_mas_dry_run_y_json() {
        let dest = Path::new("/m/s@s");
        assert_eq!(
            dry_run_argv("m", SHA, dest).expect("argv válido"),
            [
                "--from",
                "huggingface_hub==2.7.0",
                "hf",
                "download",
                "--revision",
                SHA,
                "--exclude",
                "onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack",
                "--local-dir",
                "/m/s@s",
                "--dry-run",
                "--format",
                "json",
                "--",
                "m",
            ]
            .map(str::to_string)
        );
    }

    /// La puerta del chokepoint rechaza id/revisión hostiles antes de spawnear.
    #[test]
    fn builders_reject_a_hostile_id_or_revision() {
        let dest = Path::new("/m/s@s");
        assert_eq!(
            download_argv("--local-dir=/tmp", SHA, dest),
            Err(WizardError::ModelInvalid)
        );
        assert_eq!(download_argv("m", "../x", dest), Err(WizardError::Internal));
        assert_eq!(models_info_argv("m\n"), Err(WizardError::ModelInvalid));
    }

    #[test]
    fn head_sha_sale_del_json_y_exige_40_hex() {
        let body = format!("{{\"id\":\"m\",\"sha\":\"{SHA}\",\"siblings\":[]}}");
        assert_eq!(parse_head_sha(&body).as_deref(), Ok(SHA));
        for bad in [
            "not json at all",
            "{\"id\":\"m\"}",
            "{\"sha\":\"abc123\"}",
            "{\"sha\":\"zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz\"}",
        ] {
            assert_eq!(
                parse_head_sha(bad),
                Err(WizardError::PhaseFailed),
                "sin SHA de 40 hex no hay revisión: {bad}"
            );
        }
    }

    #[test]
    fn dry_run_suma_sizes_y_no_inventa_nada() {
        assert_eq!(
            parse_dry_run_total("[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":2048}]"),
            Some(3072)
        );
        // Un `size` nulo (o salida no JSON) ⇒ sin total, nunca un 0 falso.
        assert_eq!(
            parse_dry_run_total("[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":null}]"),
            None
        );
        assert_eq!(parse_dry_run_total("tabla humana sin json"), None);
    }
}
