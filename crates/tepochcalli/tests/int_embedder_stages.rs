//! S5: Change Embedder C1–C2 and Change milestones/gate (ADR-023 §4.5,
//! accumulation). Tier `int_`: real FS (`tempfile`), port fakes (`RecordingProc`,
//! `FakeHttp`, `TapUi`) and not a single binary spawn; the materialized HEAD ⇒ zero
//! subprocess calls.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::{
    cmd_ok, gate_ok, host_16gb, FakeHost, FakeHttp, LogSink, ProgressTapUi, RecordingProc, TapUi,
};
use tepochcalli::application::embedder_menu::preselect_model;
use tepochcalli::application::{
    list_snapshots, run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome,
};
use tepochcalli::domain::{CancelToken, Stage, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, Ui};

const OLD_MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const NEW_MODEL: &str = "BAAI/bge-m3";
const OLD_SHA: &str = "1111111111111111111111111111111111111111";
const NEW_SHA: &str = "2222222222222222222222222222222222222222";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for S5 fixtures")
}

/// Vault with a local TOML and `<slug>@<sha>` snapshots with weights (the weight comes from the metadata).
fn vault_with(model: &str, snapshots: &[(&str, &str, usize)]) -> tempfile::TempDir {
    let vault = tmp();
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"local\"\nmodel = \"{model}\"\ndevice = \"cpu\"\n"),
    )
    .expect("config fixture");
    for (id, sha, bytes) in snapshots {
        let dir = rt
            .join("models")
            .join(format!("{}@{sha}", id.replace('/', "__")));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; *bytes]).expect("weights fixture");
    }
    vault
}

fn old_vault() -> tempfile::TempDir {
    vault_with(OLD_MODEL, &[(OLD_MODEL, OLD_SHA, 2_500_000)])
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a RecordingProc,
    http: &'a FakeHttp,
) -> ChangeDeps<'a> {
    ChangeDeps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
        non_interactive: true,
    }
}

fn confirmed() -> ChangeOptions {
    ChangeOptions { confirm: true }
}

/// C1 lists name, directory and weight in GB with the `update` badge (only
/// metadata, no spawns); the panel marks the active one.
#[test]
fn c1_lists_snapshots_with_badges_without_spawning() {
    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    let entries = list_snapshots(&models);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].name,
        format!("{OLD_MODEL}@{OLD_SHA}"),
        "the snapshot is `<slug>@<sha>`"
    );
    assert_eq!(
        entries[0].dir,
        models.join(format!("{OLD_MODEL}@{OLD_SHA}"))
    );
    assert_eq!(
        entries[0].bytes, 2_500_000,
        "preferred-format weight only (ADR-036): config.json never counts"
    );
}

/// C2 accumulates: the old snapshot survives and the TOML points to the new one (via `--model` with a revision).
#[test]
fn c2_accumulates_the_old_snapshot_and_updates_the_toml() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    // With no network there is no metadata to serve: the explicit pin makes it unnecessary.
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();

    let report = match outcome {
        ChangeOutcome::Changed(report) => report,
        ChangeOutcome::Deleted(_) => panic!("a new model is a change, not a deletion"),
    };
    assert_eq!(report.model, NEW_MODEL);
    assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
    assert!(report.downloaded, "destino nuevo ⇒ descarga");
    let models = vault.path().join(".tepochcalli/models");
    assert_eq!(
        report.dest,
        Some(models.join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")))),
        "the report names the downloaded snapshot"
    );
    assert!(
        models
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .join("model.safetensors")
            .is_file(),
        "accumulation D-015: the old snapshot survives, no GC"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config written in C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 updates the model, got:\n{body}"
    );
    assert!(body.contains(NEW_SHA), "C3 pins the revision, got:\n{body}");
    assert!(
        body.contains("device = \"cpu\""),
        "C3 preserves the device, got:\n{body}"
    );
    // F7: notice and scan live in the log, not in panels.
    let log = sink.text();
    assert!(
        log.contains("index_refresh"),
        "the log notice: stale index until `index_refresh`, got:\n{log}"
    );
    assert!(
        log.contains("[update]") && log.contains("(active)"),
        "C1 lists via log with badge and active mark, got:\n{log}"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "a single download, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "the host's `uvx`");
    assert!(
        calls[0].args.iter().any(|arg| arg == NEW_MODEL),
        "downloads the new model, got: {:?}",
        calls[0].args
    );
}

/// Choosing the SHA that is already HEAD ⇒ zero re-download (materialized destination, no subprocess).
#[test]
fn head_already_materialized_means_zero_download() {
    let vault = vault_with(NEW_MODEL, &[(NEW_MODEL, NEW_SHA, 10)]);
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    // Empty script: any spawn blows up the test.
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(!report.downloaded, "HEAD materializado ⇒ cero re-descarga");
            assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
        }
        ChangeOutcome::Deleted(_) => panic!("a local model is a change, not a deletion"),
    }
    assert!(proc.calls().is_empty(), "reusing does not spawn");
}

/// P0-1: a destination with only `config.json` (partial download, SIGKILL) is NOT
/// reutiliza: C2 vuelve a descargar.
#[test]
fn partial_snapshot_with_only_config_downloads_again() {
    let vault = old_vault();
    let dest = vault
        .path()
        .join(".tepochcalli/models")
        .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")));
    std::fs::create_dir_all(&dest).expect("dest parcial");
    std::fs::write(dest.join("config.json"), b"{}").expect("config parcial");
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(
                report.downloaded,
                "only config.json ⇒ it is not materialized, it downloads"
            );
        }
        ChangeOutcome::Deleted(_) => panic!("a local model is a change, not a deletion"),
    }
    assert_eq!(
        proc.calls().len(),
        1,
        "the partial forces C2's download: {:?}",
        proc.calls()
    );
}

/// Without `--confirm` the change explains and mutates nothing (byte-identical TOML, no snapshot, no spawns).
#[test]
fn change_without_confirm_mutates_nothing() {
    let vault = old_vault();
    let before = std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml");
    let before_snaps = list_snapshots(&vault.path().join(".tepochcalli/models"));
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let err = run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: false })
        .expect_err("with no --confirm there is no change");
    LogSink::uninstall();
    assert_eq!(err, WizardError::UserAborted);
    assert_eq!(
        std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before,
        "the TOML stays byte-identical"
    );
    assert_eq!(
        list_snapshots(&vault.path().join(".tepochcalli/models"))
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        before_snaps
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        "no new snapshot"
    );
    assert!(
        proc.calls().is_empty(),
        "with no --confirm there is no download"
    );
    // F7: the notice goes via log (formerly the "Change warning" panel).
    let log = sink.text();
    assert!(
        log.contains("--confirm"),
        "the log names the flag, got:\n{log}"
    );
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.iter().any(|title| title == "Change warning"),
        "no titled in-bar panel (F7): {titles:?}"
    );
}

/// C1→C2→C3: three milestones (stage `C`), all three advance, and the log orders
/// scan C1 → notice (prior to C2); no internal closing (F7/F8).
#[test]
fn change_declares_three_milestones_and_orders_c1_before_c3() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = ProgressTapUi::default();
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "a new model is a change"
    );

    // Milestones: ONE three-step screen, stage C, full bar upon finishing.
    {
        let specs = ui.specs();
        assert_eq!(specs.len(), 1, "a single milestone screen");
        assert_eq!(specs[0].title, "Changing embedder");
        assert_eq!(specs[0].steps, 3, "C1 + C2 + C3");
        assert_eq!(specs[0].stage, Some("C"));
    }
    assert_eq!(ui.done()[0], 3, "the three milestones advance");

    // Observable order in the log: the C1 scan opens → notice (prior to C2).
    // No titled panels nor internal closing (F7/F8).
    let log = sink.text();
    let c1 = log
        .find(&format!("{OLD_MODEL}@{OLD_SHA}"))
        .expect("the C1 scan opens the log");
    let aviso = log
        .find(&format!("Changing to {NEW_MODEL}"))
        .expect("the pre-C2 notice goes via log");
    assert!(c1 < aviso, "C1 → notice in the log:\n{log}");
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    for banned in [Stage::C1.ui_label(), "Change warning", "Change complete"] {
        assert!(
            !titles.iter().any(|title| title == banned),
            "no titled {banned:?} panel (F7/F8): {titles:?}"
        );
    }
}

/// Shortcut declared in S5 (BACKLOG 2026-12-08): Change does NOT run the
/// `test-embed` gate — C2 downloads directly and a corrupt model is detected by
/// `index_refresh` in the harness. Absence assertion: no child
/// of the change is the `embed-check` gate.
#[test]
fn change_never_spawns_the_test_embed_gate() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "a new model is a change"
    );

    // Only C2's download (the host's `uvx`): no child is `embed-check`.
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "only C2's download, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "the host's `uvx`, not the venv");
    assert!(
        calls
            .iter()
            .all(|call| call.args.iter().all(|arg| arg != "embed-check")),
        "Change does not invoke the test-embed gate (the corrupt one is detected by \
         index_refresh), got: {calls:?}"
    );
}

/// Fake proc materializing the snapshot when the `uvx` download arrives:
/// the verified gate requires the snapshot on disk after its `ok`.
struct DownloadMaterializes {
    inner: RecordingProc,
    dest: PathBuf,
}

impl CommandRunner for DownloadMaterializes {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        if args.contains(&"download") {
            std::fs::create_dir_all(&self.dest).expect("dest fixture");
            std::fs::write(self.dest.join("config.json"), b"{}").expect("config fixture");
            std::fs::write(self.dest.join("model.safetensors"), b"w").expect("weights fixture");
        }
        self.inner.run(program, args, cwd, env)
    }
}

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

/// Beta.13 (A): with V-20 accepted, C2 downloads ONCE (uvx) and the `embed-check`
/// gate runs offline against the local snapshot; the consent probe
/// stays online. The TOML is written after the ok gate.
#[test]
fn c2_gate_child_runs_offline_after_snapshot_download() {
    let vault = old_vault();
    create_venv_python(vault.path());
    let dest = vault
        .path()
        .join(".tepochcalli/models")
        .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")));
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![1], vec![]); // V-20: "Test Embedded Model"
    let http = FakeHttp::new(HashMap::new());
    let recording = RecordingProc::scripted([cmd_ok(""), gate_ok(NEW_MODEL, 384, 650_000_000u64)]);
    let proc = DownloadMaterializes {
        inner: recording,
        dest,
    };
    let host = host_16gb();
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
        non_interactive: false,
    };

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("change with gate");
    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(report.downloaded, "destino nuevo ⇒ descarga C2");
        }
        ChangeOutcome::Deleted(_) => panic!("a new model is a change, not a deletion"),
    }

    let calls = proc.inner.calls();
    let uvx_calls = calls.iter().filter(|call| call.program == "uvx").count();
    assert_eq!(uvx_calls, 1, "exactly one uvx download, got: {calls:?}");
    let gate = calls
        .iter()
        .find(|call| call.args.iter().any(|arg| arg == "embed-check"))
        .expect("the gate runs after V-20 accepted");
    for pair in [("HF_HUB_OFFLINE", "1"), ("TRANSFORMERS_OFFLINE", "1")] {
        assert!(
            gate.env.contains(&(pair.0.to_string(), pair.1.to_string())),
            "the gate child carries {pair:?}: {:?}",
            gate.env
        );
    }
    let probes = proc.inner.probe_calls();
    assert_eq!(probes.len(), 1, "the consent probe runs the same");
    assert!(
        !probes[0].env.iter().any(|(key, _)| key == "HF_HUB_OFFLINE"),
        "the probe stays online (custom_code metadata): {:?}",
        probes[0].env
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config written in C3 after the gate");
    assert!(body.contains(NEW_MODEL), "C3 writes the model:\n{body}");
    assert!(body.contains(NEW_SHA), "C3 pins the revision:\n{body}");
}
