//! C5/S5: V-10 menu with no preselection, execution-mode choice, SHA
//! revision guard and HF tag filter (ADR-020 §4.1/§4.4/§4.5, amendment
//! 2026-12-03: the menu offers no models).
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
use tepochcalli::application::embedder_menu::{
    ask_cuda_device, preselect_choice, preselect_embedder, preselect_external_model,
    preselect_local_model, set_embedder_device, take_preselected, Phase6Deps,
};
use tepochcalli::application::{snapshot_rows, v11_options};
use tepochcalli::domain::{CancelToken, EmbedderChoice, WizardError};
use tepochcalli::ports::{
    cuda_unavailable_note, hardware_lines, CommandOutput, CommandRunner, GpuInfo, GpuProbeOutcome,
    GpuVendor, HostFacts, Ui,
};

/// Local id typed by the test in V-11 and 40-hex SHA served by the fake API.
const LOCAL_ID: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const LOCAL_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";
/// `sha` returned by the HF API in the free-id fixtures.
const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// V-10 rows with no GPU (host_16gb): CPU, API Key, Configure later.
const ROW_CPU: usize = 0;
const ROW_API: usize = 1;
const ROW_LATER: usize = 2;
/// With a GPU the CUDA row is interleaved after CPU.
const ROW_CUDA_WITH_GPU: usize = 1;
/// With a GPU the cuda:N row goes right after CUDA (same `EmbedderChoice`).
const ROW_CUDA_N: usize = 2;
const ROW_CANCEL_NO_GPU: usize = 3;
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

fn empty_http() -> FakeHttp {
    FakeHttp::new(HashMap::new())
}

/// 16 GB and **no** GPU: the owner's no-accelerator case.
fn host_without_gpu() -> FakeHost {
    FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new())
}

fn host_with_gpu() -> FakeHost {
    FakeHost::new(
        Some(16.0),
        Some(16.0),
        Some(100.0),
        vec![GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: None,
            gfx_arch: None,
        }],
    )
}

fn menu_rows(ui: &TapUi) -> String {
    ui.captured()
        .into_iter()
        .find(|line| line.contains("Embedding provider"))
        .expect("the menu must be shown")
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

#[test]
fn el_menu_de_embedder_no_preselecciona_ninguna_fila() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("choosing 'configure later' remains valid with no preselection");
    assert_eq!(report.provider, "none");

    let menu = menu_rows(&ui);
    assert!(
        menu.contains("default=18446744073709551615"),
        "the menu must not preselect any row, got: {menu}"
    );
    // The `default=<sentinel>` prefix belongs to the fake's capture format;
    // the ROWS (after `::`) cannot announce a default nor a preselection.
    let rows = menu
        .split_once("::")
        .expect("SELECT with rows")
        .1
        .to_lowercase();
    assert!(!rows.contains("default"), "no 'default' text: {rows}");
    assert!(!rows.contains("por defecto"), "{rows}");
    assert_eq!(
        menu.split(" | ").count(),
        4,
        "no GPU: CPU, API, later and cancel, got: {menu}"
    );
}

/// ADR-020 (amendment 2026-12-03): with no GPU the CUDA row does not exist; with a GPU it does,
/// and its choice writes `device = "cuda"` with no second prompt.
#[test]
fn cuda_row_exists_only_when_the_probe_saw_a_gpu() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_without_gpu();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("'configure later' closes with no GPU");
    let menu = menu_rows(&ui);
    assert!(
        !menu.contains("CUDA"),
        "with no GPU no unusable row is offered: {menu}"
    );

    let ui = TapUi::new(
        vec![ROW_CUDA_WITH_GPU, CONFIRM_YES],
        vec![LOCAL_ID.to_string()],
    );
    let host = host_with_gpu();
    let proc = FakeProc::scripted([gate_ok(LOCAL_ID, 384, 650_000_000)]);
    let http = http_meta(LOCAL_ID, LOCAL_SHA);
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), LOCAL_ID, LOCAL_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("with a GPU the CUDA row exists and closes the gate");
    assert_eq!(report.device.as_deref(), Some("cuda"));
    assert!(
        menu_rows(&ui).contains("CUDA [NVIDIA] — use the GPU"),
        "with a GPU the CUDA row takes the second position: {}",
        menu_rows(&ui)
    );
    assert_no_device_prompt(&ui);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("device = \"cuda\""), "got:\n{body}");
}

/// S7: the cuda:N row asks for index N in the V-10 menu and its value reaches
/// `tepochcalli.toml` written as `device = "cuda:N"` — with no other
/// device prompt (H9) and with the gate running over that device.
#[test]
fn cuda_n_row_escribe_el_indice_elegido_en_el_toml() {
    let ui = TapUi::new(
        vec![ROW_CUDA_N, CONFIRM_YES],
        vec!["1".to_string(), LOCAL_ID.to_string()],
    );
    let host = host_with_gpu();
    let proc = RecordingProc::scripted([gate_ok(LOCAL_ID, 384, 650_000_000)]);
    let http = http_meta(LOCAL_ID, LOCAL_SHA);
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), LOCAL_ID, LOCAL_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("cuda:1 with a valid gate closes F6");
    assert_eq!(
        report.device.as_deref(),
        Some("cuda:1"),
        "the typed index travels to the report"
    );
    let default = ui
        .events()
        .into_iter()
        .find_map(|event| match event {
            UiEvent::Input { prompt, default } if prompt == "GPU index N for cuda:N" => {
                Some(default)
            }
            _ => None,
        })
        .expect("the cuda:N row asks for index N");
    assert_eq!(
        default.as_deref(),
        Some("0"),
        "the N prompt is offered with default 0"
    );
    assert_no_device_prompt(&ui);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(
        body.contains("device = \"cuda:1\""),
        "the TOML stores the chosen cuda:N: {body}"
    );
    assert!(
        menu_rows(&ui).contains("cuda:N [NVIDIA] — use a specific GPU"),
        "the cuda:N row is offered with a GPU: {}",
        menu_rows(&ui)
    );
}

/// S7: in the N prompt only a LOOSE number is valid — a fully typed `cuda:9`
/// is rejected with a panel and asked again. The probe does not
/// publish the GPU count (`GpuInfo` does not publish the GPU count), so there is no
/// numeric ceiling to validate: a loose `9` is an accepted `cuda:9` (same
/// criterion as `domain::is_valid_device`).
#[test]
fn ask_cuda_device_rechaza_cuda9_tecleado_y_repregunta_hasta_un_numero() {
    let ui = TapUi::new(vec![], vec!["cuda:9".to_string(), "1".to_string()]);
    assert_eq!(
        ask_cuda_device(&ui).expect("after rejecting 'cuda:9' and accepting '1'"),
        "cuda:1"
    );
    let events = ui.events();
    let asks: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| {
            matches!(event, UiEvent::Input { prompt, .. } if prompt == "GPU index N for cuda:N")
        })
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        asks.len(),
        2,
        "it is re-asked after the rejection: {events:?}"
    );
    let reject = events
        .iter()
        .position(
            |event| matches!(event, UiEvent::Panel { title, .. } if title == "Invalid GPU index"),
        )
        .expect("the rejection is shown in a panel");
    assert!(
        asks[0] < reject && reject < asks[1],
        "pedido → rechazo → re-pregunta: {events:?}"
    );

    // With no GPU there is no row to choose: that path is already covered by
    // `cuda_row_exists_only_when_the_probe_saw_a_gpu` (no GPU, no row).

    // A loose N is not rejected: there is no GPU count to measure it against.
    let suelto = TapUi::new(vec![], vec!["9".to_string()]);
    assert_eq!(ask_cuda_device(&suelto).expect("n suelto"), "cuda:9");
}

/// ADR-020 (amendment 2026-12-03): `Cancel` is the last row and aborts with
/// `UserAborted` writing nothing.
#[test]
fn cancelar_aborta_typed_sin_escrituras() {
    let ui = TapUi::new(vec![ROW_CANCEL_NO_GPU], vec![]);
    let host = host_without_gpu();
    let proc = RecordingProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("cancelling does not complete F6");
    assert_eq!(err, WizardError::UserAborted, "cancel is the typed abort");
    assert!(
        ui.captured().iter().any(|line| line.ends_with("Cancel")),
        "the Cancel row is offered: {:?}",
        ui.captured()
    );
    assert!(
        !config_path(vault.path()).exists(),
        "cancelling writes no config"
    );
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "cancelling does not even create the runtime"
    );
    assert!(
        proc.calls().is_empty(),
        "cancelling does not launch the gate"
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

/// `--resume` with F6 done does not call `preselect_embedder`: the mailbox stays
/// empty and no headless-queue row is consumed on the embedder's behalf.
#[test]
fn preselected_mailbox_is_single_read() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_16gb();
    assert!(take_preselected().is_none(), "empty mailbox at start");
    preselect_embedder(&ui, &host).expect("'configure later' preselected");
    assert!(take_preselected().is_some(), "F6 takes the choice");
    assert!(take_preselected().is_none(), "a single read");
}

/// V-14/V-11/V-12 answered BEFORE V-05: the mailbox stores the decision with no
/// re-asking and writing nothing to the vault.
#[test]
fn v14_v11_v12_llenan_el_buzon_sin_escribir_config() {
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);

    assert!(take_preselected().is_none(), "empty mailbox at start");
    preselect_choice(EmbedderChoice::ConfigureLater, &host);
    let later = take_preselected().expect("V-14 'configure later'");
    assert_eq!(later.choice, EmbedderChoice::ConfigureLater);

    preselect_local_model("org/embed", "cpu", EmbedderChoice::LocalCpu, &host);
    let local = take_preselected().expect("V-11 respondida");
    assert_eq!(local.choice, EmbedderChoice::LocalCpu);
    let preset = local.preset.expect("local ID already decided");
    assert_eq!(preset.model, "org/embed");
    assert_eq!(preset.device, "cpu");
    assert!(preset.api_key.is_none(), "the local carries no key");
    assert!(preset.api_base.is_none(), "the local carries no base");
    assert!(preset.last_probe.is_none(), "the local carries no evidence");

    preselect_external_model(
        "go-embed",
        Some("https://opencode.ai/inference/go/openai/v1"),
        "clave-de-prueba",
        Some(tepochcalli::application::LastProbe {
            dims: 384,
            latency_ms: 42,
        }),
        &host,
    );
    let api = take_preselected().expect("V-12 respondida");
    assert_eq!(api.choice, EmbedderChoice::ExternalApi);
    let preset = api.preset.expect("ID and key already decided");
    assert_eq!(preset.model, "go-embed");
    assert_eq!(
        preset.api_base.as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1"),
        "the base travels in the mailbox"
    );
    assert_eq!(preset.api_key.as_deref(), Some("clave-de-prueba"));
    assert_eq!(
        preset.last_probe,
        Some(tepochcalli::application::LastProbe {
            dims: 384,
            latency_ms: 42
        }),
        "the probe evidence travels in the mailbox"
    );
    assert!(
        ui.events().is_empty(),
        "none of these three functions asks the UI"
    );
}

/// TD-92 (V-08): a `cuda*` device over a CPU torch venv is rejected typed
/// and the config stays byte-identical; with a GPU torch dist-info the
/// same change passes (fake capable).
#[test]
fn v08_rechaza_cuda_sobre_torch_cpu_y_acepta_sobre_torch_gpu() {
    let vault_with = |dist: &str| {
        let vault = tmp();
        let site = vault
            .path()
            .join(".tepochcalli/venv/lib/python3.12/site-packages");
        std::fs::create_dir_all(site.join(dist)).expect("dist-info");
        let config = vault.path().join(".tepochcalli/tepochcalli.toml");
        std::fs::write(
            &config,
            "[embedding]\nprovider = \"local\"\nmodel = \"org/embed\"\ndevice = \"cpu\"\n",
        )
        .expect("config fixture");
        (vault, config)
    };
    let (vault, config) = vault_with("torch-2.14.1+cpu.dist-info");
    let before = std::fs::read_to_string(&config).expect("config");
    assert_eq!(
        set_embedder_device(vault.path(), "cuda:0"),
        Err(WizardError::PhaseFailed),
        "cuda over cpu torch never persists"
    );
    assert_eq!(
        std::fs::read_to_string(&config).expect("config intacta"),
        before,
        "config untouched on rejection"
    );
    let (vault, config) = vault_with("torch-2.14.1+cu130.dist-info");
    set_embedder_device(vault.path(), "cuda:0").expect("cuda over cu130 torch passes (fake)");
    assert!(std::fs::read_to_string(&config)
        .expect("config")
        .contains("device = \"cuda:0\""));
}

/// V-08: changing the device does not download, does not re-index and preserves the rest of
/// the config (model and key) with 600 permissions.
#[test]
fn v08_cambia_solo_el_device_y_conserva_la_config() {
    let vault = tmp();
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime dir");
    let config = runtime.join("tepochcalli.toml");
    std::fs::write(
        &config,
        "[embedding]\nprovider = \"local\"\nmodel = \"org/embed\"\ndevice = \"cpu\"\napi_key = \"clave-de-prueba\"\n",
    )
    .expect("config fixture");

    set_embedder_device(vault.path(), "cuda:0").expect("device reescrito");
    let body = std::fs::read_to_string(&config).expect("config tras V-08");
    assert!(body.contains("device = \"cuda:0\""), "{body}");
    assert!(body.contains("model = \"org/embed\""), "{body}");
    assert!(body.contains("api_key = \"clave-de-prueba\""), "{body}");
    assert_eq!(body.matches("device =").count(), 1, "no duplicated rows");
    assert_eq!(
        set_embedder_device(vault.path(), "cuda:0"),
        Ok(()),
        "idempotente"
    );
    assert_eq!(
        set_embedder_device(vault.path(), "gpu"),
        Err(WizardError::ModelInvalid),
        "an invented device is rejected at the edge"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config)
            .expect("metadata config")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the config stays at 600");
    }
}

/// S3b/S3c (ADR-020/023/036 Amendments 2026-12-29): V-11 rows render
/// `<hf-id> @ <sha7> (<weight>) [(active)]` with the preferred-format
/// weight labelled "Weights" (duplicate formats never count), `NO_DEFAULT`
/// (no preselection wording), plus the typed/cancel rows.
#[test]
fn v11_rows_render_preferred_weights_active_and_no_default() {
    let vault = tmp();
    let models = vault.path().join(".tepochcalli/models");
    let sha_new = "2222222222222222222222222222222222222222";
    let sha_old = "1111111111111111111111111111111111111111";
    for (slug, sha, safetensors, bin) in [
        ("BAAI__bge-m3", sha_new, 1_500_000usize, 9_999usize),
        ("paraphrase-multilingual-MiniLM-L12-v2", sha_old, 10, 0),
    ] {
        let dir = models.join(format!("{slug}@{sha}"));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; safetensors])
            .expect("weights fixture");
        if bin > 0 {
            std::fs::write(dir.join("pytorch_model.bin"), vec![7u8; bin])
                .expect("duplicate-format fixture");
        }
    }
    let entries = tepochcalli::application::list_snapshots(&models);
    let rows = snapshot_rows(&entries, Some("BAAI/bge-m3"), Some(sha_new));
    assert_eq!(
        rows,
        [
            "BAAI/bge-m3 @ 2222222 (Weights 1.43 MiB) (active)",
            "paraphrase-multilingual-MiniLM-L12-v2 @ 1111111 (Weights 10 B)",
        ],
        "preferred weight only (1.43 MiB, never the raw sum with pytorch_model.bin)"
    );
    assert!(
        rows.iter().all(|row| row.contains("Weights")),
        "labelled Weights: {rows:?}"
    );
    assert!(
        rows.iter()
            .all(|row| !row.to_lowercase().contains("default")),
        "NO_DEFAULT: {rows:?}"
    );
    let options = v11_options(&entries, Some("BAAI/bge-m3"), Some(sha_new));
    assert_eq!(options.len(), 4);
    assert_eq!(options[2], "Type a new HuggingFace ID");
    assert_eq!(options[3], "Cancel");
}

/// S3c: a persisted `cuda*` device with no NVIDIA GPU is annotated
/// unavailable (visible text, reason shown); `gpu_probe` tool-absent vs
/// probe-failed render honestly and never both claim "no GPU detected".
#[test]
fn cuda_persisted_without_nvidia_is_annotated_and_probe_outcomes_are_honest() {
    let no_gpu = HostFacts {
        ram_total_gb: Some(16.0),
        ram_available_gb: Some(16.0),
        ..Default::default()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &no_gpu).as_deref(),
        Some("cuda:0 unavailable: no NVIDIA GPU detected")
    );
    assert_eq!(cuda_unavailable_note("cpu", &no_gpu), None);
    let with_nvidia = HostFacts {
        gpus: vec![GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: None,
            gfx_arch: None,
        }],
        ..no_gpu.clone()
    };
    assert_eq!(cuda_unavailable_note("cuda:0", &with_nvidia), None);
    let with_amd = HostFacts {
        gpus: vec![GpuInfo {
            name: "amd".to_string(),
            vendor: GpuVendor::Amd,
            compute_capability: None,
            gfx_arch: Some("gfx1100".to_string()),
        }],
        gpu_probe_outcome: GpuProbeOutcome::Detected,
        ..no_gpu.clone()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &with_amd),
        None,
        "ROCm persists `cuda` (ADR-028): an AMD GPU backs the device"
    );

    let failed = HostFacts {
        gpu_probe_outcome: GpuProbeOutcome::Failed,
        ..no_gpu.clone()
    };
    assert_eq!(
        cuda_unavailable_note("cuda:0", &failed).as_deref(),
        Some(
            "cuda:0 unavailable: GPU probe failed \
             (nvidia-smi/rocm-smi present but no usable output)"
        ),
        "a failed probe is never reported as no NVIDIA GPU"
    );
    let failed_lines = hardware_lines(&failed).join("\n");
    assert!(
        failed_lines.contains("GPU probe failed"),
        "honest failure:\n{failed_lines}"
    );
    assert!(
        !failed_lines.contains("no GPU detected"),
        "a failed probe never claims no GPU:\n{failed_lines}"
    );
    let absent_lines = hardware_lines(&no_gpu).join("\n");
    assert!(
        absent_lines.contains("VRAM: no GPU detected"),
        "absent tool:\n{absent_lines}"
    );
}
