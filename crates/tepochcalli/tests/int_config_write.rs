//! S5b config write hardening (SA-01/SA-04): private mode on the vault
//! `opencode.json`, pre-planted temp symlink not followed, and a symlinked
//! vault config still rejected. Tempdir only, no process.

use tepochcalli::application::phase8::{
    propagate_payload_permissions, OPENCODE_JSON, PERMISSIONS_KEY,
};
use tepochcalli::domain::WizardError;

fn payload_permissions() -> serde_json::Value {
    serde_json::json!([{"action": "shell", "resource": "STALE-*", "effect": "deny"}])
}

#[cfg(unix)]
#[test]
fn propagate_sets_vault_config_mode_600() {
    use std::os::unix::fs::PermissionsExt as _;

    let vault = tempfile::tempdir().expect("vault");
    let target = vault.path().join(OPENCODE_JSON);
    std::fs::write(&target, "{\"model\":\"user/model\"}\n").expect("vault config");
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).expect("chmod 644");

    let report = propagate_payload_permissions(vault.path(), &payload_permissions())
        .expect("propagation must succeed");
    assert!(report.changed, "permissions key added");
    let mode = std::fs::metadata(&target)
        .expect("config metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "vault opencode.json is private after propagation"
    );
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&target).expect("config"))
            .expect("config parses");
    assert_eq!(doc[PERMISSIONS_KEY], payload_permissions());
}

#[cfg(unix)]
#[test]
fn preplanted_temp_symlink_is_not_written_through() {
    let vault = tempfile::tempdir().expect("vault");
    let target = vault.path().join(OPENCODE_JSON);
    std::fs::write(&target, "{\"model\":\"user/model\"}\n").expect("vault config");
    let sentinel = vault.path().join("sentinel");
    std::fs::write(&sentinel, "do-not-touch").expect("sentinel");
    std::os::unix::fs::symlink(&sentinel, vault.path().join("opencode.json.tmp"))
        .expect("planted temp symlink");

    let report = propagate_payload_permissions(vault.path(), &payload_permissions())
        .expect("propagation must succeed");
    assert!(report.changed);
    assert_eq!(
        std::fs::read_to_string(&sentinel).expect("sentinel"),
        "do-not-touch",
        "the planted symlink target was never written through"
    );
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&target).expect("real vault config"))
            .expect("merged config parses");
    assert_eq!(doc[PERMISSIONS_KEY], payload_permissions());
    assert_eq!(doc["model"], "user/model");
}

#[cfg(unix)]
#[test]
fn symlinked_vault_config_is_still_rejected() {
    let vault = tempfile::tempdir().expect("vault");
    let outside = vault.path().join("outside.json");
    std::fs::write(&outside, "{\"untouched\":true}\n").expect("outside config");
    std::os::unix::fs::symlink(&outside, vault.path().join(OPENCODE_JSON))
        .expect("symlink vault config");

    assert_eq!(
        propagate_payload_permissions(vault.path(), &payload_permissions())
            .expect_err("symlinked vault config must be rejected"),
        WizardError::PayloadCorrupt
    );
    assert_eq!(
        std::fs::read_to_string(&outside).expect("outside readable"),
        "{\"untouched\":true}\n",
        "symlink target untouched"
    );
}
