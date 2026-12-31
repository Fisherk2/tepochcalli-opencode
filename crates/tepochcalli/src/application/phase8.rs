//! I1 `mcp.servers` merge (T13): conservative merge, structural verification
//! lives at the end of I5.
//!
//! 1. **Merge:** conservative JSON — every unrelated user server is
//!    preserved byte-for-value; only `tepochcalli-rag` is (re)written (its
//!    `environment` keeps every key the user added, imposing only
//!    `TEPOCHCALLI_ROOT` and the `MODEL_DIR` default), and a stale
//!    `markitdown` entry is removed (D19). The merged doc keeps key order
//!    (`preserve_order`) and the payload's 2-space form, and lands
//!    atomically (temp + rename in the same dir). A byte-identical entry
//!    is left untouched (`changed: false`). BEFORE any write, values
//!    that look like plaintext secrets require explicit TUI consent
//!    (I11a). The bytes captured at entry are restored in memory if the
//!    phase fails (ADR-022: no backup copy).
//! 2. **Verify (no process):** lives in `phase8_verify.rs` — the artifacts
//!    that the harness needs to start `tepochcalli-rag` are verified in
//!    Rust: the managed `opencode.json` entry, the venv interpreter,
//!    `tepochcalli_mcp` under `site-packages`, the runtime config, and an
//!    optional readable `index-meta.json`. The old `rag_status` probe
//!    launched a new Python that imported lancedb (before checking that the
//!    DB exists) from fuseblk: 300+ s measured against a timeout of 120 s,
//!    so a healthy install could fail I5 after writing everything. The deps
//!    sync now tests the actual import (`import markitdown,
//!    tepochcalli_mcp...`), and `rag_status` is still the harness tool at
//!    runtime.
//!
//! 3. **Update `permissions` (S5b):** [`propagate_payload_permissions`]
//!    replaces the vault's top-level `permissions` wholesale with the
//!    payload's (ADR-024 Amendment 2026-12-29). Update-only: the shared
//!    I1 merge above never touches the key.

use std::path::Path;

use crate::domain::WizardError;
use crate::ports::Ui;

pub use super::phase8_verify::verify_installation;

/// The only `mcp.servers` key I1 owns (spec-installer-wizard §Merge, D19).
pub const MANAGED_RAG: &str = "tepochcalli-rag";
/// Stale entry I1 removes when the user still has it (D19: conversion is
/// in-process via `add_source`, no standalone server since `ee26073`).
pub const STALE_MARKITDOWN: &str = "markitdown";
/// Vault-top config file I1 merges.
pub const OPENCODE_JSON: &str = "opencode.json";
/// Top-level `permissions` key Update propagates from the payload (S5b,
/// ADR-024 Amendment 2026-12-29). Install never touches it (see
/// [`propagate_payload_permissions`]).
pub const PERMISSIONS_KEY: &str = "permissions";
/// Contract env var (spec-mcp-server §Configuration load).
pub(super) const CONTRACT_ROOT_ENV: &str = "TEPOCHCALLI_ROOT";
/// Canonical models destination (ADR-023 §4.3): I1 defines it before I2;
/// the flow and the MCP fall back to the same default.
pub const MODEL_DIR_ENV: &str = "MODEL_DIR";
/// Default destination, relative to the vault (plural, S1).
const MODELS_DEFAULT_DIR: &str = ".tepochcalli/models";
/// Execution bound of the managed entry (beta.17: `timeout.execution` =
/// 3600000 ms = 1 h caps a long-running tool call — spec-mcp-server
/// §Amendment beta.17). Imposed on the managed entry only; other servers'
/// `timeout` values are never touched.
pub const EXECUTION_TIMEOUT_MS: u64 = 3_600_000;
/// Startup/catalog bounds of the managed entry (D-8, plan §S4a): both
/// 180000 ms = 3 min, imposed like `execution`. The host defaults are 30 s
/// for `startup` AND for `catalog` (OpenCode `mcp/client.ts`
/// `DEFAULT_STARTUP_TIMEOUT`/`DEFAULT_CATALOG_TIMEOUT` — verified in plan
/// D-8), which can kill the first spawn after an update. The hand-written
/// payload `opencode.json` carries the same literals (pinned in sync by
/// `int_phase_f8_mcp_merge`).
pub const STARTUP_TIMEOUT_MS: u64 = 180_000;
/// See [`STARTUP_TIMEOUT_MS`]: the `catalog` bound carries the same value.
pub const CATALOG_TIMEOUT_MS: u64 = 180_000;
/// Temp file for the atomic rename (same dir ⇒ same filesystem).
const OPENCODE_TMP: &str = "opencode.json.tmp";

/// What I1 established: whether the merge wrote, plus the artifacts it
/// verified (never a `rag_status` verdict: that probe is the harness's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phase8Report {
    /// `true` when the merge wrote (new/rewrote entry or removed markitdown).
    pub changed: bool,
}

/// Venv interpreter path, relative to the vault, portable by OS (D20).
#[must_use]
pub fn mcp_python_command_for(windows: bool) -> &'static str {
    if windows {
        ".tepochcalli/venv/Scripts/python.exe"
    } else {
        ".tepochcalli/venv/bin/python"
    }
}

/// This host's portable command (`cfg!(windows)` picks at compile time).
#[must_use]
pub fn mcp_python_command() -> &'static str {
    mcp_python_command_for(cfg!(windows))
}

/// The exact entry I1 manages (spec-installer-wizard §Merge): key order is
/// the payload's
/// (`type/command/cwd/protocol/environment/timeout/disabled`), preserved by
/// the `preserve_order` serializer on both write and comparison. `protocol`
/// is pinned to `legacy` (spec-mcp-server §Amendment 2026-12-10: skip OpenCode's
/// auto `server/discover` probe; the server stays dual-era). `timeout` carries
/// the imposed `startup`/`catalog`/`execution` triple (D-8/beta.17) plus
/// whatever other sibling subkeys the existing entry already had (built by
/// the caller in `merge_servers`).
pub(super) fn expected_rag_entry(
    environment: serde_json::Map<String, serde_json::Value>,
    timeout: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "type": "local",
        "command": [mcp_python_command(), "-P", "-m", "tepochcalli_mcp"],
        "cwd": ".",
        "protocol": "legacy",
        "environment": serde_json::Value::Object(environment),
        "timeout": timeout,
        "disabled": false
    })
}

/// Values that look like literal secrets in the managed entry's environment
/// (I11a): a known provider marker anywhere in the value, or a value of ≥32
/// chars that is pure base64url/hex (`[A-Za-z0-9+/=_-]`) — a real token has
/// no punctuation like `,:/`; a path like `00-resources` is too short.
///
/// Pure heuristic over key NAMES only returning which keys matched — values
/// never travel to any log or panel.
#[must_use]
pub fn secret_env_keys(environment: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    const MARKERS: [&str; 4] = ["sk-", "Bearer ", "ghp_", "xoxb-"];
    let mut keys = Vec::new();
    for (key, value) in environment {
        if let Some(text) = value.as_str() {
            if MARKERS.iter().any(|m| text.contains(m))
                || (text.len() >= 32
                    && text.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
                    }))
            {
                keys.push(key.clone());
            }
        }
    }
    keys
}
/// Environment of the managed entry: every key the user already put there
/// survives (D32 — `INDEXER_DIR`, `TEPOCHCALLI_TOP_K`…), and the contract
/// root plus the canonical `MODEL_DIR` default are imposed (ADR-023 §4.3:
/// I1 defines `MODEL_DIR` before I2). Insertion order is the user's, so
/// pointing each imposed key at its existing position keeps a rerun
/// byte-equal.
pub(super) fn merged_environment(
    current: Option<&serde_json::Value>,
) -> Result<serde_json::Map<String, serde_json::Value>, WizardError> {
    let mut environment = match current {
        // Present-but-not-an-object is a safe typed failure (never a guess),
        // same criterion as `servers_mut`.
        Some(value) => value.as_object().ok_or(WizardError::PhaseFailed)?.clone(),
        None => serde_json::Map::new(),
    };
    environment.insert(
        CONTRACT_ROOT_ENV.to_string(),
        serde_json::Value::String(".".to_string()),
    );
    environment
        .entry(MODEL_DIR_ENV.to_string())
        .or_insert_with(|| serde_json::Value::String(MODELS_DEFAULT_DIR.to_string()));
    Ok(environment)
}

/// The `mcp.servers` object, creating `mcp`/`servers` when absent; a
/// present-but-not-an-object shape is a safe typed failure (never a guess).
fn servers_mut(
    doc: &mut serde_json::Value,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, WizardError> {
    let root = doc.as_object_mut().ok_or(WizardError::PhaseFailed)?;
    let mcp = root
        .entry("mcp")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    let mcp_obj = mcp.as_object_mut().ok_or(WizardError::PhaseFailed)?;
    let servers = mcp_obj
        .entry("servers")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    servers.as_object_mut().ok_or(WizardError::PhaseFailed)
}

/// Conservative merge: drop the stale entry, (re)write the managed one only
/// when it differs. Returns whether the doc changed.
fn merge_servers(doc: &mut serde_json::Value) -> Result<bool, WizardError> {
    let servers = servers_mut(doc)?;
    // shortcut: strict JSON only (no comments); a comment-laden opencode.json
    // fails safe in `run_phase8` — upgrade to a JSONC parser if users hit it.
    let mut changed = false;
    if servers.shift_remove(STALE_MARKITDOWN).is_some() {
        changed = true;
    }
    // D-8 + beta.17: the full `timeout` triple is imposed on the managed
    // entry only — `startup`/`catalog` = 180000 (wrong values corrected,
    // missing ones added) and `execution` = 1 h; any other sibling subkey
    // already present survives, and a `timeout` non-object is replaced by
    // the imposed object.
    let mut timeout = match servers.get(MANAGED_RAG).and_then(|e| e.get("timeout")) {
        Some(value @ serde_json::Value::Object(_)) => value.clone(),
        _ => serde_json::json!({}),
    };
    if let Some(map) = timeout.as_object_mut() {
        map.insert("startup".to_string(), serde_json::json!(STARTUP_TIMEOUT_MS));
        map.insert("catalog".to_string(), serde_json::json!(CATALOG_TIMEOUT_MS));
        map.insert(
            "execution".to_string(),
            serde_json::json!(EXECUTION_TIMEOUT_MS),
        );
    }
    let expected = expected_rag_entry(
        merged_environment(servers.get(MANAGED_RAG).and_then(|e| e.get("environment")))?,
        timeout,
    );
    match servers.get(MANAGED_RAG) {
        Some(current) if current == &expected => {}
        _ => {
            servers.insert(MANAGED_RAG.to_string(), expected);
            changed = true;
        }
    }
    Ok(changed)
}

/// S5b wholesale replacement: the payload's `permissions` value replaces
/// the vault doc's, as one value (array semantics — no per-rule merge).
/// Returns whether the doc changed; an identical value is left untouched,
/// which is what makes a rerun byte-identical. A non-object root is a safe
/// typed failure (same criterion as `servers_mut`).
fn merge_payload_permissions(
    doc: &mut serde_json::Value,
    payload_permissions: &serde_json::Value,
) -> Result<bool, WizardError> {
    let root = doc.as_object_mut().ok_or(WizardError::PhaseFailed)?;
    if root.get(PERMISSIONS_KEY) == Some(payload_permissions) {
        return Ok(false);
    }
    root.insert(PERMISSIONS_KEY.to_string(), payload_permissions.clone());
    Ok(true)
}

/// S5b (ADR-024 Amendment 2026-12-29): Update-only propagation of the
/// payload's `permissions` into the vault `opencode.json` (payload wins
/// wholesale; a missing key is added); other keys are preserved by value
/// and rewritten atomically only when different. NOT part of
/// [`merge_mcp_config`] (Install I1 leaves user `permissions` untouched).
/// Failures: unparseable ⇒ `PhaseFailed` (nothing written), symlink ⇒
/// `PayloadCorrupt`, missing ⇒ `PhaseFailed` (U2 creates it); no secret
/// consent here (`environment` untouched).
pub fn propagate_payload_permissions(
    vault: &Path,
    payload_permissions: &serde_json::Value,
) -> Result<Phase8Report, WizardError> {
    let target = vault.join(OPENCODE_JSON);
    let kind = config_file_kind(&target)?.ok_or(WizardError::PhaseFailed)?;
    if kind.is_symlink() {
        return Err(WizardError::PayloadCorrupt);
    }
    let original = read_no_follow(&target).map_err(|_| WizardError::PermissionDenied)?;
    let mut doc: serde_json::Value =
        serde_json::from_slice(&original).map_err(|_| WizardError::PhaseFailed)?;
    let changed = merge_payload_permissions(&mut doc, payload_permissions)?;
    if changed {
        write_doc_atomic(&target, &doc)?;
    }
    Ok(Phase8Report { changed })
}

/// Symlink metadata of the vault config: `None` if absent, `PermissionDenied`
/// on any other fs failure (never follows a symlink).
fn config_file_kind(target: &Path) -> Result<Option<std::fs::FileType>, WizardError> {
    match std::fs::symlink_metadata(target) {
        Ok(meta) => Ok(Some(meta.file_type())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(WizardError::PermissionDenied),
    }
}

/// Read without following a symlink (unix); plain read elsewhere.
fn read_no_follow(target: &Path) -> std::io::Result<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::io::Read as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut bytes = Vec::new();
        let mut opts = std::fs::OpenOptions::new();
        opts.read(true).custom_flags(libc::O_NOFOLLOW);
        opts.open(target)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
    #[cfg(not(unix))]
    std::fs::read(target)
}

/// Pretty JSON + trailing newline, written atomically (same bytes as I1).
fn write_doc_atomic(target: &Path, doc: &serde_json::Value) -> Result<(), WizardError> {
    let mut body = serde_json::to_string_pretty(doc).map_err(|_| WizardError::PhaseFailed)?;
    body.push('\n');
    atomic_write(target, body.as_bytes())
}

/// Temp file + rename: a failed write never leaves half an `opencode.json`.
fn atomic_write(target: &Path, body: &[u8]) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention).
    use std::io::Write as _;
    let tmp = target
        .parent()
        .map(|d| d.join(OPENCODE_TMP))
        .ok_or(WizardError::PermissionDenied)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = match options.open(&tmp) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&tmp); // stale file or planted symlink itself
            match options.open(&tmp) {
                Ok(file) => file,
                Err(_) => return Err(WizardError::PermissionDenied),
            }
        }
        Err(_) => return Err(WizardError::PermissionDenied),
    };
    file.write_all(body)
        .map_err(|_| WizardError::PermissionDenied)?;
    super::installer::set_user_private(&tmp)?;
    std::fs::rename(&tmp, target).map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        WizardError::PermissionDenied
    })?;
    let _ = super::installer::set_user_private(target);
    Ok(())
}

/// I11a consent: warn with key names only, require explicit confirmation
/// before persisting (No default; decline/missing TUI fails clean; Esc/EOF via `ui.select`).
fn confirm_secret_environment(ui: &dyn Ui, keys: &[String]) -> Result<(), WizardError> {
    ui.panel(
        "Possible literal secrets in opencode.json",
        &format!(
            "These environment values for {MANAGED_RAG} look like plaintext secrets \
             and would be written unencrypted into opencode.json:\n  {}",
            keys.join(", ")
        ),
    );
    let choice = ui.select(
        "Persist opencode.json with these values?",
        &["No: cancel (recommended)", "Yes: persist anyway"],
        0,
    )?;
    if choice != 1 {
        return Err(WizardError::PhaseFailed);
    }
    Ok(())
}

/// I1: conservative merge of `mcp.servers.tepochcalli-rag` (atomic, only
/// when different, with the I11a secret-literal consent before any write).
/// Defines `MODEL_DIR` (ADR-023 §4.3 default) before I2. On any failure the
/// `opencode.json` bytes captured at entry are restored, so the user file
/// survives byte-identical without a backup copy (ADR-022). The structural
/// check moved to the end of I5 (`verify_installation`).
pub fn merge_mcp_config(vault: &Path, ui: Option<&dyn Ui>) -> Result<Phase8Report, WizardError> {
    // shortcut: every fs failure maps `PermissionDenied` (T7 convention).
    let target = vault.join(OPENCODE_JSON);
    // A symlinked config would make the merge read (and the restore write)
    // outside the vault; it is rejected like every other write boundary.
    let kind = config_file_kind(&target)?;
    if kind.is_some_and(|kind| kind.is_symlink()) {
        return Err(WizardError::PayloadCorrupt);
    }
    let original: Option<Vec<u8>> = if kind.is_some_and(|kind| kind.is_file()) {
        Some(read_no_follow(&target).map_err(|_| WizardError::PermissionDenied)?)
    } else {
        None
    };
    let outcome = merge_only(&target, original.as_deref(), ui);
    if outcome.is_err() {
        restore_opencode(&target, original.as_deref(), ui);
    }
    outcome
}

fn merge_only(
    target: &Path,
    original: Option<&[u8]>,
    ui: Option<&dyn Ui>,
) -> Result<Phase8Report, WizardError> {
    let mut doc: serde_json::Value = match original {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|_| WizardError::PhaseFailed)?,
        None => serde_json::json!({ "mcp": { "servers": {} } }),
    };
    let changed = merge_servers(&mut doc)?;
    // I11a: the merge is resolved in memory, nothing persisted yet — values
    // that look like plaintext secrets in what would be WRITTEN require
    // explicit TUI consent right before the write. Without a TUI (`None`,
    // headless) there is no confirmation possible: fail typed instead of
    // guessing (same rule as the mirror-http door). A decline or Esc/EOF
    // propagates from `ui.select` before `atomic_write`.
    if changed {
        let environment = &doc["mcp"]["servers"][MANAGED_RAG]["environment"];
        if let Some(environment) = environment.as_object() {
            let secrets = secret_env_keys(environment);
            if !secrets.is_empty() {
                match ui {
                    Some(ui) => confirm_secret_environment(ui, &secrets)?,
                    None => return Err(WizardError::PhaseFailed),
                }
            }
        }
    }
    if changed {
        write_doc_atomic(target, &doc)?;
    }
    Ok(Phase8Report { changed })
}

/// Best-effort restore of the bytes captured before the merge; a restore that
/// fails is reported, never silent (the user file is the only copy).
fn restore_opencode(target: &Path, original: Option<&[u8]>, ui: Option<&dyn Ui>) {
    let outcome = match original {
        Some(bytes) => atomic_write(target, bytes),
        None => match std::fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(WizardError::PermissionDenied),
        },
    };
    if outcome.is_err() {
        if let Some(ui) = ui {
            ui.panel(
                "Restore failed",
                "I1 failed and the original opencode.json could not be restored. \
                 Inspect the file before retrying.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_env_keys_matches_markers_and_entropy() {
        let secrets: &[&str] = &[
            "sk-proj-abcdef",
            "  Bearer eyJhbGciOiJub3RlLXJlYWwtaGlnaC1lbnRyb3B5LXN0YXRz",
            "ghp_0123456789abcdef0123456789abcdef",
            "xoxb-123-456-abcdef",
            "a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-a-", // 32, base64url-ish
            "YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXpBQkNERUZH", // 42 chars pure base64
        ];
        for value in secrets {
            let mut environment = serde_json::Map::new();
            environment.insert(
                "TEPOCHCALLI_EMBED_API_KEY".to_string(),
                serde_json::Value::String((*value).to_string()),
            );
            assert_eq!(
                secret_env_keys(&environment),
                vec!["TEPOCHCALLI_EMBED_API_KEY"],
                "must flag: {value}"
            );
        }
        let clean: &[&str] = &[
            ".",
            "9",
            "00-resources,03-Citations",
            "00-resources",
            "http://localhost:8888",
            "ocalh",
        ];
        for value in clean {
            let mut environment = serde_json::Map::new();
            environment.insert(
                "INDEXER_DIR".to_string(),
                serde_json::Value::String((*value).to_string()),
            );
            assert!(
                secret_env_keys(&environment).is_empty(),
                "must not flag: {value}"
            );
        }
        // Non-string values are ignored.
        assert!(
            secret_env_keys(serde_json::json!({"N": 1}).as_object().unwrap()).is_empty(),
            "non-string values are never flagged"
        );
    }
}
