//! S2 / R-offline-2: cancellation of the HuggingFace CLI download.
//!
//! The cancellable unit is the CHILD (`uvx hf download` via
//! `CommandRunner::run_cancellable`, which kills the group in the real adapter).
//! These tests pin the `model_download` module contract with deterministic
//! fakes (no network nor binary): fired token ⇒ no spawn, SIGINT half-way
//! ⇒ only the partial is purged and the complete snapshot is preserved (P2,
//! written exception to R-offline-3). The real group kill lives in the
//! adapter and is exercised with `sleep` in the last test: it launches the child via
//! `StdCommandRunner`, which contains none of the textual tier-guard markers
//! (`Command::new`/`bin()`), so the guard does NOT detect it — the file
//! stays `int_` as an uncaptured exception, not an admitted exception
//! by the guard.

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

/// Fake simulating mid-way cancellation: materializes the partial (as the
/// child would before the SIGINT) and returns the `UserAborted` the real
/// adapter's watcher produces after the group kill.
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

/// Already-fired token ⇒ `UserAborted` with no spawn (port default).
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
    assert!(proc.calls().is_empty(), "a fired token never spawns");
}

/// RED (TDD): SIGINT half-way ⇒ only the partial is purged; the previous complete
/// snapshot and `.cache/` survive (P2).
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
        "the partial of the cancelled download is purged"
    );
    assert!(
        old.is_dir(),
        "the previous complete snapshot is preserved (P2)"
    );
    assert!(
        cache.join("bookkeeping.json").is_file(),
        "the `.cache/huggingface/` bookkeeping stays inside the snapshot"
    );
}

/// The group kill cuts the wait: fast `UserAborted`, not the deadline.
/// Only test with a real process (`sleep`, not the binary): exercises the seam
/// `process_group`/`kill_group` of the adapter (b9).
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
        "the kill cuts the wait, not the 30 s deadline: {elapsed:?}"
    );
}
