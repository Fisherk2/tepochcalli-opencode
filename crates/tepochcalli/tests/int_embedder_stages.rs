//! S5: Change Embedder C1–C3 y Delete D1–D3 (ADR-023 §4.5, acumulación).
//!
//! Tier `int_`: FS real (`tempfile`) y fakes de los ports (`RecordingProc`
//! como subprocess `uvx`, `FakeHttp` para la metadata HF, `TapUi` para los
//! paneles); ningún test spawnea el binario. La acumulación se prueba con el
//! snapshot viejo intacto tras el cambio; el HEAD ya materializado, con cero
//! llamadas al subprocess.

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use common::{host_16gb, FakeHost, FakeHttp, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{preselect_choice, preselect_model};
use tepochcalli::application::{
    format_gb, list_snapshots, run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, MenuAction, Stage, WizardError};
use tepochcalli::ports::{CommandOutput, MenuView, Progress, ProgressSpec, Ui};

const OLD_MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const NEW_MODEL: &str = "BAAI/bge-m3";
const OLD_SHA: &str = "1111111111111111111111111111111111111111";
const NEW_SHA: &str = "2222222222222222222222222222222222222222";
const HF_API: &str = "https://huggingface.co/api/models/";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para fixtures de S5")
}

/// Vault con TOML local y snapshots materializados `<slug>@<sha>` con un
/// fichero de pesos (el peso sale de la metadata, no de ningún hash).
fn vault_with(model: &str, snapshots: &[(&str, &str, usize)]) -> tempfile::TempDir {
    let vault = tmp();
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"local\"\nmodel = \"{model}\"\ndevice = \"cpu\"\n"),
    )
    .expect("config fixture");
    for (id, sha, bytes) in snapshots {
        let dir = rt
            .join("models")
            .join(format!("{}@{sha}", id.replace('/', "__")));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; *bytes]).expect("weights fixture");
    }
    vault
}

fn old_vault() -> tempfile::TempDir {
    vault_with(OLD_MODEL, &[(OLD_MODEL, OLD_SHA, 2_500_000)])
}

fn ok(stdout: &str) -> Result<CommandOutput, WizardError> {
    Ok(CommandOutput {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

/// Metadata HF mínima que pasa el pre-filtro de etiquetas (id de embeddings
/// con SHA pineado). La URL lleva `?blobs=true`.
fn hf_meta(sha: &str) -> String {
    format!(
        "{{\"gated\":false,\"sha\":\"{sha}\",\"pipeline_tag\":\"sentence-similarity\",\
          \"tags\":[\"sentence-transformers\"],\
          \"safetensors\":{{\"parameters\":{{\"total\":50000000}}}},\
          \"siblings\":[{{\"rfilename\":\"model.safetensors\",\"size\":200000000}}]}}"
    )
}

fn http_serving(id: &str, sha: &str) -> FakeHttp {
    FakeHttp::new(HashMap::from([(
        format!("{HF_API}{id}?blobs=true"),
        hf_meta(sha).as_bytes().to_vec(),
    )]))
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a RecordingProc,
    http: &'a FakeHttp,
) -> ChangeDeps<'a> {
    ChangeDeps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
    }
}

fn confirmed() -> ChangeOptions {
    ChangeOptions { confirm: true }
}

fn panels(ui: &TapUi) -> Vec<(String, String)> {
    ui.events()
        .iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, body } => Some((title.clone(), body.clone())),
            _ => None,
        })
        .collect()
}

fn bodies(ui: &TapUi) -> String {
    panels(ui)
        .into_iter()
        .map(|(_, body)| body)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `Ui` que además captura la spec y el contador de la pantalla de hitos
/// (mismo patrón que `e2e_ui::StagesUi`), delegando el resto en `TapUi`: lo
/// que aserta es la DECLARACIÓN de hitos del producto, no el render.
struct StagesTap {
    inner: TapUi,
    specs: RefCell<Vec<ProgressSpec>>,
    done: RefCell<Vec<usize>>,
}

impl StagesTap {
    fn new() -> Self {
        Self {
            inner: TapUi::new(vec![], vec![]),
            specs: RefCell::new(Vec::new()),
            done: RefCell::new(Vec::new()),
        }
    }
}

impl Default for StagesTap {
    fn default() -> Self {
        Self::new()
    }
}

impl Ui for StagesTap {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        self.inner.panel(title, body);
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
    }

    fn run_stages(
        &self,
        spec: &ProgressSpec,
        _cancel: &CancelToken,
        work: &mut dyn FnMut(&Progress),
    ) {
        let progress = Progress::new(spec.steps);
        work(&progress);
        self.specs.borrow_mut().push(spec.clone());
        self.done.borrow_mut().push(progress.done());
    }
}

/// C1 lista nombre, directorio y peso en GB con badge `update` (solo
/// metadata, sin spawns); el panel marca el activo.
#[test]
fn c1_lists_snapshots_with_badges_without_spawning() {
    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    let entries = list_snapshots(&models);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].name,
        format!("{OLD_MODEL}@{OLD_SHA}"),
        "el snapshot es `<slug>@<sha>`"
    );
    assert_eq!(
        entries[0].dir,
        models.join(format!("{OLD_MODEL}@{OLD_SHA}"))
    );
    assert_eq!(entries[0].bytes, 2_500_000);
    assert_eq!(format_gb(2_500_000), "0.00 GB");
    assert_eq!(format_gb(1_500_000_000), "1.50 GB");
}

/// C2 acumula: el snapshot viejo sobrevive y el TOML apunta al nuevo (vía
/// `--model` con revisión explícita; un download fake).
#[test]
fn c2_accumulates_the_old_snapshot_and_updates_the_toml() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    // Sin red no hay metadata que servir: el pin explícito la hace innecesaria.
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let report = match outcome {
        ChangeOutcome::Changed(report) => report,
        ChangeOutcome::Deleted(_) => panic!("un modelo nuevo es cambio, no borrado"),
    };
    assert_eq!(report.model, NEW_MODEL);
    assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
    assert!(report.downloaded, "destino nuevo ⇒ descarga");
    let models = vault.path().join(".tepochcalli/models");
    assert!(
        models
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .join("model.safetensors")
            .is_file(),
        "acumulación D-015: el snapshot viejo sobrevive, sin GC"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config escrita en C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 actualiza el modelo, got:\n{body}"
    );
    assert!(body.contains(NEW_SHA), "C3 pinea la revisión, got:\n{body}");
    assert!(
        body.contains("device = \"cpu\""),
        "C3 conserva el device, got:\n{body}"
    );
    assert!(
        bodies(&ui).contains("index_refresh"),
        "C3 avisa índice obsoleto hasta `index_refresh`, got:\n{}",
        bodies(&ui)
    );
    assert!(
        bodies(&ui).contains("[update]") && bodies(&ui).contains("(active)"),
        "C1 lista con badge y marca del activo, got:\n{}",
        bodies(&ui)
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "una sola descarga, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "el `uvx` del host");
    assert!(
        calls[0].args.iter().any(|arg| arg == NEW_MODEL),
        "descarga el modelo nuevo, got: {:?}",
        calls[0].args
    );
}

/// Elegir el SHA que ya es HEAD ⇒ cero re-descarga (el destino ya está
/// materializado; el subprocess no se llama).
#[test]
fn head_already_materialized_means_zero_download() {
    let vault = vault_with(NEW_MODEL, &[(NEW_MODEL, NEW_SHA, 10)]);
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    // Guion vacío: cualquier spawn revienta el test.
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(!report.downloaded, "HEAD materializado ⇒ cero re-descarga");
            assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
        }
        ChangeOutcome::Deleted(_) => panic!("un modelo local es cambio, no borrado"),
    }
    assert!(proc.calls().is_empty(), "reutilizar no spawnea");
}

/// Sin `--confirm` el cambio explica y no muta nada (TOML byte-idéntico, sin
/// snapshot nuevo, sin spawns).
#[test]
fn change_without_confirm_mutates_nothing() {
    let vault = old_vault();
    let before = std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml");
    let before_snaps = list_snapshots(&vault.path().join(".tepochcalli/models"));
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: false })
        .expect_err("sin --confirm no hay cambio");
    assert_eq!(err, WizardError::UserAborted);
    assert_eq!(
        std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before,
        "el TOML queda byte-idéntico"
    );
    assert_eq!(
        list_snapshots(&vault.path().join(".tepochcalli/models"))
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        before_snaps
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        "ningún snapshot nuevo"
    );
    assert!(proc.calls().is_empty(), "sin --confirm no hay descarga");
    assert!(
        bodies(&ui).contains("--confirm"),
        "el panel nombra el flag, got:\n{}",
        bodies(&ui)
    );
}

/// Ruta con menú V-10/V-11: fila CPU + id tecleado, metadata por HTTP fake y
/// descarga por subprocess fake; el viejo acumula.
#[test]
fn change_through_the_menu_downloads_and_accumulates() {
    let vault = old_vault();
    let ui = TapUi::new(vec![0], vec![NEW_MODEL.to_string()]);
    let http = http_serving(NEW_MODEL, NEW_SHA);
    let proc = RecordingProc::scripted([ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert_eq!(report.model, NEW_MODEL);
            assert!(report.downloaded);
        }
        ChangeOutcome::Deleted(_) => panic!("la fila CPU es cambio, no borrado"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "el viejo sobrevive al cambio por menú"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "una descarga, got: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--revision", NEW_SHA]),
        "pineada al SHA de la metadata, got: {:?}",
        calls[0].args
    );
}

/// D1–D3 local: D2 borra el snapshot del modelo activo, D3 vacía la config y
/// V-17 nombra lo eliminado, su ubicación, lo que queda y sugiere volver a
/// Change Embedder.
#[test]
fn delete_removes_the_active_snapshot_and_clears_the_toml() {
    let vault = vault_with(
        OLD_MODEL,
        &[(OLD_MODEL, OLD_SHA, 10), (NEW_MODEL, NEW_SHA, 10)],
    );
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado");

    let report = match outcome {
        ChangeOutcome::Deleted(report) => report,
        ChangeOutcome::Changed(_) => panic!("ConfigureLater es borrado"),
    };
    assert_eq!(report.deleted.len(), 1);
    assert!(
        report.deleted[0]
            .to_string_lossy()
            .contains(&format!("{OLD_MODEL}@{OLD_SHA}")),
        "D2 borra el snapshot activo, got: {:?}",
        report.deleted
    );
    assert!(
        !vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .exists(),
        "el snapshot activo desaparece"
    );
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")))
            .is_dir(),
        "los demás snapshots sobreviven"
    );
    assert_eq!(
        report.remaining,
        vec![format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__"))],
        "V-17 coincide con D1 menos lo borrado"
    );
    let d1 = panels(&ui)
        .into_iter()
        .find(|(title, _)| title == Stage::D1.ui_label())
        .map(|(_, body)| body)
        .expect("D1 panel");
    assert!(
        d1.contains(OLD_MODEL) && d1.contains(&NEW_MODEL.replace('/', "__")),
        "D1 listó ambos snapshots, got:\n{d1}"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        body.contains("provider = \"none\""),
        "D3 vacía, got:\n{body}"
    );
    assert!(
        !body.contains(OLD_MODEL),
        "sin rastro del modelo, got:\n{body}"
    );
    let text = bodies(&ui);
    let titles: Vec<String> = panels(&ui).into_iter().map(|(title, _)| title).collect();
    assert!(
        titles.contains(&"Scanning installed models…".to_string()),
        "D1 lista con el literal de la etapa, got: {titles:?}"
    );
    assert!(
        titles.contains(&"Delete complete".to_string()),
        "V-17 de borrado, got titles: {titles:?}"
    );
    assert!(
        text.contains(&format!("{OLD_MODEL}@{OLD_SHA}")) && text.contains(".tepochcalli/models"),
        "V-17 nombra lo eliminado y su ubicación, got:\n{text}"
    );
    assert!(
        text.contains("config embedder"),
        "V-17 sugiere volver a Change Embedder, got:\n{text}"
    );
}

/// D con API: no hay snapshot que borrar; D3 vacía ID, proveedor Y `api_key`.
#[test]
fn delete_with_api_clears_the_key_and_keeps_snapshots() {
    let vault = old_vault();
    std::fs::write(
        vault.path().join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\napi_key = \"sk-secreta\"\n",
    )
    .expect("config api fixture");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado api");

    match outcome {
        ChangeOutcome::Deleted(report) => assert!(report.deleted.is_empty()),
        ChangeOutcome::Changed(_) => panic!("ConfigureLater es borrado"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "sin snapshot local no hay nada que borrar"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        !body.contains("sk-secreta"),
        "la clave no sobrevive, got:\n{body}"
    );
    assert!(!body.contains("openai"), "el ID tampoco, got:\n{body}");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// D sin instalación: fallo tipado sin escribir nada (ni siquiera la config).
#[test]
fn delete_without_installation_fails_without_writing() {
    let vault = tmp();
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed()).expect_err("nada que borrar");
    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "un borrado fallido no siembra runtime"
    );
}

/// C1 sobre un `MODEL_DIR` ausente: lista vacía, sin fallo (el cambio puede
/// estrenarlo).
#[test]
fn c1_with_missing_models_dir_lists_empty() {
    let vault = tmp();
    let entries = list_snapshots(&vault.path().join(".tepochcalli/models"));
    assert!(entries.is_empty(), "sin dir no hay snapshots");
}

/// C1→C2→C3: la pantalla declara exactamente tres hitos (etapa `C`) y los
/// tres avanzan; en los paneles el escaneo de C1 abre, el aviso previo a la
/// descarga de C2 va en medio y el cierre de C3 cierra.
#[test]
fn change_declares_three_milestones_and_orders_c1_before_c3() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = StagesTap::new();
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "un modelo nuevo es cambio"
    );

    // Hitos: UNA pantalla de tres pasos, etapa C, barra llena al terminar.
    {
        let specs = ui.specs.borrow();
        assert_eq!(specs.len(), 1, "una sola pantalla de hitos");
        assert_eq!(specs[0].title, "Changing embedder");
        assert_eq!(specs[0].steps, 3, "C1 + C2 + C3");
        assert_eq!(specs[0].stage, Some("C"));
    }
    assert_eq!(ui.done.borrow()[0], 3, "los tres hitos avanzan");

    // Orden observable en los paneles: C1 abre → aviso (previo a C2) → C3 cierra.
    let seen = panels(&ui.inner);
    let titles: Vec<&str> = seen.iter().map(|(title, _)| title.as_str()).collect();
    let c1 = titles
        .iter()
        .position(|title| *title == Stage::C1.ui_label())
        .expect("el panel de C1 abre");
    let aviso = titles
        .iter()
        .position(|title| *title == "Change warning")
        .expect("el aviso previo a C2");
    let c3 = titles
        .iter()
        .position(|title| *title == "Change complete")
        .expect("el cierre de C3 cierra");
    assert!(c1 < aviso && aviso < c3, "C1 → aviso → C3: {titles:?}");
}

/// Shortcut declarado en S5 (BACKLOG 2026-12-08): Change NO corre el gate
/// `test-embed` — C2 descarga directa y un modelo corrupto lo detecta
/// `index_refresh` en el harness. Aserción de ausencia al estilo de
/// `e2e_maintenance::reindex_external_provider_writes_null_dims_without_gate`.
#[test]
fn change_never_spawns_the_test_embed_gate() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "un modelo nuevo es cambio"
    );

    // Solo la descarga de C2 (el `uvx` del host): ningún hijo es `embed-check`.
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "solo la descarga de C2, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "el `uvx` del host, no el venv");
    assert!(
        calls
            .iter()
            .all(|call| call.args.iter().all(|arg| arg != "embed-check")),
        "Change no invoca el gate test-embed (el corrupto lo detecta \
         index_refresh), got: {calls:?}"
    );
}
