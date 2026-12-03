//! F6: veredicto del gate antes de anunciar/Escribir (T6c, D59).
//!
//! Dos guardas de seguridad: (a) un `ok` del gate SIN snapshot materializado
//! no se anuncia como éxito ni deja config; (b) un gate fallado conserva la
//! config preexistente byte a byte. Sin proceso hijo: `tempfile` real y los
//! fakes compartidos (`TapUi`, `RecordingProc`, `FakeHttp`, `FakeHost`).

mod common;

use std::collections::HashMap;
use std::path::Path;

use common::{gate_ok, host_16gb, FakeHost, FakeHttp, RecordingProc, TapUi};
use tepochcalli::application::embedder_menu::Phase6Deps;
use tepochcalli::domain::{CancelToken, WizardError};

const MINILM: &str = "paraphrase-multilingual-MiniLM-L12-v2";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para fixtures de F6")
}

/// El gate corre con el intérprete del venv; sin él F6 falla antes del doble.
fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("intérprete fixture");
}

fn config_path(vault: &Path) -> std::path::PathBuf {
    vault.join(".tepochcalli/config/tepochcalli.toml")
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

/// AC T6(c): `ok:true` del CLI sin `<models>/<slug>@<sha>/` es fallo de fase.
/// Ni panel «Embedding OK» ni config: el modelo no está en disco.
#[test]
fn gate_ok_without_materialized_snapshot_fails_without_config() {
    let ui = TapUi::new(vec![0, 0], vec![]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([gate_ok(MINILM, 384, 650_000_000)]);
    let http = FakeHttp::new(HashMap::new());
    let vault = tmp();
    create_venv_python(vault.path());
    // El gate dijo ok pero no dejó snapshot: no se materializó ningún modelo.

    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("un gate sin snapshot no puede cerrar F6");

    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        !config_path(vault.path()).exists(),
        "sin snapshot no se escribe media config"
    );
    assert!(
        !ui.captured()
            .iter()
            .any(|line| line.starts_with("PANEL Embedding OK")),
        "no se anuncia un modelo que no está en disco: {:?}",
        ui.captured()
    );
}

/// Un fallo de F6 no puede pisar la config viva: el tmp+rename no se abre
/// hasta que el gate y la verificación del snapshot han pasado.
#[test]
fn failed_gate_leaves_preexisting_config_byte_identical() {
    let before = b"[embedding]\nprovider = \"local\"\nmodel = \"keep-me\"\n";
    let vault = tmp();
    let dir = vault.path().join(".tepochcalli").join("config");
    std::fs::create_dir_all(&dir).expect("config dir fixture");
    std::fs::write(dir.join("tepochcalli.toml"), before).expect("config preexistente");
    create_venv_python(vault.path());
    let ui = TapUi::new(vec![0, 0], vec![]);
    let host = host_16gb();
    let proc = RecordingProc::scripted([Err(WizardError::PhaseFailed)]);
    let http = FakeHttp::new(HashMap::new());

    let err = tepochcalli::application::embedder_menu::run_phase6(
        &deps(&ui, &host, &proc, &http),
        vault.path(),
    )
    .expect_err("un gate fallido debe fallar F6");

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
