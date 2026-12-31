//! S5: Change Embedder C1–C3 and Delete D1–D3 (ADR-023 §4.5, accumulation).
//! Tier `int_`: real FS (`tempfile`), port fakes (`RecordingProc`,
//! `FakeHttp`, `TapUi`) and not a single binary spawn; the materialized HEAD ⇒ zero
//! subprocess calls.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::hf::{hf_meta, http_serving};
use common::{
    cmd_ok, gate_ok, host_16gb, FakeHost, FakeHttp, LogSink, ProgressTapUi, RecordingProc, TapUi,
    UiEvent,
};
use tepochcalli::application::embedder_menu::{
    preselect_choice, preselect_external_model, preselect_model,
};
use tepochcalli::application::{
    list_snapshots, run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, Stage, WizardError};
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

/// C3 only rewrites `[embedding]`: a hand-made `[chunking]` (values and
/// comment included) survives the embedder change verbatim.
#[test]
fn c3_preserves_a_handwritten_chunking_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[chunking]\nmax_chunk_size = 1024  # owner's note\noverlap = 128\n");
    std::fs::write(&toml, &before).expect("toml with a hand-made chunking");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[chunking]\nmax_chunk_size = 1024  # owner's note\noverlap = 128\n"),
        "the hand-made chunking survives verbatim, got:\n{body}"
    );
    assert!(
        !body.contains("1536"),
        "no default overwriting the hand-made one, got:\n{body}"
    );
}

/// ADR-031: C3 does not undo U2's migration either — a hand-made `[extraction]`
/// (values and comment) survives the embedder change verbatim.
#[test]
fn c3_preserves_a_handwritten_extraction_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[extraction]\nmax_file_bytes = 2097152  # owner's note\n");
    std::fs::write(&toml, &before).expect("toml with a hand-made extraction");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[extraction]\nmax_file_bytes = 2097152  # owner's note\n"),
        "the hand-made extraction survives verbatim, got:\n{body}"
    );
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

/// S3c (ADR-020/023 Amendment 2026-12-29): C3 preserves unknown
/// `[embedding]` keys verbatim (`precision`, existing `trust_remote_code`,
/// an invented future key); only managed keys change.
#[test]
fn c3_preserves_unknown_embedding_keys_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"{OLD_MODEL}\"\nrevision = \"{OLD_SHA}\"\n\
             precision = \"fp16\"\ntrust_remote_code = true\ncustom_future_key = \"keep-me\"\ndevice = \"cpu\"\n"
        ),
    )
    .expect("toml with unknown embedding keys");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for kept in [
        "precision = \"fp16\"\n",
        "trust_remote_code = true\n",
        "custom_future_key = \"keep-me\"\n",
    ] {
        assert!(
            body.contains(kept),
            "unknown key survives verbatim:\n{body}"
        );
        assert_eq!(
            body.matches(kept.trim_end()).count(),
            1,
            "no duplicate:\n{body}"
        );
    }
    assert!(body.contains(NEW_MODEL), "managed model updated:\n{body}");
    assert!(
        body.contains(&format!("revision = \"{NEW_SHA}\"")),
        "managed revision updated:\n{body}"
    );
    assert!(
        !body.contains(OLD_SHA),
        "old managed revision gone:\n{body}"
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

/// `true` when `body` carries an active `key = …` line (prefix-safe:
/// `api_key` must not match `env_name_api_key`).
fn has_key_line(body: &str, key: &str) -> bool {
    body.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// B1/S3c: an API -> API Change must drop the old provider's managed keys
/// (`env_name_api_key`, `api_version`, `trust_remote_code`, plus `api_base`
/// and `last_probe_*`) while a truly unknown key (`precision`) survives
/// verbatim.
#[test]
fn c3_cross_provider_api_to_api_drops_api_keys_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/old-embed\"\n\
         api_key = \"sk-old-secret\"\napi_base = \"https://example.invalid/v1\"\n\
         api_version = \"2024-01-01\"\nlast_probe_dims = 384\nlast_probe_latency_ms = 42\n\
         last_probe_cause = \"timeout\"\n\
         env_name_api_key = \"OLD_ENV_NAME\"\ntrust_remote_code = true\nprecision = \"fp16\"\n",
    )
    .expect("api -> api toml fixture");

    preselect_external_model(
        "openai/new-embed",
        None,
        "sk-new-secret",
        None,
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in [
        "api_base",
        "api_version",
        "last_probe_dims",
        "last_probe_latency_ms",
        "last_probe_cause",
        "env_name_api_key",
        "trust_remote_code",
    ] {
        assert!(
            !has_key_line(&body, dropped),
            "stale API key `{dropped}` must not survive an API -> API change:\n{body}"
        );
    }
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "the new managed key is written:\n{body}"
    );
    assert!(
        !body.contains("sk-old-secret"),
        "old secret is gone:\n{body}"
    );
    assert!(
        !body.contains("OLD_ENV_NAME"),
        "old env reference is gone:\n{body}"
    );
    assert!(
        !body.contains("2024-01-01"),
        "old api_version is gone:\n{body}"
    );
    assert!(
        has_key_line(&body, "precision"),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "precision verbatim:\n{body}"
    );
    assert!(
        body.contains("model = \"openai/new-embed\""),
        "managed model written:\n{body}"
    );
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "managed API key written:\n{body}"
    );
}

/// EV-04: a C3 rewrite drops a stale `last_probe_cause` while keeping the
/// fresh `last_probe_dims`/`last_probe_latency_ms` written by the builder.
#[test]
fn c3_drops_stale_probe_cause_and_keeps_fresh_probe_evidence() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/old-embed\"\n\
         api_key = \"sk-old-secret\"\nlast_probe_dims = 111\nlast_probe_latency_ms = 7\n\
         last_probe_cause = \"timeout\"\n",
    )
    .expect("probe cause fixture");

    preselect_external_model(
        "openai/new-embed",
        None,
        "sk-new-secret",
        Some(tepochcalli::application::LastProbe {
            dims: 768,
            latency_ms: 55,
        }),
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        !has_key_line(&body, "last_probe_cause"),
        "stale last_probe_cause must be dropped:\n{body}"
    );
    assert!(
        body.contains("last_probe_dims = 768\n") && body.contains("last_probe_latency_ms = 55\n"),
        "fresh probe evidence survives:\n{body}"
    );
    assert!(
        !body.contains("last_probe_dims = 111") && !body.contains("last_probe_latency_ms = 7"),
        "stale probe evidence is gone:\n{body}"
    );
}

/// S3c follow-up (code review): preservation covers UNKNOWN keys only.
/// An API -> local Change must NOT carry the old provider's known keys
/// (`api_key`, `api_base`, `api_version`, `last_probe_*`,
/// `env_name_api_key`) into the new local config, while a truly unknown
/// key (`precision`) still survives verbatim.
#[test]
fn c3_cross_provider_api_to_local_drops_api_keys_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\n\
         api_key = \"sk-old-secret\"\napi_base = \"https://example.invalid/v1\"\n\
         api_version = \"2024-01-01\"\nlast_probe_dims = 384\nlast_probe_latency_ms = 42\n\
         last_probe_cause = \"timeout\"\n\
         env_name_api_key = \"OLD_ENV_NAME\"\nprecision = \"fp16\"\n",
    )
    .expect("api toml fixture");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> local change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in [
        "api_key",
        "api_base",
        "api_version",
        "last_probe_dims",
        "last_probe_latency_ms",
        "last_probe_cause",
        "env_name_api_key",
    ] {
        assert!(
            !has_key_line(&body, dropped),
            "old API key `{dropped}` must not survive into the local config:\n{body}"
        );
    }
    assert!(
        !body.contains("sk-old-secret"),
        "old secret is gone:\n{body}"
    );
    assert!(
        !body.contains("OLD_ENV_NAME"),
        "old env reference is gone:\n{body}"
    );
    assert!(
        has_key_line(&body, "precision"),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "precision verbatim:\n{body}"
    );
    assert!(
        body.contains(NEW_MODEL),
        "managed local model written:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{NEW_SHA}\"")),
        "managed revision:\n{body}"
    );
}

/// S3c follow-up (code review): a local -> API Change must NOT keep the
/// local-only `device`/`revision` keys, while unknown keys survive.
#[test]
fn c3_cross_provider_local_to_api_drops_device_revision_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"{OLD_MODEL}\"\nrevision = \"{OLD_SHA}\"\n\
             device = \"cpu\"\nprecision = \"fp16\"\ncustom_future_key = \"keep-me\"\n"
        ),
    )
    .expect("local toml fixture");

    preselect_external_model(
        "openai/text-embedding-3-small",
        None,
        "sk-new-secret",
        None,
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("local -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in ["device", "revision"] {
        assert!(
            !has_key_line(&body, dropped),
            "local-only `{dropped}` must not survive into the API config:\n{body}"
        );
    }
    assert!(
        !body.contains(OLD_SHA),
        "old local revision is gone:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("custom_future_key = \"keep-me\""),
        "unknown key survives:\n{body}"
    );
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "managed API key written:\n{body}"
    );
    assert!(
        body.contains("provider = \"litellm\""),
        "managed provider written:\n{body}"
    );
}
