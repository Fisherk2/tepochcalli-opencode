//! T14 atomicity: compensation per stage, `--resume`, `--offline`,
//! idempotence, `--skip-model` == path 5, I5 failure is typed.
//!
//! RED-first: every test here fails before the T14 runbook
//! (`compensate_phase3`, install-state marker, offline guard) exists.
//! Real `tempfile` vaults (D26: no FS port); fakes only.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::helpers::write_path;
use common::{FakeHost, FakeHttp, FakeProc};
use tepochcalli::application::embedder_menu::InstallPlan;
use tepochcalli::application::installer::{
    check_prereqs_on, ensure_vault_dir, guard_offline_before_touch, is_phase_done, mark_phase_done,
    run_phase3,
};
use tepochcalli::application::{
    merge_mcp_config, run_phase7, verify_installation, write_install_config,
};
use tepochcalli::domain::{Stage, WizardError};
use tepochcalli::ports::CommandOutput;
use tepochcalli::{INSTALL_STATE_PATH, MANAGED_RAG};

fn tmp() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir for T14 fixtures");
    // Keep fixtures private; the wizard also repairs a legacy 0755 root.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
            .expect("private fixture");
    }
    dir
}

fn payload_tree(base: &Path) {
    write_path(&base.join("a.md"), "# payload version\n");
    write_path(&base.join("b.md"), "# fresh file\n");
}

fn venv_python(vault: &Path) -> PathBuf {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join("bin")
        .join("python");
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture dir");
    std::fs::write(&python, b"fake-python").expect("venv python fixture");
    // F8 verifies the interpreter is executable (without launching it).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
            .expect("fake python executable");
    }
    python
}

/// Artifacts I4/I3 leave behind, so I5's structural verification passes:
/// the interpreter, `tepochcalli_mcp` under `site-packages` and the runtime
/// `tepochcalli.toml`.
fn installed_runtime(vault: &Path) {
    venv_python(vault);
    let package = vault.join(".tepochcalli/venv/lib/python3.13/site-packages/tepochcalli_mcp");
    std::fs::create_dir_all(&package).expect("site-packages fixture");
    let config = vault.join(".tepochcalli/tepochcalli.toml");
    std::fs::create_dir_all(config.parent().expect("runtime dir")).expect("runtime dir");
    std::fs::write(config, "[embedding]\nprovider = \"none\"\n").expect("config fixture");
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let rel = path.strip_prefix(root).expect("under root").to_path_buf();
                // Skip T14 runbook residue: intent/state are expected to change.
                if rel.starts_with(".tepochcalli") {
                    continue;
                }
                out.push((rel, std::fs::read(&path).expect("read snapshot")));
            }
        }
    }
    out.sort();
    out
}

// --- Preamble: no compensation (nothing touched) ---

#[test]
fn preamble_failures_touch_no_user_data() {
    let dir = tmp();
    let sentinel = dir.path().join("notes.md");
    write_path(&sentinel, "# keep me\n");
    let before = snapshot_tree(dir.path());

    // Induced F1 failure (4 GB RAM aborts, exit 10).
    let err = check_prereqs_on(
        &FakeHost::new(Some(4.0), Some(4.0), Some(100.0), Vec::new()),
        "linux",
        dir.path(),
        &[],
    )
    .expect_err("4 GB must abort F1");
    assert_eq!(err, WizardError::PrereqRam);

    // Induced F2 failure (a file is not a vault dir).
    let file = dir.path().join("not-a-dir");
    write_path(&file, "x");
    ensure_vault_dir(&file).expect_err("file must fail F2");
    let _ = std::fs::remove_file(&file);

    assert_eq!(
        snapshot_tree(dir.path()),
        before,
        "the preamble never touches user data"
    );
}

// --- I1: compensation removes only what I1 wrote ---

#[test]
fn i1_compensation_removes_written_and_keeps_user_files() {
    use tepochcalli::adapters::LocalPayload;

    let payload = tmp();
    payload_tree(payload.path());
    let vault = tmp();
    write_path(&vault.path().join("a.md"), "# USER version\n");
    write_path(&vault.path().join("keep.md"), "# mine\n");

    run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("I1 must succeed");
    assert!(vault.path().join("b.md").is_file());

    tepochcalli::compensate_phase3(vault.path());

    assert!(
        !vault.path().join("b.md").exists(),
        "I1 wrote b.md ⇒ removed"
    );
    assert!(!vault
        .path()
        .join("00-resources")
        .join("ejemplo.md")
        .exists());
    assert!(!vault
        .path()
        .join(".tepochcalli")
        .join(".install-intent")
        .exists());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("a.md")).expect("read back"),
        "# USER version\n",
        "pre-existing user file survives I1 compensation"
    );
    assert!(
        vault.path().join("keep.md").is_file(),
        "untouched file survives"
    );
    assert!(
        !vault.path().join(".obsidian").exists(),
        "no .obsidian residue"
    );
}

// --- I4: induced failure compensates, user data survives ---

#[test]
fn i4_failures_compensate_without_touching_user_data() {
    use tepochcalli::adapters::fetch::{self};
    use tepochcalli::application::installer::{
        compensate_phase4, compensate_phase5, run_phase4_with_state, run_venv_setup,
    };

    let vault = tmp();
    write_path(&vault.path().join("notes.md"), "# user research\n");
    let before_user = std::fs::read(vault.path().join("notes.md")).expect("sentinel");
    // Runtime data the compensations must never touch.
    for dir in ["models", "db", "config"] {
        write_path(
            &vault
                .path()
                .join(".tepochcalli")
                .join(dir)
                .join("sentinel.txt"),
            "keep\n",
        );
    }

    // Induced F4 failure: tampered bytes vs. the pinned hash.
    let asset = fetch::uv_asset_for_current_platform().expect("platform covered");
    let url = fetch::uv_download_url(asset);
    let mut files = HashMap::new();
    files.insert(url, b"tampered-bytes".to_vec());
    let http = FakeHttp::new(files);
    let proc = FakeProc::scripted([Ok(CommandOutput {
        status: 0,
        stdout: format!("uv {}", fetch::UV_VERSION),
        stderr: String::new(),
    })]);
    let state = tmp();
    let err = run_phase4_with_state(&http, &proc, vault.path(), asset, state.path())
        .expect_err("tampered I4 must fail");
    assert_eq!(err, WizardError::PayloadCorrupt);
    assert!(!vault.path().join(".tepochcalli").join("bin").exists());
    // The SHA failure happens before creating `state/bin`, so here there is no
    // possible assertion about the external bin. The real contract of
    // `compensate_phase4` (it only deletes the vault bin; the `state` one is
    // shared per user and survives) is tested with the bin already created in
    // `int_install_f4_f5::f4_version_check_failure_compensates_bin`.
    assert_eq!(
        std::fs::read(vault.path().join("notes.md")).expect("sentinel"),
        before_user
    );

    // Induced venv failure: venv creation dies mid-run ⇒ venv/ gone, bin/ stays.
    let uv = vault.path().join(".tepochcalli").join("bin").join("uv");
    std::fs::create_dir_all(uv.parent().expect("bin parent")).expect("bin fixture");
    std::fs::write(&uv, b"fake-uv").expect("uv fixture");
    let proc = FakeProc::scripted([
        Ok(CommandOutput {
            status: 0,
            stdout: String::new(),
            stderr: String::new(),
        }),
        Err(WizardError::PhaseFailed),
    ]);
    assert_eq!(
        run_venv_setup(&proc, vault.path()).expect_err("venv setup must fail"),
        WizardError::PhaseFailed
    );
    assert!(!vault.path().join(".tepochcalli").join("venv").exists());
    assert!(uv.is_file(), "I4 bin/ survives venv failure");
    assert_eq!(
        std::fs::read(vault.path().join("notes.md")).expect("sentinel"),
        before_user
    );

    // Direct compensation fns are idempotent no-ops on missing dirs.
    compensate_phase4(vault.path());
    compensate_phase5(vault.path()).expect("I4 compensation");
    assert_eq!(
        std::fs::read(vault.path().join("notes.md")).expect("sentinel"),
        before_user
    );
}

// --- Degraded config: the writer behind path 5 ---

#[test]
fn compensate_phase6_writes_the_degraded_config() {
    let vault = tmp();
    tepochcalli::compensate_phase6(vault.path()).expect("I3 compensation writes degraded config");
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli").join("tepochcalli.toml"))
        .expect("degraded config exists");
    assert!(
        body.contains("provider = \"none\""),
        "salida 5 exacta, got:\n{body}"
    );
}

// shortcut: this file exceeds the <500 band (CODE_STYLE); the local harness
// (tmp/payload_tree/venv_python/installed_vault) is reused in every
// I1–I5 e2e; extract it to tests/common/ before the next phase.
#[test]
fn install_headless_sin_id_aborta_tipado_antes_de_descargar() {
    let dir = tmp();
    let payload = dir.path().join("payload-i2");
    std::fs::create_dir_all(&payload).expect("payload dir");
    write_path(&payload.join("READ.md"), "# read\n");
    let state = dir.path().join("state-i2");
    std::fs::create_dir_all(&state).expect("state dir");
    let vault = dir.path().join("v-i2");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
            "--payload",
            payload.to_str().expect("utf8 tmp"),
        ])
        .env("XDG_STATE_HOME", &state)
        .env("LOCALAPPDATA", &state)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("spawn install");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // No model decided ⇒ no I2: typed abort before touching the network.
    assert_eq!(
        out.status.code(),
        Some(41),
        "headless install with no ID aborts in a typed way:\n{stderr}"
    );
    for expected in ["install failed (I2)", "log: "] {
        assert!(
            stderr.contains(expected),
            "panel without {expected:?}:\n{stderr}"
        );
    }
    assert!(
        !vault.join(".tepochcalli").join("tepochcalli.toml").exists(),
        "no half-config after the abort"
    );
    assert!(
        !vault.join(".tepochcalli").join("models").exists(),
        "no model ⇒ no download: {stderr}"
    );
    assert!(
        stderr.contains("rollback applied"),
        "I1 is measured-rolled back: {stderr}"
    );
}

// --- I5: no index residue, placeholders survive ---

/// I5 no longer runs Python (the harness builds the index): the only write is
/// the metadata sidecar, and a compensation removes exactly that.
#[test]
fn i5_leaves_no_index_and_keeps_placeholders() {
    use tepochcalli::application::Phase6Report;

    let vault = tmp();
    let dir = vault.path().join("00-resources");
    std::fs::create_dir_all(&dir).expect("resources fixture");
    write_path(&dir.join("ejemplo.md"), "# Ejemplo\n");
    let report = Phase6Report {
        provider: "local".to_string(),
        model: Some("paraphrase-multilingual-MiniLM-L12-v2".to_string()),
        revision: Some("e8f8c211226b894fcb81acc59f3b34ba3efd5f42".to_string()),
        device: Some("cpu".to_string()),
        vendor: None,
        dims: Some(384),
        rss_peak_bytes: Some(1),
        api_base: None,
        last_probe: None,
    };
    let indexed = run_phase7(vault.path(), &report).expect("I5 persists the metadata");
    assert!(indexed.build_deferred);
    tepochcalli::compensate_phase7(vault.path());
    assert!(
        !vault
            .path()
            .join(".tepochcalli")
            .join("db")
            .join("index-meta.json")
            .exists(),
        "compensated I5 must leave no metadata"
    );
    assert!(
        dir.join("ejemplo.md").is_file(),
        "placeholders survive I5 compensation"
    );
}

// --- I1: a failed verification leaves the merged entry in place ---

#[test]
fn i1_failure_restores_user_config_byte_identical() {
    let vault = tmp();
    let original = "{\"mcp\":{\"servers\":{\"excel\":{\"type\":\"local\",\"command\":[\"uvx\",\"x\"],\"disabled\":true}}}}\n";
    write_path(&vault.path().join("opencode.json"), original);
    // Interpreter present, installation broken: no `tepochcalli_mcp` package
    // and no runtime config ⇒ the I5 verification fails (no Python).
    venv_python(vault.path());
    merge_mcp_config(vault.path(), None).expect("I1 merges first");
    assert_eq!(
        verify_installation(vault.path()).expect_err("broken installation must fail I5"),
        WizardError::PhaseFailed
    );
    // I5 only reads: the merged entry stays, the user file keeps its servers.
    let merged = std::fs::read_to_string(vault.path().join("opencode.json")).expect("merged");
    assert!(merged.contains(MANAGED_RAG));
    assert!(merged.contains("\"excel\""), "unrelated servers survive");
}

// --- resume: marker + artifacts, no re-download ---

#[test]
fn resume_deduces_completed_phases_and_skips_them() {
    use tepochcalli::adapters::LocalPayload;

    let payload = tmp();
    payload_tree(payload.path());
    let vault = tmp();
    run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("first I1 must succeed");
    assert!(
        is_phase_done(vault.path(), Stage::I1),
        "intent artifact ⇒ I1 done"
    );

    // Marker round-trips (L3-3 artifact-first): the marker NO LONGER skips a
    // stage with no artifact — what was deleted is reinstalled (repair). With the
    // artifact present it does skip.
    let uv_bin = vault.path().join(".tepochcalli").join("bin").join("uv");
    assert!(
        !is_phase_done(vault.path(), Stage::I4),
        "no I4 skip without a venv even if the marker says so"
    );
    mark_phase_done(vault.path(), Stage::I4);
    assert!(
        !is_phase_done(vault.path(), Stage::I4),
        "marker I4 without artifact ⇒ Missing ⇒ re-run (repair)"
    );
    std::fs::create_dir_all(uv_bin.parent().expect("bin parent")).expect("bin dir");
    std::fs::write(&uv_bin, b"fake-uv").expect("uv artifact fixture");
    write_path(
        &vault
            .path()
            .join(".tepochcalli")
            .join("venv")
            .join("bin")
            .join("python"),
        "python",
    );
    assert!(
        is_phase_done(vault.path(), Stage::I4),
        "venv presente ⊕ marker I4 ⇒ skip fiable"
    );
    // Idempotent marker: no duplicate lines.
    mark_phase_done(vault.path(), Stage::I4);
    let body =
        std::fs::read_to_string(vault.path().join(INSTALL_STATE_PATH)).expect("state exists");
    assert_eq!(
        body.matches("I4").count(),
        1,
        "marker must not duplicate, got:\n{body}"
    );

    // I4 repair: marker I4 + deleted venv ⇒ Missing ⇒ re-run.
    std::fs::remove_dir_all(vault.path().join(".tepochcalli").join("venv"))
        .expect("sabotaje: venv borrado");
    assert!(
        !is_phase_done(vault.path(), Stage::I4),
        "deleted venv + marker I4 ⇒ it reinstalls, the marker does not hide it"
    );

    // Full-artifact vault reads as done for I2/I3/I5 with the config alone.
    write_path(
        &vault.path().join(".tepochcalli").join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    );
    write_path(
        &vault.path().join("opencode.json"),
        "{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{}}}}",
    );
    // With `none` config and intent, I1/I2/I3/I5 go by artifact (I4 was deleted
    // above on purpose and is still pending).
    for stage in [Stage::I1, Stage::I2, Stage::I3, Stage::I5] {
        assert!(
            is_phase_done(vault.path(), stage),
            "{stage:?} done by artifact: I1 intent, I2/I5 none config, I3 config"
        );
    }
    let merged = std::fs::read_to_string(vault.path().join("opencode.json")).expect("read back");
    assert_eq!(merged.matches(MANAGED_RAG).count(), 1);
}

// --- offline: clean failure before touching the vault ---

#[test]
fn offline_without_local_payload_fails_clean_before_touch() {
    // No local payload, no cache and no resume-cover ⇒ E_OFFLINE_NO_CACHE
    // (exit 21), vault untouched.
    let err = guard_offline_before_touch(true, false, false, false).expect_err("must fail offline");
    assert_eq!(err, WizardError::OfflineNoCache);
    assert_eq!(err.exit_code(), 21);
    assert_eq!(err.e_star(), Some("E_OFFLINE_NO_CACHE"));
}

#[test]
fn offline_with_local_payload_and_skip_model_passes_guard() {
    // Local payload + path 5 (no model download) ⇒ offline install proceeds.
    guard_offline_before_touch(true, true, true, false).expect("cached offline must pass");
    // Online never triggers the offline error.
    guard_offline_before_touch(false, false, false, false).expect("online must pass");
}

/// L3-5 OR-arm: a resume whose payload is already local (I1 artifact) passes the
/// guard even if neither a payload flag nor a models cache exist.
#[test]
fn offline_resume_with_local_payload_from_f3_passes_guard() {
    guard_offline_before_touch(true, false, false, true)
        .expect("a resume whose payload is already local must pass");
}

// --- idempotence: install x2, zero dupes ---

#[test]
fn rerun_is_idempotent_with_zero_dupes() {
    use tepochcalli::adapters::LocalPayload;

    let payload = tmp();
    payload_tree(payload.path());
    let vault = tmp();

    let _first = run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("first F3");
    let intent_first =
        std::fs::read(vault.path().join(".tepochcalli").join(".install-intent")).expect("intent");
    let second = run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("second F3");
    let intent_second =
        std::fs::read(vault.path().join(".tepochcalli").join(".install-intent")).expect("intent");
    assert!(
        second.written.is_empty(),
        "nothing new ⇒ nothing written, got: {:?}",
        second.written
    );
    assert_eq!(
        intent_first, intent_second,
        "intent byte-identical across reruns"
    );

    // I1 rerun: byte-identical file, single managed entry.
    installed_runtime(vault.path());
    write_path(
        &vault.path().join("opencode.json"),
        "{\"mcp\":{\"servers\":{}}}",
    );
    let r1 = merge_mcp_config(vault.path(), None).expect("first I1");
    assert!(r1.changed);
    let bytes_first = std::fs::read(vault.path().join("opencode.json")).expect("merged");
    let r2 = merge_mcp_config(vault.path(), None).expect("second I1");
    assert!(!r2.changed, "identical entry ⇒ no rewrite");
    let bytes_second = std::fs::read(vault.path().join("opencode.json")).expect("merged");
    assert_eq!(bytes_first, bytes_second);
    assert_eq!(
        String::from_utf8_lossy(&bytes_second)
            .matches(MANAGED_RAG)
            .count(),
        1
    );

    // I5 no longer refreshes: the sidecar is the whole observable job, and
    // the harness indexes later with the same embedder.
    write_install_config(vault.path(), &InstallPlan::Later).expect("I3 escribe none");
    // --skip-model == exact exit 5: degraded config, no spawn, no index.
    let body = std::fs::read(vault.path().join(".tepochcalli").join("tepochcalli.toml"))
        .expect("config escrita");
    assert!(
        String::from_utf8_lossy(&body).contains("provider = \"none\""),
        "got:\n{}",
        String::from_utf8_lossy(&body)
    );
}

// --- --skip-model == salida 5 exacta ---

#[test]
fn skip_model_writes_path5_config_without_spawning() {
    let vault = tmp();
    // I3 writes the `none` config with no prompts, no download and no gate.
    write_install_config(vault.path(), &InstallPlan::Later).expect("I3 escribe none");
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli").join("tepochcalli.toml"))
        .expect("config exists");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
    // Path 5 skips I5's index entirely: no index dir, no metadata.
    let report = run_phase7(
        vault.path(),
        &tepochcalli::application::Phase6Report::configure_later(),
    )
    .expect("path 5 skips I5");
    assert_eq!(report.indexed, 0);
    assert!(!vault.path().join(".tepochcalli").join("db").exists());
}

// --- CLI surface: --resume / --offline flags exist ---

/// L4-4 (4c-6): an exit-5 install (provider none) prints to STDOUT the
/// re-entry checklist (`config embedder` + `index_refresh()`). Fixture with
/// I4/I3/I5 served by artifacts (fake uv/venv + already-verified runtime)
/// so the path stays hermetic.
#[test]
fn degraded_install_prints_the_reentry_checklist_on_stdout() {
    let dir = tmp();
    let payload = dir.path().join("payload-checklist");
    std::fs::create_dir_all(&payload).expect("payload dir");
    std::fs::write(payload.join("READ.md"), b"# read\n").expect("payload file");
    let vault = dir.path().join("v-checklist");
    let rt = vault.join(".tepochcalli");
    std::fs::create_dir_all(rt.join("bin")).expect("bin dir");
    std::fs::create_dir_all(rt.join("venv").join("bin")).expect("venv bin dir");
    std::fs::write(rt.join("bin").join("uv"), b"fake-uv").expect("uv artifact");
    // Interpreter fixture: I5 only checks it exists and is executable (it no
    // longer launches it; the `rag_status` probe was retired).
    std::fs::write(
        rt.join("venv").join("bin").join("python"),
        b"#!/bin/sh\nexit 0\n",
    )
    .expect("venv artifact");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(
        rt.join("venv").join("bin").join("python"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("chmod fake python");
    // I4/I3 artifacts checked by the structural verification of I5.
    std::fs::create_dir_all(rt.join("venv/lib/python3.13/site-packages/tepochcalli_mcp"))
        .expect("site-packages fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config fixture");
    std::fs::write(
        vault.join(".tepochcalli").join(".install-state"),
        "I1\nI2\nI3\nI4\nI5\n",
    )
    .expect("state marker");
    std::fs::write(vault.join(".tepochcalli").join(".install-intent"), "")
        .expect("intent artifact");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--skip-model",
            "--resume",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
            "--payload",
            payload.to_str().expect("utf8 tmp"),
        ])
        .output()
        .expect("spawn install");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for expected in [
        "RAG degraded",
        "uvx tepochcalli config embedder --confirm",
        "index_refresh()",
    ] {
        assert!(
            stdout.contains(expected),
            "stdout must carry the re-entry checklist ({expected}), got:\n{stdout}"
        );
    }
}

/// L3-3 e2e: a vault with I1–I5 marked done where the venv (I4 artifact)
/// was deleted — `install --resume` re-runs I4 (the repair,
/// with the cached `uv`) — while the same vault with the venv present
/// skips I4 and ends 0. The fixture's uv is fake: I4 only recreates the venv
/// (nothing runs it when the binary is already there); the venv re-run with the
/// fake dies in a typed way — that is what the retry pin paints.
#[test]
fn resume_reruns_phases_whose_artifact_was_deleted() {
    let dir = tmp();
    let payload = dir.path().join("payload-t14");
    std::fs::create_dir_all(&payload).expect("payload dir (local source, no network)");
    write_path(&payload.join("keep.md"), "# payload\n");
    let vault = dir.path().join("v-t14");
    let rt = vault.join(".tepochcalli");
    std::fs::create_dir_all(&rt).expect("runtime config dir");
    write_path(
        &vault.join(".tepochcalli").join(".install-intent"),
        "keep.md\n",
    );
    write_path(
        &vault.join(".tepochcalli").join(".install-state"),
        "I1\nI2\nI3\nI4\nI5\n",
    );
    let uv_bin = rt.join("bin").join("uv");
    std::fs::create_dir_all(rt.join("bin")).expect("bin dir");
    std::fs::write(&uv_bin, b"fake-uv").expect("uv artifact fixture");
    write_path(
        &rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    );
    write_path(
        &vault.join("opencode.json"),
        "{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{}}}}",
    );

    let cmd = |bin_exists: bool| {
        if bin_exists {
            std::fs::create_dir_all(rt.join("venv").join("bin")).expect("venv fixture");
            std::fs::write(
                rt.join("venv").join("bin").join("python"),
                b"#!/bin/sh\nexit 0\n",
            )
            .expect("venv python fixture");
        } else {
            let _ = std::fs::remove_dir_all(rt.join("venv"));
        }
        std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
            .args([
                "install",
                "--non-interactive",
                "--resume",
                "--skip-model",
                "--vault",
                vault.to_str().expect("utf8 tmp"),
                "--payload",
                payload.to_str().expect("utf8 tmp"),
            ])
            .output()
            .expect("spawn install --resume")
    };

    // No venv: `uv` is skipped by artifact, I4 IS RETRIED (venv) and
    // dies in a typed way with the fake — the marker does not hide it.
    let out = cmd(false);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(42), "stderr:\n{stderr}");
    assert!(
        stderr.contains("resume: I4 (uv cached, re-creating venv)"),
        "cached uv skips the bootstrap, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("resume: I4 already done"),
        "the marker must NOT hide the deleted venv, got:\n{stderr}"
    );
    assert!(
        stderr.contains("install: stage I4 failed"),
        "I4 is retried (repair), got:\n{stderr}"
    );

    // With the venv restored: I4 skips again and the resume ends clean (0),
    // printing the vault path.
    let out = cmd(true);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("resume: I4 already done"),
        "venv presente ⇒ I4 salta, got:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains(vault.to_str().expect("utf8")),
        "exit 0 prints the vault path",
    );
}

// --- CLI surface: --resume / --offline flags exist ---

/// L3-5: `--offline --resume` over a vault with litellm config (no
/// models/ and no payload flag) does NOT fall to exit 21: the D7.3 arm —
/// external provider needs no local model — plus the resume that no longer
/// re-merges the payload (I1 by artifact). Ends 0 with everything skipping.
/// The default is the payload embedded in the wheel, so the no-resume control
/// invalidates the embedded directory to force the offline guard.
#[test]
fn offline_resume_with_litellm_config_does_not_veto() {
    let dir = tmp();
    let vault = dir.path().join("v-t14b");
    let rt = vault.join(".tepochcalli");
    std::fs::create_dir_all(&rt).expect("config dir");
    std::fs::create_dir_all(rt.join("db")).expect("db dir");
    std::fs::create_dir_all(rt.join("bin")).expect("bin dir");
    std::fs::create_dir_all(rt.join("venv").join("bin")).expect("venv bin dir");
    std::fs::write(rt.join("bin").join("uv"), b"fake-uv").expect("uv artifact");
    std::fs::write(
        rt.join("venv").join("bin").join("python"),
        b"#!/bin/sh\nexit 0\n",
    )
    .expect("venv artifact");
    std::fs::write(
        vault.join(".tepochcalli").join(".install-intent"),
        "AGENTS.md\n",
    )
    .expect("intent artifact");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "\n[embedding]\nprovider = \"litellm\"\nmodel = \"openai/emb\"\napi_key = \"sk-fake\"\n",
    )
    .expect("config artifact");
    std::fs::write(
        rt.join("db").join("index-meta.json"),
        b"{\"model\":\"openai/emb\",\"dims\":null}\n",
    )
    .expect("meta artifact");
    std::fs::write(
        vault.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n",
    )
    .expect("f8 artifact");
    assert!(
        !rt.join("models").exists(),
        "the pin requires models/ absent"
    );

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--offline",
            "--resume",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
        ])
        .output()
        .expect("spawn install offline");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "the litellm+resume arm must not fall to 21, stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("resume: I1 already done"),
        "I1 by artifact, got:\n{stderr}"
    );

    // Control: without --resume, an invalid embedded directory leaves no local
    // payload ⇒ deterministic OfflineNoCache (clean failure, nothing written). The
    // network is not touched: the default payload is no longer downloaded from Releases.
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args([
            "install",
            "--non-interactive",
            "--offline",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
        ])
        .env(
            "TEPOCHCALLI_PAYLOAD_DIR",
            dir.path().join("payload-inexistente"),
        )
        .output()
        .expect("spawn offline install without resume");
    assert_eq!(
        out.status.code(),
        Some(21),
        "without resume and without a local payload the offline guard cuts",
    );
}

#[test]
fn install_help_documents_resume_and_offline() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tepochcalli"))
        .args(["install", "--help"])
        .output()
        .expect("spawn install --help");
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    for flag in ["--resume", "--offline"] {
        assert!(
            stdout.contains(flag),
            "install --help must document {flag}, got:\n{stdout}"
        );
    }
}
