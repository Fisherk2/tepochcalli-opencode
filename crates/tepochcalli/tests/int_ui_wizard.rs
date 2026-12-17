//! V-05…V-17 en proceso: las pantallas comparten el bloque común y el grafo
//! no salta etapas. Sin TTY ni hijo: constructores puros de `adapters` más
//! fakes de `common` para los prompts.

mod common;

use std::cell::RefCell;

use common::{FakeHttp, LogSink, ProgressTapUi, TapUi};
use tepochcalli::adapters::ui_screen::{
    CONTACT_FOOTER, KEYS_MENU, KEYS_OPERATION, REPO_FOOTER, SEPARATOR,
};
use tepochcalli::adapters::ui_wizard::{
    api_screen, ask_submenu, change_embedder_screen, execution_screen, graph, hf_id_screen,
    mode_screen, plan_input, progress_screen, rollback_screen, summary_screen, v05_screen,
    v19_screen, v20_screen, EmbedderSub, VStep,
};
use tepochcalli::application::embedder_menu::take_preselected;
use tepochcalli::application::{EmbedderPresence, HomeView};
use tepochcalli::domain::{installed_state, menu_spec, EmbedderChoice, MenuAction, WizardError};
use tepochcalli::ports::{HostFacts, HttpClient, HttpPostError, MenuView, Ui};

fn view(installed: Option<&str>, presence: EmbedderPresence) -> HomeView {
    HomeView {
        spec: menu_spec(installed_state(installed, "0.1.0-beta.7")),
        wizard: "0.1.0-beta.7".to_string(),
        installed: installed.map(str::to_string),
        embedder: presence,
        embedder_detail: "not configured".to_string(),
        vault: "/tmp/tepochcalli-vault".to_string(),
    }
}

fn facts() -> HostFacts {
    HostFacts {
        ram_total_gb: Some(16.0),
        ram_available_gb: Some(8.0),
        gpus: Vec::new(),
    }
}

#[test]
fn v07_v08_v14_share_the_hardware_block_byte_for_byte() {
    let facts = facts();
    let block = tepochcalli::adapters::ui_screen::hardware_block(&facts);
    assert_eq!(
        block,
        format!(
            "- RAM: 16.0 GiB (measured)\n- VRAM: no GPU detected\n- CPU: {} (host architecture)\n",
            std::env::consts::ARCH
        ),
        "el texto del bloque de hardware es el de la instantánea del dueño"
    );
    let installed = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    for screen in [
        mode_screen(&installed, &facts, false),
        mode_screen(&installed, &facts, true),
        change_embedder_screen(&installed, &facts),
        execution_screen(&installed, &facts),
    ] {
        let body = screen.render();
        assert!(
            body.contains(&block),
            "{} debe llevar el bloque idéntico:\n{body}",
            screen.title
        );
    }
}

#[test]
fn all_v_screens_carry_the_common_block() {
    let installed = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let none = view(None, EmbedderPresence::None);
    let screens = vec![
        (v05_screen(MenuAction::Install, &installed, None), KEYS_MENU),
        (mode_screen(&none, &facts(), true), KEYS_MENU),
        (mode_screen(&installed, &facts(), false), KEYS_MENU),
        (hf_id_screen(&installed, &[".tepochcalli/"]), KEYS_MENU),
        (api_screen(&installed, &[".tepochcalli/"]), KEYS_MENU),
        (change_embedder_screen(&installed, &facts()), KEYS_MENU),
        (execution_screen(&installed, &facts()), KEYS_MENU),
        (
            progress_screen(&installed, "🟢 Update 🟢", &[]),
            KEYS_OPERATION,
        ),
        (
            summary_screen(
                MenuAction::Install,
                &installed,
                true,
                false,
                true,
                ".tepochcalli/models",
            ),
            KEYS_MENU,
        ),
    ];
    assert!(
        v05_screen(MenuAction::Install, &installed, None)
            .render()
            .starts_with("Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6 · embedder:"),
        "la versión instalada sale solo de `.tepochcalli/pyproject.toml`"
    );
    for (screen, keys) in screens {
        let rendered = screen.render();
        for expected in [
            "Tepochcalli 0.1.0-beta.7 · ",
            keys,
            "📂 /tmp/tepochcalli-vault",
        ] {
            assert!(
                rendered.contains(expected),
                "falta `{expected}` en la pantalla {}: \n{rendered}",
                screen.title
            );
        }
        // Corrector 2026-12-10: con marco no hay separador; el pie falta
        // solo en la pantalla de operación (progress_screen).
        assert!(
            !rendered.contains(SEPARATOR),
            "vista con marco, sin separador: {}",
            screen.title
        );
        if screen.title == "🟢 Update 🟢" {
            assert!(
                !rendered.contains(REPO_FOOTER),
                "operaciones sin pie: {rendered}"
            );
        } else {
            assert!(
                rendered.contains(REPO_FOOTER) && rendered.contains(CONTACT_FOOTER),
                "pie presente en {}: \n{rendered}",
                screen.title
            );
        }
    }
}

#[test]
fn v11_suggestion_is_text_and_v12_names_where_the_key_is_saved() {
    let v = view(None, EmbedderPresence::None);
    let hf = hf_id_screen(&v, &[".tepochcalli/tepochcalli.toml"]).render();
    assert!(
        hf.contains("https://huggingface.co/models?other=embeddings")
            && hf.contains("https://huggingface.co/models?other=text-embeddings-inference")
            && hf.contains("https://huggingface.co/models?other=text-embeddings\n")
            && hf.contains("https://huggingface.co/models?other=embedding"),
        "las 4 URLs de etiquetas de la guía:\n{hf}"
    );
    assert!(
        hf.contains(".tepochcalli/tepochcalli.toml"),
        "la lista de ficheros a tocar va al frente:\n{hf}"
    );
    assert!(
        hf.contains("ibm-granite/granite-embedding-311m-multilingual-r2"),
        "la sugerencia va en el texto: {hf}"
    );
    assert!(
        !hf.contains("-> ibm-granite"),
        "ningún modelo queda preseleccionado: {hf}"
    );
    let api = api_screen(&v, &[".tepochcalli/tepochcalli.toml"]).render();
    assert!(api.contains(".tepochcalli/tepochcalli.toml"), "{api}");
    assert!(api.contains("600"), "{api}");
    assert!(api.contains("gitignored"), "{api}");
    // beta.18 (D-UI1): sin etiquetas de campo ni líneas falsas «▶️ Type…»;
    // los tres prompts llevan etiqueta+ejemplo y aparecen al capturar.
    for forbidden in [
        "▶️ Type",
        "Provider base URL",
        "Enter your OpenAI API model ID",
        "API Key:",
    ] {
        assert!(
            !api.contains(forbidden),
            "V-12 sin `{forbidden}` duplicado:\n{api}"
        );
    }
}

#[test]
fn six_routes_do_not_skip_a_screen() {
    let cases = [
        (
            graph(MenuAction::Install, None),
            vec![
                VStep::InstallMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::InstallProgress,
                VStep::Summary,
            ],
        ),
        (
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::ChangeModel)),
            vec![
                VStep::ChangeMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::Download,
                VStep::Summary,
            ],
        ),
        (
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::DeleteModel)),
            vec![VStep::Confirm, VStep::DeleteModel, VStep::Summary],
        ),
        (
            graph(
                MenuAction::ChangeEmbedder,
                Some(EmbedderSub::ChangeExecution),
            ),
            vec![VStep::ChangeExecution, VStep::Summary],
        ),
        (
            graph(MenuAction::Update, None),
            vec![VStep::Confirm, VStep::UpdateProgress, VStep::Summary],
        ),
        (
            graph(MenuAction::Desinstall, None),
            vec![VStep::Confirm, VStep::RemoveProgress, VStep::Summary],
        ),
    ];
    for (got, expected) in cases {
        assert_eq!(got, expected, "el grafo del dueño no se salta etapas");
    }
}

#[test]
fn v14_keeps_configure_later_and_shows_hardware_without_a_bar() {
    let v = view(None, EmbedderPresence::None);
    let rendered = mode_screen(&v, &facts(), true).render();
    for expected in [
        "💻 Hardware available:",
        "- RAM: 16.0 GiB (measured)",
        "- VRAM: no GPU detected",
        "- CPU: ",
        "How do you want to run the embedder model?",
    ] {
        assert!(
            rendered.contains(expected),
            "falta `{expected}`:\n{rendered}"
        );
    }
    assert!(
        !rendered.contains("ETA"),
        "sin ETA antes de V-05: {rendered}"
    );
    assert!(
        !rendered.contains("%"),
        "sin barra antes de V-05: {rendered}"
    );
    // La fila «Configurar después» sigue en el menú real (guía visual no exhaustiva).
    let rows = tepochcalli::application::embedder_rows(&facts());
    assert!(
        rows.iter().any(|(choice, label)| *choice
            == tepochcalli::domain::EmbedderChoice::ConfigureLater
            && label.contains("Configure later")),
        "la fila de RAG degraded se conserva"
    );
}

#[test]
fn v18_progress_screens_have_the_operation_help_and_no_enter() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    for title in [
        "🟢 Update 🟢",
        "🟣 Change Embedder 🟣",
        "🔴 Remove 🔴",
        "🔵 Install 🔵",
        "⚠️ Rollback ⚠️",
    ] {
        let rendered = progress_screen(&v, title, &[".tepochcalli/"]).render();
        assert!(rendered.contains(KEYS_OPERATION), "{title}: {rendered}");
        assert!(!rendered.contains("Enter = elegir"), "{title}: {rendered}");
        assert!(rendered.contains("rollback"), "aviso de V-18 en {title}");
    }
}

#[test]
fn v18_named_restored_files_and_keeps_the_common_block() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let rendered = rollback_screen(
        &v,
        &[".tepochcalli/venv".to_string(), "opencode.json".to_string()],
    )
    .render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        "📂 /tmp/tepochcalli-vault -> The following files/directories will be restored to their original version:",
        "⎡ ⚠️ Rollback ⚠️ ⎦",
        "- .tepochcalli/venv",
        "- opencode.json",
        "⚠️ In case of corruption, restore the vault from your backup",
    ] {
        assert!(
            rendered.contains(expected),
            "falta `{expected}`:\n{rendered}"
        );
    }
    // Corrector 2026-12-10: V-18 sin línea de teclas y sin pie (guía).
    assert!(
        !rendered.contains(KEYS_OPERATION) && !rendered.contains(REPO_FOOTER),
        "V-18 sin teclas ni pie:\n{rendered}"
    );
}

/// F9: V-19 y V-20 son pantallas completas con bloque común (versión,
/// separador, teclas, pie), no paneles crudos dentro de la barra.
#[test]
fn v19_y_v20_llevan_el_bloque_comun_completo() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let delta = vec!["torch 2.14.1+cpu -> 2.15.0+cpu".to_string()];
    let v19 = v19_screen(&v, Some(&delta), "cpu", None).render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 📦 Dependencies 📦 ⎦",
        "Dependencies that will be downloaded: (1)",
        " - torch 2.14.1+cpu -> 2.15.0+cpu\n",
        "`uv sync --frozen --no-dev --extra cpu`",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v19.contains(expected), "V-19 sin `{expected}`:\n{v19}");
    }

    let v20 = v20_screen(&v, "BAAI/bge-m3", 30).render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 🧪 Test Model Embedder 🧪 ⎦",
        "The model BAAI/bge-m3 will be checked",
        "up to 30 minutes",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v20.contains(expected), "V-20 sin `{expected}`:\n{v20}");
    }
}

/// Vault con snapshot pineado + TOML local: la vista V-07 lee de disco
/// la lista y los campos del modelo activo.
fn vault_con_modelo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("vault fixture");
    let runtime = dir.path().join(".tepochcalli");
    let snapshot = runtime
        .join("models")
        .join(format!("BAAI__bge-m3@{}", "a".repeat(40)));
    std::fs::create_dir_all(&snapshot).expect("snapshot fixture");
    std::fs::write(snapshot.join("model.safetensors"), vec![7u8; 2_500_000])
        .expect("weights fixture");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
    )
    .expect("toml fixture");
    dir
}

#[test]
fn v07_lista_y_campos_del_modelo_activo() {
    let dir = vault_con_modelo();
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = dir.path().to_string_lossy().into_owned();
    let rendered = change_embedder_screen(&v, &facts()).render();
    for expected in [
        &format!("BAAI__bge-m3@{}", "a".repeat(40))[..],
        "- Model: BAAI/bge-m3",
        "- Weight: 2.5 MB",
        "- HuggingFace ID: BAAI/bge-m3",
        "- Execution: CPU",
        "- RAM: 16.0 GiB (measured)",
        "- VRAM: no GPU detected",
    ] {
        assert!(
            rendered.contains(expected),
            "V-07 sin `{expected}`:\n{rendered}"
        );
    }
    assert!(
        rendered.contains("Your embedder model is configured"),
        "intro V-07:\n{rendered}"
    );
}

/// Ui que graba opciones y paneles para fijar qué se presenta al Select.
#[derive(Default)]
struct RecordingUi {
    options: RefCell<Vec<String>>,
    panel_body: RefCell<String>,
}

impl Ui for RecordingUi {
    fn select(
        &self,
        _prompt: &str,
        options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        *self.options.borrow_mut() = options.iter().map(|option| option.to_string()).collect();
        Ok(0)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, _title: &str, body: &str) {
        self.panel_body.borrow_mut().push_str(body);
    }

    fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        Err(WizardError::UserAborted)
    }
}

#[test]
fn v07_sin_modelo_local_no_presenta_opciones_bloqueadas() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::None);
    let ui = RecordingUi::default();
    let picked = ask_submenu(&ui, &v).expect("submenú sin modelo");
    assert_eq!(picked, Some(EmbedderSub::ChangeModel));
    assert_eq!(
        ui.options.borrow().as_slice(),
        ["Change Model - Local or API Key", "Cancel"],
        "solo habilitadas al Select"
    );
    let body = ui.panel_body.borrow().clone();
    assert!(
        body.contains("Change execution mode - CUDA or CPU [Blocked option]")
            && body.contains("Delete Local Model [Blocked option]"),
        "bloqueadas visibles en el cuerpo:\n{body}"
    );
}

/// V-11: un id no plausible repinta la pantalla con el error y re-pide;
/// el válido sigue el flujo (aceptar) sin tocar red real (http fake).
#[test]
fn v11_id_invalido_repinta_con_error_y_repide() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let ui = TapUi::new(
        vec![0],
        vec!["../bad id".to_string(), "BAAI/bge-m3".to_string()],
    );
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("tras el re-prompt el id válido cierra");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Invalid HuggingFace model ID"),
        "el repintado con error quedó en la captura:\n{captured}"
    );
}

/// Http fake del probe (F1.3): outcome guionizado y registro de la llamada
/// (url, bearer, body) — la clave solo se aserta aquí, jamás en pantalla.
struct ProbeHttp {
    outcome: Result<(u16, Vec<u8>), HttpPostError>,
    calls: RefCell<Vec<(String, String, String)>>,
}

impl ProbeHttp {
    fn new(outcome: Result<(u16, Vec<u8>), HttpPostError>) -> Self {
        Self {
            outcome,
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl HttpClient for ProbeHttp {
    fn get(&self, _url: &str) -> Result<Vec<u8>, WizardError> {
        Err(WizardError::NetDownload)
    }
    fn download(&self, _url: &str, _dest: &std::path::Path, _sha: &str) -> Result<(), WizardError> {
        Err(WizardError::NetDownload)
    }
    fn probe(&self, _url: &str) -> Result<(), WizardError> {
        Ok(())
    }
    fn post_bearer_json(
        &self,
        url: &str,
        bearer: &str,
        body: &str,
        _timeout: std::time::Duration,
    ) -> Result<(u16, Vec<u8>), HttpPostError> {
        self.calls
            .borrow_mut()
            .push((url.to_string(), bearer.to_string(), body.to_string()));
        self.outcome.clone()
    }
}

fn v12_view() -> HomeView {
    view(Some("0.1.0-beta.6"), EmbedderPresence::None)
}

fn plan_external(ui: &TapUi, v: &HomeView, http: &dyn HttpClient) -> Result<bool, WizardError> {
    plan_input(
        ui,
        v,
        Some((EmbedderChoice::ExternalApi, None)),
        &[".tepochcalli/tepochcalli.toml"],
        http,
    )
}

/// V-12 beta.17: base inválida (http no-loopback) e ID con `://` repintan
/// con error y re-piden; la base válida viaja recortada al buzón.
#[test]
fn v12_base_e_id_invalidos_repintan_y_la_base_viaja_al_buzon() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::None);
    let ui = TapUi::new(
        vec![0, 0],
        vec![
            "http://example.com/v1".to_string(),
            "https://opencode.ai/inference/go/openai/v1/".to_string(),
            "https://qwen3-embedding-8b".to_string(),
            "qwen3-embedding-8b".to_string(),
            "sk-test".to_string(),
        ],
    );
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::ExternalApi, None)),
        &[".tepochcalli/tepochcalli.toml"],
        &http,
    )
    .expect("tras los re-prompts el flujo cierra");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Invalid provider base URL"),
        "base inválida repintada:\n{captured}"
    );
    assert!(
        captured.contains("separate base and ID"),
        "guía base/ID visible:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("V-12 deja el preset en el buzón");
    assert_eq!(
        preset.api_base.as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1"),
        "base recortada (sin `/` final) en el buzón"
    );
    assert_eq!(preset.model, "qwen3-embedding-8b");
    assert_eq!(preset.api_key.as_deref(), Some("sk-test"));
}

/// V-12 beta.17: base vacía ⇒ sin `api_base` (comportamiento previo) y el
/// buzón la lleva como `None`.
#[test]
fn v12_base_vacia_viaja_como_none_al_buzon() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::None);
    let ui = TapUi::new(
        vec![0, 0],
        vec![
            String::new(),
            "qwen3-embedding-8b".to_string(),
            "sk-test".to_string(),
        ],
    );
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::ExternalApi, None)),
        &[".tepochcalli/tepochcalli.toml"],
        &http,
    )
    .expect("base vacía es válida");
    assert!(accepted);
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("preset en el buzón");
    assert_eq!(preset.api_base, None, "sin base ⇒ None, sin escritura");
}

/// F1.3: «Test embedded model» con éxito ⇒ UNA llamada compuesta
/// `{base}/embeddings`, dims y latencia en pantalla, y el plan se
/// preselecciona. La clave no aparece en ninguna captura.
#[test]
fn v12_probe_test_exito_preselecciona_y_muestra_dims() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![1, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-x".to_string(),
            "sk-secret-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Ok((
        200,
        br#"{"data":[{"embedding":[0.1,0.2,0.3]}]}"#.to_vec(),
    )));
    let accepted = plan_external(&ui, &v, &http).expect("probe ok ⇒ plan bueno");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Embedding OK"),
        "éxito visible:\n{captured}"
    );
    assert!(
        captured.contains("Test embedded model? (Enter = Skip, Esc = exit)"),
        "A11y-Minor1: la etiqueta dice el default y la salida:\n{captured}"
    );
    assert!(captured.contains("dims=3"), "dims medidas:\n{captured}");
    assert!(
        captured.contains("latency="),
        "latencia medida:\n{captured}"
    );
    assert!(
        !captured.contains("sk-secret-xyz"),
        "la clave jamás en pantalla:\n{captured}"
    );
    let calls = http.calls.borrow();
    assert_eq!(calls.len(), 1, "exactamente una llamada de probe");
    assert_eq!(calls[0].0, "https://api.example.com/v1/embeddings");
    assert_eq!(calls[0].1, "sk-secret-xyz");
    assert!(
        calls[0].2.contains("\"model\": \"embed-x\""),
        "{}",
        calls[0].2
    );
    assert!(calls[0].2.contains("\"input\": \"test\""), "{}", calls[0].2);
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("tras el probe ok el plan se preselecciona");
    assert_eq!(preset.model, "embed-x");
    let evidence = preset
        .last_probe
        .expect("el probe con éxito deja evidencia para el TOML (S8)");
    assert_eq!(evidence.dims, 3, "las dims medidas viajan al buzón");
}

/// F1.3: probe ejecutado y fallido (401) ⇒ causa `auth` visible sin la clave
/// (ni siquiera si el cuerpo del proveedor la repite), la config NO se
/// preselecciona y se vuelve a V-12 a corregir; guardar exige Skip explícito.
#[test]
fn v12_probe_fallido_vuelve_a_v12_sin_preseleccionar() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![1, 0, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-roto".to_string(),
            "sk-secret-xyz".to_string(),
            "https://api.example.com/v1".to_string(),
            "embed-bueno".to_string(),
            "sk-secret-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Ok((401, br#"{"error":"bad key sk-secret-xyz"}"#.to_vec())));
    let accepted = plan_external(&ui, &v, &http).expect("segunda vuelta con Skip cierra");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Probe failed (auth)"),
        "causa clasificada visible:\n{captured}"
    );
    assert!(
        captured.contains("check the API key"),
        "A11y-I2: cláusula accionable para auth:\n{captured}"
    );
    assert!(
        !captured.contains("sk-secret-xyz"),
        "ni el cuerpo crudo ni la clave cruzan a la pantalla:\n{captured}"
    );
    assert_eq!(http.calls.borrow().len(), 1, "una sola llamada (la pedida)");
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("la segunda vuelta (Skip) sí preselecciona");
    assert_eq!(
        preset.model, "embed-bueno",
        "el ID del probe fallido nunca se preseleccionó"
    );
    assert_eq!(
        preset.last_probe, None,
        "fallo + Skip posterior: sin evidencia de probe"
    );
}

/// F1.3: Skip ⇒ cero llamadas, guarda permitida con aviso «configuration
/// untested» junto al resumen; la selección es del usuario (default Skip).
#[test]
fn v12_probe_skip_no_llama_y_avisa_sin_probar() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![0, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-x".to_string(),
            "sk-secret-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Err(HttpPostError::Timeout));
    let accepted = plan_external(&ui, &v, &http).expect("Skip guarda igual");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.to_lowercase().contains("untested"),
        "aviso sin probar visible:\n{captured}"
    );
    assert!(
        http.calls.borrow().is_empty(),
        "Skip ⇒ contador de llamadas 0"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("el plan se preselecciona");
    assert_eq!(preset.last_probe, None, "Skip ⇒ sin evidencia de probe");
}

/// F1.3 sin base: el wizard no conoce el endpoint nativo y sin venv en este
/// momento (install fresco) el probe se declara no disponible y equivale a
/// Skip con aviso — nunca bloquea ni llama por HTTP.
#[test]
fn v12_probe_sin_base_sin_venv_es_no_disponible_y_guarda() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![1, 0],
        vec![
            String::new(),
            "mistral/embed-1".to_string(),
            "sk-secret-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Err(HttpPostError::Network));
    let accepted = plan_external(&ui, &v, &http).expect("no disponible ⇒ guarda con aviso");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("unavailable"),
        "indisponibilidad declarada:\n{captured}"
    );
    assert!(
        http.calls.borrow().is_empty(),
        "sin base no hay POST directo"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("guarda como Skip");
    assert_eq!(preset.api_base, None);
    assert_eq!(preset.model, "mistral/embed-1");
    assert_eq!(preset.last_probe, None, "no disponible ⇒ sin evidencia");
}

/// A11y-I1: la pantalla de error del probe NO se repinta limpia al instante:
/// la siguiente pantalla mostrada antes del siguiente input conserva el
/// texto «Probe failed» (si no, `clear_screen` lo borra del scrollback).
#[test]
fn v12_probe_fallido_la_pantalla_retiene_el_error() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![1, 0, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-roto".to_string(),
            "sk-secret-xyz".to_string(),
            "https://api.example.com/v1".to_string(),
            "embed-bueno".to_string(),
            "sk-secret-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Ok((401, br#"{"error":"nope"}"#.to_vec())));
    let accepted = plan_external(&ui, &v, &http).expect("segunda vuelta cierra");
    assert!(accepted);
    only_drain_mailbox();
    // El último panel antes del SEGUNDO input de base debe ser el del error.
    let events = ui.captured();
    let base_inputs: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with("INPUT Provider base URL"))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(base_inputs.len(), 2, "dos rondas de captura: {events:?}");
    let before_second = &events[..base_inputs[1]];
    let last_panel = before_second
        .iter()
        .rev()
        .find(|line| line.starts_with("PANEL"))
        .expect("hay panel antes del segundo input");
    assert!(
        last_panel.contains("Probe failed"),
        "la pantalla retenida muestra el error:\n{last_panel}"
    );
}

fn only_drain_mailbox() {
    let _ = take_preselected();
}

/// A11y-I2: cada causa lleva su cláusula accionable en la misma frase;
/// timeout recomienda reintentar sin el genérico «correct the fields».
#[test]
fn v12_probe_fallido_nombra_la_accion_segun_la_causa() {
    for (outcome, clause, forbidden) in [
        (
            Err(HttpPostError::Timeout),
            "check the connection and retry",
            "correct the fields",
        ),
        (
            Ok((404, br#"{"error":"no model"}"#.to_vec())),
            "check the base URL and model ID",
            "",
        ),
    ] {
        let v = v12_view();
        let ui = TapUi::new(
            vec![1, 0, 0],
            vec![
                "https://api.example.com/v1".to_string(),
                "embed-x".to_string(),
                "sk-secret-xyz".to_string(),
                "https://api.example.com/v1".to_string(),
                "embed-x".to_string(),
                "sk-secret-xyz".to_string(),
            ],
        );
        let http = ProbeHttp::new(outcome);
        plan_external(&ui, &v, &http).expect("segunda vuelta (Skip) cierra");
        only_drain_mailbox();
        let captured = ui.captured().join("\n");
        assert!(captured.contains(clause), "cláusula visible:\n{captured}");
        if !forbidden.is_empty() {
            assert!(
                !captured.contains(forbidden),
                "sin el genérico:\n{captured}"
            );
        }
    }
}

/// L2: la clave recién capturada en V-12 queda anotada en el registro del
/// scrubber (`note_secrets`) antes del probe, para que log/paneles la tapen
/// aunque viaje en un stderr ajeno. Clave única por test (registro global).
#[test]
fn v12_clave_capturada_queda_anotada_en_el_scrubber() {
    let v = v12_view();
    let secret = "sk-noted-v12-7c1d";
    let ui = TapUi::new(
        vec![0, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-x".to_string(),
            secret.to_string(),
        ],
    );
    let http = ProbeHttp::new(Err(HttpPostError::Network));
    let accepted = plan_external(&ui, &v, &http).expect("Skip cierra");
    assert!(accepted);
    only_drain_mailbox();
    assert!(
        tepochcalli::domain::failure::snapshot_secrets()
            .iter()
            .any(|known| known == secret),
        "la clave capturada está anotada para el scrubber"
    );
    assert_eq!(
        tepochcalli::domain::failure::scrub_now(&format!("k={secret}")),
        "k=[redacted]",
        "y el scrubber la enmascara"
    );
}

/// beta.18 (D-UI1/D-PROBE): los 3 prompts exactos, una vez y en orden
/// base→ID→clave; el probe corre DENTRO de `run_stages` estilo V-13
/// (banner/steps/stage/header, 1 hito) con la línea SOLO-HOST por la salida
/// viva — jamás la clave.
#[test]
fn v12_probe_corre_en_run_stages_con_banner_v13_y_prompts_exactos() {
    let v = v12_view();
    let ui = ProgressTapUi::with_script(
        vec![1, 0],
        vec![
            "https://api.example.com/v1".to_string(),
            "embed-x".to_string(),
            "sk-probe-line-xyz".to_string(),
        ],
    );
    let http = ProbeHttp::new(Ok((200, br#"{"data":[{"embedding":[0.1,0.2]}]}"#.to_vec())));
    let sink = LogSink::install();
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::ExternalApi, None)),
        &[".tepochcalli/tepochcalli.toml"],
        &http,
    )
    .expect("probe ok ⇒ plan bueno");
    LogSink::uninstall();
    assert!(accepted);
    only_drain_mailbox();
    let prompts: Vec<String> = ui
        .captured()
        .into_iter()
        .filter(|line| line.starts_with("INPUT ") || line.starts_with("SECRET INPUT "))
        .collect();
    assert_eq!(
        prompts,
        [
            "INPUT Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings)",
            "INPUT Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)",
            "SECRET INPUT API Key (not shown on screen)",
        ],
        "un prompt por campo, en orden:\n{prompts:?}"
    );
    let specs = ui.specs();
    assert_eq!(specs.len(), 1, "una sola pantalla de progreso: {specs:?}");
    assert_eq!(specs[0].banner, "Testing embedded model");
    assert_eq!(specs[0].steps, 1);
    assert_eq!(specs[0].eta, None);
    assert_eq!(specs[0].stage, Some("C"), "precedente C de embedder_stages");
    assert!(
        specs[0]
            .header
            .as_deref()
            .is_some_and(|header| header.contains("🟣 Change Embedder 🟣")),
        "header V-13:\n{:?}",
        specs[0].header
    );
    assert_eq!(ui.done(), [1], "el hito se completa al volver el probe");
    let logged = sink.text();
    assert!(
        logged.contains("POST api.example.com/embeddings — 1 call (probe)"),
        "línea solo-host en la salida viva:\n{logged}"
    );
    assert!(
        !logged.contains("sk-probe-line-xyz"),
        "la clave jamás en el log:\n{logged}"
    );
    assert_eq!(http.calls.borrow().len(), 1, "exactamente una llamada");
}

/// beta.18 (D-UI2): ID/clave vacíos o inválidos ya NO abortan en silencio —
/// ⚠️ estática sin eco y re-pedido del mismo prompt; el válido cierra.
#[test]
fn v12_id_y_clave_vacios_o_invalidos_repiden_sin_abortar() {
    let v = v12_view();
    let ui = TapUi::new(
        vec![0, 0],
        vec![
            String::new(),
            String::new(),
            "a b".to_string(),
            "mistral/embed-1".to_string(),
            String::new(),
            "bad key".to_string(),
            "sk-ok-1".to_string(),
        ],
    );
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::ExternalApi, None)),
        &[".tepochcalli/tepochcalli.toml"],
        &http,
    )
    .expect("tras los re-pedidos el flujo cierra (antes: UserAborted)");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("⚠️ Invalid model ID"),
        "ID inválido repintado:\n{captured}"
    );
    assert!(
        captured.contains("⚠️ Invalid API key"),
        "clave inválida repintada:\n{captured}"
    );
    assert!(
        !captured.contains("bad key"),
        "sin eco de la clave tecleada:\n{captured}"
    );
    assert_eq!(
        captured
            .matches("INPUT Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)")
            .count(),
        3,
        "mismo prompt de ID en cada re-pedido:\n{captured}"
    );
    assert_eq!(
        captured
            .matches("SECRET INPUT API Key (not shown on screen)")
            .count(),
        3,
        "mismo prompt de clave en cada re-pedido:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("preset en el buzón");
    assert_eq!(preset.model, "mistral/embed-1");
    assert_eq!(preset.api_key.as_deref(), Some("sk-ok-1"));
}

/// V-17: nombre humano de la acción (nunca el Debug) y notas de la guía
/// (configure-later / venv ausente) solo cuando aplican.
#[test]
fn v17_nombre_humano_y_notas_de_la_guia() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let done = summary_screen(
        MenuAction::ChangeEmbedder,
        &v,
        true,
        true,
        false,
        "/vault/.tepochcalli/models",
    )
    .render();
    assert!(
        done.contains("completed the Change Embedder successfully"),
        "nombre humano:\n{done}"
    );
    assert!(
        !done.contains("ChangeEmbedder successfully"),
        "jamás el Debug del enum:\n{done}"
    );
    assert!(
        done.contains("The RAG will not work unless you add a model in /vault/.tepochcalli/models")
            && done.contains("tepochcalli.toml.example"),
        "nota configure-later:\n{done}"
    );
    assert!(
        done.contains("No .venv found") && done.contains("uvx tepochcalli update"),
        "nota de venv ausente:\n{done}"
    );

    let clean = summary_screen(
        MenuAction::Install,
        &v,
        true,
        false,
        true,
        "/vault/.tepochcalli/models",
    )
    .render();
    assert!(
        !clean.contains("will not work unless") && !clean.contains("No .venv found"),
        "sin notas cuando no aplican:\n{clean}"
    );
}
