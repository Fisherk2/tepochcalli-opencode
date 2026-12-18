//! `--model`/`--revision`: the already-decided local embedder, with no prompts.
//!
//! Composes the same path as `int_failure_frame_contract` (real `cli/` modules
//! + port doubles) because the real gate would download over the network: the
//!   flag does not change the gate policy, only how the ID is chosen.

#![allow(dead_code)] // included modules: the test only exercises F6 and the swap.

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

/// Venv interpreter: `run_flow_cli` does not try to spawn without it (F5 run).
fn fake_venv(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join("bin")
        .join("python");
    std::fs::create_dir_all(python.parent().expect("venv bin")).expect("venv dir fixture");
    std::fs::write(python, b"fake-python").expect("venv python fixture");
}

/// Snapshot the real gate would have materialized: `<slug>@<sha>/`.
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

/// `true` when the user saw no prompt (menu, ID or secret).
fn no_prompts_happened(ui: &TapUi) -> bool {
    !ui.events().into_iter().any(|event| {
        matches!(
            event,
            UiEvent::Select { .. } | UiEvent::Input { .. } | UiEvent::Secret { .. }
        )
    })
}

/// Checklist: `install --non-interactive --model X` installs with that model,
/// with no 41 nor confirmation: I3 writes the config from the plan and I5's gate
/// verifies it.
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

    let plan = take_install_plan().expect("the mailbox brings the --model plan");
    write_install_config(dir.path(), &plan).expect("I3 writes without asking");
    assert!(
        no_prompts_happened(&ui),
        "no menu, no ID: {:?}",
        ui.events()
    );
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains(&format!("model = \"{MODEL}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "the pin is the flag's SHA, got:\n{body}"
    );
    assert!(body.contains("device = \"cpu\""), "got:\n{body}");

    let gated = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("--model cannot abort: it is the user's explicit decision");
    assert_eq!(gated.provider, "local");
    assert_eq!(gated.model.as_deref(), Some(MODEL));
    assert_eq!(gated.revision.as_deref(), Some(SHA));
}

/// Explicit `--revision`: the down API does not prevent the pin (I3 writes the SHA
/// of the flag and I5's gate verifies it).
#[test]
fn install_con_revision_explicita_no_depende_de_la_metadata() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    materialize(dir.path(), MODEL, SHA);
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), None, &host);
    let ui = TapUi::new(vec![], vec![]);
    let proc = FakeProc::scripted([gate_ok(MODEL, 1024, 2_000_000_000)]);
    let http = FakeHttp::new(HashMap::new()); // every GET fails: no metadata
    let deps = Phase6Deps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        non_interactive: true,
    };
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    let plan = take_install_plan().expect("the mailbox brings the --model plan");
    write_install_config(dir.path(), &plan).expect("I3 writes with no metadata");
    let gated = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("--revision pins with no metadata");

    assert_eq!(gated.revision.as_deref(), Some(SHA));
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "got:\n{body}"
    );
}

/// With no `--revision` and no SHA to pin, the local plan brings no revision: I3
/// refuses to write a `local` with no pin (ADR-020 §4.5) and leaves no config.
#[test]
fn install_sin_sha_ni_revision_falla_sin_escribir_config() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, None, None, &host);
    let ui = TapUi::new(vec![], vec![]);

    let plan = take_install_plan().expect("the mailbox brings the --model plan");
    // With no pin there is no I2 to download nor I3 to write: the caller resolves
    // the SHA (HEAD) or fails in a typed way before the first write.
    assert!(
        matches!(
            plan,
            tepochcalli::application::embedder_menu::InstallPlan::Local { revision: None, .. }
        ),
        "with no --revision the plan invents no pin: {plan:?}"
    );
    assert!(
        !config_path(dir.path()).exists(),
        "a local with no SHA-40 leaves no config (not even `none`): {}",
        config_path(dir.path()).display()
    );
    assert!(
        no_prompts_happened(&ui),
        "the plan comes from the mailbox, with no prompts: {:?}",
        ui.events()
    );
}

/// `config embedder --model`: the change receives the already-decided choice,
/// downloads the snapshot (accumulating) and writes the config without asking for the ID.
/// With an explicit revision the metadata is not needed (the pin is already given).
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
    // Script with the download: metadata is not consulted (explicit pin).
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
        .expect("change with --model");
    let report = match outcome {
        ChangeOutcome::Changed(report) => report,
        ChangeOutcome::Deleted(_) => panic!("a new model is a change, not a deletion"),
    };

    assert_eq!(report.model, MODEL);
    assert!(report.downloaded, "destino nuevo ⇒ descarga");
    assert!(
        no_prompts_happened(&ui),
        "no menu nor ID: {:?}",
        ui.events()
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(
        body.contains(&format!("model = \"{MODEL}\"")),
        "got:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{SHA}\"")),
        "the pin travels to the config, got:\n{body}"
    );
}

/// S7: `install --model X --device cuda:0` escribe `device = "cuda:0"` en
/// `tepochcalli.toml` (the flag beats the live TOML).
#[test]
fn install_con_device_cuda_escribe_cuda_en_el_toml() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), Some("cuda:0"), &host);

    let plan = take_install_plan().expect("the mailbox brings the --model plan");
    write_install_config(dir.path(), &plan).expect("I3 writes without asking");
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains("device = \"cuda:0\""),
        "the flag pins cuda:0, got:\n{body}"
    );
}

/// S7: an invalid `--device` is not propagated: it falls to the live TOML (here `cpu`).
#[test]
fn install_con_device_invalido_cae_al_vivo() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let host = host_16gb();
    preselect_model(dir.path(), MODEL, Some(SHA), Some("banana"), &host);

    let plan = take_install_plan().expect("the mailbox brings the --model plan");
    write_install_config(dir.path(), &plan).expect("I3 writes without asking");
    let body = std::fs::read_to_string(config_path(dir.path())).expect("config escrita");
    assert!(
        body.contains("device = \"cpu\""),
        "invalid device ⇒ live/cpu, got:\n{body}"
    );
}

/// S7: edge validation — `--device` requires `--model`, clashes with
/// `--skip-model` and only accepts `cpu`/`cuda`/`cuda:N`.
#[test]
fn device_flag_se_valida_en_el_borde() {
    let mut err = Vec::new();
    // With no --model there is no device to pin.
    assert_eq!(
        install::validate_model_flags("install", None, None, Some("cuda:0"), false, &mut err),
        Err(2)
    );
    // Degraded carries no device.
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
    // Shape: cuda:N requires a numeric index.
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
            "{bad} is not a device"
        );
    }
    // Valid combination.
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
    assert!(err.is_empty(), "valid writes nothing: {err:?}");
}
