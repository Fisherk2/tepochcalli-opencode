//! Gap #6 — cancellable-gate composition (R-offline-2 / T16) under
//! `run_phase6`: the `None ⇒ Err(Internal)` branch of
//! `embedder_gate::run_gate_cancellable` and partial purging in the
//! FULL composition (until now purging was an observable no-op in
//! every test).
//!
//! C4: the UI no longer fires the token (there is no Cancel button); SIGINT is
//! translated by the composition root, so the cancellation fake fires the
//! token from the test before running the phase. Real `tempfile` vaults
//! (D26), no child process and no TTY.

// Shared fakes: this target reuses four of them.
mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use common::hf::{hf_meta, http_serving};
use common::{host_16gb, FakeHost, RecordingProc};
use tepochcalli::domain::{CancelToken, MenuAction, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, HttpClient, MenuView, Ui};
use tepochcalli::Phase6Deps;

/// Id and revision typed by the test in V-11 and served by the fake API: the gate's
/// snapshot is `<slug>@<sha>`.
const MINILM: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const MINILM_SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for gate-cancel fixtures")
}

/// Materializes the venv interpreter: without it `run_flow_cli` returns
/// `Internal` BEFORE touching the `CommandRunner`, and the test would measure something
/// other than the gate composition.
fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("venv python fixture");
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a dyn CommandRunner,
    http: &'a dyn HttpClient,
    cancel: CancelToken,
) -> Phase6Deps<'a> {
    Phase6Deps {
        ui,
        host,
        proc,
        http,
        cancel,
        non_interactive: false,
    }
}

/// What the download screen does with `work`. The UI NEVER touches the token:
/// in C4 only the composition root fires it upon receiving SIGINT.
#[derive(Clone, Copy)]
enum Screen {
    /// Runs `work()` on screen and returns the gate result.
    RunWork,
    /// A UI that gives up: it never runs `work` ⇒ the gate's `outcome`
    /// stays `None`.
    NeverRunWork,
}

/// Fake `Ui` of the gate: answers the menu by script and runs
/// `run_cancellable` according to [`Screen`]. No terminal and no state
/// shared with other tests.
struct GateUi {
    selects: RefCell<VecDeque<usize>>,
    screen: Screen,
}

impl GateUi {
    fn new(selects: Vec<usize>, screen: Screen) -> Self {
        Self {
            selects: RefCell::new(selects.into()),
            screen,
        }
    }
}

impl Ui for GateUi {
    fn select(
        &self,
        _prompt: &str,
        _options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        self.selects
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        // V-11: the typed id. Without it there is no local pick (the catalog does not
        // exist), so the script delivers it here.
        Ok(MINILM.to_string())
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, _title: &str, _body: &str) {}

    fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn run_cancellable(&self, _title: &str, _cancel: &CancelToken, work: &mut dyn FnMut()) {
        if matches!(self.screen, Screen::RunWork) {
            work();
        }
    }
}

/// Fake `CommandRunner` modelling a download that ALREADY started writing its
/// snapshot in `models/` and ends cancelled: it creates the partial BEFORE
/// returning `UserAborted` (the state the real child would leave half-way — it is
/// exactly what R-offline-2's purging exists to clean).
struct AbortingDownload {
    partial: PathBuf,
}

impl CommandRunner for AbortingDownload {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        std::fs::create_dir_all(&self.partial).expect("partial dir fixture");
        std::fs::write(self.partial.join("config.json"), b"{}").expect("partial file fixture");
        Err(WizardError::UserAborted)
    }
}

/// Gap #6(a) — `None ⇒ Err(Internal)` branch: a UI never running `work`
/// leaves the `outcome` unfilled and the gate fails IN NOISE, never in
/// silence (there is no gate that ran and nothing to purge). The token stays
/// alive: this case is not a cancellation.
///
/// Regression it detects: if `embedder_gate.rs:64` changed the
/// `None => Err(WizardError::Internal)` for any other branch (a default
/// `Ok`, a `UserAborted`, or stopping to `match` on
/// `outcome`), the assert goes red. The empty `RecordingProc` proves there was
/// no child: the venv IS materialized (its guard would pass), so
/// if `work` had run there would be a spawn recorded in its place.
#[test]
fn ui_que_no_ejecuta_work_falla_con_internal_sin_spawn() {
    let vault = tmp();
    create_venv_python(vault.path());
    let ui = GateUi::new(vec![0, 0], Screen::NeverRunWork);
    let host = host_16gb();
    let proc = RecordingProc::scripted([]);
    let http = http_serving(MINILM, &hf_meta(MINILM_SHA));

    let got = tepochcalli::run_phase6(
        &deps(&ui, &host, &proc, &http, CancelToken::new()),
        vault.path(),
    );

    assert_eq!(
        got,
        Err(WizardError::Internal),
        "an outcome never filled is an internal error, not a success"
    );
    assert!(
        proc.calls().is_empty(),
        "with no `work` there is no gate to launch: {:?}",
        proc.calls()
    );
    assert!(
        !tepochcalli::config_path(vault.path()).exists(),
        "no half config is written when the gate did not even run"
    );
}

/// R-offline-2 (`.cache/`): the HF workspace is born during the cancelled download
/// and rollback does NOT count it as residue — `models_snapshot` excludes it because
/// huggingface_hub 1.33.0 uses it as workspace, not as a resumable snapshot.
/// (It was covered before by an e2e reaching the gate; with the catalog retired, a
/// hermetic install can no longer type the ID nor serve the HF metadata.)
#[test]
fn cache_del_gate_cancelado_no_es_un_resto_del_rollback() {
    let vault = tmp();
    create_venv_python(vault.path());
    let snapshot =
        tepochcalli::InstallSnapshot::capture(vault.path()).expect("vault fixture snapshot");
    // The gate creates the workspace while downloading; the snapshot partial
    // is left by the double and purged by the cancellation.
    let cache = vault
        .path()
        .join(".tepochcalli")
        .join("models")
        .join(".cache");
    std::fs::create_dir_all(&cache).expect("cache fixture");
    std::fs::write(cache.join("partial.incomplete"), b"x").expect("workspace partial");
    let partial = vault
        .path()
        .join(".tepochcalli")
        .join("models")
        .join(format!("{MINILM}@{MINILM_SHA}"));
    let ui = GateUi::new(vec![0, 0], Screen::RunWork);
    let host = host_16gb();
    let proc = AbortingDownload {
        partial: partial.clone(),
    };
    let http = http_serving(MINILM, &hf_meta(MINILM_SHA));
    let cancel = CancelToken::new();
    cancel.cancel();

    let got = tepochcalli::run_phase6(&deps(&ui, &host, &proc, &http, cancel), vault.path());
    assert_eq!(got, Err(WizardError::UserAborted));

    let report = tepochcalli::application::rollback_install(vault.path(), &snapshot);
    assert!(
        !partial.exists(),
        "the new snapshot's partial does not survive"
    );
    assert!(
        cache.join("partial.incomplete").is_file(),
        "`.cache/` is workspace, not residue: it is preserved"
    );
    assert!(
        report.leftovers.is_empty(),
        "no residue declared by `.cache/`: {report:?}"
    );
}

/// Gap #6(b) — whole composition: SIGINT (simulated by firing the token
/// before the phase) aborts the gate and PURGING observes the partial the
/// download left half-way. The process fake creates
/// `<models>/<slug>@<sha>/` before returning `UserAborted`; the UI only
/// runs `work`, without deciding the cancellation.
///
/// Regression it detects: if the `purge_partials` of the branch disappeared
/// `Some(Err(UserAborted))` (embedder_gate.rs:60), the new partial
/// would survive and the first assert goes red; if purging deleted too much
/// (a legitimate previous snapshot), the second.
#[test]
fn gate_abortado_purga_el_parcial_y_conserva_el_modelo_previo() {
    let vault = tmp();
    create_venv_python(vault.path());
    // A model already cached before the run: purging never touches it.
    let prev = vault
        .path()
        .join(".tepochcalli")
        .join("models")
        .join("prev-model@sha");
    std::fs::create_dir_all(&prev).expect("prev model dir fixture");
    std::fs::write(prev.join("config.json"), b"{}").expect("prev model fixture");
    // The cancelled download's partial, with the real snapshot formula.
    let partial = vault
        .path()
        .join(".tepochcalli")
        .join("models")
        .join(format!("{MINILM}@{MINILM_SHA}"));
    let ui = GateUi::new(vec![0, 0], Screen::RunWork);
    let host = host_16gb();
    let proc = AbortingDownload {
        partial: partial.clone(),
    };
    let http = http_serving(MINILM, &hf_meta(MINILM_SHA));
    let cancel = CancelToken::new();
    cancel.cancel();

    let got = tepochcalli::run_phase6(&deps(&ui, &host, &proc, &http, cancel), vault.path());

    assert_eq!(
        got,
        Err(WizardError::UserAborted),
        "the cancellation propagates in a typed way to F6"
    );
    assert!(
        !partial.exists(),
        "the partial born during the cancelled download is purged"
    );
    assert!(
        prev.join("config.json").is_file(),
        "a legitimate previous model survives purging"
    );
}
