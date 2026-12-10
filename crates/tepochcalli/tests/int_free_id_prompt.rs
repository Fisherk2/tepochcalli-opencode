//! Gap 2 del auditor Phase 6.12: el prompt de id libre de AMBOS flujos (F6 y
//! cambio C1–C3) solo SUGIERE el ejemplo de Granite 311m como texto — nunca
//! vive en un slot `default` del input ni `selected` del menú (ADR-020 §4.1:
//! sin default ni preselección de modelo).
//!
//! Sin hijo y sin red: `tempfile` real, fakes compartidos (`TapUi`,
//! `FakeProc`/`RecordingProc`, `FakeHttp` con `sha` no-hex que corta el flujo
//! justo después del prompt).

mod common;

use common::hf::http_serving;
use common::{host_16gb, FakeHost, FakeHttp, FakeProc, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{run_phase6, Phase6Deps};
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, Ui, NO_DEFAULT};

/// El ejemplo que ADR-020 permite SUGERIR en el prompt (nunca preseleccionar).
const GRANITE_EXAMPLE: &str = "ibm-granite/granite-embedding-311m-multilingual-r2";
/// Id tecleado por el test: cualquiera plausible sirve para llegar al prompt.
const FREE_ID: &str = "org/some-embed-model";
/// Metadata HF que corta el flujo tras el prompt (gemelo del guard de sha).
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

/// Contrato del prompt de id libre en un flujo concreto: el ejemplo de
/// Granite aparece SOLO como texto del prompt, el input va sin default y
/// ninguna fila del menú del embedder queda preseleccionada.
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
        "un solo input de id libre, events: {events:?}"
    );
    let (prompt, default) = inputs[0];
    assert!(
        prompt.contains(GRANITE_EXAMPLE),
        "el prompt sugiere el ejemplo de Granite 311m, got: {prompt}"
    );
    assert_eq!(
        default, &None,
        "el input no puede llevar un model id en el slot default, got: {default:?}"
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
    assert!(!selects.is_empty(), "el menú del embedder debe preguntarse");
    for (options, default) in selects {
        assert_eq!(
            default, NO_DEFAULT,
            "sin fila preseleccionada en el menú, options: {options:?}"
        );
        assert!(
            options
                .iter()
                .all(|option| !option.contains(GRANITE_EXAMPLE) && !option.contains("311m")),
            "Granite solo vive en el prompt, no como fila del menú: {options:?}"
        );
    }
}

/// F6 (menú de instalación) y el cambio C1–C3 comparten el contrato del prompt:
/// ejemplo en el texto, cero default en el input, cero preselección en el menú.
#[test]
fn el_prompt_de_id_libre_sugiere_granite_sin_default_en_f6_y_cambio() {
    // --- F6: fila CPU → id libre → rechazo por sha no-hex → menú → fin. ---
    let ui = TapUi::new(vec![0, 2], vec![FREE_ID.to_string()]);
    let host = host_16gb();
    let proc = FakeProc::scripted([]);
    let http = http_serving(FREE_ID, SHA_MAIN);
    let vault = tempfile::tempdir().expect("vault fixture");
    run_phase6(&phase6_deps(&ui, &host, &proc, &http), vault.path())
        .expect("rechazo + «configurar después» completa F6 sin spawn");
    assert_free_id_prompt_contract(&ui);

    // --- Cambio C1–C3: mismo prompt, mismo contrato; el sha malo aborta. ---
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
        .expect_err("un sha no-hex aborta el cambio tras el prompt");
    assert_eq!(err, WizardError::ModelInvalid);
    assert!(
        proc.calls().is_empty(),
        "cero spawns tras el prompt, argv: {:?}",
        proc.calls()
    );
    assert_free_id_prompt_contract(&ui);
}
