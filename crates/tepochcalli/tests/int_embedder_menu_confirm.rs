//! C5/S5: download confirmation, model badge and the `test-embed` gate.
//!
//! No child and no network: real `tempfile` (D26), local fakes (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp`, `FakeHost`). Download-progress tests
//! live in S6.

// Shared fakes: this target reuses several of them.
mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::{
    gate_ok, host_16gb, FakeHost, FakeHttp, FakeProc, LogSink, RecordingProc, TapUi, UiEvent,
};
use tepochcalli::application::embedder_menu::Phase6Deps;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, Ui};

/// Local id typed by the test in V-11 and 40-hex SHA served by the fake API.
const LOCAL_ID: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const LOCAL_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";
/// `sha` returned by the HF API in the free-id fixtures.
const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// V-10 rows with no GPU (host_16gb): CPU, API Key, Configure later.
const ROW_CPU: usize = 0;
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

fn gate_invalid() -> Result<CommandOutput, WizardError> {
    Ok(CommandOutput {
        status: 0,
        stdout: "{\"ok\":false,\"code\":\"E_MODEL_INVALID\"}".to_string(),
        stderr: String::new(),
    })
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

/// 16 GB and **no** GPU: the owner's no-accelerator case.
fn host_without_gpu() -> FakeHost {
    FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new())
}

/// The device has NO second prompt: the V-10 row already decides it (H9).
fn assert_no_device_prompt(ui: &TapUi) {
    assert!(
        !ui.events().into_iter().any(|event| matches!(
            event,
            UiEvent::Select { ref prompt, .. } if prompt.contains("Dispositivo")
        )),
        "the device is not asked again: {:?}",
        ui.events()
    );
}

/// D8.2: classification is emitted in the confirmation PRIOR to download, and
/// a "No" aborts with no config and no snapshot — the gate (which downloads) does not
/// run. The order is measured over the UI events and over the spawns.
#[test]
fn confirmacion_del_badge_precede_a_la_descarga_y_el_no_no_escribe() {
    let ui = TapUi::new(vec![ROW_CPU, 1], vec![LOCAL_ID.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(LOCAL_ID, 384, 650_000_000)]);
    let http = http_meta(LOCAL_ID, LOCAL_SHA);
    let vault = tmp();
    create_venv_python(vault.path());
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("'No' in the confirmation does not complete F6");

    assert_eq!(err, WizardError::UserAborted, "typed abort, no config");
    assert!(
        proc.calls().is_empty(),
        "the 'No' happens before the gate spawn: {:?}",
        proc.calls()
    );
    assert!(
        !config_path(vault.path()).exists(),
        "'No' does not write tepochcalli.toml"
    );
    assert!(
        !vault.path().join(".tepochcalli").join("models").exists(),
        "'No' leaves no snapshot in models/"
    );

    // Order: recommendation panel BEFORE the confirmation select, and
    // both after the ID input and before any spawn.
    let events = ui.events();
    let panel_at = events
        .iter()
        .position(|event| {
            matches!(event, UiEvent::Panel { title, .. } if title == "Model recommendation")
        })
        .expect("the classification is emitted");
    let confirm_at = events
        .iter()
        .position(|event| {
            matches!(event, UiEvent::Select { prompt, .. } if prompt.contains("Download the model"))
        })
        .expect("the download confirmation is asked");
    let input_at = events
        .iter()
        .position(|event| matches!(event, UiEvent::Input { .. }))
        .expect("the id is typed");
    assert!(
        input_at < panel_at && panel_at < confirm_at,
        "ID → classification → confirmation: {events:?}"
    );
    let UiEvent::Panel { body, .. } = &events[panel_at] else {
        unreachable!("panel located by title")
    };
    assert!(
        body.contains("Recommendation: ✅"),
        "a light model in 16 GB is recommendable: {body}"
    );

    // And the confirmation select preselects no row.
    let UiEvent::Select {
        options, default, ..
    } = &events[confirm_at]
    else {
        unreachable!("select located by prompt")
    };
    assert_eq!(options, &vec!["Yes".to_string(), "No".to_string()]);
    assert_eq!(*default, tepochcalli::ports::NO_DEFAULT);
}

/// A model estimated too large for the no-GPU host is announced ⛔ with a
/// warning (not a block) in the pre-download confirmation.
#[test]
fn el_badge_avisa_sin_bloquear_cuando_el_modelo_no_cabe_sin_gpu() {
    let id = "org/modelo-enorme";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}?blobs=true"),
        hf_meta_with_sha(
            false,
            "sentence-similarity",
            &["sentence-transformers"],
            HF_SHA,
            // ~32 GB resident (params × 4 B × 1.3) on a 16 GB host.
            6_150_000_000,
        ),
    );
    // The "No" avoids downloading the huge model in the test.
    let ui = TapUi::new(vec![ROW_CPU, 1], vec![id.to_string()]);
    let host = host_without_gpu();
    let proc = RecordingProc::scripted([]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("'No' closes without downloading");
    assert_eq!(err, WizardError::UserAborted);
    let panel = ui
        .captured()
        .into_iter()
        .find(|line| line.starts_with("PANEL Model recommendation"))
        .expect("the classification is emitted");
    assert!(panel.contains("⛔"), "not recommended: {panel}");
    assert!(
        panel.contains("no GPU detected") && panel.contains("warning"),
        "D8.3: explicit warning, never a block: {panel}"
    );
    assert!(proc.calls().is_empty(), "nothing was downloaded");
    assert!(!config_path(vault.path()).exists());
}

/// Proxy of the CPU row: the id typed in V-11 reaches the gate with its SHA.
#[test]
fn local_cpu_writes_config_after_gate() {
    let ui = TapUi::new(vec![ROW_CPU, CONFIRM_YES], vec![LOCAL_ID.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(LOCAL_ID, 384, 650_000_000)]);
    let http = http_meta(LOCAL_ID, LOCAL_SHA);
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), LOCAL_ID, LOCAL_SHA);
    let sink = LogSink::install();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("CPU + typed id + valid gate closes F6");
    LogSink::uninstall();
    assert_eq!(report.provider, "local");
    assert_eq!(report.model.as_deref(), Some(LOCAL_ID));
    assert_eq!(report.dims, Some(384));
    assert_eq!(report.rss_peak_bytes, Some(650_000_000));

    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "a single gate: {calls:?}");
    let call = &calls[0];
    assert!(
        call.program.ends_with("python") || call.program.ends_with("python.exe"),
        "gate must run the venv interpreter, got: {}",
        call.program
    );
    assert_eq!(
        &call.args,
        &[
            "-P",
            "-m",
            "tepochcalli_flow",
            "embed-check",
            "--model",
            LOCAL_ID,
            "--revision",
            LOCAL_SHA,
            "--device",
            "cpu"
        ]
    );
    assert!(
        call.env
            .iter()
            .any(|(k, v)| k == "HF_HOME" && v.contains(".tepochcalli")),
        "gate must sandbox the model cache under the vault, got: {:?}",
        call.env
    );

    assert_no_device_prompt(&ui);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"local\""), "got:\n{body}");
    assert!(
        body.contains(&format!("model = \"{LOCAL_ID}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{LOCAL_SHA}\"")),
        "the config must pin the same revision as the snapshot: {body}"
    );
    assert_eq!(report.device.as_deref(), Some("cpu"));
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");
    // F7: the "Embedding OK" announcement goes via the log seam, not via panel.
    let log = sink.text();
    assert!(
        log.contains("Embedding OK") && log.contains("measured"),
        "gate RSS labelled as measured in the log:\n{log}"
    );
}

#[test]
fn id_libre_estima_antes_del_gate() {
    let id = "sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}?blobs=true"),
        hf_meta(
            false,
            "sentence-similarity",
            &["sentence-transformers"],
            117_600_000,
        ),
    );
    let ui = TapUi::new(vec![ROW_CPU, CONFIRM_YES], vec![id.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(id, 384, 650_000_000)]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), id, HF_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("free id with estimate and valid gate");
    assert_eq!(report.model.as_deref(), Some(id));
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("estimated") && line.contains("611")),
        "estimated RAM with provenance: {:?}",
        ui.captured()
    );
    assert_eq!(
        &proc.calls()[0].args,
        &[
            "-P",
            "-m",
            "tepochcalli_flow",
            "embed-check",
            "--model",
            id,
            "--revision",
            HF_SHA,
            "--device",
            "cpu"
        ]
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains(&format!("model = \"{id}\"")), "got:\n{body}");
    assert!(
        body.contains(&format!("revision = \"{HF_SHA}\"")),
        "got:\n{body}"
    );
}

#[test]
fn las_cuatro_etiquetas_hf_pasan_el_filtro() {
    // ADR-020 §4.4: SUGGESTION filter, verified with local doubles; the
    // `test-embed` gate remains the truth (nothing is downloaded here).
    for (n, tag) in [
        "other=embeddings",
        "other=text-embeddings-inference",
        "other=text-embeddings",
        "other=embedding",
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("org/etiqueta-{n}");
        let mut files = HashMap::new();
        files.insert(
            format!("https://huggingface.co/api/models/{id}?blobs=true"),
            hf_meta(false, "feature-extraction", &[tag], 50_000_000),
        );
        let ui = TapUi::new(vec![ROW_CPU, CONFIRM_YES], vec![id.clone()]);
        let host = host_16gb();
        let proc = RecordingProc::scripted([gate_ok(&id, 384, 300_000_000)]);
        let http = FakeHttp::new(files);
        let vault = tmp();
        create_venv_python(vault.path());
        materialize(vault.path(), &id, HF_SHA);
        let report = tepochcalli::application::embedder_menu::run_phase6(
            &deps(&ui, &host, &proc, &http),
            vault.path(),
        )
        .unwrap_or_else(|err| panic!("the {tag} tag was not accepted: {err:?}"));
        assert_eq!(report.provider, "local");
        assert_eq!(report.model.as_deref(), Some(id.as_str()));
        assert!(
            !ui.captured()
                .iter()
                .any(|line| line.contains("E_MODEL_INVALID")),
            "the {tag} tag must pass the filter: {:?}",
            ui.captured()
        );
        assert_eq!(proc.calls().len(), 1, "the gate ran with {tag}");
    }
}

#[test]
fn non_embedding_returns_to_menu_without_config() {
    let id = "org/not-an-embedder";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}?blobs=true"),
        hf_meta(false, "text-generation", &["text-generation"], 1_000_000),
    );
    // Rejection on the first pass and "configure later" on the second.
    let ui = TapUi::new(vec![ROW_CPU, ROW_LATER], vec![id.to_string()]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("the menu recovers after rejecting the id");
    assert_eq!(report.provider, "none");
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("E_MODEL_INVALID")),
        "rejection must name the code: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config degradada");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
    assert!(!body.contains(id), "the rejected id never reaches config");
}

#[test]
fn gate_failure_propagates_typed_without_writing_config() {
    let ui = TapUi::new(
        vec![ROW_CPU, CONFIRM_YES],
        vec!["org/mystery-model".to_string()],
    );
    let host = host_16gb();
    let proc = FakeProc::scripted([gate_invalid()]);
    let http = http_meta("org/mystery-model", HF_SHA);
    let vault = tmp();
    create_venv_python(vault.path());
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("the rejected gate must propagate its cause");
    assert_eq!(err, WizardError::ModelLoadFailed);
    assert!(
        !config_path(vault.path()).exists(),
        "a rejected gate never writes config"
    );
}
