//! Gap 2 of the Phase 6.12 auditor: the free-id prompt of BOTH flows (F6 and
//! the C1–C3 change) only SUGGESTS the Granite 311m example as text — it never
//! lives in an `input` `default` slot nor a menu `selected` (ADR-020 §4.1:
//! no model default nor preselection).
//!
//! No child and no network: real `tempfile`, shared fakes (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp` with a non-hex `sha` cutting the flow
//! right after the prompt).

mod common;

use common::hf::http_serving;
use common::{host_16gb, FakeHost, FakeHttp, FakeProc, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{run_phase6, Phase6Deps};
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, Ui, NO_DEFAULT};

/// The example ADR-020 allows SUGGESTING in the prompt (never preselecting).
const GRANITE_EXAMPLE: &str = "ibm-granite/granite-embedding-311m-multilingual-r2";
/// Id typed by the test: any plausible one serves to reach the prompt.
const FREE_ID: &str = "org/some-embed-model";
/// HF metadata cutting the flow after the prompt (twin of the sha guard).
const SHA_MAIN: &str = "{\"sha\":\"main\"}";

fn phase6_deps<'a>(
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
        cancel: CancelToken::new(),
        non_interactive: false,
    }
}

/// Free-id prompt contract in a concrete flow: the Granite example
/// appears ONLY as prompt text, the input goes with no default and
/// no row of the embedder menu is preselected.
fn assert_free_id_prompt_contract(ui: &TapUi) {
    let events = ui.events();

    let inputs: Vec<(&String, &Option<String>)> = events
        .iter()
        .filter_map(|event| match event {
            UiEvent::Input { prompt, default } => Some((prompt, default)),
            _ => None,
        })
        .collect();
    assert_eq!(
        inputs.len(),
        1,
        "a single free-id input, events: {events:?}"
    );
    let (prompt, default) = inputs[0];
    assert!(
        prompt.contains(GRANITE_EXAMPLE),
        "the prompt suggests the Granite 311m example, got: {prompt}"
    );
    assert_eq!(
        default, &None,
        "the input cannot carry a model id in the default slot, got: {default:?}"
    );

    let selects: Vec<(&Vec<String>, usize)> = events
        .iter()
        .filter_map(|event| match event {
            UiEvent::Select {
                prompt,
                options,
                default,
            } if prompt.contains("Embedding provider") => Some((options, *default)),
            _ => None,
        })
        .collect();
    assert!(!selects.is_empty(), "the embedder menu must be asked");
    for (options, default) in selects {
        assert_eq!(
            default, NO_DEFAULT,
            "no preselected row in the menu, options: {options:?}"
        );
        assert!(
            options
                .iter()
                .all(|option| !option.contains(GRANITE_EXAMPLE) && !option.contains("311m")),
            "Granite only lives in the prompt, not as a menu row: {options:?}"
        );
    }
}

/// F6 (install menu) and the C1–C3 change share the prompt contract:
/// example in the text, zero default in the input, zero preselection in the menu.
#[test]
fn el_prompt_de_id_libre_sugiere_granite_sin_default_en_f6_y_cambio() {
    // --- F6: CPU row → free id → rejection by non-hex sha → menu → end. ---
    let ui = TapUi::new(vec![0, 2], vec![FREE_ID.to_string()]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = http_serving(FREE_ID, SHA_MAIN);
    let vault = tempfile::tempdir().expect("vault fixture");
    run_phase6(&phase6_deps(&ui, &host, &proc, &http), vault.path())
        .expect("rejection + 'configure later' completes F6 with no spawn");
    assert_free_id_prompt_contract(&ui);

    // --- C1–C3 change: same prompt, same contract; the bad sha aborts. ---
    let vault = tempfile::tempdir().expect("vault fixture");
    let ui = TapUi::new(vec![0], vec![FREE_ID.to_string()]);
    let proc = RecordingProc::scripted([]);
    let http = http_serving(FREE_ID, SHA_MAIN);
    let deps = ChangeDeps {
        ui: &ui,
        host: &host_16gb(),
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: std::path::PathBuf::from("uvx"),
        non_interactive: true,
    };
    let err = run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: true })
        .expect_err("a non-hex sha aborts the change after the prompt");
    assert_eq!(err, WizardError::ModelInvalid);
    assert!(
        proc.calls().is_empty(),
        "zero spawns after the prompt, argv: {:?}",
        proc.calls()
    );
    assert_free_id_prompt_contract(&ui);
}
