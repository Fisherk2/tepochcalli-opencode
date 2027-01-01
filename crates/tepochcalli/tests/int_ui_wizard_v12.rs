//! V-12 in-process: base URL / ID validation and the probe outcomes (success,
//! failure, Skip, unavailable). No TTY nor child.

mod common;

use std::cell::RefCell;

use common::{FakeHttp, TapUi};
use tepochcalli::adapters::ui_wizard::plan_input;
use tepochcalli::application::embedder_menu::take_preselected;
use tepochcalli::application::{EmbedderPresence, HomeView};
use tepochcalli::domain::{installed_state, menu_spec, EmbedderChoice, WizardError};
use tepochcalli::ports::{HttpClient, HttpPostError};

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
