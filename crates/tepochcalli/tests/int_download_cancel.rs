//! S2 / R-offline-2: cancelación de la descarga por CLI de HuggingFace.
//!
//! La unidad cancelable es el HIJO (`uvx hf download` vía
//! `CommandRunner::run_cancellable`, que mata al grupo en el adaptador real).
//! Estos tests pinnean el contrato del módulo `model_download` con fakes
//! deterministas (sin red ni binario): token disparado ⇒ sin spawn, SIGINT a
//! mitad ⇒ se purga SOLO el parcial y el snapshot completo se conserva (P2,
//! excepción escrita a R-offline-3). El kill real del grupo vive en el
//! adaptador y se ejercita con `sleep` en el último test: lanza el hijo por
//! `StdCommandRunner`, que no contiene los marcadores textuales del guard de
//! tiers (`Command::new`/`bin()`), así que el guard NO lo detecta — el fichero
//! sigue siendo `int_` como excepción no capturada, no como excepción admitida
//! por la guarda.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::RecordingProc;
use tepochcalli::adapters::StdCommandRunner;
use tepochcalli::application::model_download::{run_download, DownloadSpec};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner};

const MODEL: &str = "BAAI/bge-m3";
const SHA: &str = "abcdef1234567890abcdef1234567890abcdef12";

/// Fake que simula la cancelación a mitad: materializa el parcial (como haría
/// el hijo antes del SIGINT) y devuelve el `UserAborted` que el watcher del
/// adaptador real produce tras el kill del grupo.
struct AbortingProc {
    models: PathBuf,
    partial: String,
}

impl CommandRunner for AbortingProc {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        Err(WizardError::Internal)
    }

    fn run_cancellable(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
        _cancel: &CancelToken,
    ) -> Result<CommandOutput, WizardError> {
        std::fs::create_dir_all(self.models.join(&self.partial)).expect("parcial fixture");
        Err(WizardError::UserAborted)
    }
}

/// Token ya disparado ⇒ `UserAborted` sin spawn (default del port).
#[test]
fn download_cancel_sin_spawn_con_token_disparado() {
    let models = tempfile::tempdir().expect("tempdir");
    let proc = RecordingProc::scripted([Ok(CommandOutput {
        status: 0,
        stdout: String::new(),
        stderr: String::new(),
    })]);
    let token = CancelToken::new();
    token.cancel();

    let got = run_download(
        &proc,
        &DownloadSpec {
            uvx: Path::new("uvx"),
            models_base: models.path(),
            model_id: MODEL,
            revision: SHA,
            token: None,
        },
        &token,
    );

    assert_eq!(got, Err(WizardError::UserAborted));
    assert!(
        proc.calls().is_empty(),
        "un token disparado no llega a spawnear"
    );
}

/// RED (TDD): SIGINT a mitad ⇒ se purga SOLO el parcial; el snapshot
/// completo previo y `.cache/` sobreviven (P2).
#[test]
fn download_cancel_purga_parcial_y_conserva_completo() {
    let models = tempfile::tempdir().expect("tempdir");
    let old = models.path().join("old@sha");
    std::fs::create_dir_all(&old).expect("snapshot previo fixture");
    let cache = models.path().join(".cache");
    std::fs::create_dir_all(&cache).expect("workspace fixture");
    std::fs::write(cache.join("bookkeeping.json"), b"{}").expect("bookkeeping fixture");
    let proc = AbortingProc {
        models: models.path().to_path_buf(),
        partial: format!("{}@{SHA}", "BAAI__bge-m3"),
    };
    let token = CancelToken::new();

    let got = run_download(
        &proc,
        &DownloadSpec {
            uvx: Path::new("uvx"),
            models_base: models.path(),
            model_id: MODEL,
            revision: SHA,
            token: None,
        },
        &token,
    );

    assert_eq!(got, Err(WizardError::UserAborted));
    assert!(
        !models.path().join(format!("BAAI__bge-m3@{SHA}")).exists(),
        "el parcial de la descarga cancelada se purga"
    );
    assert!(old.is_dir(), "el snapshot completo previo se conserva (P2)");
    assert!(
        cache.join("bookkeeping.json").is_file(),
        "el bookkeeping `.cache/huggingface/` queda dentro del snapshot"
    );
}

/// El kill del grupo corta la espera: `UserAborted` rápido, no el plazo.
/// Único test con proceso real (`sleep`, no el binario): ejercita el seam
/// `process_group`/`kill_group` del adaptador (b9).
#[cfg(unix)]
#[test]
fn download_cancel_kill_corta_la_espera() {
    let cwd = tempfile::tempdir().expect("tempdir");
    let token = CancelToken::new();
    let arm = token.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        arm.cancel();
    });
    let started = Instant::now();
    let got = StdCommandRunner.run_cancellable(
        "sleep",
        &["30"],
        cwd.path(),
        &[],
        Duration::from_secs(30),
        &token,
    );
    let elapsed = started.elapsed();
    assert_eq!(got, Err(WizardError::UserAborted));
    assert!(
        elapsed < Duration::from_secs(5),
        "el kill corta la espera, no el plazo de 30 s: {elapsed:?}"
    );
}
