//! C6: `custom_code`/`auto_map` guard (ADR-020 §4.4) — deny by default.
//!
//! No child and no network: real `tempfile`, the shared `common` fakes
//! (`TapUi`, `RecordingProc`) and the simulated flow CLI in the script. Covers
//! both consent branches, non-inheritance under `--non-interactive`,
//! the `--trust-remote-code` flag and the strict probe parser.

mod common;

use std::path::{Path, PathBuf};

use common::hf::{hf_meta, http_serving};
use common::{
    gate_ok, host_16gb, recording_probe_custom, FakeHost, FakeHttp, RecordingProc, TapUi, UiEvent,
};
use tepochcalli::application::embedder_menu::{run_phase6, Phase6Deps};
use tepochcalli::application::flow_contract::{parse_probe, PROBE_SUBCOMMAND};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, Ui};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir of the custom-code guard")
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

fn config_path(vault: &Path) -> PathBuf {
    vault.join(".tepochcalli").join("tepochcalli.toml")
}

/// Id typed by the test in V-11 and its SHA-40: the catalog no longer exists, so
/// the local choice is always an id + the revision the API serves.
const MODEL: &str = "org/test-embed";
const SHA: &str = "1111111111111111111111111111111111111111";

fn typed_id() -> (String, String) {
    (MODEL.to_string(), SHA.to_string())
}

/// Snapshot the gate says it materialized (same formula as the flow).
fn materialize(vault: &Path, model: &str, sha: &str) {
    let dir = vault
        .join(".tepochcalli")
        .join("models")
        .join(format!("{}@{sha}", model.replace('/', "__")));
    std::fs::create_dir_all(&dir).expect("snapshot dir fixture");
    std::fs::write(dir.join("config.json"), b"{}").expect("snapshot file fixture");
    std::fs::write(dir.join("model.safetensors"), b"w").expect("weights fixture");
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a dyn CommandRunner,
    http: &'a FakeHttp,
    non_interactive: bool,
) -> Phase6Deps<'a> {
    Phase6Deps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        non_interactive,
    }
}

fn meta_http() -> FakeHttp {
    http_serving(MODEL, &hf_meta(SHA))
}

/// Emitted panels with the test's `title :: body` format.
fn panel_text(ui: &TapUi) -> Vec<String> {
    ui.panels()
        .into_iter()
        .map(|(title, body)| format!("{title} :: {body}"))
        .collect()
}

/// `--non-interactive` + `custom_code` ⇒ `ModelInvalid` (43), no gate, no
/// model writes and with the re-entry in the panel (ADR-020 §4.4).
#[test]
fn non_interactive_custom_code_is_model_invalid_with_no_writes_and_names_reentry() {
    let _ = tepochcalli::application::take_gate_cause();
    let vault = tmp();
    create_venv_python(vault.path());
    let models = vault.path().join(".tepochcalli").join("models");
    std::fs::create_dir_all(&models).expect("models fixture");
    std::fs::write(models.join("sentinel"), b"keep").expect("sentinel fixture");

    let (model, sha) = typed_id();
    let ui = TapUi::new(vec![0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]).with_probe(
        recording_probe_custom(&model, &sha, &["configuration_embed.py"]),
    );

    let err = run_phase6(&deps(&ui, &host, &proc, &http, true), vault.path())
        .expect_err("with no TTY there is no consent: typed rejection");

    assert_eq!(err, WizardError::ModelInvalid);
    assert!((43..=45).contains(&err.exit_code()), "no new code band");
    assert!(proc.calls().is_empty(), "no embed-check is spawned");
    assert_eq!(
        std::fs::read(models.join("sentinel")).expect("sentinel intacto"),
        b"keep",
        "cero escrituras bajo models/"
    );
    assert_eq!(
        std::fs::read_dir(&models).expect("models legible").count(),
        1,
        "not even a new snapshot"
    );
    assert!(
        panel_text(&ui)
            .iter()
            .any(|panel| panel.contains("uvx tepochcalli config embedder")),
        "the panel names the re-entry: {:?}",
        panel_text(&ui)
    );
    let probe = proc.probe_calls();
    assert_eq!(probe.len(), 1, "a single metadata probe");
    assert_eq!(
        &probe[0].args[..4],
        ["-P", "-m", "tepochcalli_flow", PROBE_SUBCOMMAND],
        "-P precedes -m so the vault cwd cannot shadow modules"
    );
    assert!(
        probe[0].args.iter().any(|arg| arg == "--revision"),
        "the probe requires a pinned SHA"
    );
}

/// A concession recorded in a previous run does NOT authorize a new
/// download in headless mode (ADR-020 §4.4: no silent inheritance).
#[test]
fn non_interactive_does_not_inherit_recorded_trust_remote_code() {
    let _ = tepochcalli::application::take_gate_cause();
    let vault = tmp();
    create_venv_python(vault.path());
    let dir = config_path(vault.path());
    std::fs::create_dir_all(dir.parent().expect("config dir")).expect("config fixture");
    std::fs::write(
        &dir,
        "[embedding]\nprovider = \"local\"\nmodel = \"acme/embed\"\ntrust_remote_code = true\n",
    )
    .expect("config with a previous concession");

    let (model, sha) = typed_id();
    let ui = TapUi::new(vec![0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)])
        .with_probe(recording_probe_custom(&model, &sha, &["modeling_embed.py"]));

    let err = run_phase6(&deps(&ui, &host, &proc, &http, true), vault.path())
        .expect_err("the record does not authorize a new download");
    assert_eq!(err, WizardError::ModelInvalid);
    assert!(proc.calls().is_empty(), "still no embed-check");
}

/// Denying (row 0, the preselected one) writes no config nor completes F6.
#[test]
fn interactive_denial_writes_nothing_and_never_spawns_the_gate() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    let ui = TapUi::new(vec![0, 0, 0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]).with_probe(
        recording_probe_custom(&model, &sha, &["configuration_embed.py"]),
    );

    let err = run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path())
        .expect_err("denying by default cancels without completing the phase");
    assert_eq!(err, WizardError::UserAborted);
    assert!(proc.calls().is_empty(), "no gate after denying");
    assert!(!config_path(vault.path()).exists(), "with no config");
    let select = ui
        .events()
        .into_iter()
        .find_map(|event| match event {
            UiEvent::Select {
                prompt,
                options,
                default,
            } if prompt.contains("third-party code") => Some((options, default)),
            _ => None,
        })
        .expect("was asked about third-party code");
    assert_eq!(select.1, 0, "denying is the default option");
    assert!(select.0[0].contains("No"), "the first row is No");
}

/// An explicit "Yes" passes `--trust-remote-code` to the gate and records it in
/// `[embedding]`, with the full warning in the panel.
#[test]
fn interactive_consent_forwards_flag_and_records_constancia() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), &model, &sha);
    let files = ["configuration_embed.py", "modeling_embed.py"];
    let ui = TapUi::new(vec![0, 0, 1], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)])
        .with_probe(recording_probe_custom(&model, &sha, &files));

    let report =
        run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path()).expect("with consent");
    assert_eq!(report.provider, "local");

    let calls = proc.calls();
    let gate = calls
        .iter()
        .find(|call| call.args.iter().any(|arg| arg == "embed-check"))
        .expect("the gate runs after the Yes");
    assert!(
        gate.args.iter().any(|arg| arg == "--trust-remote-code"),
        "the flag is only passed with consent: {:?}",
        gate.args
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(
        body.contains("trust_remote_code = true"),
        "record in [embedding]: {body}"
    );
    let text = panel_text(&ui).join("\n");
    for file in files {
        assert!(
            text.contains(file),
            "the .py file is missing from the warning: {text}"
        );
    }
    for phrase in ["00-resources/", ".tepochcalli/db/", "API key", &model, &sha] {
        assert!(
            text.contains(phrase),
            "{phrase} is missing from the warning: {text}"
        );
    }
}

/// A repo with no custom code follows the usual path: no extra prompt
/// nor record (the UI script only brings menu + device).
#[test]
fn probe_without_custom_code_proceeds_without_prompt_or_constancia() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), &model, &sha);
    let ui = TapUi::new(vec![0, 0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]);
    let report =
        run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path()).expect("gate normal");
    assert_eq!(report.provider, "local");
    assert_eq!(proc.probe_calls().len(), 1, "the probe runs the same");
    assert!(!ui.events().into_iter().any(|event| matches!(
        event,
        UiEvent::Select { ref prompt, .. } if prompt.contains("third-party code")
    )));
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(!body.contains("trust_remote_code"), "no concession: {body}");
}

/// Strict parser of the C6 contract: no invented defaults; `ok:false` is a
/// typed rejection with a cause, and broken JSON fails the phase.
#[test]
fn parse_probe_is_strict_and_preserves_the_probe_cause() {
    let _ = tepochcalli::application::take_gate_cause();
    let good = format!(
        "{{\"ok\":true,\"custom_code\":false,\"py_files\":[\"a.py\",\"b.py\"],\"repo\":\"acme/e\",\"revision\":\"{}\"}}",
        "1".repeat(40)
    );
    let parsed = parse_probe(&good).expect("well-formed probe");
    assert!(!parsed.custom_code);
    assert_eq!(parsed.py_files, ["a.py", "b.py"]);
    assert_eq!(parsed.repo, "acme/e");

    for malformed in [
        "not json at all",
        "{\"ok\":true,\"custom_code\":true}",
        "{\"ok\":true,\"custom_code\":\"yes\",\"py_files\":[],\"repo\":\"r\",\"revision\":\"s\"}",
        "{\"ok\":true,\"custom_code\":false,\"py_files\":[1],\"repo\":\"r\",\"revision\":\"s\"}",
        "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"\",\"revision\":\"s\"}",
    ] {
        assert!(
            parse_probe(malformed).is_err(),
            "no invented defaults: {malformed}"
        );
    }
    let err = parse_probe("{\"ok\":false,\"error\":\"E_CUSTOM\",\"detail\":\"auto_map\"}")
        .expect_err("probe fallido");
    assert_eq!(err, WizardError::ModelInvalid);
    let cause = tepochcalli::application::take_gate_cause().expect("probe cause");
    assert!(cause.context().contains("E_CUSTOM"));
    assert!(cause.context().contains("auto_map"));
    assert_eq!(
        parse_probe("garabato").expect_err("ilegible"),
        WizardError::PhaseFailed
    );
}

/// The old story of the resumable HF cache cannot return to the code:
/// huggingface_hub 1.33.0 cleans interrupted blobs in `finally`.
#[test]
fn embedder_gate_has_no_false_resume_wording() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("application")
            .join("embedder_gate.rs"),
    )
    .expect("fuente legible");
    for phrase in [
        "reanudable",
        "para reanudar",
        "reanude el blob",
        "para que la próxima corrida reanude",
    ] {
        assert!(
            !src.contains(phrase),
            "false claim about `.cache/`: {phrase}"
        );
    }
    assert!(src.contains("finally"), "documents the real hf_hub cleanup");
}
