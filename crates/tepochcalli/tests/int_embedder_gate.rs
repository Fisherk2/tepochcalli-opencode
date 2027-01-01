//! F6: gate verdict before announcing/writing (T6c, D59).
//!
//! Two safety guards: (a) a gate `ok` with NO materialized snapshot
//! is not announced as success nor leaves config; (b) a failed gate preserves the
//! pre-existing config byte for byte. No child process: real `tempfile` and the
//! fakes compartidos (`TapUi`, `RecordingProc`, `FakeHttp`, `FakeHost`).

mod common;

use std::path::Path;

use common::hf::local_http;
use common::{gate_ok, host_16gb, FakeHost, FakeHttp, RecordingProc, TapUi};
use tepochcalli::application::embedder_menu::Phase6Deps;
use tepochcalli::domain::{CancelToken, WizardError};

const MINILM: &str = "paraphrase-multilingual-MiniLM-L12-v2";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for F6 fixtures")
}

/// The gate runs with the venv interpreter; without it F6 fails before the double.
fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("interpreter's parent")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("fixture interpreter");
}

fn config_path(vault: &Path) -> std::path::PathBuf {
    vault.join(".tepochcalli/tepochcalli.toml")
}

fn deps<'a>(
    ui: &'a TapUi,
    host: &'a FakeHost,
    proc: &'a RecordingProc,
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

/// AC T6(c): `ok:true` from the CLI with no `<models>/<slug>@<sha>/` is a stage failure.
/// Neither an "Embedding OK" panel nor config: the model is not on disk.
#[test]
fn gate_ok_without_materialized_snapshot_fails_without_config() {
    let ui = TapUi::new(vec![0, 0], vec![MINILM.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(MINILM, 384, 650_000_000)]);
    let http = local_http(MINILM);
    let vault = tmp();
    create_venv_python(vault.path());
    // The gate said ok but left no snapshot: no model was materialized.

    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("a gate with no snapshot cannot close F6");

    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        !config_path(vault.path()).exists(),
        "with no snapshot no half config is written"
    );
    assert!(
        !ui.captured()
            .iter()
            .any(|line| line.starts_with("PANEL Embedding OK")),
        "a model that is not on disk is not announced: {:?}",
        ui.captured()
    );
}

/// An F6 failure cannot overwrite the live config: tmp+rename does not open
/// until the gate and the snapshot verification have passed.
#[test]
fn failed_gate_leaves_preexisting_config_byte_identical() {
    let before = b"[embedding]\nprovider = \"local\"\nmodel = \"keep-me\"\n";
    let vault = tmp();
    let dir = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&dir).expect("runtime dir fixture");
    std::fs::write(dir.join("tepochcalli.toml"), before).expect("config preexistente");
    create_venv_python(vault.path());
    let ui = TapUi::new(vec![0, 0], vec![MINILM.to_string()]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([Err(WizardError::PhaseFailed)]);
    let http = local_http(MINILM);

    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("a failed gate must fail F6");

    assert_eq!(err, WizardError::PhaseFailed);
    let after = std::fs::read(dir.join("tepochcalli.toml")).expect("config intacta");
    assert_eq!(
        after, before,
        "interrupted F6 must leave config byte-identical"
    );
    assert!(
        !dir.join("tepochcalli.toml.tmp").exists(),
        "no temp file may leak after a failed write"
    );
}
