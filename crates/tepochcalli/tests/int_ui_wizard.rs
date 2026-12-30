//! V-05…V-17 in-process: screens share the common block and the graph
//! skips no stages. No TTY nor child: pure `adapters` constructors plus
//! `common` fakes for the prompts.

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
        gpu_probe_outcome: tepochcalli::ports::GpuProbeOutcome::ToolAbsent,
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
        "the hardware block text is that of the owner's snapshot"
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
            "{} must carry the identical block:\n{body}",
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
        "the installed version comes only from `.tepochcalli/pyproject.toml`"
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
                "`{expected}` is missing in screen {}: \n{rendered}",
                screen.title
            );
        }
        // Correction 2026-12-10: with a frame there is no separator; the footer is missing
        // only in the operation screen (progress_screen).
        assert!(
            !rendered.contains(SEPARATOR),
            "framed view, no separator: {}",
            screen.title
        );
        if screen.title == "🟢 Update 🟢" {
            assert!(
                !rendered.contains(REPO_FOOTER),
                "operations with no footer: {rendered}"
            );
        } else {
            assert!(
                rendered.contains(REPO_FOOTER) && rendered.contains(CONTACT_FOOTER),
                "footer present in {}: \n{rendered}",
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
        "the guide's 4 tag URLs:\n{hf}"
    );
    assert!(
        hf.contains(".tepochcalli/tepochcalli.toml"),
        "the list of files to touch goes first:\n{hf}"
    );
    assert!(
        hf.contains("ibm-granite/granite-embedding-311m-multilingual-r2"),
        "the suggestion goes in the text: {hf}"
    );
    assert!(
        !hf.contains("-> ibm-granite"),
        "no model remains preselected: {hf}"
    );
    let api = api_screen(&v, &[".tepochcalli/tepochcalli.toml"]).render();
    assert!(api.contains(".tepochcalli/tepochcalli.toml"), "{api}");
    assert!(api.contains("600"), "{api}");
    assert!(api.contains("gitignored"), "{api}");
    // beta.18 (D-UI1): no field labels nor false "▶️ Type…" lines;
    // the three prompts carry label+example and appear when captured.
    for forbidden in [
        "▶️ Type",
        "Provider base URL",
        "Enter your OpenAI API model ID",
        "API Key:",
    ] {
        assert!(
            !api.contains(forbidden),
            "V-12 with no duplicated `{forbidden}`:\n{api}"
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
        assert_eq!(got, expected, "the owner's graph skips no stages");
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
    assert!(!rendered.contains("ETA"), "no ETA before V-05: {rendered}");
    assert!(!rendered.contains("%"), "no bar before V-05: {rendered}");
    // The "Configure later" row stays in the real menu (non-exhaustive visual guide).
    let rows = tepochcalli::application::embedder_rows(&facts());
    assert!(
        rows.iter().any(|(choice, label)| *choice
            == tepochcalli::domain::EmbedderChoice::ConfigureLater
            && label.contains("Configure later")),
        "the degraded RAG row is preserved"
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
        assert!(rendered.contains("rollback"), "V-18 notice in {title}");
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
    // Correction 2026-12-10: V-18 with no key line and no footer (guide).
    assert!(
        !rendered.contains(KEYS_OPERATION) && !rendered.contains(REPO_FOOTER),
        "V-18 with no keys nor footer:\n{rendered}"
    );
}

/// F9: V-19 and V-20 are complete screens with the common block (version,
/// separator, keys, footer), not raw panels inside the bar.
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
        assert!(v19.contains(expected), "V-19 without `{expected}`:\n{v19}");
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
        assert!(v20.contains(expected), "V-20 without `{expected}`:\n{v20}");
    }
}

/// Vault with a pinned snapshot + local TOML: the V-07 view reads from disk
/// the list and the active model's fields.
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
        // S3b row format with the preferred-format "Weights" (never the
        // raw directory name/sum the pre-S3 listing showed).
        "BAAI/bge-m3 @ aaaaaaa (Weights 2.38 MiB) (active)",
        "- Model: BAAI/bge-m3",
        "- Weights 2.38 MiB",
        "- HuggingFace ID: BAAI/bge-m3",
        "- Execution: CPU",
        "- RAM: 16.0 GiB (measured)",
        "- VRAM: no GPU detected",
    ] {
        assert!(
            rendered.contains(expected),
            "V-07 without `{expected}`:\n{rendered}"
        );
    }
    assert!(
        rendered.contains("Your embedder model is configured"),
        "intro V-07:\n{rendered}"
    );
}

/// Ui recording options and panels to pin what is presented to the Select.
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
    let picked = ask_submenu(&ui, &v).expect("submenu with no model");
    assert_eq!(picked, Some(EmbedderSub::ChangeModel));
    assert_eq!(
        ui.options.borrow().as_slice(),
        ["Change Model - Local or API Key", "Cancel"],
        "only enabled ones to the Select"
    );
    let body = ui.panel_body.borrow().clone();
    assert!(
        body.contains("Change execution mode - CUDA or CPU [Blocked option]")
            && body.contains("Delete Local Model [Blocked option]"),
        "blocked ones visible in the body:\n{body}"
    );
}

/// V-11: a non-plausible id repaints the screen with the error and re-asks;
/// the valid one follows the flow (accept) without touching real network (fake http).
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
    .expect("after the re-prompt the valid id closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Invalid HuggingFace model ID"),
        "the repaint with the error stayed in the capture:\n{captured}"
    );
}

/// Fake Http of the probe (F1.3): scripted outcome and call record
/// (url, bearer, body) — the key is only asserted here, never on screen.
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

/// V-12 beta.17: invalid base (non-loopback http) and ID with `://` repaint
/// with error and re-ask; the valid base travels trimmed to the mailbox.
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
    .expect("after the re-prompts the flow closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Invalid provider base URL"),
        "invalid base repainted:\n{captured}"
    );
    assert!(
        captured.contains("separate base and ID"),
        "base/ID guide visible:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("V-12 leaves the preset in the mailbox");
    assert_eq!(
        preset.api_base.as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1"),
        "trimmed base (no trailing `/`) in the mailbox"
    );
    assert_eq!(preset.model, "qwen3-embedding-8b");
    assert_eq!(preset.api_key.as_deref(), Some("sk-test"));
}

/// V-12 beta.17: empty base ⇒ no `api_base` (previous behaviour) and the
/// mailbox carries it as `None`.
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
    .expect("empty base is valid");
    assert!(accepted);
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("preset in the mailbox");
    assert_eq!(preset.api_base, None, "no base ⇒ None, no writing");
}

/// F1.3: "Test embedded model" succeeded ⇒ ONE composed call to
/// `{base}/embeddings`, dims and latency on screen, and the plan is
/// preselected. The key appears in no capture.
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
        "visible success:\n{captured}"
    );
    assert!(
        captured.contains("Test embedded model? (Enter = Skip, Esc = exit)"),
        "A11y-Minor1: the label says the default and the exit:\n{captured}"
    );
    assert!(captured.contains("dims=3"), "dims medidas:\n{captured}");
    assert!(
        captured.contains("latency="),
        "latencia medida:\n{captured}"
    );
    assert!(
        !captured.contains("sk-secret-xyz"),
        "the key never on screen:\n{captured}"
    );
    let calls = http.calls.borrow();
    assert_eq!(calls.len(), 1, "exactly one probe call");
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
        .expect("after the ok probe the plan is preselected");
    assert_eq!(preset.model, "embed-x");
    let evidence = preset
        .last_probe
        .expect("the successful probe leaves evidence for the TOML (S8)");
    assert_eq!(evidence.dims, 3, "the measured dims travel to the mailbox");
}

/// F1.3: probe run and failed (401) ⇒ visible `auth` cause without the key
/// (not even if the provider body repeats it), the config is NOT
/// preselected and returns to V-12 to correct; saving requires an explicit Skip.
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
    let accepted = plan_external(&ui, &v, &http).expect("second round with Skip closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Probe failed (auth)"),
        "causa clasificada visible:\n{captured}"
    );
    assert!(
        captured.contains("check the API key"),
        "A11y-I2: actionable clause for auth:\n{captured}"
    );
    assert!(
        !captured.contains("sk-secret-xyz"),
        "neither the raw body nor the key crosses to the screen:\n{captured}"
    );
    assert_eq!(
        http.calls.borrow().len(),
        1,
        "a single call (the requested one)"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("the second round (Skip) does preselect");
    assert_eq!(
        preset.model, "embed-bueno",
        "the failed probe's ID was never preselected"
    );
    assert_eq!(
        preset.last_probe, None,
        "failure + later Skip: no probe evidence"
    );
}

/// F1.3: Skip ⇒ zero calls, save allowed with the "configuration
/// untested" notice next to the summary; the choice is the user's (Skip default).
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
        "untested notice visible:\n{captured}"
    );
    assert!(http.calls.borrow().is_empty(), "Skip ⇒ call counter 0");
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("the plan is preselected");
    assert_eq!(preset.last_probe, None, "Skip ⇒ no probe evidence");
}

/// F1.3 with no base: the wizard does not know the native endpoint and with no venv at this
/// moment (fresh install) the probe is declared unavailable and equals
/// Skip with a notice — it never blocks nor calls over HTTP.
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
    let accepted = plan_external(&ui, &v, &http).expect("unavailable ⇒ save with a notice");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("unavailable"),
        "indisponibilidad declarada:\n{captured}"
    );
    assert!(
        http.calls.borrow().is_empty(),
        "with no base there is no direct POST"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("save as Skip");
    assert_eq!(preset.api_base, None);
    assert_eq!(preset.model, "mistral/embed-1");
    assert_eq!(preset.last_probe, None, "unavailable ⇒ no evidence");
}

/// A11y-I1: the probe error screen is NOT repainted clean at once:
/// the next screen shown before the next input preserves the
/// "Probe failed" text (otherwise `clear_screen` erases it from scrollback).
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
    // The last panel before the SECOND base input must be the error one.
    let events = ui.captured();
    let base_inputs: Vec<usize> = events
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with("INPUT Provider base URL"))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(base_inputs.len(), 2, "two capture rounds: {events:?}");
    let before_second = &events[..base_inputs[1]];
    let last_panel = before_second
        .iter()
        .rev()
        .find(|line| line.starts_with("PANEL"))
        .expect("there is a panel before the second input");
    assert!(
        last_panel.contains("Probe failed"),
        "the retained screen shows the error:\n{last_panel}"
    );
}

fn only_drain_mailbox() {
    let _ = take_preselected();
}

/// A11y-I2: each cause carries its actionable clause in the same sentence;
/// timeout recommends retrying without the generic "correct the fields".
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
        assert!(captured.contains(clause), "visible clause:\n{captured}");
        if !forbidden.is_empty() {
            assert!(
                !captured.contains(forbidden),
                "without the generic:\n{captured}"
            );
        }
    }
}

/// L2: the key just captured in V-12 is noted in the scrubber registry
/// (`note_secrets`) before the probe, so log/panels cover it
/// even if it travels in a foreign stderr. Unique key per test (global registry).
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
        "the captured key is noted for the scrubber"
    );
    assert_eq!(
        tepochcalli::domain::failure::scrub_now(&format!("k={secret}")),
        "k=[redacted]",
        "and the scrubber masks it"
    );
}

/// beta.18 (D-UI1/D-PROBE): the 3 exact prompts, once and in order
/// base→ID→key; the probe runs INSIDE `run_stages` V-13 style
/// (banner/steps/stage/header, 1 milestone) with the HOST-ONLY line via the live
/// output — never the key.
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
        "one prompt per field, in order:\n{prompts:?}"
    );
    let specs = ui.specs();
    assert_eq!(specs.len(), 1, "a single progress screen: {specs:?}");
    assert_eq!(specs[0].banner, "Testing embedded model");
    assert_eq!(specs[0].steps, 1);
    assert_eq!(specs[0].eta, None);
    assert_eq!(specs[0].stage, Some("C"), "C precedent of embedder_stages");
    assert!(
        specs[0]
            .header
            .as_deref()
            .is_some_and(|header| header.contains("🟣 Change Embedder 🟣")),
        "header V-13:\n{:?}",
        specs[0].header
    );
    assert_eq!(
        ui.done(),
        [1],
        "the milestone completes upon the probe returning"
    );
    let logged = sink.text();
    assert!(
        logged.contains("POST api.example.com/embeddings — 1 call (probe)"),
        "host-only line in the live output:\n{logged}"
    );
    assert!(
        !logged.contains("sk-probe-line-xyz"),
        "the key never in the log:\n{logged}"
    );
    assert_eq!(http.calls.borrow().len(), 1, "exactly one call");
}

/// beta.18 (D-UI2): empty or invalid ID/key no longer abort in silence —
/// static ⚠️ with no echo and re-asking the same prompt; the valid one closes.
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
    .expect("after the re-asks the flow closes (before: UserAborted)");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("⚠️ Invalid model ID"),
        "invalid ID repainted:\n{captured}"
    );
    assert!(
        captured.contains("⚠️ Invalid API key"),
        "invalid key repainted:\n{captured}"
    );
    assert!(
        !captured.contains("bad key"),
        "no echo of the typed key:\n{captured}"
    );
    assert_eq!(
        captured
            .matches("INPUT Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)")
            .count(),
        3,
        "same ID prompt at each re-ask:\n{captured}"
    );
    assert_eq!(
        captured
            .matches("SECRET INPUT API Key (not shown on screen)")
            .count(),
        3,
        "same key prompt at each re-ask:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("preset in the mailbox");
    assert_eq!(preset.model, "mistral/embed-1");
    assert_eq!(preset.api_key.as_deref(), Some("sk-ok-1"));
}

/// V-17: human name of the action (never the Debug) and guide notes
/// (configure-later / missing venv) only when they apply.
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
        "human name:\n{done}"
    );
    assert!(
        !done.contains("ChangeEmbedder successfully"),
        "never the enum Debug:\n{done}"
    );
    assert!(
        done.contains("The RAG will not work unless you add a model in /vault/.tepochcalli/models")
            && done.contains("tepochcalli.toml.example"),
        "configure-later note:\n{done}"
    );
    assert!(
        done.contains("No .venv found") && done.contains("uvx tepochcalli update"),
        "missing-venv note:\n{done}"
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
        "no notes when they do not apply:\n{clean}"
    );
}

/// S3b: V-11 in the interactive wizard lists the installed snapshot;
/// picking it preselects model+sha verbatim with no typed input and no
/// HTTP probe call (empty fake HTTP would fail the typed path).
#[test]
fn v11_snapshot_pick_preselects_the_sha_without_typing_or_http() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"org/old\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");
    let sha = "2222222222222222222222222222222222222222";
    let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");

    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    // Selects: V-11 snapshot row, then Accept.
    let ui = TapUi::new(vec![0, 0], vec![]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("snapshot pick closes V-11");
    assert!(accepted);
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("the pick travels in the mailbox");
    assert_eq!(preset.model, "BAAI/bge-m3");
    assert_eq!(preset.revision.as_deref(), Some(sha), "sha reused verbatim");
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("BAAI/bge-m3 @ 2222222 (Weights 10 B)"),
        "the V-11 row is offered:\n{captured}"
    );
    assert!(
        !captured.contains("INPUT"),
        "no typed ID asked:\n{captured}"
    );
}

/// B5: the weight line follows the active revision when two revisions of
/// the same model are installed.
#[test]
fn v10_weight_line_follows_the_active_revision() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    let sha_old = "1111111111111111111111111111111111111111";
    let sha_new = "2222222222222222222222222222222222222222";
    for (sha, bytes) in [(sha_old, 10usize), (sha_new, 20usize)] {
        let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
        std::fs::create_dir_all(&snap).expect("snapshot fixture");
        std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(snap.join("model.safetensors"), vec![7u8; bytes]).expect("weights fixture");
    }
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\n\
             revision = \"{sha_new}\"\ndevice = \"cpu\"\n"
        ),
    )
    .expect("toml fixture");
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    let rendered = mode_screen(&v, &facts(), false).render();
    assert!(
        rendered.contains("- Weights 20 B"),
        "active revision's weight shown:\n{rendered}"
    );
    assert!(
        !rendered.contains("- Weights 10 B"),
        "older revision's weight is not shown:\n{rendered}"
    );
    assert!(
        rendered.contains("BAAI/bge-m3 @ 2222222 (Weights 20 B) (active)"),
        "the active row is marked:\n{rendered}"
    );
}

/// gap11: V-11 "Cancel" row returns to the menu (`plan_input` false) with
/// no typed input and no preset written; "Type a new HuggingFace ID" after
/// the snapshot list falls through to the typed prompt.
#[test]
fn v11_cancel_and_type_new_rows_after_a_snapshot_list() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"org/old\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");
    let sha = "2222222222222222222222222222222222222222";
    let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();

    // Cancel row index 2 = 1 snapshot + "Type a new HuggingFace ID" + "Cancel".
    let ui = TapUi::new(vec![2], vec![]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("cancel returns to the menu");
    assert!(!accepted, "Cancel returns false without writing a preset");
    assert!(take_preselected().is_none(), "cancel writes no preset");
    let captured = ui.captured().join("\n");
    assert!(
        !captured.contains("INPUT"),
        "cancel asks no typed ID:\n{captured}"
    );

    // Type-new row index 1, then Accept.
    let ui = TapUi::new(vec![1, 0], vec!["BAAI/bge-m3".to_string()]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("typed path closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("BAAI/bge-m3 @ 2222222 (Weights 10 B)"),
        "snapshot rows are offered first:\n{captured}"
    );
    assert!(
        captured.contains("Type a new HuggingFace ID"),
        "typed row is offered:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("typed id travels in the mailbox");
    assert_eq!(preset.model, "BAAI/bge-m3");
    assert_eq!(preset.revision, None, "typed path does not pin in V-11");
}

/// S3c: the V-10 menu screen annotates a persisted `cuda*` device as
/// unavailable when no NVIDIA GPU was probed, shows the preferred
/// "Weights", and rendering never rewrites the persisted config.
#[test]
fn v10_screen_annotates_persisted_cuda_unavailable_without_rewriting_config() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    let toml = "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\n\
                revision = \"2222222222222222222222222222222222222222\"\ndevice = \"cuda:0\"\n";
    std::fs::write(rt.join("tepochcalli.toml"), toml).expect("config fixture");
    let snap = rt
        .join("models")
        .join("BAAI__bge-m3@2222222222222222222222222222222222222222");
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");

    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    let rendered = mode_screen(&v, &facts(), false).render();
    assert!(
        rendered.contains("unavailable: no NVIDIA GPU detected"),
        "persisted cuda annotated unavailable:\n{rendered}"
    );
    assert!(
        rendered.contains("Weights"),
        "honest weight label:\n{rendered}"
    );
    assert_eq!(
        std::fs::read_to_string(rt.join("tepochcalli.toml")).expect("config intact"),
        toml,
        "display annotation never rewrites the persisted config"
    );
}
