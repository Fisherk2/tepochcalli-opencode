//! `--model`/`--revision`: el embedder local ya decidido, sin prompts.
//!
//! Compone el mismo camino que `int_failure_frame_contract` (módulos `cli/`
//! reales + dobles de puerto) porque el gate real descargaría por red: el
//! flag no cambia la política del gate, solo cómo se elige el ID.

#![allow(dead_code)] // módulos incluidos: el test solo ejercita F6 y el swap.

#[path = "../src/cli/cancel_aware.rs"]
mod cancel_aware;
#[path = "../src/cli/flags.rs"]
mod flags;
#[path = "../src/cli/install.rs"]
mod install;
#[path = "../src/cli/install_phases.rs"]
mod install_phases;
#[path = "../src/cli/report.rs"]
mod report;
#[path = "../src/cli/usage.rs"]
mod usage;

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::swap_support::{hf_meta, http_serving, installed_vault, refresh_ok, HF_SHA, NEW_MODEL};
use common::{gate_ok, host_16gb, FakeHttp, FakeProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::preselect_model;
use tepochcalli::application::swap::{run_swap, SwapDeps, SwapOptions};
use tepochcalli::application::Phase6Deps;
use tepochcalli::domain::{CancelToken, VaultPath, WizardError};

const MODEL: &str = "BAAI/bge-m3";
const SHA: &str = "1111111111111111111111111111111111111111";

/// Interprete del venv: `run_flow_cli` no intenta spawn sin él (F5 corrida).
fn fake_venv(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join("bin")
        .join("python");
    std::fs::create_dir_all(python.parent().expect("venv bin")).expect("venv dir fixture");
    std::fs::write(python, b"fake-python").expect("venv python fixture");
}

/// Snapshot que el gate real habría materializado: `<slug>@<sha>/`.
fn materialize(vault: &Path, model: &str, revision: &str) {
    let dir = vault
        .join(".tepochcalli")
        .join("models")
        .join(format!("{}@{revision}", model.replace('/', "__")));
    std::fs::create_dir_all(&dir).expect("snapshot dir fixture");
    std::fs::write(dir.join("config.json"), b"{}").expect("snapshot file fixture");
}

fn config_path(vault: &Path) -> std::path::PathBuf {
    vault.join(".tepochcalli").join("tepochcalli.toml")
}

/// `true` cuando el usuario no vio ningún prompt (menú, ID o secreto).
fn no_prompts_happened(ui: &TapUi) -> bool {
    !ui.events().into_iter().any(|event| {
        matches!(
            event,
            UiEvent::Select { .. } | UiEvent::Input { .. } | UiEvent::Secret { .. }
        )
    })
}

/// Checklist: `install --non-interactive --model X` instala con ese modelo,
/// sin 41 ni confirmación, y solo tras el gate verificado escribe la config.
#[test]
fn install_con_model_no_pregunta_y_escribe_la_config() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    materialize(dir.path(), MODEL, SHA);
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), &host);
    let ui = TapUi::new(vec![], vec![]);
    let proc = FakeProc::scripted([gate_ok(MODEL, 1024, 2_000_000_000)]);
    let http = http_serving(MODEL, &hf_meta(SHA));
    let deps = Phase6Deps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        non_interactive: true,
    };
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    let report = install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut None)
        .expect("--model no puede abortar: es la decisión explícita del usuario");

    assert_eq!(report.provider, "local");
    assert_eq!(report.model.as_deref(), Some(MODEL));
    assert_eq!(report.revision.as_deref(), Some(SHA));
    assert!(
        no_prompts_happened(&ui),
        "sin menú, sin ID: {:?}",
        ui.events()
    );
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains(&format!("model = \"{MODEL}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "el pin es el SHA del flag, got:\n{body}"
    );
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");
}

/// `--revision` explícita: la API caída no impide el pin (el gate sigue
/// materializando y verificando antes de escribir).
#[test]
fn install_con_revision_explicita_no_depende_de_la_metadata() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    materialize(dir.path(), MODEL, SHA);
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), &host);
    let ui = TapUi::new(vec![], vec![]);
    let proc = FakeProc::scripted([gate_ok(MODEL, 1024, 2_000_000_000)]);
    let http = FakeHttp::new(HashMap::new()); // toda GET falla: sin metadata
    let deps = Phase6Deps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        non_interactive: true,
    };
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    let report = install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut None)
        .expect("--revision fija el pin sin metadata");

    assert_eq!(report.revision.as_deref(), Some(SHA));
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "got:\n{body}"
    );
}

/// Sin `--revision` y sin SHA de la API: fallo tipado, sin degradar a `none`
/// y sin dejar config. Un `--model` explícito no puede acabar en `none`.
#[test]
fn install_sin_sha_ni_revision_falla_sin_escribir_config() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, None, &host);
    let ui = TapUi::new(vec![], vec![]);
    // Sin script: cualquier spawn del gate revienta el test.
    let proc = FakeProc::scripted([]);
    // Metadata sin `sha`: la API no dio commit que pinear.
    let http = http_serving(MODEL, r#"{"gated":false,"tags":["sentence-transformers"]}"#);
    let deps = Phase6Deps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        non_interactive: true,
    };
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    let code = install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut None)
        .expect_err("sin SHA-40 no se escribe config");

    assert_eq!(
        code,
        WizardError::ModelInvalid.exit_code(),
        "fallo tipado 43"
    );
    assert!(
        !config_path(dir.path()).exists(),
        "un local sin SHA-40 no deja config (ni siquiera `none`): {}",
        config_path(dir.path()).display()
    );
}

/// `config embedder --model`: el swap recibe la elección ya decidida, corre
/// gate + refresh y escribe la config sin preguntar el ID.
#[test]
fn config_embedder_con_model_no_pregunta_el_id_y_escribe_la_config() {
    let vault = installed_vault();
    let host = host_16gb();
    preselect_model(vault.path(), NEW_MODEL, Some(HF_SHA), &host);
    let ui = TapUi::new(vec![], vec![]);
    let proc = FakeProc::scripted([gate_ok(NEW_MODEL, 1024, 3_000_000_000), refresh_ok(2)]);
    let http = http_serving(NEW_MODEL, &hf_meta(HF_SHA));
    let deps = SwapDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        non_interactive: false,
    };
    let opts = SwapOptions {
        confirm: true,
        keep_previous: false,
    };

    let report = run_swap(&deps, vault.path(), &opts).expect("swap con --model");

    assert_eq!(report.model, NEW_MODEL);
    assert!(
        no_prompts_happened(&ui),
        "sin menú ni ID: {:?}",
        ui.events()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config conmutada");
    assert!(
        body.contains(&format!("model = \"{NEW_MODEL}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{HF_SHA}\"")),
        "el pin viaja a la config, got:\n{body}"
    );
}
