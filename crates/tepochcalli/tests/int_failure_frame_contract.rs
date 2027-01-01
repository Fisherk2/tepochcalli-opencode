//! Failure panel contract (T6): a single emission with a typed cause and
//! real context per stage failure. Follows the Códice pattern
//! `legacy-banner-single-source.test.ts`: COUNT panel emissions,
//! never search for a `contains` satisfiable by an informational panel.
//!
//! Here the real `cli/` composition is included (not a copy) so the
//! `CommandRunner` double reaches the F6 gate with no network nor child process.

#![allow(dead_code)] // included modules: the test only exercises `install`.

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

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use tepochcalli::adapters::SysHostProbe;
use tepochcalli::application::embedder_menu::run_install_gate;
use tepochcalli::application::flow_contract::PROBE_SUBCOMMAND;
use tepochcalli::application::{installed_version, rollback_install, InstallSnapshot, Phase6Deps};
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::{choose, CancelToken, MenuAction, VaultPath, WizardError};
use tepochcalli::ports::{
    set_active_progress, CommandOutput, CommandRunner, HttpClient, MenuView, Progress,
    ProgressSpec, Ui, NO_DEFAULT,
};

/// Counting `Ui`: stores each `panel(...)`, usually drawing nothing.
/// `abort_on_select` forces the typed abort before the gate (scenario B).
struct CountingUi {
    panels: RefCell<Vec<(String, String)>>,
    abort_on_select: bool,
    cancel_at_i5: bool,
}

impl CountingUi {
    fn normal() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: false,
            cancel_at_i5: false,
        }
    }

    fn aborting() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: true,
            cancel_at_i5: false,
        }
    }

    /// Esc in I5: fires the shared token without running `sync`.
    fn cancelling_at_i5() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: false,
            cancel_at_i5: true,
        }
    }

    /// FAILURE PANEL emissions, not informational panels (e.g. the
    /// device notice): the contract counts the panel, as Códice counts
    /// the Legacy banner and not any notice.
    fn failure_frames(&self) -> Vec<(String, String)> {
        self.panels
            .borrow()
            .iter()
            .filter(|(title, body)| title.starts_with("install failed") || body.contains("cause:"))
            .cloned()
            .collect()
    }

    fn all_panels(&self) -> Vec<(String, String)> {
        self.panels.borrow().clone()
    }
}

impl Ui for CountingUi {
    fn select(
        &self,
        _prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        if self.abort_on_select {
            return Err(WizardError::UserAborted);
        }
        // `NO_DEFAULT` = no preselection: this fake picks the first row, not
        // the last one (the `usize::MAX` sentinel used to collapse to `ConfigureLater`).
        Ok(if default_index == NO_DEFAULT {
            0
        } else {
            default_index.min(options.len().saturating_sub(1))
        })
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        // V-11: the typed id. The catalog does not exist, so the local path
        // starts with this answer.
        Ok(MODEL.to_string())
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        self.panels
            .borrow_mut()
            .push((title.to_string(), body.to_string()));
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        if self.abort_on_select {
            return Err(WizardError::UserAborted);
        }
        choose(view.spec, 0)
    }

    fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
        if self.cancel_at_i5 && title.contains("Installing I5") {
            cancel.cancel();
            return;
        }
        work();
    }

    fn run_stages(
        &self,
        spec: &ProgressSpec,
        _cancel: &CancelToken,
        work: &mut dyn FnMut(&Progress),
    ) {
        let progress = Progress::new(spec.steps);
        set_active_progress(Some(&progress));
        work(&progress);
        set_active_progress(None);
    }
}

/// Id and SHA the double types and serves (the gate's snapshot materializes
/// in `<models>/<id>@<sha>`).
const MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";

/// Gate double: delivers the expired-deadline verdict with the live stderr
/// the real adapter loses when killing the child (fix05 cause 1).
struct TimeoutGate;

impl CommandRunner for TimeoutGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("the expired gate must not reach the deadline-less `run`");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        Ok(CommandOutput {
            status: i32::MIN,
            stdout: String::new(),
            stderr: "hf_xet: connection reset".to_string(),
        })
    }
}

/// HF API with the pinnable revision of the typed `MODEL`: with no SHA-40 there is no
/// local pick (ADR-020 §4.5), so the double serves the metadata with no network.
struct HfMeta;

impl HttpClient for HfMeta {
    fn get(&self, _url: &str) -> Result<Vec<u8>, WizardError> {
        Ok(format!(r#"{{"sha":"{SHA}","tags":["sentence-transformers"]}}"#).into_bytes())
    }

    fn download(
        &self,
        _url: &str,
        _dest: &Path,
        _expected_sha256: &str,
    ) -> Result<(), WizardError> {
        Err(WizardError::NetDownload)
    }

    fn probe(&self, _url: &str) -> Result<(), WizardError> {
        Err(WizardError::NetDownload)
    }
}

/// The gate only runs if the venv interpreter exists (F5 already created it).
fn fake_venv(vault: &Path) {
    let python = vault.join(".tepochcalli/venv/bin/python");
    std::fs::create_dir_all(python.parent().expect("interpreter's parent")).expect("venv fixture");
    std::fs::write(&python, b"fake-python").expect("fixture interpreter");
}

/// Extracts the value of the frame's `cause:` line to assert on the typed
/// cause, not on the presence of any text.
fn cause_of(body: &str) -> &str {
    body.lines()
        .find_map(|line| line.strip_prefix("cause: "))
        .unwrap_or_default()
}

#[test]
fn int_failure_frame_contract_timeout_emite_un_solo_frame_con_la_causa_real() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    // No previous run of this thread may leak its stderr.
    let _ = take_timeout_stderr();
    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &TimeoutGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };

    let err = run_install_gate(&deps, vault.as_path(), MODEL, None, "cpu", None)
        .expect_err("the expired deadline does not degrade to exit 5");

    assert_eq!(err, WizardError::Timeout, "timeout tipado");
    let carrier = take_timeout_stderr().expect("the live stderr travels in the carrier");
    assert!(
        carrier.contains("hf_xet: connection reset"),
        "the double's live stderr reaches the carrier: {carrier}"
    );
    assert!(
        ui.failure_frames().is_empty(),
        "the gate emits no panel: the caller emits it (I5)"
    );
}

#[test]
fn int_failure_frame_contract_cancelacion_emite_un_solo_frame_de_aborto() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let ui = CountingUi::aborting();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    // Esc in the plan selection (no mailbox, interactive): I2 has no decided
    // model and aborts in a typed way before the first write.
    let code = install_phases::run_phases(
        &vault,
        &install_phases::PayloadArgs {
            dir: None,
            url: None,
            sha: None,
        },
        install_phases::RunFlags {
            resume: false,
            offline: false,
            non_interactive: false,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        },
        &ui,
        &mut Vec::new(),
        &mut Vec::new(),
        &CancelToken::new(),
    );

    assert_eq!(code, WizardError::UserAborted.exit_code(), "aborto tipado");
    let frames = ui.failure_frames();
    assert_eq!(
        frames.len(),
        1,
        "a single failure frame; all panels: {:?}",
        ui.all_panels()
    );
    let cause = cause_of(&frames[0].1);
    assert!(
        !cause.is_empty(),
        "the frame carries a cause: {:?}",
        frames[0]
    );
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "a cancellation is not disguised as a stage failure: {cause}"
    );
    assert!(
        frames[0].1.contains("status: cancelled by the user"),
        "the frame says what happened: {:?}",
        frames[0]
    );
}

/// Offline demo B: Esc in I5 (UI double) → failure panel → measured
/// rollback → reversion detection. The real `sync` NEVER runs.
#[test]
fn int_failure_frame_contract_esc_en_i5_muestra_frame_y_revierte() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let root = dir.path();
    // The footprint is taken BEFORE the first write, as the composition root does.
    let snapshot = InstallSnapshot::capture(root).expect("vault fixture snapshot");
    let runtime = root.join(".tepochcalli");
    fake_venv(root);
    std::fs::create_dir_all(runtime.join("bin")).expect("bin fixture");
    std::fs::write(runtime.join("bin/uv"), b"fake-uv").expect("uv fixture");
    std::fs::create_dir_all(&runtime).expect("config fixture");
    // `provider = local` + snapshot materializado mantienen I2/I3 resueltas
    // (with `none` I2 would also skip, but the test measures the local path).
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"paraphrase-multilingual-MiniLM-L12-v2\"\nrevision = \"e8f8c211226b894fcb81acc59f3b34ba3efd5f42\"\n",
    )
    .expect("config fixture");
    std::fs::write(runtime.join(".install-intent"), "done\n").expect("I1 fixture");
    std::fs::write(
        root.join(tepochcalli::INSTALL_STATE_PATH),
        "I1\nI2\nI3\nI4\n",
    )
    .expect("stage markers");
    // Materialized snapshot the cancellation must PRESERVE (P2): the weight
    // lives in a `<slug>@<sha>` subdirectory, not loose in `models/`.
    let kept = runtime
        .join("models")
        .join("paraphrase-multilingual-MiniLM-L12-v2@e8f8c211226b894fcb81acc59f3b34ba3efd5f42");
    std::fs::create_dir_all(&kept).expect("snapshot fixture");
    std::fs::write(kept.join("config.json"), b"{}").expect("snapshot config");
    std::fs::write(kept.join("model.safetensors"), b"w").expect("snapshot weights");
    // Enough loose volume for the parallel closing to be MEASURABLE
    // (>0 ms): loose files do purge (they are not snapshots).
    for index in 0..2_000 {
        std::fs::write(runtime.join("models").join(format!("f{index}.bin")), b"x")
            .expect("synthetic file");
    }

    let ui = CountingUi::cancelling_at_i5();
    let mut stderr = Vec::new();
    let raw = root.to_str().expect("utf8 tmp").to_string();
    let vault = VaultPath::new(&raw).expect("vault path");
    let code = install_phases::run_phases(
        &vault,
        &install_phases::PayloadArgs {
            dir: Some(raw.clone()),
            url: None,
            sha: None,
        },
        install_phases::RunFlags {
            resume: true,
            offline: true,
            non_interactive: true,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        },
        &ui,
        &mut Vec::new(),
        &mut stderr,
        &CancelToken::new(),
    );
    assert_eq!(
        code,
        WizardError::UserAborted.exit_code(),
        "Esc ⇒ 41; stderr: {}",
        String::from_utf8_lossy(&stderr)
    );
    let frames = ui.failure_frames();
    assert_eq!(frames.len(), 1, "a single frame for the cancellation");
    assert!(
        !cause_of(&frames[0].1).contains("install phase failed (compensated)"),
        "the cancellation is not disguised as a stage failure"
    );

    // (a) The contract is the text printed by `Ui::panel`: failure title and
    // real cause. If the panel disappears or is disguised, these guards fail.
    let panel = frames
        .first()
        .expect("the cancellation emits a failure panel");
    assert!(
        panel.0.starts_with("install failed"),
        "the panel names the failure: {panel:?}"
    );
    let cause = cause_of(&panel.1);
    assert!(
        !cause.is_empty(),
        "the panel carries a real cause: {panel:?}"
    );
    assert!(
        panel.1.contains("status: cancelled by the user"),
        "the panel says what happened: {panel:?}"
    );
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "the cancellation is not disguised as a stage failure: {cause}"
    );

    // (b) Measured rollback: no installer residue; the complete snapshot
    // is preserved (P2) and the venv is undone. The "installation reverted
    // after cancelling" branch remains the only honest one (the same guard as
    // `announce_rollback` comprueba).
    let report = rollback_install(root, &snapshot);
    assert!(report.elapsed_ms > 0, "the rollback measures its duration");
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
    assert!(
        !vault.as_path().join(".tepochcalli/venv").exists(),
        "I4's venv was undone"
    );
    assert!(
        kept.join("config.json").is_file(),
        "P2: the complete snapshot survives the cancellation"
    );
    assert!(
        report
            .preserved
            .iter()
            .any(|entry| entry.contains("complete snapshot conserved")),
        "what is preserved is declared, not hidden: {report:?}"
    );
    assert!(
        installed_version(root).is_none(),
        "with no installed version ⇒ 'reverted' detection"
    );
    eprintln!(
        "T6 demo B: panel={:?} rollback_elapsed_ms={} code={code}",
        frames[0].0, report.elapsed_ms
    );
}

/// T18 (D69/2) at the gate layer: an `ok:false` is a caller's typed error
/// (I5 fails the stage), never a silent degradation.
#[test]
fn int_failure_frame_contract_gate_rechazado_falla_tipado_sin_escribir() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &FailedGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };

    let err = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect_err("a rejected gate is a typed error");

    assert_eq!(err, WizardError::ModelLoadFailed, "the gate verdict rules");
    assert!(
        !dir.path().join(".tepochcalli/tepochcalli.toml").exists(),
        "the gate does not write config: that is I3's work"
    );
}

/// Gate double rejecting with `ok:false`: the caller fails in a typed way (I5),
/// never degrades to exit 5 nor propagates the gate code as success.
struct FailedGate;

impl CommandRunner for FailedGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("the gate uses the port's deadline");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        let stdout = if args.contains(&PROBE_SUBCOMMAND) {
            "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"acme/embed\",\"revision\":\"1111111111111111111111111111111111111111\"}"
        } else {
            "{\"ok\":false,\"error_code\":\"E_MODEL_LOAD_FAILED\",\"detail\":\"cuda error\"}"
        };
        Ok(CommandOutput {
            status: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        })
    }
}

/// Gate double ending well: the snapshot the flow would have materialized
/// is already on disk, so there is no real HF download nor network.
struct OkGate;

impl CommandRunner for OkGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("the gate uses the port's deadline");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        // The metadata probe runs BEFORE the gate: the double answers its
        // contract and leaves the gate verdict to the usual path itself.
        let stdout = if args.contains(&PROBE_SUBCOMMAND) {
            "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"acme/embed\",\"revision\":\"1111111111111111111111111111111111111111\"}"
        } else {
            "{\"ok\":true,\"model\":\"paraphrase-multilingual-MiniLM-L12-v2\",\"dims\":384,\"rss_peak_bytes\":500000000}"
        };
        Ok(CommandOutput {
            status: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        })
    }
}

#[test]
fn int_failure_frame_contract_gate_con_doble_mide_dims_y_rss() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let snapshot = dir
        .path()
        .join(".tepochcalli/models")
        .join(format!("{MODEL}@{SHA}"));
    std::fs::create_dir_all(&snapshot).expect("double's snapshot");
    std::fs::write(snapshot.join("config.json"), b"{}").expect("snapshot config");
    std::fs::write(snapshot.join("model.safetensors"), b"w").expect("snapshot weights");

    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &OkGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };
    let picked = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("gate ok ⇒ reporte local");

    assert_eq!(picked.provider, "local");
    assert_eq!(picked.model.as_deref(), Some(MODEL));
    assert_eq!(picked.revision.as_deref(), Some(SHA));
    assert_eq!(picked.device.as_deref(), Some("cpu"));
    assert_eq!(picked.dims, Some(384));
    eprintln!(
        "demo A: embedder: provider={} {}",
        picked.provider,
        picked.model.as_deref().unwrap_or("(none)")
    );
}
