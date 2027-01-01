//! C5/S5: API key, gated-repo token, configure-later and the no-network /
//! non-SHA guards (ADR-020 §4.1/§4.4/§4.5, amendment 2026-12-03: the menu
//! offers no models).
//!
//! No child and no network: real `tempfile` (D26), local fakes (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp`, `FakeHost`).

// Shared fakes: this target reuses several of them.
mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::{gate_ok, host_16gb, FakeHost, FakeHttp, FakeProc, RecordingProc, TapUi};
use tepochcalli::application::embedder_menu::Phase6Deps;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, Ui};

/// Local id typed by the test in V-11.
const LOCAL_ID: &str = "paraphrase-multilingual-MiniLM-L12-v2";
/// `sha` returned by the HF API in the free-id fixtures.
const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// V-10 rows with no GPU (host_16gb): CPU, API Key, Configure later.
const ROW_CPU: usize = 0;
const ROW_API: usize = 1;
const ROW_LATER: usize = 2;
/// Download confirmation: row 0 = "Yes".
const CONFIRM_YES: usize = 0;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for C5 fixtures")
}

/// Materializes the venv python (shared CLI `is_file` guard).
fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("venv python fixture");
}

/// Snapshot left by the real gate: `<models>/<slug>@<sha>/`.
fn materialize(vault: &Path, model: &str, revision: &str) {
    let dir = vault
        .join(".tepochcalli")
        .join("models")
        .join(format!("{}@{revision}", model.replace('/', "__")));
    std::fs::create_dir_all(&dir).expect("snapshot dir fixture");
    std::fs::write(dir.join("config.json"), b"{}").expect("snapshot file fixture");
    std::fs::write(dir.join("model.safetensors"), b"w").expect("weights fixture");
}

fn hf_meta(gated: bool, pipeline_tag: &str, tags: &[&str], params_total: u64) -> Vec<u8> {
    hf_meta_with_sha(gated, pipeline_tag, tags, HF_SHA, params_total)
}

/// Local double of the HF API with the test-controlled `sha`.
fn hf_meta_with_sha(
    gated: bool,
    pipeline_tag: &str,
    tags: &[&str],
    sha: &str,
    params_total: u64,
) -> Vec<u8> {
    let tags_json = tags
        .iter()
        .map(|t| format!("\"{t}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"gated\":{gated},\"sha\":\"{sha}\",\"pipeline_tag\":\"{pipeline_tag}\",\
         \"tags\":[{tags_json}],\
         \"safetensors\":{{\"parameters\":{{\"total\":{params_total}}}}},\
         \"siblings\":[{{\"rfilename\":\"model.safetensors\",\"size\":470000000}}]}}"
    )
    .into_bytes()
}

/// `FakeHttp` with the metadata of `id` and the given `sha`. The URL carries
/// `?blobs=true`, as `probe_free_id` requests it.
fn http_meta(id: &str, sha: &str) -> FakeHttp {
    FakeHttp::new(HashMap::from([(
        format!("https://huggingface.co/api/models/{id}?blobs=true"),
        hf_meta_with_sha(
            false,
            "sentence-similarity",
            &["sentence-transformers"],
            sha,
            117_600_000,
        ),
    )]))
}

fn config_path(vault: &Path) -> PathBuf {
    vault.join(".tepochcalli").join("tepochcalli.toml")
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a dyn CommandRunner,
    http: &'a FakeHttp,
) -> Phase6Deps<'a> {
    Phase6Deps {
        ui,
        host,
        proc,
        http,
        // No menu test fires cancellation (S4/S6).
        cancel: CancelToken::new(),
        non_interactive: false,
    }
}

fn empty_http() -> FakeHttp {
    FakeHttp::new(HashMap::new())
}

#[test]
fn gated_repo_asks_token_and_passes_it_to_gate_env() {
    let id = "org/gated-model";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}?blobs=true"),
        hf_meta(
            true,
            "sentence-similarity",
            &["sentence-transformers"],
            50_000_000,
        ),
    );
    let token = "hf-test-token-never-logged";
    let ui = TapUi::new(
        vec![ROW_CPU, CONFIRM_YES],
        vec![id.to_string(), token.to_string()],
    );
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(id, 384, 300_000_000)]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), id, HF_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("a gated repo with a token must pass the gate");
    assert_eq!(report.model.as_deref(), Some(id));
    let calls = proc.calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0]
            .env
            .iter()
            .any(|(k, v)| k == "HF_TOKEN" && v == token),
        "token must reach the download env, got: {:?}",
        calls[0].env
    );
    assert!(
        ui.captured().iter().any(|line| line.contains("gated")),
        "gated repos warn before downloading: {:?}",
        ui.captured()
    );
    for line in ui.captured() {
        assert!(
            !line.contains(token),
            "redaction breach — token leaked into UI output: {line}"
        );
    }
}

#[test]
fn api_key_lands_only_in_gitignored_config() {
    let secret = "sk-test-4f8a2c9e-key-must-never-leak";
    let ui = TapUi::new(
        vec![ROW_API],
        vec![
            "openai/text-embedding-3-small".to_string(),
            secret.to_string(),
        ],
    );
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("API Key does not invoke the gate");
    assert_eq!(report.provider, "litellm");
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"litellm\""), "got:\n{body}");
    assert!(body.contains(secret), "the key must be persisted: {body}");
    for line in ui.captured() {
        assert!(
            !line.contains(secret),
            "redaction breach — key leaked into UI output: {line}"
        );
    }
}

#[test]
fn configure_later_skips_gate_and_writes_none() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("configuring later does not invoke the gate");
    assert_eq!(report.provider, "none");
    assert_eq!(report.model, None);
    assert_eq!(report.dims, None);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// ADR-020 (amendment 2026-12-03): with no catalog there is no fallback SHA. A free
/// id whose metadata cannot be read (no network) fails in a typed way and writes no
/// `tepochcalli.toml`: a `local` with no `revision` degraded the runtime to `none`.
#[test]
fn local_pick_without_network_writes_no_config() {
    let ui = TapUi::new(vec![ROW_CPU, CONFIRM_YES], vec![LOCAL_ID.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(LOCAL_ID, 384, 1)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    // The real gate DOES materialize the snapshot (it inherits the vault default with no
    // API): the `slug@*` verification would pass and the config would be written with no
    // `revision` — the bug the guard closes.
    materialize(vault.path(), LOCAL_ID, "sin-pin");
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("with no HF API there is no revision to pin");
    assert_eq!(
        err,
        WizardError::NetDownload,
        "the network cause is preserved typed (no SHA is invented)"
    );
    assert!(
        !config_path(vault.path()).exists(),
        "a local with no revision writes no config"
    );
    assert!(
        proc.calls().is_empty(),
        "the gate is not even launched: {:?}",
        proc.calls()
    );
}

/// A `sha` that is not a 40-hex commit does not pin config either: the rejection is
/// the model's (`E_MODEL_INVALID`) and returns to the menu writing nothing.
#[test]
fn local_pick_with_non_sha_revision_writes_no_config() {
    let ui = TapUi::new(vec![ROW_CPU, ROW_LATER], vec![LOCAL_ID.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([]);
    let http = http_meta(LOCAL_ID, "main");
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("a non-SHA revision returns to the menu writing nothing");
    assert_eq!(report.provider, "none");
    assert!(
        proc.calls().is_empty(),
        "the gate did no spawn (zero download): {:?}",
        proc.calls()
    );
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("E_MODEL_INVALID")),
        "the rejection reason must be visible: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config degradada");
    assert!(
        !body.contains(LOCAL_ID),
        "the rejected id never reaches config"
    );
    assert!(
        !body.contains("main"),
        "'main' is never pinned as a revision"
    );
    assert!(
        !body.contains("provider = \"local\""),
        "a local with no SHA never remains: {body}"
    );
}
