//! V-12 probe in-process: error retention, cause clauses, secret scrubber,
//! the V-13-style progress screen and re-asks. No TTY nor child.

mod common;

use std::cell::RefCell;

use common::{FakeHttp, LogSink, ProgressTapUi, TapUi};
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
