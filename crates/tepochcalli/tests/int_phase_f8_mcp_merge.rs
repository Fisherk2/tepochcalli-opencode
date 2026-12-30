//! I1 `mcp.servers` merge + portable command + I5 structural verification.
//!
//! Real `tempfile` vaults (D26: no FS port); no process at all: I5 verifies
//! the installation in Rust instead of spawning a `rag_status` probe (which
//! imported lancedb from fuseblk and blew the 120 s timeout on a healthy
//! install). The fixtures lay the same artifacts I4/I3/I5 leave behind: the
//! venv interpreter, `tepochcalli_mcp` under its `site-packages` and the
//! runtime `tepochcalli.toml`.

mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use tepochcalli::application::phase8::{
    mcp_python_command, mcp_python_command_for, merge_mcp_config, propagate_payload_permissions,
    verify_installation, Phase8Report, MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON, PERMISSIONS_KEY,
    STALE_MARKITDOWN,
};
use tepochcalli::domain::error::take_phase_detail;
use tepochcalli::domain::WizardError;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for T13 fixtures")
}

/// Minimal user `opencode.json`: two unrelated servers, no managed keys.
fn user_config() -> String {
    "{\"mcp\":{\"servers\":{\
     \"excel\":{\"type\":\"local\",\"command\":[\"uvx\",\"excel-mcp-server\",\"stdio\"],\"disabled\":true},\
     \"jupyter\":{\"type\":\"local\",\"command\":[\"uvx\",\"mcp-jupyter-notebook\"],\"disabled\":true}}}\
     ,\"model\":\"opencode/big-pickle\"}\n"
        .to_string()
}

fn write_config(vault: &Path, body: &str) -> PathBuf {
    let target = vault.join(OPENCODE_JSON);
    std::fs::write(&target, body).expect("fixture opencode.json");
    target
}

/// FakeUi for the I11a consent gate: scripted `select` answers (1 = confirm,
/// 0 = decline) plus a count of the warning panels shown.
struct ConsentUi {
    select_answers: RefCell<VecDeque<usize>>,
    panels: RefCell<Vec<(String, String)>>,
}

/// Errors that should never happen in these scripts surface as UserAborted
/// (the adapters' prompt-failure invariant).
impl ConsentUi {
    fn confirming() -> Self {
        Self::new([1])
    }

    fn declining() -> Self {
        Self::new([0])
    }

    fn new(answers: impl IntoIterator<Item = usize>) -> Self {
        Self {
            select_answers: RefCell::new(answers.into_iter().collect()),
            panels: RefCell::new(Vec::new()),
        }
    }

    fn panels(&self) -> Vec<(String, String)> {
        self.panels.borrow().clone()
    }
}

impl tepochcalli::ports::Ui for ConsentUi {
    fn select(
        &self,
        _prompt: &str,
        _options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        self.select_answers
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        self.panels
            .borrow_mut()
            .push((title.to_string(), body.to_string()));
    }

    fn menu(
        &self,
        _view: &tepochcalli::ports::MenuView<'_>,
    ) -> Result<tepochcalli::domain::MenuAction, WizardError> {
        Err(WizardError::UserAborted)
    }
}

/// Vault venv interpreter fixture (I4 artifact).
fn venv_python(vault: &Path) -> PathBuf {
    let python = vault.join(mcp_python_command());
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture dir");
    std::fs::write(&python, b"fake-python").expect("venv python fixture");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
            .expect("fake python executable");
    }
    python
}

/// `tepochcalli_mcp` under the venv's `site-packages` (I4 artifact).
fn site_packages(vault: &Path) -> PathBuf {
    let package = vault
        .join(".tepochcalli/venv")
        .join("lib")
        .join("python3.13")
        .join("site-packages")
        .join("tepochcalli_mcp");
    std::fs::create_dir_all(&package).expect("site-packages fixture");
    package
}

/// `tepochcalli.toml` (I3 artifact): `provider` is the anchor I5 re-checks.
fn runtime_config(vault: &Path, body: &str) -> PathBuf {
    let target = vault.join(".tepochcalli/tepochcalli.toml");
    std::fs::create_dir_all(target.parent().expect("runtime dir")).expect("runtime dir fixture");
    std::fs::write(&target, body).expect("runtime config fixture");
    target
}

/// Everything I4/I3 leave behind, so I5 verification passes.
fn installed_vault() -> tempfile::TempDir {
    let vault = tmp();
    venv_python(vault.path());
    site_packages(vault.path());
    runtime_config(vault.path(), "[embedding]\nprovider = \"none\"\n");
    vault
}

fn occurrences(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// The managed entry exactly as I1 writes it, with a caller-supplied
/// `environment` (so a test can pre-seed user keys).
fn managed_entry(environment: serde_json::Value) -> String {
    serde_json::json!({"mcp": {"servers": {MANAGED_RAG: {
        "type": "local",
        "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
        "cwd": ".",
        "protocol": "legacy",
        "environment": environment,
        "timeout": {"startup": 180000, "catalog": 180000, "execution": 3600000},
        "disabled": false
    }}}})
    .to_string()
}

#[test]
fn i1_merges_and_never_writes_a_bak() {
    let vault = installed_vault();
    write_config(vault.path(), &user_config());

    let report: Phase8Report =
        merge_mcp_config(vault.path(), None).expect("I1 must succeed on a user config");
    assert!(report.changed, "new entry ⇒ changed");
    assert!(
        !vault.path().join("opencode.json.bak").exists(),
        "ADR-022: no .bak, the bytes live in memory during the phase"
    );
}

#[test]
fn i1_preserves_unrelated_servers_and_manages_only_rag() {
    let vault = installed_vault();
    let original = user_config();
    write_config(vault.path(), &original);

    merge_mcp_config(vault.path(), None).expect("I1 must succeed");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged config");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged must parse");
    // Unrelated servers survive with values and (disabled) flags intact.
    assert_eq!(doc["mcp"]["servers"]["excel"]["disabled"], true);
    assert_eq!(
        doc["mcp"]["servers"]["excel"]["command"][0],
        serde_json::Value::String("uvx".to_string())
    );
    assert_eq!(doc["mcp"]["servers"]["jupyter"]["disabled"], true);
    assert_eq!(doc["model"], "opencode/big-pickle");
    // Only the managed entry was added: the rest is structurally identical.
    let mut current: serde_json::Value = serde_json::from_str(&merged).expect("re-parse");
    let mut before: serde_json::Value = serde_json::from_str(&original).expect("fixture parses");
    for key in [MANAGED_RAG, STALE_MARKITDOWN] {
        current["mcp"]["servers"]
            .as_object_mut()
            .expect("servers")
            .remove(key);
        before["mcp"]["servers"]
            .as_object_mut()
            .expect("servers")
            .remove(key);
    }
    assert_eq!(current, before, "conservative merge: the rest is untouched");
    // The managed entry has the exact payload shape (D17: `python -m`, never a console script).
    let entry = &doc["mcp"]["servers"][MANAGED_RAG];
    assert_eq!(entry["type"], "local");
    assert_eq!(entry["command"][1], "-P");
    assert_eq!(entry["command"][2], "-m");
    assert_eq!(entry["command"][3], "tepochcalli_mcp");
    assert_eq!(entry["cwd"], ".");
    assert_eq!(
        entry["protocol"], "legacy",
        "beta.13: skip OpenCode's auto server/discover probe (initialize first)"
    );
    assert_eq!(entry["environment"]["TEPOCHCALLI_ROOT"], ".");
    assert_eq!(
        entry["environment"][MODEL_DIR_ENV], ".tepochcalli/models",
        "I1 defines MODEL_DIR before I2"
    );
    assert_eq!(entry["disabled"], false);
}

#[test]
fn i1_rewrites_only_when_different_second_run_is_noop() {
    let vault = installed_vault();
    // Stale form: console-script command instead of `python -m` (D17).
    write_config(
        vault.path(),
        "{\"mcp\":{\"servers\":{\
         \"tepochcalli-rag\":{\"type\":\"local\",\
         \"command\":[\".tepochcalli/venv/bin/tepochcalli-mcp\"],\
         \"cwd\":\".\",\"environment\":{\"TEPOCHCALLI_ROOT\":\".\"},\"disabled\":false}}}}",
    );

    let first = merge_mcp_config(vault.path(), None).expect("first I1 must succeed");
    assert!(first.changed, "stale entry must be rewritten");
    let after_first =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("merged config exists");

    let second = merge_mcp_config(vault.path(), None).expect("second I1 must succeed");
    assert!(!second.changed, "identical entry ⇒ no rewrite");
    let after_second =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config still exists");
    assert_eq!(
        after_first, after_second,
        "no-op rerun ⇒ byte-identical file"
    );
    assert_eq!(
        occurrences(&String::from_utf8_lossy(&after_second), MANAGED_RAG),
        1,
        "zero duplicate entries"
    );
}

#[test]
fn i1_keeps_user_environment_keys_and_defines_model_dir() {
    // User-added env vars (INDEXER_DIR, TEPOCHCALLI_TOP_K…) are data, not
    // drift: re-running the installer must not delete them. MODEL_DIR is
    // imposed (ADR-023 §4.3) even when the user never set it.
    let vault = installed_vault();
    let original = managed_entry(serde_json::json!({
        "TEPOCHCALLI_ROOT": ".",
        "MODEL_DIR": ".tepochcalli/models",
        "INDEXER_DIR": "00-resources,03-Citations",
        "TEPOCHCALLI_TOP_K": "9"
    }));
    write_config(vault.path(), &original);

    let report = merge_mcp_config(vault.path(), None).expect("I1 must succeed");
    assert!(!report.changed, "a satisfied entry is not a change");
    let merged =
        std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("config still exists");
    assert_eq!(merged, original, "changed == false ⇒ file not rewritten");

    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    let env = doc["mcp"]["servers"][MANAGED_RAG]["environment"]
        .as_object()
        .expect("environment object");
    assert_eq!(env.len(), 4, "same four keys survive, got: {env:?}");
    assert_eq!(env["TEPOCHCALLI_ROOT"], ".");
    assert_eq!(env[MODEL_DIR_ENV], ".tepochcalli/models");
    assert_eq!(env["INDEXER_DIR"], "00-resources,03-Citations");
    assert_eq!(env["TEPOCHCALLI_TOP_K"], "9");
}

#[test]
fn i1_environment_preservation_is_idempotent() {
    let vault = installed_vault();
    let original = managed_entry(serde_json::json!({
        "INDEXER_DIR": "00-resources,03-Citations",
        "MODEL_DIR": ".tepochcalli/models",
        "TEPOCHCALLI_ROOT": "."
    }));
    write_config(vault.path(), &original);

    let first = merge_mcp_config(vault.path(), None).expect("first pass must succeed");
    assert!(!first.changed, "already-canonical entry ⇒ no rewrite");
    let second = merge_mcp_config(vault.path(), None).expect("second pass must succeed");
    assert!(!second.changed, "strict idempotency across reruns");
    assert_eq!(
        std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original,
        "neither pass rewrote the file"
    );
}

#[test]
fn i1_non_object_environment_fails_and_writes_nothing() {
    // Never guess: a malformed `environment` is a typed failure, and
    // compensation leaves the user file byte-identical.
    let vault = installed_vault();
    let original = managed_entry(serde_json::json!([]));
    write_config(vault.path(), &original);
    let _ = take_phase_detail();

    assert_eq!(
        merge_mcp_config(vault.path(), None).expect_err("non-object environment must fail"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "nothing written, byte-identical"
    );
}

#[test]
fn i1_entry_without_environment_gains_roots_and_model_dir() {
    let vault = installed_vault();
    let original = serde_json::json!({"mcp": {"servers": {MANAGED_RAG: {
        "type": "local",
        "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
        "cwd": ".",
        "disabled": false
    }}}})
    .to_string();
    write_config(vault.path(), &original);

    let report = merge_mcp_config(vault.path(), None).expect("I1 must succeed");
    assert!(report.changed, "adding the environment is a change");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged config");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"],
        serde_json::json!({ "TEPOCHCALLI_ROOT": ".", "MODEL_DIR": ".tepochcalli/models" }),
        "only the imposed keys"
    );
}

/// beta.17 + D-8: the managed entry imposes the full `timeout` triple —
/// `startup`/`catalog` = 180000 (both 30 s host defaults raised so the first
/// spawn survives) and `execution` = 3600000 — when created and when merging
/// over a different previous one (wrong values are corrected, not preserved);
/// other servers' `timeout` is not touched.
#[test]
fn i1_imposes_execution_timeout_on_the_managed_entry_only() {
    // New vault (no opencode.json): the entry is born with the timeout.
    let fresh = installed_vault();
    let created = merge_mcp_config(fresh.path(), None).expect("I1 creates the entry");
    assert!(created.changed, "entrada nueva ⇒ changed");
    let doc: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fresh.path().join(OPENCODE_JSON)).expect("merge"),
    )
    .expect("merged parses");
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["timeout"]["execution"], 3600000,
        "1 h execution timeout when creating"
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["timeout"]["startup"], 180000,
        "D-8: startup imposed when creating (host default is 30 s)"
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["timeout"]["catalog"], 180000,
        "D-8: catalog imposed when creating (host default is 30 s)"
    );

    // Vault with a different previous timeout in the managed one and another server with
    // its own: 3600000 is imposed only in the managed one.
    let vault = installed_vault();
    write_config(
        vault.path(),
        &serde_json::json!({"mcp": {"servers": {
            MANAGED_RAG: {
                "type": "local",
                "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
                "cwd": ".",
                "protocol": "legacy",
                "environment": {"TEPOCHCALLI_ROOT": ".", "MODEL_DIR": ".tepochcalli/models"},
                "timeout": {"execution": 5000, "startup": 12345},
                "disabled": false
            },
            "excel": {
                "type": "local",
                "command": ["uvx", "excel-mcp-server"],
                "timeout": {"execution": 777},
                "disabled": true
            }
        }}})
        .to_string(),
    );
    let report = merge_mcp_config(vault.path(), None).expect("I1 fusiona");
    assert!(
        report.changed,
        "different timeout ⇒ the managed entry is rewritten"
    );
    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    let timeout = &doc["mcp"]["servers"][MANAGED_RAG]["timeout"];
    assert_eq!(timeout["execution"], 3600000, "execution impuesto");
    assert_eq!(
        timeout["startup"], 180000,
        "D-8: a wrong startup is corrected (imposed), not preserved"
    );
    assert_eq!(timeout["catalog"], 180000, "D-8: catalog imposed alongside");
    assert_eq!(
        doc["mcp"]["servers"]["excel"]["timeout"]["execution"], 777,
        "the foreign server's timeout is not touched"
    );
    let second = merge_mcp_config(vault.path(), None).expect("segunda pasada");
    assert!(!second.changed, "already imposed ⇒ idempotent no-op");
}

/// D-8: a pre-existing entry carrying only `timeout.execution` (the beta.17
/// shape every installed vault has) gains `startup`/`catalog` on merge,
/// without touching any other key of the entry.
#[test]
fn i1_adds_startup_and_catalog_to_an_execution_only_entry() {
    let vault = installed_vault();
    write_config(
        vault.path(),
        &serde_json::json!({"mcp": {"servers": {MANAGED_RAG: {
            "type": "local",
            "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
            "cwd": ".",
            "protocol": "legacy",
            "environment": {"TEPOCHCALLI_ROOT": ".", "MODEL_DIR": ".tepochcalli/models"},
            "timeout": {"execution": 3600000},
            "disabled": false
        }}}})
        .to_string(),
    );

    let report = merge_mcp_config(vault.path(), None).expect("I1 must succeed");
    assert!(report.changed, "adding startup/catalog is a change");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    let entry = &doc["mcp"]["servers"][MANAGED_RAG];
    assert_eq!(entry["timeout"]["startup"], 180000, "startup added");
    assert_eq!(entry["timeout"]["catalog"], 180000, "catalog added");
    assert_eq!(entry["timeout"]["execution"], 3600000, "execution intact");
    assert_eq!(entry["protocol"], "legacy", "no other key is touched");
    assert_eq!(entry["disabled"], false);
    let second = merge_mcp_config(vault.path(), None).expect("second pass");
    assert!(!second.changed, "already imposed ⇒ idempotent no-op");
}

/// Plan S4a sync pin: the hand-written payload entry (the wheel source) and
/// the wizard's imposed triple cannot drift apart (same pattern as
/// `int_version_consistency` reading the payload pyproject).
#[test]
fn payload_managed_entry_carries_the_imposed_timeout_triple() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../obsidian-workspace/opencode.json");
    let body = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("payload opencode.json readable: {err}"));
    let doc: serde_json::Value = serde_json::from_str(&body).expect("payload parses");
    let timeout = &doc["mcp"]["servers"][MANAGED_RAG]["timeout"];
    assert_eq!(timeout["startup"], 180000, "D-8 startup in the payload");
    assert_eq!(timeout["catalog"], 180000, "D-8 catalog in the payload");
    assert_eq!(
        timeout["execution"], 3600000,
        "execution intact in the payload"
    );
}

#[test]
fn i1_removes_stale_markitdown_and_never_registers_it() {
    let vault = installed_vault();
    write_config(
        vault.path(),
        "{\"mcp\":{\"servers\":{\
         \"excel\":{\"type\":\"local\",\"command\":[\"uvx\",\"x\"],\"disabled\":true},\
         \"markitdown\":{\"type\":\"local\",\"command\":[\"uvx\",\"markitdown-mcp\"],\"disabled\":false}}}}",
    );

    let report = merge_mcp_config(vault.path(), None).expect("I1 must succeed");
    assert!(
        report.changed,
        "removing the stale entry counts as a change"
    );

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged config");
    assert_eq!(
        occurrences(&merged, STALE_MARKITDOWN),
        0,
        "markitdown is gone (D19)"
    );
    assert_eq!(occurrences(&merged, MANAGED_RAG), 1);
    assert!(
        merged.contains("\"excel\""),
        "unrelated servers survive the removal"
    );
}

#[test]
fn f8_venv_command_is_portable_by_os() {
    // D20: POSIX vs Windows venv layout; `cfg!(windows)` picks at compile time.
    assert_eq!(
        mcp_python_command_for(false),
        ".tepochcalli/venv/bin/python"
    );
    assert_eq!(
        mcp_python_command_for(true),
        ".tepochcalli/venv/Scripts/python.exe"
    );
}

#[test]
fn i1_write_is_atomic_and_legible() {
    let vault = installed_vault();
    write_config(vault.path(), &user_config());

    merge_mcp_config(vault.path(), None).expect("I1 must succeed");

    assert!(
        !vault.path().join("opencode.json.tmp").exists(),
        "no temp file may leak from the atomic rename"
    );
    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged config");
    assert!(
        merged.starts_with("{\n  \"mcp\""),
        "legible 2-space form like the payload, got:\n{merged}"
    );
    assert!(merged.ends_with("}\n"), "POSIX trailing newline");
}

#[test]
fn i1_merges_and_i5_verifies_in_milliseconds_without_python() {
    let vault = installed_vault();
    write_config(vault.path(), &user_config());

    let started = std::time::Instant::now();
    let report = merge_mcp_config(vault.path(), None).expect("I1 must succeed");
    verify_installation(vault.path()).expect("I5 must verify");
    let elapsed = started.elapsed();

    assert!(report.changed);
    eprintln!("I5 verification (no process): {elapsed:?}");
    assert!(
        elapsed < std::time::Duration::from_secs(1),
        "verification is in Rust, without importing the venv: {elapsed:?}"
    );
    // The venv interpreter is only *checked*, never executed: a fixture that
    // fails if run would have broken the phase.
    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    assert_eq!(occurrences(&merged, MANAGED_RAG), 1);
}

/// Each missing artifact is a typed failure whose reason reaches the panel's
/// `detail:` line. The merge already wrote; the check only reads.
#[test]
fn i5_missing_artifacts_fail_typed_with_a_legible_reason() {
    struct Case {
        name: &'static str,
        break_vault: fn(&Path),
        expected: &'static str,
    }
    let cases = [
        Case {
            name: "no interpreter",
            break_vault: |vault| {
                std::fs::remove_file(vault.join(mcp_python_command())).expect("remove python");
            },
            expected: "python: missing",
        },
        Case {
            name: "no package",
            break_vault: |vault| {
                std::fs::remove_dir_all(site_packages(vault).parent().expect("site-packages"))
                    .expect("remove site-packages");
            },
            expected: "tepochcalli_mcp not found under site-packages",
        },
        Case {
            name: "no runtime config",
            break_vault: |vault| {
                std::fs::remove_file(vault.join(".tepochcalli/tepochcalli.toml"))
                    .expect("remove config");
            },
            expected: "tepochcalli.toml",
        },
    ];
    for case in cases {
        let vault = installed_vault();
        let original = user_config();
        write_config(vault.path(), &original);
        merge_mcp_config(vault.path(), None).expect("I1 merges before the check");
        (case.break_vault)(vault.path());
        let _ = take_phase_detail();

        let err = verify_installation(vault.path()).expect_err(case.name);
        assert_eq!(err, WizardError::PhaseFailed, "case: {}", case.name);
        let detail = take_phase_detail().expect("the reason reaches the panel");
        assert!(
            detail.tail.contains(case.expected),
            "case {}: got {:?}",
            case.name,
            detail.tail
        );
        assert_eq!(
            detail.status, "I5 verification failed",
            "case {}: {:?}",
            case.name, detail.status
        );
    }
}

#[test]
fn i1_missing_opencode_json_is_created_and_i5_verifies_afterwards() {
    // I1 lays the base (the payload may or may not ship one); a failed I5
    // check leaves the merged file in place — the install-level rollback
    // (snapshot bytes) owns the restore, not the check.
    let vault = installed_vault();
    assert!(!vault.path().join(OPENCODE_JSON).exists());

    let report = merge_mcp_config(vault.path(), None).expect("missing file must be created");
    assert!(report.changed);
    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("created");
    assert_eq!(occurrences(&merged, MANAGED_RAG), 1);
    assert!(
        !vault.path().join("opencode.json.bak").exists(),
        "nothing pre-existed ⇒ no backup needed"
    );
    verify_installation(vault.path()).expect("I5 verifies the merged file");

    // A broken installation fails the check but keeps the merged file: the
    // restore belongs to the install rollback (snapshot bytes).
    let fresh = installed_vault();
    merge_mcp_config(fresh.path(), None).expect("I1 merges");
    std::fs::remove_dir_all(fresh.path().join(".tepochcalli/venv"))
        .expect("break the installation");
    assert!(verify_installation(fresh.path()).is_err());
    assert!(
        fresh.path().join(OPENCODE_JSON).exists(),
        "the check never deletes user files"
    );
}

/// I11a consent fixtures: a user key whose value looks like a plaintext
/// secret inside the managed entry.
fn secret_config() -> String {
    managed_entry(serde_json::json!({
        "TEPOCHCALLI_EMBED_API_KEY": "sk-proj-this-would-be-a-real-literal-secret"
    }))
}

#[test]
fn i1_secret_environment_decline_fails_clean_and_writes_nothing() {
    let vault = installed_vault();
    let original = secret_config();
    write_config(vault.path(), &original);
    let ui = ConsentUi::declining();

    assert_eq!(
        merge_mcp_config(vault.path(), Some(&ui))
            .expect_err("a declined consent is a typed failure"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "decline ⇒ nothing persisted, byte-identical"
    );
    assert!(
        !vault.path().join("opencode.json.bak").exists(),
        "a failed run leaves no .bak"
    );
    let panels = ui.panels();
    assert!(
        !panels.is_empty(),
        "the risk is explained before the question"
    );
    for (_, body) in panels {
        assert!(
            !body.contains("sk-proj"),
            "values never travel to the panel, only key names: {body}"
        );
        assert!(
            body.contains("TEPOCHCALLI_EMBED_API_KEY"),
            "the panel names the affected keys"
        );
    }
}

#[test]
fn i1_secret_environment_confirm_persists_and_rerun_is_noop() {
    let vault = installed_vault();
    write_config(vault.path(), &secret_config());
    // Two passes: both confirm (every pass that would WRITE asks again).
    let ui = ConsentUi::confirming();

    let first = merge_mcp_config(vault.path(), Some(&ui)).expect("consent ⇒ I1 succeeds");
    assert!(first.changed, "the confirmed merge is written");
    let after_first =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("merged config exists");
    let doc: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&after_first)).expect("merged parses");
    // The secret stays (D32: user keys are data) and gains the imposed keys.
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"]["TEPOCHCALLI_EMBED_API_KEY"],
        "sk-proj-this-would-be-a-real-literal-secret"
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"]["TEPOCHCALLI_ROOT"],
        "."
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["environment"][MODEL_DIR_ENV],
        ".tepochcalli/models"
    );

    // Identical rerun: nothing to persist ⇒ no gate, byte-identical file.
    let second = merge_mcp_config(vault.path(), Some(&ui)).expect("second I1");
    assert!(!second.changed, "idempotent rerun never re-asks");
    let after_second =
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config still exists");
    assert_eq!(after_first, after_second, "no-op rerun ⇒ byte-identical");
}

/// S5b payload `permissions` fixture (small stand-in for the shipped array).
fn payload_permissions() -> serde_json::Value {
    serde_json::json!([
        {"action": "shell", "resource": "export PATH=*", "effect": "deny"},
        {"action": "subagent", "resource": "*", "effect": "ask"},
    ])
}

/// S5b (ADR-024 Amendment 2026-12-29): the Update-only propagation replaces
/// the vault's stale `permissions` wholesale (payload wins, array semantics:
/// no per-rule merge), leaves every other key/server value untouched, and
/// is idempotent (second run: unchanged, byte-identical file).
#[test]
fn update_permissions_payload_wins_user_keys_survive_and_rerun_is_noop() {
    let vault = installed_vault();
    let custom_server = serde_json::json!({
        "type": "local", "command": ["uvx", "excel-mcp-server"], "disabled": true
    });
    write_config(
        vault.path(),
        &serde_json::json!({
            "model": "opencode/big-pickle",
            "custom": {"nested": [1, 2, 3]},
            PERMISSIONS_KEY: [
                {"action": "shell", "resource": "STALE-MARKER-*", "effect": "deny"}
            ],
            "mcp": {"servers": {"excel": custom_server}},
        })
        .to_string(),
    );

    let report = propagate_payload_permissions(vault.path(), &payload_permissions())
        .expect("Update permissions propagation must succeed");
    assert!(report.changed, "stale permissions ⇒ changed");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    assert!(
        !merged.contains("STALE-MARKER"),
        "the stale vault policy is gone: {merged}"
    );
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    assert_eq!(
        doc[PERMISSIONS_KEY],
        payload_permissions(),
        "payload wins wholesale (no per-rule merge)"
    );
    assert_eq!(doc["model"], "opencode/big-pickle", "user key untouched");
    assert_eq!(
        doc["custom"],
        serde_json::json!({"nested": [1, 2, 3]}),
        "user key untouched"
    );
    assert_eq!(
        doc["mcp"]["servers"]["excel"], custom_server,
        "custom server untouched"
    );

    // Idempotency: a second run changes nothing and rewrites nothing.
    let second = propagate_payload_permissions(vault.path(), &payload_permissions())
        .expect("second propagation must succeed");
    assert!(!second.changed, "already-propagated ⇒ no-op");
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        merged.as_bytes(),
        "no-op rerun ⇒ byte-identical file"
    );
}

/// S5b: a vault whose `opencode.json` lacks `permissions` gains the payload's.
#[test]
fn update_permissions_missing_key_is_added() {
    let vault = installed_vault();
    write_config(vault.path(), &user_config());

    let report = propagate_payload_permissions(vault.path(), &payload_permissions())
        .expect("missing key must be added");
    assert!(report.changed, "adding the key is a change");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    assert_eq!(doc[PERMISSIONS_KEY], payload_permissions());
    assert_eq!(doc["model"], "opencode/big-pickle", "user key untouched");
    assert!(
        doc["mcp"]["servers"]["excel"].is_object(),
        "servers untouched"
    );
}

/// S5b scope pin: the shared Install seam (`merge_mcp_config`, used by I1
/// on Install and by U2 for `mcp.servers.*` on Update) does NOT propagate
/// `permissions` — only the Update-only propagation above does. Install
/// over a pre-existing user config therefore keeps today's behaviour.
#[test]
fn install_merge_does_not_refresh_permissions() {
    let vault = installed_vault();
    let stale = serde_json::json!([
        {"action": "shell", "resource": "STALE-MARKER-*", "effect": "deny"}
    ]);
    write_config(
        vault.path(),
        &serde_json::json!({
            PERMISSIONS_KEY: stale,
            "mcp": {"servers": {"excel": {"type": "local"}}},
        })
        .to_string(),
    );

    merge_mcp_config(vault.path(), None).expect("I1 merge must succeed");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    let doc: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    assert_eq!(
        doc[PERMISSIONS_KEY], stale,
        "Install keeps the user's permissions untouched"
    );
    assert_eq!(
        doc["mcp"]["servers"][MANAGED_RAG]["type"], "local",
        "the managed entry is still merged"
    );
}

/// S5b: an unparseable vault file keeps today's failure behaviour — typed
/// `PhaseFailed`, nothing written, file byte-identical (no new recovery).
#[test]
fn update_permissions_unparseable_vault_fails_and_writes_nothing() {
    let vault = installed_vault();
    let original = "{not json";
    write_config(vault.path(), original);

    assert_eq!(
        propagate_payload_permissions(vault.path(), &payload_permissions())
            .expect_err("unparseable vault config must fail"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "nothing written, byte-identical"
    );
}

/// gap12: S5b failure branches keep the pinned mappings and write nothing partial.
#[test]
fn update_permissions_missing_symlink_non_object_and_unwritable_fail_typed() {
    fn fails(vault: &Path, expected: WizardError) {
        assert_eq!(
            propagate_payload_permissions(vault, &payload_permissions()).expect_err("must fail"),
            expected
        );
    }
    // Missing vault file ⇒ PhaseFailed (U2 creates it before S5b).
    let vault = installed_vault();
    fails(vault.path(), WizardError::PhaseFailed);
    assert!(
        !vault.path().join(OPENCODE_JSON).exists(),
        "nothing created"
    );
    // Symlinked config ⇒ PayloadCorrupt; the link target is never written.
    #[cfg(unix)]
    {
        let vault = installed_vault();
        let outside = vault.path().join("outside.json");
        std::fs::write(&outside, "{\"untouched\": true}\n").expect("outside config");
        std::os::unix::fs::symlink(&outside, vault.path().join(OPENCODE_JSON))
            .expect("symlink opencode.json");
        fails(vault.path(), WizardError::PayloadCorrupt);
        assert_eq!(
            std::fs::read_to_string(&outside).expect("outside readable"),
            "{\"untouched\": true}\n",
            "symlink target untouched"
        );
    }
    // Non-object root (`[]`) ⇒ PhaseFailed, file byte-identical.
    let vault = installed_vault();
    write_config(vault.path(), "[]\n");
    fails(vault.path(), WizardError::PhaseFailed);
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        b"[]\n"
    );
    // Atomic write failure (temp path occupied by a dir) ⇒ PermissionDenied,
    // original bytes intact and no partial write.
    let vault = installed_vault();
    let original = "{\"model\": \"user/model\"}\n";
    write_config(vault.path(), original);
    std::fs::create_dir(vault.path().join("opencode.json.tmp")).expect("blocking tmp dir");
    fails(vault.path(), WizardError::PermissionDenied);
    assert_eq!(
        std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original
    );
}

/// S5b sync pin (same pattern as the timeout-triple pin above): the shipped
/// payload array (298 rules after S5a) propagates verbatim into an old vault.
#[test]
fn shipped_payload_permissions_propagate_verbatim() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../obsidian-workspace/opencode.json");
    let body = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("payload opencode.json readable: {err}"));
    let doc: serde_json::Value = serde_json::from_str(&body).expect("payload parses");
    let shipped = doc[PERMISSIONS_KEY].clone();
    assert_eq!(
        shipped
            .as_array()
            .expect("payload permissions is an array")
            .len(),
        298,
        "S5a shipped length"
    );

    let vault = installed_vault();
    write_config(
        vault.path(),
        &serde_json::json!({
            "model": "opencode/big-pickle",
            PERMISSIONS_KEY: [
                {"action": "shell", "resource": "STALE-MARKER-*", "effect": "deny"}
            ],
        })
        .to_string(),
    );
    propagate_payload_permissions(vault.path(), &shipped).expect("propagation must succeed");

    let merged = std::fs::read_to_string(vault.path().join(OPENCODE_JSON)).expect("merged");
    let updated: serde_json::Value = serde_json::from_str(&merged).expect("merged parses");
    assert_eq!(
        updated[PERMISSIONS_KEY], shipped,
        "298 payload rules, verbatim"
    );
    assert_eq!(
        updated["model"], "opencode/big-pickle",
        "user key untouched"
    );
}

#[test]
fn i1_secret_environment_without_tui_fails_instead_of_persisting() {
    // Headless has no confirmation surface: fail typed, never persist the
    // secret silently (same rule as the mirror-http door in main).
    let vault = installed_vault();
    let original = secret_config();
    write_config(vault.path(), &original);

    assert_eq!(
        merge_mcp_config(vault.path(), None).expect_err("no TUI ⇒ no persistence of secrets"),
        WizardError::PhaseFailed
    );
    assert_eq!(
        std::fs::read(vault.path().join(OPENCODE_JSON)).expect("config exists"),
        original.as_bytes(),
        "headless never writes the secret entry"
    );
}
