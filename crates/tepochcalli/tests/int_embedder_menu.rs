//! C5/S5: menú D7.1 sin preselección, badge por peso + hardware, guarda de
//! revisión SHA y filtro de etiquetas HF (ADR-020 §4.1/§4.4/§4.5).
//!
//! Sin hijo y sin red: `tempfile` real (D26), fakes locales (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp`, `FakeHost`). Los tests de avance
//! de descarga viven en S6.

// Shared fakes: este target reutiliza varios de ellos.
mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::{gate_ok, host_16gb, FakeHost, FakeHttp, FakeProc, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{preselect_embedder, take_preselected, Phase6Deps};
use tepochcalli::config::{catalog_rows, parse_presets};
use tepochcalli::domain::{is_sha40_revision, CancelToken, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, GpuInfo, Ui};

/// Los dos presets embebidos y su SHA pineada (espejo de `presets.toml`).
const MINILM: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const MINILM_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";
const BGE: &str = "BAAI/bge-m3";
const BGE_SHA: &str = "5617a9f61b028005a4858fdac845db406aefb181";
/// `sha` que la API de HF devuelve en los fixtures de id libre.
const HF_SHA: &str = "1111111111111111111111111111111111111111";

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

fn config_path(vault: &Path) -> PathBuf {
    vault
        .join(".tepochcalli")
        .join("config")
        .join("tepochcalli.toml")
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
    FakeHost::new(Some(16.0), Some(16.0), Some(100.0), None)
}

fn device_select(ui: &TapUi) -> (Vec<String>, usize) {
    ui.events()
        .into_iter()
        .find_map(|event| match event {
            UiEvent::Select {
                prompt,
                options,
                default,
            } if prompt.contains("Dispositivo") => Some((options, default)),
            _ => None,
        })
        .expect("el menú de dispositivo debe preguntarse")
}

fn menu_rows(ui: &TapUi) -> String {
    ui.captured()
        .into_iter()
        .find(|line| line.contains("Embedding provider"))
        .expect("el menú debe mostrarse")
}

#[test]
fn el_menu_de_embedder_no_preselecciona_ninguna_fila() {
    let ui = TapUi::new(vec![4], vec![]);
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
    assert_eq!(menu.split(" | ").count(), 5, "5 salidas, got: {menu}");
}

#[test]
fn el_catalogo_no_exponia_default_ni_flag() {
    let toml = include_str!("../src/config/presets.toml");
    assert!(
        !toml.contains("recommended_flag"),
        "la flag salió del contrato"
    );
    assert!(
        !toml.contains("(default)"),
        "ningún nombre anuncia un default"
    );

    let presets = parse_presets().expect("catálogo embebido válido");
    let (first, second) = catalog_rows(&presets).expect("dos filas de catálogo");
    assert_eq!(first.name, "MiniLM multilingüe");
    assert_eq!(second.name, "BGE-M3 (GPU)");
    assert!(is_sha40_revision(&first.revision));
    assert!(is_sha40_revision(&second.revision));
}

#[test]
fn badge_recomendable_refleja_peso_y_hardware() {
    let ui = TapUi::new(vec![4], vec![]);
    let host = host_without_gpu();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("path 5 sin gate");
    let rows = menu_rows(&ui);
    assert!(
        rows.contains("MiniLM multilingüe Recomendable: ✅"),
        "preset ligero con RAM holgada: {rows}"
    );
    assert!(
        rows.contains("BGE-M3 (GPU) Recomendable: ⛔")
            && rows.contains("GPU no detectada: aviso, no bloqueo"),
        "GPU requerida sin GPU ⇒ ⛔ + aviso, nunca bloqueo: {rows}"
    );

    // Con GPU y RAM justa, el mismo preset pesado pasa a ⚠️ (viable).
    let ui = TapUi::new(vec![4], vec![]);
    let host = FakeHost::new(
        Some(3.5),
        Some(3.5),
        Some(100.0),
        Some(GpuInfo {
            name: "nvidia".to_string(),
        }),
    );
    tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("path 5 sin gate");
    assert!(
        menu_rows(&ui).contains("BGE-M3 (GPU) Recomendable: ⚠️"),
        "badge debe moverse con el hardware: {}",
        menu_rows(&ui)
    );
}

#[test]
fn path1_ok_writes_local_config_after_gate() {
    let ui = TapUi::new(vec![0, 0], vec![]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(MINILM, 384, 650_000_000)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), MINILM, MINILM_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("path 1 con gate válido debe cerrar F6");
    assert_eq!(report.provider, "local");
    assert_eq!(report.model.as_deref(), Some(MINILM));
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
            MINILM,
            "--revision",
            MINILM_SHA
        ]
    );
    assert!(
        call.env
            .iter()
            .any(|(k, v)| k == "HF_HOME" && v.contains(".tepochcalli")),
        "gate must sandbox the model cache under the vault, got: {:?}",
        call.env
    );

    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"local\""), "got:\n{body}");
    assert!(
        body.contains(&format!("model = \"{MINILM}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{MINILM_SHA}\"")),
        "la config debe pinear la misma revisión que el snapshot: {body}"
    );
    assert_eq!(report.device.as_deref(), Some("cpu"));
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");
    assert!(
        ui.captured().iter().any(|line| line.contains("medido")),
        "RSS del gate etiquetado como medido: {:?}",
        ui.captured()
    );
}

#[test]
fn path2_ok_writes_large_preset() {
    let ui = TapUi::new(vec![1, 0], vec![]);
    let host = host_16gb();
    let proc = FakeProc::scripted([gate_ok(BGE, 1024, 3_000_000_000)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), BGE, BGE_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("path 2 con gate válido debe cerrar F6");
    assert_eq!(report.provider, "local");
    assert_eq!(report.model.as_deref(), Some(BGE));
    assert_eq!(report.dims, Some(1024));
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains(&format!("model = \"{BGE}\"")), "got:\n{body}");
    assert!(
        body.contains(&format!("revision = \"{BGE_SHA}\"")),
        "got:\n{body}"
    );
}

#[test]
fn path3_free_id_estimates_then_gates_ok() {
    let id = "sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}"),
        hf_meta(
            false,
            "sentence-similarity",
            &["sentence-transformers"],
            117_600_000,
        ),
    );
    let ui = TapUi::new(vec![2, 0], vec![id.to_string()]);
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
    .expect("path 3 con estimación y gate válido");
    assert_eq!(report.model.as_deref(), Some(id));
    assert!(
        ui.captured()
            .iter()
            .any(|line| line.contains("estimado") && line.contains("611")),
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
            HF_SHA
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
fn path3_las_cuatro_etiquetas_hf_pasan_el_filtro() {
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
            format!("https://huggingface.co/api/models/{id}"),
            hf_meta(false, "feature-extraction", &[tag], 50_000_000),
        );
        let ui = TapUi::new(vec![2, 0], vec![id.clone()]);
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
fn path3_non_embedding_returns_to_menu_without_config() {
    let id = "org/not-an-embedder";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}"),
        hf_meta(false, "text-generation", &["text-generation"], 1_000_000),
    );
    let ui = TapUi::new(vec![2, 4], vec![id.to_string()]);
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
fn path3_gate_failure_propagates_typed_without_writing_config() {
    let ui = TapUi::new(vec![2, 0], vec!["org/mystery-model".to_string()]);
    let host = host_16gb();
    let proc = FakeProc::scripted([gate_invalid()]);
    let http = empty_http();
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
fn path3_gated_repo_asks_token_and_passes_it_to_gate_env() {
    let id = "org/gated-model";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}"),
        hf_meta(
            true,
            "sentence-similarity",
            &["sentence-transformers"],
            50_000_000,
        ),
    );
    let token = "hf-test-token-never-logged";
    let ui = TapUi::new(vec![2, 0], vec![id.to_string(), token.to_string()]);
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
fn path4_key_lands_only_in_gitignored_config() {
    let secret = "sk-test-4f8a2c9e-key-must-never-leak";
    let ui = TapUi::new(
        vec![3],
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
    .expect("path 4 no invoca el gate");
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
fn path5_skips_gate_and_writes_none() {
    let ui = TapUi::new(vec![4], vec![]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = empty_http();
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("path 5 sin gate");
    assert_eq!(report.provider, "none");
    assert_eq!(report.model, None);
    assert_eq!(report.dims, None);
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// H9 / ADR-015 §4.1: sin GPU el dispositivo no ofrece `cuda`, dice por qué y
/// la fila preseleccionada sigue siendo `cpu` (no es un default de embedder).
#[test]
fn device_without_gpu_offers_only_cpu_and_shows_the_reason() {
    let ui = TapUi::new(vec![0, 0], vec![]);
    let host = host_without_gpu();
    let proc = FakeProc::scripted([gate_ok(MINILM, 384, 650_000_000)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), MINILM, MINILM_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("sin GPU el camino 1 sigue siendo válido con cpu");

    assert_eq!(report.device.as_deref(), Some("cpu"));
    let (options, default) = device_select(&ui);
    assert_eq!(options, vec!["cpu".to_string()], "sin GPU: solo cpu");
    assert_eq!(default, 0, "cpu va preseleccionado en el menú de device");
    assert!(
        ui.captured().iter().any(|line| line
            == "PANEL Dispositivo de inferencia :: \
                GPU no detectada: cuda no se ofrece en este equipo (puedes forzarla en el TOML)."),
        "la razón debe ser visible antes de elegir: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");
}

/// H9 / ADR-015 §4.1: con GPU la fila `cuda` existe y la elección llega al TOML.
#[test]
fn device_with_gpu_offers_cuda_and_writes_the_choice() {
    let ui = TapUi::new(vec![0, 1], vec![]);
    let host = FakeHost::new(
        Some(16.0),
        Some(16.0),
        Some(100.0),
        Some(GpuInfo {
            name: "nvidia".to_string(),
        }),
    );
    let proc = FakeProc::scripted([gate_ok(MINILM, 384, 650_000_000)]);
    let http = empty_http();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), MINILM, MINILM_SHA);
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("con GPU el camino 1 acepta cuda");

    assert_eq!(report.device.as_deref(), Some("cuda"));
    let (options, default) = device_select(&ui);
    assert_eq!(options, vec!["cpu".to_string(), "cuda".to_string()]);
    assert_eq!(
        default, 0,
        "el catálogo sugiere cpu: sin autoselección de GPU"
    );
    assert!(
        !ui.captured()
            .iter()
            .any(|line| line.contains("GPU no detectada")),
        "con GPU no hay razón que mostrar: {:?}",
        ui.captured()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config written");
    assert!(body.contains("device = \"cuda\""), "got:\n{body}");
}

/// `--resume` con F6 hecha no llama a `preselect_embedder`: el buzón queda
/// vacío y ninguna fila de la cola headless se consume en nombre del embedder.
#[test]
fn preselected_mailbox_is_single_read() {
    let ui = TapUi::new(vec![4], vec![]);
    let host = host_16gb();
    assert!(take_preselected().is_none(), "buzón vacío al empezar");
    preselect_embedder(&ui, &host).expect("path 5 preseleccionado por el usuario");
    assert!(take_preselected().is_some(), "F6 toma la elección");
    assert!(take_preselected().is_none(), "una sola lectura");
}

/// ADR-020 §4.5 / C5-T3: una revisión que no es SHA de 40 hex se rechaza en el
/// borde del gate, ANTES de spawn (primer connect de descarga). El doble local
/// registra cualquier llamada: cero llamadas = cero descarga.
#[test]
fn revision_no_sha_no_llega_a_red() {
    let id = "org/sha-no-hex";
    let mut files = HashMap::new();
    files.insert(
        format!("https://huggingface.co/api/models/{id}"),
        hf_meta_with_sha(
            false,
            "sentence-similarity",
            &["embeddings"],
            "main",
            50_000_000,
        ),
    );
    // Rechazo en la primera pasada y "configurar después" en la segunda.
    let ui = TapUi::new(vec![2, 4], vec![id.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([]);
    let http = FakeHttp::new(files);
    let vault = tmp();
    let report = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect("una revisión no-SHA vuelve al menú sin descargar");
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
        !body.contains(id),
        "la revisión inválida nunca llega a config"
    );
    assert!(
        !body.contains("main"),
        "«main» nunca se pinea como revisión"
    );
}
