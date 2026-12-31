//! C5/S5: V-10 menu rows, device choice and Cancel (ADR-020 §4.1/§4.4/§4.5,
//! amendment 2026-12-03: the menu offers no models).
//!
//! No child and no network: real `tempfile` (D26), local fakes (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp`, `FakeHost`). Download-progress tests
//! live in S6.

// Shared fakes: this target reuses several of them.
mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::{gate_ok, host_16gb, FakeHost, FakeHttp, FakeProc, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{ask_cuda_device, Phase6Deps};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, GpuInfo, GpuVendor, Ui};

/// Local id typed by the test in V-11 and 40-hex SHA served by the fake API.
const LOCAL_ID: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const LOCAL_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";
/// V-10 rows with no GPU (host_16gb): CPU, API Key, Configure later.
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
