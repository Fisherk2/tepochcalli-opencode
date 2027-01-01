//! S5b: Update-only payload `permissions` propagation (`propagate_payload_permissions`).
//!
//! Real `tempfile` vaults (D26: no FS port); no process at all.

mod common;

use std::path::{Path, PathBuf};

use tepochcalli::application::phase8::{
    mcp_python_command, merge_mcp_config, propagate_payload_permissions, MANAGED_RAG,
    OPENCODE_JSON, PERMISSIONS_KEY,
};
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
