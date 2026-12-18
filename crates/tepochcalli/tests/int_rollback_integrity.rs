//! R-offline-3 (T15): rollback restores the snapshot's bytes and deletes what
//! the run added — notes, PDFs and `.obsidian/` are never touched.
//!
//! Real `tempfile` vaults (D26: no FS port) and no child processes.

// `common` is a shared module: this target does not touch most fakes.
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::helpers;
use common::{backup_dirs, FakeHttp, FakeProc, TapUi};
use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::{ensure_vault_dir, rollback_install, run_phase3, InstallSnapshot};
use tepochcalli::domain::CancelToken;
use tepochcalli::OPENCODE_JSON;
use tepochcalli::{run_update, run_update_with_cancel, UpdateDeps};

/// Minimal Update fixture: degraded TOML (I5 done by `none`), venv
/// present (I4 done) and `uv.lock` equal to the payload's (U5 skips).
fn update_vault(dir: &std::path::Path) {
    write(
        &dir.join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    );
    write(
        &dir.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {}}}\n",
    );
    write(&dir.join(".tepochcalli/uv.lock"), b"lock v1\n");
    write(&dir.join(".tepochcalli/venv/bin/python"), b"python\n");
    write(
        &dir.join(".tepochcalli/pyproject.toml"),
        b"version = \"0.0.9\"\n",
    );
    write(&dir.join("00-resources/nota.md"), b"# nota del usuario\n");
}

/// Minimal payload: it only changes the lock when the test requests it.
fn update_payload(dir: &std::path::Path, lock: &[u8]) {
    write(&dir.join(".opencode/agents/a.md"), b"# agente\n");
    write(
        &dir.join(".tepochcalli/pyproject.toml"),
        b"version = \"0.1.0\"\n",
    );
    write(&dir.join(".tepochcalli/uv.lock"), lock);
    write(&dir.join("opencode.json"), b"{\"payload\": true}\n");
}

fn update_deps<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> UpdateDeps<'a> {
    UpdateDeps {
        proc,
        http,
        host: common::no_gpu_host(),
        non_interactive: true,
    }
}

/// Mid-way U3: the rename fails in a typed way, rollback restores the 2 configs
/// byte-by-byte, the staging is purged and the U1 backup stays (ADR-024 §4.1).
#[test]
fn update_fallido_en_u3_restaura_los_2_configs() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    // Trap: the payload brings `.tepochcalli/trap` as a file and the vault has it
    // as a directory with content (the rename fails, with no fallback).
    std::fs::create_dir_all(vault.join(".tepochcalli/trap")).expect("trap dir");
    write(&vault.join(".tepochcalli/trap/hijo.md"), b"trampa\n");
    let payload = dir.path().join("payload");
    update_payload(&payload, b"lock v1\n");
    write(&payload.join(".tepochcalli/trap"), b"nuevo\n");
    let before_toml =
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml fixture");
    let before_json = std::fs::read(vault.join("opencode.json")).expect("json fixture");
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let ui = TapUi::new(vec![], vec![]);

    let err = run_update(
        &common::FakePayload::new(&payload),
        &ui,
        &vault,
        &update_deps(&proc, &http),
    )
    .expect_err("the Update with a trap cannot exit 0");

    assert!(
        matches!(
            err,
            tepochcalli::WizardError::DiskFull | tepochcalli::WizardError::PermissionDenied
        ),
        "typed publication failure, got: {err:?}"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before_toml,
        "the TOML returns byte-by-byte"
    );
    assert_eq!(
        std::fs::read(vault.join("opencode.json")).expect("json"),
        before_json,
        "the opencode.json returns byte-by-byte (undoes U2's merge)"
    );
    assert_eq!(
        std::fs::read(vault.join("00-resources/nota.md")).expect("nota"),
        b"# nota del usuario\n"
    );
    assert_eq!(backup_dirs(&vault).len(), 1, "the U1 backup survives");
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "the staging is purged"
    );
}

/// SIGINT in U3 (token cancelled on entry): U1/U2 already ran, so
/// the 2 configs stay identical and the staging purged.
#[test]
fn update_cancelado_en_u3_restaura_los_2_configs() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    let payload = dir.path().join("payload");
    update_payload(&payload, b"lock v1\n");
    let before = tree(&vault);
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let ui = TapUi::new(vec![], vec![]);
    let cancel = CancelToken::new();
    cancel.cancel();

    let err = run_update_with_cancel(
        &common::FakePayload::new(&payload),
        &ui,
        &vault,
        &update_deps(&proc, &http),
        &cancel,
    )
    .expect_err("a cancelled token aborts in a typed way");

    assert!(
        matches!(err, tepochcalli::WizardError::UserAborted),
        "got: {err:?}"
    );
    // The tree gains the U1 backup and the 2 P5 `.gitignore` lines (ensured
    // before copying the `api_key`); the 2 configs stay identical.
    let mut after = tree(&vault);
    after.retain(|rel, _| !rel.starts_with(".tepochcalli-backup-"));
    let ignore = after.remove(".gitignore").expect("U1 siembra .gitignore");
    let mut expected = before;
    expected.retain(|rel, _| !rel.starts_with(".tepochcalli-backup-"));
    expected.remove(".gitignore");
    assert_eq!(after, expected);
    let ignore = String::from_utf8(ignore).expect("gitignore utf8");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert!(
            ignore.lines().any(|owned| owned.trim() == line),
            "`{line}` stays before the backup, got:\n{ignore}"
        );
    }
    assert_eq!(backup_dirs(&vault).len(), 1, "U1 had already backed up");
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "the staging is purged"
    );
}

/// Update rollback scope: ONLY the 2 configs return; what U3 already
/// published stays (the staging is not a global commit).
#[test]
fn rollback_update_solo_restaura_los_2_configs() {
    use tepochcalli::application::{backup_configs, rollback_update};

    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    let saved = backup_configs(&vault)
        .expect("backup U1")
        .expect("there are configs");

    // U2/U3 overwrite: json merge, published file and pending staging.
    write(
        &vault.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {}}}\n",
    );
    write(&vault.join(".opencode/nuevo.md"), b"# publicado\n");
    let staging = vault.join(".tepochcalli-staging");
    std::fs::create_dir_all(&staging).expect("staging pendiente");

    rollback_update(&vault, Some(&saved));

    assert_eq!(
        std::fs::read(vault.join("opencode.json")).expect("json"),
        b"{\"mcp\": {\"servers\": {}}}\n".as_slice(),
        "the json returns to its previous bytes"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        b"[embedding]\nprovider = \"none\"\n".as_slice()
    );
    assert!(
        vault.join(".opencode/nuevo.md").is_file(),
        "what U3 published is not undone"
    );
    assert!(!staging.exists(), "the staging is purged");
}

/// Relative path → bytes, recursive. Empty directories do not appear in the
/// map: equality is of FILES, not of empty structure.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(rel) = path.strip_prefix(dir) {
                    out.insert(rel.to_string_lossy().into_owned(), bytes);
                }
            }
        }
    }
    out
}

fn write(path: &Path, body: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture dir");
    }
    std::fs::write(path, body).expect("fixture file");
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

/// Local payload of 2 `.md` (one inside `00-resources/`).
fn payload(dir: &Path) -> PathBuf {
    write(&dir.join("00-resources").join("nuevo.md"), b"# nuevo\n");
    write(&dir.join("AGENTS.md"), b"# agents\n");
    dir.to_path_buf()
}

/// Vault with a previous runtime: config, markers and I4 artifacts.
fn prior_vault(marker: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join("00-resources/nota.md"), b"# nota del usuario\n");
    write(&vault.join(".obsidian/app.json"), b"{\"theme\":\"dark\"}");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"viejo");
    write(
        &vault.join(".tepochcalli/.install-state"),
        marker.as_bytes(),
    );
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    (dir, vault)
}

#[test]
fn install_fresco_fallido_no_deja_ni_el_directorio() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let payload_dir = payload(&dir.path().join("payload"));
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    ensure_vault_dir(&vault).expect("vault nuevo");
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    // Etapas posteriores simuladas: marker, `bin/`, `venv/` y config.
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        report.is_complete(),
        "rollback leaves no fresh-install residue: {report:?}"
    );
    assert!(
        !vault.exists(),
        "a failed fresh install leaves not even the directory"
    );
}

/// Legacy marker on purpose (b10: `F1`/`F2` are ignored, the preamble does not
/// mark): artifacts corroborate I3/I4, and I1 remains as a stage of THIS
/// run — its journal (`.install-intent`) only lists what it writes now.
/// With a previous intent deleting it would destroy the previous payload: that case
/// stays outside the promise (declared limit).
#[test]
fn reinstalacion_no_toca_lo_del_usuario_y_restaura_los_bytes() {
    let (dir, vault) = prior_vault("F1\nF2\n");
    let before = tree(&vault);
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    let payload_dir = payload(&dir.path().join("payload"));
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");
    write(
        &vault.join(".tepochcalli/db/index-meta.json"),
        b"{\"model\":\"nuevo\",\"dims\":1}\n",
    );
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );

    rollback_install(&vault, &snapshot);

    assert_eq!(tree(&vault), before, "the tree returns byte by byte");
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "I1's journal does not survive the rollback"
    );
}

#[test]
fn modelo_previo_sobrevive_y_el_parcial_nuevo_se_purga() {
    let (dir, vault) = prior_vault("I3\nI4\n");
    let old = vault.join(".tepochcalli/models/old@sha");
    write(&old.join("config.json"), b"{}");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    let payload_dir = payload(&dir.path().join("payload"));
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    // Partial of this run: empty directory (no weights) ⇒ purged.
    // A complete new snapshot would be preserved (P2, covered in frame B
    // of `int_failure_frame_contract`).
    let new = vault.join(".tepochcalli/models/new@sha");
    std::fs::create_dir_all(&new).expect("snapshot parcial fixture");

    rollback_install(&vault, &snapshot);

    assert!(old.is_dir(), "a legitimate previous model is never touched");
    assert!(!new.exists(), "this run's born partial is purged");
}

#[test]
fn resume_no_revierte_lo_que_ya_estaba() {
    let (_dir, vault) = prior_vault("I1\nI2\nI3\nI4\n");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    // Only I5 is written in this run.
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");
    write(
        &vault.join(".tepochcalli/db/index-meta.json"),
        b"{\"model\":\"nuevo\",\"dims\":1}\n",
    );
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );

    rollback_install(&vault, &snapshot);

    assert!(
        vault.join(".tepochcalli/bin/uv").is_file(),
        "what is already installed (I4) survives a resume"
    );
    assert!(
        vault.join(".tepochcalli/venv/bin/python").is_file(),
        "what is already installed (I4) survives a resume"
    );
    assert_eq!(
        std::fs::read(vault.join("00-resources/nota.md")).expect("nota"),
        b"# nota del usuario\n",
        "the previous payload and user data stay intact"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("config"),
        b"viejo",
        "the config returns to its previous bytes"
    );
    assert!(
        !vault.join(".tepochcalli/db/index-meta.json").exists(),
        "this run's sidecar is rolled back (absent before ⇒ absent now)"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/.install-state")).expect("marker"),
        b"I1\nI2\nI3\nI4\n",
        "the marker returns to the stages that were already there"
    );
}

/// Gap #7(a) — `rollback_install` with EMPTY `executed`: snapshot and current
/// state coincide ⇒ nothing is compensated, no panic and no
/// temporary is created.
///
/// Regression it detects: if `executed` were computed wrongly (e.g. including
/// stages that were ALREADY in `snapshot.completed`, or compensating by
/// default), rollback would touch I4 over a vault that never changed —
/// `compensate_phase4`/`compensate_phase5` would take `bin/uv` or
/// `venv/`— and `tree()` would stop being byte-identical. An orphan temporary
/// would also appear in the map.
#[test]
fn rollback_sin_etapas_ejecutadas_es_un_no_op_byte_identico() {
    let (_dir, vault) = prior_vault("I3\nI4\n");
    let before = tree(&vault);
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        report.compensated.is_empty(),
        "with no executed stages nothing was undone: {report:?}"
    );
    assert_eq!(
        tree(&vault),
        before,
        "with no new stages the tree returns byte by byte, with no temporaries"
    );
    assert!(
        vault.join(".tepochcalli/bin/uv").is_file(),
        "what is already installed (I4) is not compensated in a run that did not touch it"
    );
    assert!(
        vault.join(".tepochcalli/venv/bin/python").is_file(),
        "what is already installed (I4) is not compensated in a run that did not touch it"
    );
}

/// Gap #7(b) — FIRST branch of the reverse order: I1 in `executed` (never
/// exercised before). Pre-existing runtime so as not to fire the runtime deletion;
/// the snapshot is captured WITHOUT I1 completed and afterwards I1 "runs":
/// `opencode.json` with the managed key plus the marker.
///
/// Regression it detects: if `rollback_install` did not restore `opencode.json`
/// from the snapshot, the merge would survive and `tree()` would stop being
/// byte-identical. With no `.bak`: restoration uses the snapshot's bytes
/// (ADR-022).
#[test]
fn rollback_compensa_i1_y_restaura_opencode_json_desde_el_snapshot() {
    let (_dir, vault) = prior_vault("I3\nI4\n");
    // The USER's file, WITHOUT the managed key: I1 is not completed at snapshot time.
    // at the moment of the snapshot.
    let original: &[u8] = b"{\"mcp\":{\"servers\":{\"otro-server\":{}}}}\n";
    write(&vault.join(OPENCODE_JSON), original);
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    let before = tree(&vault);

    // I1 "ran": merge with the key, no `.bak`, plus its marker.
    write(
        &vault.join(OPENCODE_JSON),
        b"{\"mcp\":{\"servers\":{\"otro-server\":{},\"tepochcalli-rag\":{\"type\":\"local\"}}}}\n",
    );
    tepochcalli::mark_phase_done(&vault, tepochcalli::Stage::I1);
    assert!(
        tepochcalli::completed_phases(&vault).contains(&tepochcalli::Stage::I1),
        "the fixture must leave I1 completed"
    );

    rollback_install(&vault, &snapshot);

    assert_eq!(
        std::fs::read(vault.join(OPENCODE_JSON)).expect("opencode.json"),
        original,
        "the snapshot restores opencode.json's previous bytes"
    );
    assert!(
        !vault.join("opencode.json.bak").exists(),
        "there is no .bak to remove"
    );
    assert_eq!(
        tree(&vault),
        before,
        "the rest of the tree stays byte-identical"
    );
}

/// P0-1 (P1-2): a user file created AFTER the snapshot (while the
/// installation ran) survives the rollback. Before, `remove_dir_all(vault)` was done
/// and it took it along.
#[test]
fn rollback_no_borra_el_contenido_del_usuario_creado_tras_el_snapshot() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot"); // did not exist

    ensure_vault_dir(&vault).expect("vault nuevo");
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    // The user saves a note while the installation runs.
    write(&vault.join("nota-usuario.md"), "# mía\n".as_bytes());

    let report = rollback_install(&vault, &snapshot);

    assert_eq!(
        std::fs::read(vault.join("nota-usuario.md")).expect("the note survives"),
        "# mía\n".as_bytes(),
        "a user file created during the install is not deleted"
    );
    assert!(
        !report.preserved.is_empty(),
        "the report must declare the preserved content: {report:?}"
    );
    assert!(
        !report.leftovers.iter().any(|p| p.contains("nota-usuario")),
        "what is preserved is not a residue: {report:?}"
    );
}

/// Verified gap: I1 writes outside the runtime (`.opencode/`,
/// `10-templates/`, `AGENTS.md`, `.gitignore`) BEFORE `.install-intent` exists
/// (written after I1's SUCCESS). If I1 fails half-way, intent-based
/// compensation has nothing to delete: verification must declare
/// those roots as residue, not claim "the vault stayed as it was".
#[test]
fn rollback_declara_resto_cuando_i1_dejo_ficheros_sin_intent() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("empty pre-existing vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    // Half-way I1: merged part of the payload and died before write_intent.
    write(&vault.join(".opencode/agents/x.md"), b"# agente\n");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        !report.is_complete(),
        "residue with no intent cannot be deemed clean: {report:?}"
    );
    assert!(
        report.leftovers.iter().any(|p| p == ".opencode"),
        "the managed root that survived is declared as residue: {report:?}"
    );
}

/// I1 writes `opencode.json` OUTSIDE the runtime; if the run overwrote it with no
/// `.bak` (failure before the backup), rollback must measure the bytes
/// against the snapshot and declare the file as residue.
#[test]
fn rollback_detecta_opencode_json_modificado() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join(OPENCODE_JSON), b"{\"mcp\":{\"servers\":{}}}\n");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");

    // Overwritten after the snapshot without marking I1 nor leaving a .bak.
    write(
        &vault.join(OPENCODE_JSON),
        b"{\"mcp\":{\"servers\":{\"otro\":{}}}}\n",
    );

    let report = rollback_install(&vault, &snapshot);

    assert!(!report.is_complete(), "{report:?}");
    assert!(
        report.leftovers.iter().any(|p| p == OPENCODE_JSON),
        "the altered opencode.json is declared as residue: {report:?}"
    );
}

/// P0-1: the report is honest — if the runtime cannot be deleted, it declares it
/// incomplete instead of claiming the vault stayed as it was.
#[cfg(unix)]
#[test]
fn rollback_incompleto_cuando_el_runtime_no_se_puede_borrar() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    ensure_vault_dir(&vault).expect("vault nuevo");
    let runtime = vault.join(".tepochcalli");
    write(&runtime.join("bin/uv"), b"uv");
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o555))
        .expect("read-only runtime");

    let report = rollback_install(&vault, &snapshot);

    // Restore permissions so `tempfile` can clean its directory.
    let _ = std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755));

    assert!(
        runtime.is_dir(),
        "fixture: the runtime could not be deleted (0o555), so it is still there"
    );
    assert!(
        !report.is_complete(),
        "a runtime that could not be deleted leaves residue: {report:?}"
    );
    assert!(!report.leftovers.is_empty(), "{report:?}");
}

/// Legacy b10 map: an `.install-state` with F1–F8 ids does not abort the
/// re-entry — it is translated to stages (`F3`→I1, `F4`/`F5`→I4, `F6`→I2+I3,
/// `F7`→I5, `F8`→I1+I5; `F1`/`F2` were preamble). With no artifacts corroborating it,
/// the marker alone does not skip stages with a `Missing` probe.
#[test]
fn el_install_state_legacy_se_mapea_a_etapas_sin_abortar() {
    use tepochcalli::{completed_phases, is_phase_done, Stage};

    // Only marker, no artifacts: the map translates, the probe rules.
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join(".tepochcalli/.install-state"), b"F6\n");
    let done = completed_phases(&vault);
    assert!(done.contains(&Stage::I2), "F6 mapea a I2: {done:?}");
    assert!(done.contains(&Stage::I3), "F6 mapea a I3: {done:?}");
    assert!(
        !is_phase_done(&vault, Stage::I2),
        "with no snapshot there is no I2 skip even if the marker says so"
    );

    // Full legacy file + artifacts: everything resolved, no abort.
    let dir = tmp();
    let vault = dir.path().join("vault");
    // Artifacts corroborating the map: intent (I1), config (I3), venv (I4).
    write(&vault.join(".tepochcalli/.install-intent"), b"done\n");
    write(
        &vault.join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    );
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"F1\nF2\nF3\nF4\nF5\nF6\nF7\nF8\n",
    );

    let done = completed_phases(&vault);
    for stage in [Stage::I1, Stage::I2, Stage::I3, Stage::I4, Stage::I5] {
        assert!(
            done.contains(&stage),
            "{stage:?} must come from the legacy map: {done:?}"
        );
        assert!(is_phase_done(&vault, stage));
    }
}
/// P0 (data loss): a `tepochcalli.toml` that EXISTS and cannot be read
/// (`EISDIR`, no permissions nor root) aborts the snapshot with a typed error. With no
/// snapshot no compensation is possible — and therefore the unreadable file
/// is never deleted "because it did not exist".
#[cfg(unix)]
#[test]
fn capture_aborta_con_un_config_ilegible_y_no_lo_borra() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let config = vault.join(".tepochcalli/tepochcalli.toml");
    std::fs::create_dir_all(&config).expect("config ilegible (EISDIR)");
    std::fs::write(config.join("api-key"), b"secreto").expect("fixture mark");

    let got = InstallSnapshot::capture(&vault);

    assert_eq!(
        got.err(),
        Some(tepochcalli::WizardError::PermissionDenied),
        "an unreadable file is a typed error, not 'absent'"
    );
    assert!(
        config.join("api-key").is_file(),
        "the aborted snapshot does not delete the unreadable config"
    );
}
