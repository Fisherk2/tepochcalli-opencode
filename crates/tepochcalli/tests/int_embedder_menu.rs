//! C5/S5: menú V-10 sin preselección, elección de modo de ejecución, guarda de
//! revisión SHA y filtro de etiquetas HF (ADR-020 §4.1/§4.4/§4.5, enmienda
//! 2026-12-03: el menú no ofrece modelos).
//!
//! Sin hijo y sin red: `tempfile` real (D26), fakes locales (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp`, `FakeHost`). Los tests de avance
//! de descarga viven en S6.

// Shared fakes: este target reutiliza varios de ellos.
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
use tepochcalli::domain::{CancelToken, EmbedderChoice, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, GpuInfo, GpuVendor, Ui};

/// Id local que el test teclea en V-11 y SHA de 40 hex que sirve la API falsa.
const LOCAL_ID: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const LOCAL_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";
/// `sha` que la API de HF devuelve en los fixtures de id libre.
const HF_SHA: &str = "1111111111111111111111111111111111111111";

/// Filas de V-10 sin GPU (host_16gb): CPU, API Key, Configurar después.
const ROW_CPU: usize = 0;
const ROW_API: usize = 1;
const ROW_LATER: usize = 2;
/// Con GPU la fila CUDA se intercala después de CPU.
const ROW_CUDA_WITH_GPU: usize = 1;
/// Con GPU la fila cuda:N va justo después de CUDA (misma `EmbedderChoice`).
const ROW_CUDA_N: usize = 2;
const ROW_CANCEL_NO_GPU: usize = 3;
/// Confirmación de descarga: fila 0 = «Sí».
const CONFIRM_YES: usize = 0;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para fixtures de C5")
}

/// Materializa el venv python (guard `is_file` del CLI compartido).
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

/// Snapshot que deja el gate real: `<models>/<slug>@<sha>/`.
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

/// Doble local de la API de HF con el `sha` controlado por el test.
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

/// `FakeHttp` con la metadata de `id` y el `sha` indicado. La URL lleva
/// `?blobs=true`, como la pide `probe_free_id`.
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
        // Ninguna prueba del menú dispara la cancelación (S4/S6).
        cancel: CancelToken::new(),
        non_interactive: false,
    }
}

fn empty_http() -> FakeHttp {
    FakeHttp::new(HashMap::new())
}

/// 16 GB y **sin** GPU: el caso del dueño sin acelerador.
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
        .expect("el menú debe mostrarse")
}

/// El device NO tiene segundo prompt: la fila de V-10 ya lo decide (H9).
fn assert_no_device_prompt(ui: &TapUi) {
    assert!(
        !ui.events().into_iter().any(|event| matches!(
            event,
            UiEvent::Select { ref prompt, .. } if prompt.contains("Dispositivo")
        )),
        "no se vuelve a preguntar el dispositivo: {:?}",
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
    .expect("elegir «configurar después» sigue siendo válido sin preselección");
    assert_eq!(report.provider, "none");

    let menu = menu_rows(&ui);
    assert!(
        menu.contains("default=18446744073709551615"),
        "el menú no debe preseleccionar fila alguna, got: {menu}"
    );
    // El prefijo `default=<centinela>` es del formato de captura del fake;
    // las FILAS (tras `::`) no pueden anunciar default ni preselección.
    let rows = menu
        .split_once("::")
        .expect("SELECT con filas")
        .1
        .to_lowercase();
    assert!(!rows.contains("default"), "sin texto «default»: {rows}");
    assert!(!rows.contains("por defecto"), "{rows}");
    assert_eq!(
        menu.split(" | ").count(),
        4,
        "sin GPU: CPU, API, después y cancelar, got: {menu}"
    );
}

/// ADR-020 (enmienda 2026-12-03): sin GPU la fila CUDA no existe; con GPU sí,
/// y su elección escribe `device = "cuda"` sin segundo prompt.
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
    .expect("«configurar después» cierra sin GPU");
    let menu = menu_rows(&ui);
    assert!(
        !menu.contains("CUDA"),
        "sin GPU no se ofrece una fila que no puede correr: {menu}"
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
    .expect("con GPU la fila CUDA existe y cierra el gate");
    assert_eq!(report.device.as_deref(), Some("cuda"));
    assert!(
        menu_rows(&ui).contains("CUDA [NVIDIA] — use the GPU"),
        "con GPU la fila CUDA ocupa la segunda posición: {}",
        menu_rows(&ui)
    );
    assert_no_device_prompt(&ui);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("device = \"cuda\""), "got:\n{body}");
}

/// S7: la fila cuda:N pide el índice N en el menú de V-10 y su valor llega
/// escrito a `tepochcalli.toml` como `device = "cuda:N"` — sin ningún otro
/// prompt de dispositivo (H9) y con el gate corriendo sobre ese device.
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
    .expect("cuda:1 con gate válido cierra F6");
    assert_eq!(
        report.device.as_deref(),
        Some("cuda:1"),
        "el índice tecleado viaja hasta el reporte"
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
        .expect("la fila cuda:N pide el índice N");
    assert_eq!(
        default.as_deref(),
        Some("0"),
        "el prompt de N se ofrece con default 0"
    );
    assert_no_device_prompt(&ui);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(
        body.contains("device = \"cuda:1\""),
        "el TOML guarda el cuda:N elegido: {body}"
    );
    assert!(
        menu_rows(&ui).contains("cuda:N [NVIDIA] — use a specific GPU"),
        "la fila cuda:N se ofrece con GPU: {}",
        menu_rows(&ui)
    );
}

/// S7: en el prompt de N solo vale un número SUELTO — `cuda:9` tecleado
/// completo se rechaza con panel y se vuelve a preguntar. El probe no
/// publica el nº de GPUs (`GpuInfo` no publica el nº de GPUs), así que no hay techo
/// numérico que validar: un `9` suelto es un `cuda:9` aceptado (mismo
/// criterio que `domain::is_valid_device`).
#[test]
fn ask_cuda_device_rechaza_cuda9_tecleado_y_repregunta_hasta_un_numero() {
    let ui = TapUi::new(vec![], vec!["cuda:9".to_string(), "1".to_string()]);
    assert_eq!(
        ask_cuda_device(&ui).expect("tras rechazar «cuda:9» y aceptar «1»"),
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
    assert_eq!(asks.len(), 2, "se re-pregunta tras el rechazo: {events:?}");
    let reject = events
        .iter()
        .position(
            |event| matches!(event, UiEvent::Panel { title, .. } if title == "Invalid GPU index"),
        )
        .expect("el rechazo se muestra en un panel");
    assert!(
        asks[0] < reject && reject < asks[1],
        "pedido → rechazo → re-pregunta: {events:?}"
    );

    // Sin GPU no hay fila que elegir: esa ruta ya la cubre
    // `cuda_row_exists_only_when_the_probe_saw_a_gpu` (sin GPU, sin fila).

    // Un N suelto no se rechaza: no hay conteo de GPUs contra el que medirlo.
    let suelto = TapUi::new(vec![], vec!["9".to_string()]);
    assert_eq!(ask_cuda_device(&suelto).expect("n suelto"), "cuda:9");
}

/// ADR-020 (enmienda 2026-12-03): `Cancelar` es la última fila y aborta con
/// `UserAborted` sin escribir nada.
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
    .expect_err("cancelar no completa F6");
    assert_eq!(
        err,
        WizardError::UserAborted,
        "cancelar es el aborto tipado"
    );
    assert!(
        ui.captured().iter().any(|line| line.ends_with("Cancel")),
        "la fila Cancelar se ofrece: {:?}",
        ui.captured()
    );
    assert!(
        !config_path(vault.path()).exists(),
        "cancelar no escribe config"
    );
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "cancelar no crea ni el runtime"
    );
    assert!(proc.calls().is_empty(), "cancelar no lanza el gate");
}

/// D8.2: la clasificación se emite en la confirmación PREVIA a la descarga, y
/// un «No» aborta sin config y sin snapshot — el gate (quien descarga) no
/// corre. El orden se mide sobre los eventos de la UI y sobre los spawns.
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
    .expect_err("«No» en la confirmación no completa F6");

    assert_eq!(err, WizardError::UserAborted, "aborto tipado, sin config");
    assert!(
        proc.calls().is_empty(),
        "el «No» ocurre antes del spawn del gate: {:?}",
        proc.calls()
    );
    assert!(
        !config_path(vault.path()).exists(),
        "«No» no escribe tepochcalli.toml"
    );
    assert!(
        !vault.path().join(".tepochcalli").join("models").exists(),
        "«No» no deja snapshot en models/"
    );

    // Orden: panel de recomendación ANTES del select de confirmación, y
    // ambos después del input del ID y antes de cualquier spawn.
    let events = ui.events();
    let panel_at = events
        .iter()
        .position(|event| {
            matches!(event, UiEvent::Panel { title, .. } if title == "Model recommendation")
        })
        .expect("la clasificación se emite");
    let confirm_at = events
        .iter()
        .position(|event| {
            matches!(event, UiEvent::Select { prompt, .. } if prompt.contains("Download the model"))
        })
        .expect("se pide la confirmación de descarga");
    let input_at = events
        .iter()
        .position(|event| matches!(event, UiEvent::Input { .. }))
        .expect("el id se teclea");
    assert!(
        input_at < panel_at && panel_at < confirm_at,
        "ID → clasificación → confirmación: {events:?}"
    );
    let UiEvent::Panel { body, .. } = &events[panel_at] else {
        unreachable!("panel localizado por título")
    };
    assert!(
        body.contains("Recommendation: ✅"),
        "un modelo ligero en 16 GB es recomendable: {body}"
    );

    // Y el select de confirmación no preselecciona ninguna fila.
    let UiEvent::Select {
        options, default, ..
    } = &events[confirm_at]
    else {
        unreachable!("select localizado por prompt")
    };
    assert_eq!(options, &vec!["Yes".to_string(), "No".to_string()]);
    assert_eq!(*default, tepochcalli::ports::NO_DEFAULT);
}

/// Un modelo estimado demasiado grande para el host sin GPU se anuncia ⛔ con
/// aviso (no bloqueo) en la confirmación previa a la descarga.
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
            // ~32 GB residentes (params × 4 B × 1.3) en un host de 16 GB.
            6_150_000_000,
        ),
    );
    // El «No» evita descargar el modelo enorme en el test.
    let ui = TapUi::new(vec![ROW_CPU, 1], vec![id.to_string()]);
    let host = host_without_gpu();
    let proc = RecordingProc::scripted([]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("«No» cierra sin descargar");
    assert_eq!(err, WizardError::UserAborted);
    let panel = ui
        .captured()
        .into_iter()
        .find(|line| line.starts_with("PANEL Model recommendation"))
        .expect("la clasificación se emite");
    assert!(panel.contains("⛔"), "not recommended: {panel}");
    assert!(
        panel.contains("no GPU detected") && panel.contains("warning"),
        "D8.3: aviso explícito, nunca bloqueo: {panel}"
    );
    assert!(proc.calls().is_empty(), "no se descargó nada");
    assert!(!config_path(vault.path()).exists());
}

/// Proxy de la fila CPU: el id tecleado en V-11 llega al gate con su SHA.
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
    .expect("CPU + id tecleado + gate válido cierra F6");
    LogSink::uninstall();
    assert_eq!(report.provider, "local");
    assert_eq!(report.model.as_deref(), Some(LOCAL_ID));
    assert_eq!(report.dims, Some(384));
    assert_eq!(report.rss_peak_bytes, Some(650_000_000));

    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "un solo gate: {calls:?}");
    let call = &calls[0];
    assert!(
        call.program.ends_with("python") || call.program.ends_with("python.exe"),
        "gate must run the venv interpreter, got: {}",
        call.program
    );
    assert_eq!(
        &call.args,
        &[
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
        "la config debe pinear la misma revisión que el snapshot: {body}"
    );
    assert_eq!(report.device.as_deref(), Some("cpu"));
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");
    // F7: el anuncio «Embedding OK» va por el seam de log, no por panel.
    let log = sink.text();
    assert!(
        log.contains("Embedding OK") && log.contains("measured"),
        "RSS del gate etiquetado como medido en el log:\n{log}"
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
    .expect("id libre con estimación y gate válido");
    assert_eq!(report.model.as_deref(), Some(id));
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("estimated") && line.contains("611")),
        "RAM estimada con procedencia: {:?}",
        ui.captured()
    );
    assert_eq!(
        &proc.calls()[0].args,
        &[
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
    // ADR-020 §4.4: filtro de SUGERENCIA, verificado con dobles locales; el
    // gate `test-embed` sigue siendo la verdad (no se descarga nada aquí).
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
        .unwrap_or_else(|err| panic!("la etiqueta {tag} no fue aceptada: {err:?}"));
        assert_eq!(report.provider, "local");
        assert_eq!(report.model.as_deref(), Some(id.as_str()));
        assert!(
            !ui.captured()
                .iter()
                .any(|line| line.contains("E_MODEL_INVALID")),
            "la etiqueta {tag} debe pasar el filtro: {:?}",
            ui.captured()
        );
        assert_eq!(proc.calls().len(), 1, "el gate corrió con {tag}");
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
    // Rechazo en la primera pasada y «configurar después» en la segunda.
    let ui = TapUi::new(vec![ROW_CPU, ROW_LATER], vec![id.to_string()]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("el menú se recupera tras rechazar el id");
    assert_eq!(report.provider, "none");
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("E_MODEL_INVALID")),
        "rechazo debe nombrar el código: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config degradada");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
    assert!(!body.contains(id), "el id rechazado nunca llega a config");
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
    .expect_err("el gate rechazado debe propagar su causa");
    assert_eq!(err, WizardError::ModelLoadFailed);
    assert!(
        !config_path(vault.path()).exists(),
        "un gate rechazado nunca escribe config"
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
    .expect("repo gated con token debe pasar el gate");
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
        "los repos gated avisan antes de descargar: {:?}",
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
    .expect("API Key no invoca el gate");
    assert_eq!(report.provider, "litellm");
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"litellm\""), "got:\n{body}");
    assert!(body.contains(secret), "la clave debe persistirse: {body}");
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
    .expect("configurar después no invoca el gate");
    assert_eq!(report.provider, "none");
    assert_eq!(report.model, None);
    assert_eq!(report.dims, None);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// ADR-020 (enmienda 2026-12-03): sin catálogo no hay SHA de reserva. Un id
/// libre cuya metadata no se puede leer (sin red) falla tipado y no escribe
/// `tepochcalli.toml`: `local` sin `revision` degradaba el runtime a `none`.
#[test]
fn local_pick_without_network_writes_no_config() {
    let ui = TapUi::new(vec![ROW_CPU, CONFIRM_YES], vec![LOCAL_ID.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(LOCAL_ID, 384, 1)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    // El gate real SÍ materializa el snapshot (hereda el default del vault sin
    // API): la verificación `slug@*` pasaría y la config se escribiría sin
    // `revision` — el bug que el guard cierra.
    materialize(vault.path(), LOCAL_ID, "sin-pin");
    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("sin API de HF no hay revisión que pinear");
    assert_eq!(
        err,
        WizardError::NetDownload,
        "la causa de red se conserva tipada (no se inventa un SHA)"
    );
    assert!(
        !config_path(vault.path()).exists(),
        "un local sin revisión no escribe config"
    );
    assert!(
        proc.calls().is_empty(),
        "ni siquiera se lanza el gate: {:?}",
        proc.calls()
    );
}

/// Un `sha` que no es commit de 40 hex tampoco pincha config: el rechazo es
/// del modelo (`E_MODEL_INVALID`) y vuelve al menú sin escribir.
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
    .expect("una revisión no-SHA vuelve al menú sin escribir");
    assert_eq!(report.provider, "none");
    assert!(
        proc.calls().is_empty(),
        "el gate no hizo spawn (cero descarga): {:?}",
        proc.calls()
    );
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("E_MODEL_INVALID")),
        "la razón del rechazo debe ser visible: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config degradada");
    assert!(
        !body.contains(LOCAL_ID),
        "el id rechazado no llega a config"
    );
    assert!(
        !body.contains("main"),
        "«main» nunca se pinea como revisión"
    );
    assert!(
        !body.contains("provider = \"local\""),
        "nunca queda un local sin SHA: {body}"
    );
}

/// `--resume` con F6 hecha no llama a `preselect_embedder`: el buzón queda
/// vacío y ninguna fila de la cola headless se consume en nombre del embedder.
#[test]
fn preselected_mailbox_is_single_read() {
    let ui = TapUi::new(vec![ROW_LATER], vec![]);
    let host = host_16gb();
    assert!(take_preselected().is_none(), "buzón vacío al empezar");
    preselect_embedder(&ui, &host).expect("«configurar después» preseleccionado");
    assert!(take_preselected().is_some(), "F6 toma la elección");
    assert!(take_preselected().is_none(), "una sola lectura");
}

/// V-14/V-11/V-12 respondidas ANTES de V-05: el buzón guarda la decisión sin
/// volver a preguntar y sin escribir nada en el vault.
#[test]
fn v14_v11_v12_llenan_el_buzon_sin_escribir_config() {
    let host = host_16gb();
    let ui = TapUi::new(vec![], vec![]);

    assert!(take_preselected().is_none(), "buzón vacío al empezar");
    preselect_choice(EmbedderChoice::ConfigureLater, &host);
    let later = take_preselected().expect("V-14 «configurar después»");
    assert_eq!(later.choice, EmbedderChoice::ConfigureLater);

    preselect_local_model("org/embed", "cpu", EmbedderChoice::LocalCpu, &host);
    let local = take_preselected().expect("V-11 respondida");
    assert_eq!(local.choice, EmbedderChoice::LocalCpu);
    let preset = local.preset.expect("ID local ya decidido");
    assert_eq!(preset.model, "org/embed");
    assert_eq!(preset.device, "cpu");
    assert!(preset.api_key.is_none(), "el local no lleva clave");
    assert!(preset.api_base.is_none(), "el local no lleva base");
    assert!(preset.last_probe.is_none(), "el local no lleva evidencia");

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
    let preset = api.preset.expect("ID y clave ya decididos");
    assert_eq!(preset.model, "go-embed");
    assert_eq!(
        preset.api_base.as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1"),
        "la base viaja en el buzón"
    );
    assert_eq!(preset.api_key.as_deref(), Some("clave-de-prueba"));
    assert_eq!(
        preset.last_probe,
        Some(tepochcalli::application::LastProbe {
            dims: 384,
            latency_ms: 42
        }),
        "la evidencia del probe viaja en el buzón"
    );
    assert!(
        ui.events().is_empty(),
        "ninguna de estas tres funciones pregunta a la UI"
    );
}

/// V-08: cambiar el device no descarga, no re-indexa y conserva el resto de
/// la config (modelo y clave) con permisos 600.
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
    assert_eq!(body.matches("device =").count(), 1, "sin filas duplicadas");
    assert_eq!(
        set_embedder_device(vault.path(), "cuda:0"),
        Ok(()),
        "idempotente"
    );
    assert_eq!(
        set_embedder_device(vault.path(), "gpu"),
        Err(WizardError::ModelInvalid),
        "un device inventado se rechaza en el borde"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config)
            .expect("metadata config")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "la config sigue con 600");
    }
}
