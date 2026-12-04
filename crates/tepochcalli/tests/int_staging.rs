//! ADR-022 atomic staging: install/update publish by `rename`; remove renames
//! the managed entries into the staging dir and deletes it. No journal, no
//! `.bak`, no named backup.

mod common;

use std::path::{Path, PathBuf};

use common::helpers::write_rel;
use common::{CancellingUi, FakePayload, TapUi};
use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::staging::{self, PublishMode};
use tepochcalli::application::{run_phase3, run_uninstall, run_update, UPDATE_SCOPES};
use tepochcalli::domain::WizardError;
use tepochcalli::STAGING_DIR;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the staging fixtures")
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).expect("fixture read")
}

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read fixture tree")
            .map(|entry| entry.expect("dir entry").path())
            .collect();
        names.sort();
        for path in names {
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("rel path")
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn no_staging_or_bak(vault: &Path) {
    let names: Vec<String> = std::fs::read_dir(vault)
        .expect("vault readable")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|name| name.starts_with(STAGING_DIR)),
        "staging residue: {names:?}"
    );
    assert!(
        !names.iter().any(|name| name.contains(".bak")),
        "a `.bak` must never be created: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with(".tepochcalli-backup-")),
        "no named backup: {names:?}"
    );
}

fn update_payload() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), "AGENTS.md", "# AGENTS new\n");
    write_rel(dir.path(), ".opencode/agents/itzamna.md", "new agent\n");
    write_rel(dir.path(), ".gitignore", "*.bak\n");
    write_rel(dir.path(), "opencode.json", "{\"nuevo\":true}\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    // These must be excluded by UPDATE_EXCLUDES.
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "payload-venv\n");
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "provider = \"none\"\n",
    );
    write_rel(dir.path(), "00-resources/no-viaja.md", "nope\n");
    dir
}

fn update_vault() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), "AGENTS.md", "# AGENTS old\n");
    write_rel(dir.path(), ".opencode/agents/itzamna.md", "old agent\n");
    write_rel(dir.path(), ".opencode/skills/vieja/SKILL.md", "mine\n");
    write_rel(dir.path(), ".gitignore", "/venv\n");
    write_rel(dir.path(), "opencode.json", "{\"viejo\":true}\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(
        dir.path(),
        ".tepochcalli/venv/bin/python",
        "runtime-python\n",
    );
    write_rel(dir.path(), ".tepochcalli/db/chunks.lance", "index\n");
    write_rel(
        dir.path(),
        ".tepochcalli/tepochcalli.toml",
        "provider = \"local\"\n",
    );
    write_rel(dir.path(), "00-resources/nota.md", "# mine\n");
    write_rel(dir.path(), "10-templates/mia.md", "# my template\n");
    write_rel(dir.path(), ".obsidian/app.json", "{\"theme\": \"dark\"}\n");
    dir
}

#[test]
fn install_stages_then_publishes_without_replacing_user_files() {
    let payload = tmp();
    write_rel(payload.path(), "a.md", "# payload\n");
    write_rel(payload.path(), "00-resources/user.md", "# would replace\n");
    write_rel(payload.path(), ".obsidian/app.json", "{}\n");
    let vault = tmp();
    write_rel(vault.path(), "00-resources/user.md", "# mine\n");

    let report = run_phase3(&LocalPayload::new(payload.path()), vault.path()).expect("F3");

    assert_eq!(read(vault.path(), "00-resources/user.md"), "# mine\n");
    assert_eq!(read(vault.path(), "a.md"), "# payload\n");
    assert!(report.written.contains(&vault.path().join("a.md")));
    assert!(!vault.path().join(".obsidian").exists());
    no_staging_or_bak(vault.path());
}

#[test]
fn install_failure_leaves_no_staging_and_no_payload() {
    let vault = tmp();
    write_rel(vault.path(), "nota.md", "# mine\n");
    let before = snapshot(vault.path());

    let err = run_phase3(
        &LocalPayload::new(Path::new("/definitely/missing-payload")),
        vault.path(),
    )
    .expect_err("a missing payload source is a typed failure");

    assert!(matches!(err, WizardError::PayloadCorrupt), "got: {err:?}");
    assert_eq!(snapshot(vault.path()), before, "nothing was published");
    no_staging_or_bak(vault.path());
}

#[test]
fn update_publishes_by_rename_and_keeps_runtime_and_user_files() {
    let vault = update_vault();
    let payload = update_payload();
    let ui = TapUi::new(vec![], vec![]);

    let report = run_update(&FakePayload::new(payload.path()), &ui, vault.path())
        .expect("update must succeed");

    assert!(report.written > 0);
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS new\n");
    assert_eq!(read(vault.path(), ".gitignore"), "*.bak\n");
    assert_eq!(
        read(vault.path(), ".opencode/agents/itzamna.md"),
        "new agent\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/pyproject.toml"),
        "version = \"0.1.0\"\n"
    );
    // Runtime artifacts are excluded: the live bytes survive.
    assert_eq!(
        read(vault.path(), ".tepochcalli/venv/bin/python"),
        "runtime-python\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/tepochcalli.toml"),
        "provider = \"local\"\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/db/chunks.lance"),
        "index\n"
    );
    // Out-of-scope content is never visited.
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mine\n");
    assert_eq!(read(vault.path(), "10-templates/mia.md"), "# my template\n");
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    assert_eq!(
        read(vault.path(), ".opencode/skills/vieja/SKILL.md"),
        "mine\n"
    );
    no_staging_or_bak(vault.path());
}

#[test]
fn second_update_is_a_noop() {
    let vault = update_vault();
    let payload = update_payload();
    let ui = TapUi::new(vec![], vec![]);
    run_update(&FakePayload::new(payload.path()), &ui, vault.path()).expect("first update");
    let before = snapshot(vault.path());

    let report =
        run_update(&FakePayload::new(payload.path()), &ui, vault.path()).expect("second update");

    assert_eq!(report.written, 0, "identical bytes are not rewritten");
    assert_eq!(snapshot(vault.path()), before);
}

#[test]
fn update_cancelled_before_publish_leaves_the_vault_intact() {
    let vault = update_vault();
    let payload = update_payload();
    let before = snapshot(vault.path());

    let err = run_update(
        &FakePayload::new(payload.path()),
        &CancellingUi::default(),
        vault.path(),
    )
    .expect_err("a cancelled update aborts typed");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(snapshot(vault.path()), before, "no file was published");
    no_staging_or_bak(vault.path());
}

#[test]
fn remove_renames_and_deletes_without_a_named_backup() {
    let vault = update_vault();

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("remove must succeed");

    assert!(report.removed);
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(!vault.path().join(scope).exists(), "{scope} was removed");
    }
    // User content survives by construction.
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS old\n");
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mine\n");
    assert_eq!(read(vault.path(), "10-templates/mia.md"), "# my template\n");
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    no_staging_or_bak(vault.path());
}

#[test]
fn remove_cancelled_before_moving_keeps_every_scope() {
    let vault = update_vault();

    let err = run_uninstall(&CancellingUi::default(), vault.path())
        .expect_err("a cancelled remove aborts typed");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(vault.path().join(scope).exists(), "{scope} survives");
    }
    no_staging_or_bak(vault.path());
}

#[test]
fn stale_staging_is_discarded_at_the_start_of_an_operation() {
    let vault = tmp();
    write_rel(vault.path(), "nota.md", "# mine\n");
    write_rel(vault.path(), &format!("{STAGING_DIR}/old.md"), "# stale\n");

    let staging = staging::open(vault.path()).expect("staging");

    assert!(!vault.path().join(STAGING_DIR).join("old.md").exists());
    assert!(staging.starts_with(vault.path()));
}

#[test]
fn publish_failure_is_typed_and_never_falls_back_to_a_copy() {
    let vault = tmp();
    write_rel(vault.path(), "AGENTS.md/trap.md", "trap\n");
    let staging = staging::open(vault.path()).expect("staging");
    write_rel(&staging, "AGENTS.md", "new\n");

    let err = staging::publish(&staging, vault.path(), PublishMode::Replace, None)
        .expect_err("renaming a file over a non-empty dir fails");

    assert!(
        matches!(err, WizardError::DiskFull | WizardError::PermissionDenied),
        "typed filesystem failure, got: {err:?}"
    );
    assert!(
        vault.path().join("AGENTS.md/trap.md").is_file(),
        "the destination dir is untouched (no copy fallback)"
    );
    staging::close(&staging).expect("close staging");
    no_staging_or_bak(vault.path());
}

#[test]
fn update_scopes_pin_the_five_managed_paths() {
    assert_eq!(
        UPDATE_SCOPES,
        [
            ".opencode",
            ".tepochcalli",
            ".gitignore",
            "opencode.json",
            "AGENTS.md"
        ]
    );
}

#[test]
fn stage_tree_ignores_out_of_scope_and_excluded_entries() {
    let payload = update_payload();
    let staging = tmp();

    tepochcalli::adapters::payload::stage_tree(
        payload.path(),
        staging.path(),
        &UPDATE_SCOPES,
        &tepochcalli::UPDATE_EXCLUDES,
        None,
    )
    .expect("stage");

    assert!(staging.path().join("AGENTS.md").is_file());
    assert!(!staging.path().join("00-resources/no-viaja.md").exists());
    assert!(!staging.path().join(".tepochcalli/venv").exists());
    assert!(!staging
        .path()
        .join(".tepochcalli/tepochcalli.toml")
        .exists());
}
