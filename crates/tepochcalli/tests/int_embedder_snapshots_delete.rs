//! S5: snapshot pick, menu-driven change, Delete D1–D3 and their failure
//! paths (ADR-023 §4.5, accumulation). Tier `int_`: real FS (`tempfile`),
//! port fakes and not a single binary spawn; the materialized HEAD ⇒ zero
//! subprocess calls.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::hf::{hf_meta, http_serving};
use common::{cmd_ok, host_16gb, FakeHost, FakeHttp, LogSink, RecordingProc, TapUi, UiEvent};
use tepochcalli::application::embedder_menu::{preselect_choice, preselect_model};
use tepochcalli::application::{
    list_snapshots, run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, WizardError};
use tepochcalli::ports::Ui;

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

/// S3b (ADR-020/023 Amendment 2026-12-29): picking an installed snapshot
/// row in V-11 reuses its sha verbatim — no download process, no HTTP
/// metadata probe, no typed input — and C3 pins that sha. The row is
/// `<hf-id> @ <sha7> (Weights <w>)`, `(active)` only on the configured
/// model+revision, and the select preselects nothing (`NO_DEFAULT`).
#[test]
fn snapshot_pick_spawns_no_download_and_persists_the_sha_verbatim() {
    let vault = vault_with(
        OLD_MODEL,
        &[(OLD_MODEL, OLD_SHA, 10), (NEW_MODEL, NEW_SHA, 10)],
    );
    // Selects: V-10 CPU row, then V-11 first snapshot row (BAAI sorts first).
    let ui = TapUi::new(vec![0, 0], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("snapshot pick");
    match outcome {
        ChangeOutcome::Changed(report) => {
            assert_eq!(report.model, NEW_MODEL);
            assert_eq!(
                report.revision.as_deref(),
                Some(NEW_SHA),
                "the picked sha is reused verbatim (no HEAD re-pin)"
            );
            assert!(!report.downloaded, "installed pick downloads nothing");
        }
        ChangeOutcome::Deleted(_) => panic!("a snapshot pick is a change, not a deletion"),
    }
    assert!(
        proc.calls().is_empty(),
        "no download process spawns: {:?}",
        proc.calls()
    );
    assert!(
        !ui.events()
            .into_iter()
            .any(|event| matches!(event, UiEvent::Input { .. })),
        "no typed HF ID is asked on a snapshot pick"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config written in C3");
    assert!(
        body.contains(&format!("revision = \"{NEW_SHA}\"")),
        "C3 pins picked sha:\n{body}"
    );
    // The V-11 select itself: exact rows + NO_DEFAULT.
    let tap_events = ui.events();
    let select = tap_events
        .iter()
        .find_map(|event| match event {
            UiEvent::Select {
                prompt,
                options,
                default,
            } if prompt.contains("snapshot") => Some((prompt.clone(), options.clone(), *default)),
            _ => None,
        })
        .expect("the V-11 snapshot select is shown");
    assert_eq!(
        select.2,
        tepochcalli::ports::NO_DEFAULT,
        "NO_DEFAULT: nothing preselected"
    );
    assert_eq!(
        select.1,
        [
            "BAAI/bge-m3 @ 2222222 (Weights 10 B)",
            "paraphrase-multilingual-MiniLM-L12-v2 @ 1111111 (Weights 10 B) (active)",
            "Type a new HuggingFace ID",
            "Cancel",
        ],
        "V-11 rows in contract format with preferred weights"
    );
}

/// gap11: V-11 "Cancel" on the change path aborts with `UserAborted`
/// without touching the config or spawning a download.
#[test]
fn change_v11_cancel_row_aborts_without_writing() {
    let vault = vault_with(
        OLD_MODEL,
        &[(OLD_MODEL, OLD_SHA, 10), (NEW_MODEL, NEW_SHA, 10)],
    );
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let before = std::fs::read(&toml).expect("toml before");
    // V-10 CPU row, then V-11 Cancel (2 snapshots + TypeNew + Cancel = 3).
    let ui = TapUi::new(vec![0, 3], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    let err =
        run_embedder_change(&deps, vault.path(), &confirmed()).expect_err("V-11 cancel aborts");
    assert_eq!(err, WizardError::UserAborted);
    assert_eq!(
        std::fs::read(&toml).expect("toml after"),
        before,
        "config untouched"
    );
    assert!(proc.calls().is_empty(), "no download spawns");
}

/// Local D1–D3: D2 deletes the active snapshot, D3 empties the config and V-17 names what was deleted,
/// its location, what remains and suggests returning to Change Embedder.
#[test]
fn delete_removes_the_active_snapshot_and_clears_the_toml() {
    let vault = vault_with(
        OLD_MODEL,
        &[(OLD_MODEL, OLD_SHA, 10), (NEW_MODEL, NEW_SHA, 10)],
    );
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado");
    LogSink::uninstall();

    let report = match outcome {
        ChangeOutcome::Deleted(report) => report,
        ChangeOutcome::Changed(_) => panic!("ConfigureLater is a deletion"),
    };
    assert_eq!(report.deleted.len(), 1);
    assert!(
        report.deleted[0]
            .to_string_lossy()
            .contains(&format!("{OLD_MODEL}@{OLD_SHA}")),
        "D2 deletes the active snapshot, got: {:?}",
        report.deleted
    );
    assert!(
        !vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .exists(),
        "the active snapshot disappears"
    );
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")))
            .is_dir(),
        "the other snapshots survive"
    );
    assert_eq!(
        report.remaining,
        vec![format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__"))],
        "V-17 matches D1 minus what was deleted"
    );
    // F7: the D1 scan goes via log (formerly a titled panel with the literal).
    let log = sink.text();
    assert!(
        log.contains(OLD_MODEL) && log.contains(&NEW_MODEL.replace('/', "__")),
        "D1 listed both snapshots via log, got:\n{log}"
    );
    assert!(
        log.contains(&format!("{OLD_MODEL}@{OLD_SHA}")) && log.contains(".tepochcalli/models"),
        "the scan names the deleted snapshot and its location, got:\n{log}"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        body.contains("provider = \"none\""),
        "D3 empties, got:\n{body}"
    );
    assert!(
        !body.contains(OLD_MODEL),
        "no trace of the model, got:\n{body}"
    );
    // F7/F8: neither the titled scan nor the internal closing panel exist;
    // the visible closing is the report + the caller's stdout/V-17 line.
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.contains(&"Scanning installed models…".to_string()),
        "D1 is no longer a titled panel, got: {titles:?}"
    );
    assert!(
        !titles.contains(&"Delete complete".to_string()),
        "no internal closing panel (F8), got titles: {titles:?}"
    );
}

/// P1: if `none` cannot be written, D2 does not run and the snapshot survives.
#[test]
fn failed_none_write_leaves_the_snapshot_intact() {
    let vault = old_vault();
    // A `.tmp` that is a directory makes `write_private` fail without touching the TOML.
    std::fs::create_dir_all(vault.path().join(".tepochcalli/tepochcalli.toml.tmp"))
        .expect("tmp blocker");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed())
        .expect_err("writing `none` fails before deleting");
    assert_eq!(err, WizardError::PermissionDenied);
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "with no `none` written, D2 does not delete the snapshot"
    );
}

/// P1: if D2 fails, the config already says `none` (coherent) and the snapshot stays.
#[cfg(unix)]
#[test]
fn failed_delete_leaves_the_config_at_none() {
    use std::os::unix::fs::PermissionsExt as _;

    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    let original = std::fs::metadata(&models).expect("models metadata");
    let mut readonly = original.permissions();
    readonly.set_mode(0o500);
    std::fs::set_permissions(&models, readonly).expect("models readonly");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed())
        .expect_err("D2 cannot unlink the snapshot");
    std::fs::set_permissions(&models, original.permissions()).expect("restore models mode");

    assert_eq!(err, WizardError::PermissionDenied);
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        body.contains("provider = \"none\""),
        "the `none` is already written when D2 fails, got:\n{body}"
    );
    assert!(
        models.join(format!("{OLD_MODEL}@{OLD_SHA}")).is_dir(),
        "the orphaned snapshot stays listed"
    );
}

/// D with API: there is no snapshot to delete; D3 empties ID, provider AND `api_key`.
#[test]
fn delete_with_api_clears_the_key_and_keeps_snapshots() {
    let vault = old_vault();
    std::fs::write(
        vault.path().join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\napi_key = \"sk-secreta\"\n",
    )
    .expect("config api fixture");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado api");

    match outcome {
        ChangeOutcome::Deleted(report) => assert!(report.deleted.is_empty()),
        ChangeOutcome::Changed(_) => panic!("ConfigureLater is a deletion"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "with no local snapshot there is nothing to delete"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        !body.contains("sk-secreta"),
        "the key does not survive, got:\n{body}"
    );
    assert!(
        !body.contains("openai"),
        "the ID does not either, got:\n{body}"
    );
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// D with no installation: typed failure writing nothing (not even the config).
#[test]
fn delete_without_installation_fails_without_writing() {
    let vault = tmp();
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err =
        run_embedder_change(&deps, vault.path(), &confirmed()).expect_err("nothing to delete");
    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "a failed deletion seeds no runtime"
    );
}

/// C1 over an absent `MODEL_DIR`: empty listing, no failure (the change can debut it).
#[test]
fn c1_with_missing_models_dir_lists_empty() {
    let vault = tmp();
    let entries = list_snapshots(&vault.path().join(".tepochcalli/models"));
    assert!(entries.is_empty(), "with no dir there are no snapshots");
}

/// Beta.13 (A): the C1 scan only lists pinned snapshots; HF's bookkeeping
/// left at the `MODEL_DIR` root (its `HF_HOME`) is not a snapshot.
#[test]
fn c1_scan_ignores_hf_home_bookkeeping_junk() {
    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    for junk in [
        ".agent_harnesses.json",
        ".check_for_update_done",
        ".check_for_skill_update_done",
    ] {
        std::fs::write(models.join(junk), b"x").expect("junk fixture");
    }
    for junk_dir in ["xet", ".cache"] {
        std::fs::create_dir_all(models.join(junk_dir)).expect("junk dir fixture");
    }

    let names: Vec<String> = list_snapshots(&models)
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(
        names,
        vec![format!("{OLD_MODEL}@{OLD_SHA}")],
        "only the pinned snapshot is inventory"
    );

    // And a real run's C1 log does not name it either.
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();
    assert!(matches!(outcome, ChangeOutcome::Changed(_)));
    let log = sink.text();
    assert!(
        log.contains(&format!("{OLD_MODEL}@{OLD_SHA}")),
        "C1 lists the pinned one:\n{log}"
    );
    assert!(
        !log.contains(".agent_harnesses"),
        "HF bookkeeping is not listed as a snapshot:\n{log}"
    );
}

/// Path with the V-10/V-11 menu: CPU row + "Type a new HuggingFace ID"
/// row (the vault already has an installed snapshot, so V-11 lists it
/// first) + typed id, metadata over fake HTTP and fake download.
#[test]
fn change_through_the_menu_downloads_and_accumulates() {
    let vault = old_vault();
    let ui = TapUi::new(vec![0, 1], vec![NEW_MODEL.to_string()]);
    let http = http_serving(NEW_MODEL, &hf_meta(NEW_SHA));
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert_eq!(report.model, NEW_MODEL);
            assert!(report.downloaded);
        }
        ChangeOutcome::Deleted(_) => panic!("the CPU row is a change, not a deletion"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "the old one survives the menu change"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "a download, got: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--revision", NEW_SHA]),
        "pinned to the metadata SHA, got: {:?}",
        calls[0].args
    );
}
