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
#[path = "../src/cli/install_lifecycle.rs"]
mod install_lifecycle;
#[path = "../src/cli/install_model.rs"]
mod install_model;
#[path = "../src/cli/install_phases.rs"]
mod install_phases;
#[path = "../src/cli/install_tree.rs"]
mod install_tree;
#[path = "../src/cli/install_venv_deps.rs"]
mod install_venv_deps;
#[path = "../src/cli/report.rs"]
mod report;
#[path = "../src/cli/usage.rs"]
mod usage;

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::hf::{hf_meta, http_serving};
use common::{gate_ok, host_16gb, FakeHttp, FakeProc, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{
    preselect_model, run_install_gate, take_install_plan, write_install_config,
};
use tepochcalli::application::Phase6Deps;
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome};
use tepochcalli::domain::{CancelToken, VaultPath};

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
    std::fs::write(dir.join("model.safetensors"), b"w").expect("weights fixture");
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
/// sin 41 ni confirmación: I3 escribe la config desde el plan y el gate de I5
/// la verifica.
#[test]
fn install_con_model_no_pregunta_y_escribe_la_config() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    materialize(dir.path(), MODEL, SHA);
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), None, &host);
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

    let plan = take_install_plan().expect("el buzón trae el plan --model");
    write_install_config(dir.path(), &plan).expect("I3 escribe sin preguntar");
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

    let gated = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("--model no puede abortar: es la decisión explícita del usuario");
    assert_eq!(gated.provider, "local");
    assert_eq!(gated.model.as_deref(), Some(MODEL));
    assert_eq!(gated.revision.as_deref(), Some(SHA));
}

/// `--revision` explícita: la API caída no impide el pin (I3 escribe el SHA
/// del flag y el gate de I5 lo verifica).
#[test]
fn install_con_revision_explicita_no_depende_de_la_metadata() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    materialize(dir.path(), MODEL, SHA);
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), None, &host);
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

    let plan = take_install_plan().expect("el buzón trae el plan --model");
    write_install_config(dir.path(), &plan).expect("I3 escribe sin metadata");
    let gated = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("--revision fija el pin sin metadata");

    assert_eq!(gated.revision.as_deref(), Some(SHA));
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "got:\n{body}"
    );
}

/// Sin `--revision` y sin SHA que pinear, el plan local no trae revisión: I3
/// se niega a escribir `local` sin pin (ADR-020 §4.5) y no deja config.
#[test]
fn install_sin_sha_ni_revision_falla_sin_escribir_config() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, None, None, &host);
    let ui = TapUi::new(vec![], vec![]);

    let plan = take_install_plan().expect("el buzón trae el plan --model");
    // Sin pin no hay I2 que descargar ni I3 que escribir: el caller resuelve
    // el SHA (HEAD) o falla tipado antes del primer write.
    assert!(
        matches!(
            plan,
            tepochcalli::application::embedder_menu::InstallPlan::Local { revision: None, .. }
        ),
        "sin --revision el plan no inventa pin: {plan:?}"
    );
    assert!(
        !config_path(dir.path()).exists(),
        "un local sin SHA-40 no deja config (ni siquiera `none`): {}",
        config_path(dir.path()).display()
    );
    assert!(
        no_prompts_happened(&ui),
        "el plan sale del buzón, sin prompts: {:?}",
        ui.events()
    );
}

/// `config embedder --model`: el cambio recibe la elección ya decidida,
/// descarga el snapshot (acumulando) y escribe la config sin preguntar el ID.
/// Con revisión explícita la metadata no hace falta (el pin ya viene dado).
#[test]
fn config_embedder_con_model_no_pregunta_el_id_y_escribe_la_config() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"old/model\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");
    let host = host_16gb();
    preselect_model(vault.path(), MODEL, Some(SHA), None, &host);
    let ui = TapUi::new(vec![], vec![]);
    // Guion con la descarga: la metadata no se consulta (pin explícito).
    let proc = RecordingProc::scripted([Ok(tepochcalli::ports::CommandOutput {
        status: 0,
        stdout: String::new(),
        stderr: String::new(),
    })]);
    let http = FakeHttp::new(HashMap::new());
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: std::path::PathBuf::from("uvx"),
        non_interactive: true,
    };

    let outcome = run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: true })
        .expect("cambio con --model");
    let report = match outcome {
        ChangeOutcome::Changed(report) => report,
        ChangeOutcome::Deleted(_) => panic!("un modelo nuevo es cambio, no borrado"),
    };

    assert_eq!(report.model, MODEL);
    assert!(report.downloaded, "destino nuevo ⇒ descarga");
    assert!(
        no_prompts_happened(&ui),
        "sin menú ni ID: {:?}",
        ui.events()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(
        body.contains(&format!("model = \"{MODEL}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "el pin viaja a la config, got:\n{body}"
    );
}

/// S7: `install --model X --device cuda:0` escribe `device = "cuda:0"` en
/// `tepochcalli.toml` (el flag gana al TOML vivo).
#[test]
fn install_con_device_cuda_escribe_cuda_en_el_toml() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), Some("cuda:0"), &host);

    let plan = take_install_plan().expect("el buzón trae el plan --model");
    write_install_config(dir.path(), &plan).expect("I3 escribe sin preguntar");
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains("device = \"cuda:0\""),
        "el flag fija cuda:0, got:\n{body}"
    );
}

/// S7: un `--device` inválido no se propaga: cae al TOML vivo (aquí `cpu`).
#[test]
fn install_con_device_invalido_cae_al_vivo() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), Some("banana"), &host);

    let plan = take_install_plan().expect("el buzón trae el plan --model");
    write_install_config(dir.path(), &plan).expect("I3 escribe sin preguntar");
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains("device = \"cpu\""),
        "device inválido ⇒ vivo/cpu, got:\n{body}"
    );
}

/// S7: validación del borde — `--device` exige `--model`, choca con
/// `--skip-model` y solo acepta `cpu`/`cuda`/`cuda:N`.
#[test]
fn device_flag_se_valida_en_el_borde() {
    let mut err = Vec::new();
    // Sin --model no hay device que fijar.
    assert_eq!(
        install::validate_model_flags("install", None, None, Some("cuda:0"), false, &mut err),
        Err(2)
    );
    // Degradado no lleva device.
    err.clear();
    assert_eq!(
        install::validate_model_flags(
            "install",
            Some(MODEL),
            Some(SHA),
            Some("cuda:0"),
            true,
            &mut err
        ),
        Err(2)
    );
    // Forma: cuda:N exige índice numérico.
    for bad in ["gpu", "cuda:", "cuda:N", "cpu0", ""] {
        err.clear();
        assert_eq!(
            install::validate_model_flags(
                "install",
                Some(MODEL),
                Some(SHA),
                Some(bad),
                false,
                &mut err
            ),
            Err(2),
            "{bad} no es device"
        );
    }
    // Combinación válida.
    err.clear();
    assert_eq!(
        install::validate_model_flags(
            "install",
            Some(MODEL),
            Some(SHA),
            Some("cuda:0"),
            false,
            &mut err
        ),
        Ok(())
    );
    assert!(err.is_empty(), "válido no escribe: {err:?}");
}
