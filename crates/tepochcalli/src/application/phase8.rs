//! F8 `mcp.servers` merge (T13): conservative merge, structural verification,
//! atomic publication.
//!
//! Single-responsibility orchestrator over the filesystem plus `domain` —
//! never `adapters/`. Two steps, in order:
//!
//! 1. **Merge:** conservative JSON merge — every unrelated user server is
//!    preserved byte-for-value; only `tepochcalli-rag` is (re)written (its
//!    `environment` keeps every key the user added, imposing only
//!    `TEPOCHCALLI_ROOT`), and a stale `markitdown` entry is removed (D19).
//!    The merged doc keeps key order (`preserve_order`) and the payload's
//!    2-space form, and lands atomically (temp + rename in the same dir). A
//!    byte-identical entry is left untouched (`changed: false`). BEFORE any
//!    write, values that look like plaintext secrets require explicit TUI
//!    consent (I11a). The bytes captured at entry are restored in memory if
//!    the phase fails (ADR-022: no backup copy).
//! 2. **Verify (no process):** the artifacts the harness needs to start
//!    `tepochcalli-rag` are checked in Rust — the managed `opencode.json`
//!    entry, the venv interpreter, `tepochcalli_mcp` under the venv's
//!    `site-packages`, the runtime config and an optional readable
//!    `index-meta.json`. The old `rag_status` probe spawned a fresh Python
//!    that imported lancedb (before checking the DB exists) from fuseblk:
//!    300+ s measured against a 120 s timeout, so a healthy install could
//!    fail F8 after writing everything. F5 already proves the real import
//!    (`import markitdown, tepochcalli_mcp…`), and `rag_status` stays the
//!    harness's own tool at runtime.

use std::path::Path;

use crate::domain::error::stash_phase_detail;
use crate::domain::WizardError;
use crate::ports::Ui;

use super::text::config_value;

/// The only `mcp.servers` key F8 owns (spec-installer-wizard §Merge, D19).
pub const MANAGED_RAG: &str = "tepochcalli-rag";
/// Stale entry F8 removes when the user still has it (D19: conversion is
/// in-process via `add_source`, no standalone server since `ee26073`).
pub const STALE_MARKITDOWN: &str = "markitdown";
/// Vault-top config file F8 merges.
pub const OPENCODE_JSON: &str = "opencode.json";
/// Temp file for the atomic rename (same dir ⇒ same filesystem).
const OPENCODE_TMP: &str = "opencode.json.tmp";
/// Contract env var (spec-mcp-server §Carga de configuración).
const CONTRACT_ROOT_ENV: &str = "TEPOCHCALLI_ROOT";

/// RAG health the swap summary publishes; derived from the provider it just
/// wrote (F8 no longer executes the `rag_status` probe).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RagHealth {
    /// Embedder configured and index consistent.
    Ok,
    /// `provider = "none"` (or mismatch): install is complete, RAG degraded.
    Degraded,
}

impl RagHealth {
    /// Lowercase spec literal (`"ok"` / `"degraded"`) for the summary line.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Degraded => "degraded",
        }
    }
}

/// What F8 established: whether the merge wrote, plus the artifacts it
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

/// The exact entry F8 manages (spec-installer-wizard §Merge): key order is
/// the payload's (`type/command/cwd/environment/disabled`), preserved by
/// the `preserve_order` serializer on both write and comparison.
fn expected_rag_entry(
    environment: serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "type": "local",
        "command": [mcp_python_command(), "-m", "tepochcalli_mcp"],
        "cwd": ".",
        "environment": serde_json::Value::Object(environment),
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
/// survives (D32 — `INDEXER_DIR`, `TEPOCHCALLI_TOP_K`…), and only the
/// contract root is imposed. Insertion order is the user's, so pointing
/// `TEPOCHCALLI_ROOT` at its existing position keeps a rerun byte-equal.
fn merged_environment(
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
    let expected = expected_rag_entry(merged_environment(
        servers.get(MANAGED_RAG).and_then(|e| e.get("environment")),
    )?);
    match servers.get(MANAGED_RAG) {
        Some(current) if current == &expected => {}
        _ => {
            servers.insert(MANAGED_RAG.to_string(), expected);
            changed = true;
        }
    }
    Ok(changed)
}

/// Temp file + rename in the same dir: a failed write never leaves half an
/// `opencode.json` (same pattern as the F6 config and F7 metadata writes).
fn atomic_write(target: &Path, body: &[u8]) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention).
    let tmp = target
        .parent()
        .map(|dir| dir.join(OPENCODE_TMP))
        .ok_or(WizardError::PermissionDenied)?;
    std::fs::write(&tmp, body).map_err(|_| WizardError::PermissionDenied)?;
    std::fs::rename(&tmp, target).map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        WizardError::PermissionDenied
    })
}

/// A failed structural check: typed failure plus the reason in the panel's
/// `detail:` (the user sees which artifact is missing, not just a 42).
fn verify_failed(detail: &str) -> WizardError {
    stash_phase_detail("F8 verification failed".to_string(), detail);
    WizardError::PhaseFailed
}

/// The managed `mcp.servers.tepochcalli-rag` entry the harness will read.
fn check_mcp_entry(vault: &Path) -> Result<(), WizardError> {
    let path = vault.join(OPENCODE_JSON);
    let body = std::fs::read_to_string(&path)
        .map_err(|err| verify_failed(&format!("{OPENCODE_JSON}: {err}")))?;
    let doc: serde_json::Value = serde_json::from_str(&body)
        .map_err(|err| verify_failed(&format!("{OPENCODE_JSON}: {err}")))?;
    let entry = doc
        .get("mcp")
        .and_then(|mcp| mcp.get("servers"))
        .and_then(|servers| servers.get(MANAGED_RAG))
        .ok_or_else(|| verify_failed(&format!("{OPENCODE_JSON}: no mcp.servers.{MANAGED_RAG}")))?;
    let command = entry
        .get("command")
        .and_then(|value| value.as_array())
        .ok_or_else(|| {
            verify_failed(&format!(
                "{OPENCODE_JSON}: {MANAGED_RAG}.command is not an array"
            ))
        })?;
    let has_module = command
        .iter()
        .any(|arg| arg.as_str() == Some("tepochcalli_mcp"));
    if !(command.iter().any(|arg| arg.as_str() == Some("-m")) && has_module) {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.command does not run `python -m tepochcalli_mcp`"
        )));
    }
    if entry.get("cwd").and_then(|value| value.as_str()).is_none() {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.cwd is missing"
        )));
    }
    let environment = entry
        .get("environment")
        .and_then(|value| value.as_object())
        .ok_or_else(|| {
            verify_failed(&format!(
                "{OPENCODE_JSON}: {MANAGED_RAG}.environment is not an object"
            ))
        })?;
    if environment
        .get(CONTRACT_ROOT_ENV)
        .and_then(|value| value.as_str())
        .is_none()
    {
        return Err(verify_failed(&format!(
            "{OPENCODE_JSON}: {MANAGED_RAG}.environment lacks {CONTRACT_ROOT_ENV}"
        )));
    }
    Ok(())
}

/// The interpreter the registered command names, present and executable.
fn check_interpreter(vault: &Path) -> Result<(), WizardError> {
    let relative = mcp_python_command();
    let python = vault.join(relative);
    if !python.is_file() {
        return Err(verify_failed(&format!("{relative}: missing")));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&python)
            .map_err(|err| verify_failed(&format!("{relative}: {err}")))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            return Err(verify_failed(&format!("{relative}: not executable")));
        }
    }
    Ok(())
}

/// `tepochcalli_mcp` inside the venv's `site-packages` (POSIX
/// `lib/python*/site-packages`, Windows `Lib/site-packages`).
fn check_package(vault: &Path) -> Result<(), WizardError> {
    const PACKAGE: &str = "tepochcalli_mcp";
    let venv = vault
        .join(super::installer::RUNTIME_DIR)
        .join(super::installer::VENV_DIR_NAME);
    let windows = venv.join("Lib").join("site-packages").join(PACKAGE);
    if windows.is_dir() {
        return Ok(());
    }
    if let Ok(entries) = std::fs::read_dir(venv.join("lib")) {
        for entry in entries.flatten() {
            if entry.path().join("site-packages").join(PACKAGE).is_dir() {
                return Ok(());
            }
        }
    }
    Err(verify_failed(&format!(
        "{}: {PACKAGE} not found under site-packages",
        super::installer::VENV_DIR_NAME
    )))
}

/// The runtime config the registered server loads (`provider` is its anchor).
fn check_runtime_config(vault: &Path) -> Result<(), WizardError> {
    const CONFIG: &str = "tepochcalli.toml";
    let path = super::embedder_menu::config_path(vault);
    let body = std::fs::read_to_string(&path).map_err(|err| {
        verify_failed(&format!(
            "{}/{CONFIG}: {err}",
            super::installer::RUNTIME_DIR
        ))
    })?;
    if config_value(&body, "provider").is_none() {
        return Err(verify_failed(&format!(
            "{}/{CONFIG}: no `provider` line",
            super::installer::RUNTIME_DIR
        )));
    }
    Ok(())
}

/// `index-meta.json` is optional (path 5 has no index) but must be readable.
fn check_index_meta(vault: &Path) -> Result<(), WizardError> {
    let path = super::phase7::index_meta_path(vault);
    if !path.exists() {
        return Ok(());
    }
    std::fs::read_to_string(&path)
        .map(|_| ())
        .map_err(|err| verify_failed(&format!("index-meta.json: {err}")))
}

/// F8 verification without a subprocess: milliseconds, no venv import.
fn verify_installation(vault: &Path) -> Result<(), WizardError> {
    check_mcp_entry(vault)?;
    check_interpreter(vault)?;
    check_package(vault)?;
    check_runtime_config(vault)?;
    check_index_meta(vault)
}

/// I11a consent: warn (never the values, only the key names) and require an
/// explicit confirmation before persisting. The default row is "No": nothing
/// is written yet, so a decline (or a missing TUI, `None`) fails clean with
/// an untouched vault — the rollback-as-other-doors guarantee is trivially
/// true. Esc/EEOF surfaces through `ui.select` itself (`UserAborted`, the
/// adapters' documented prompt-failure invariant).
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

/// F8: conservative merge (atomic, only when different, with the I11a
/// secret-literal consent before any write) → structural verification in
/// Rust (`verify_installation`), no Python. On any failure the
/// `opencode.json` bytes captured at entry are restored, so the user file
/// survives byte-identical without a backup copy (ADR-022).
pub fn run_phase8(vault: &Path, ui: Option<&dyn Ui>) -> Result<Phase8Report, WizardError> {
    // shortcut: every fs failure maps `PermissionDenied` (T7 convention).
    let target = vault.join(OPENCODE_JSON);
    // A symlinked config would make the merge read (and the restore write)
    // outside the vault; it is rejected like every other write boundary.
    let kind = match std::fs::symlink_metadata(&target) {
        Ok(meta) => Some(meta.file_type()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(WizardError::PermissionDenied),
    };
    if kind.is_some_and(|kind| kind.is_symlink()) {
        return Err(WizardError::PayloadCorrupt);
    }
    let original: Option<Vec<u8>> = if kind.is_some_and(|kind| kind.is_file()) {
        Some(std::fs::read(&target).map_err(|_| WizardError::PermissionDenied)?)
    } else {
        None
    };
    let outcome = merge_and_verify(vault, &target, original.as_deref(), ui);
    if outcome.is_err() {
        restore_opencode(&target, original.as_deref(), ui);
    }
    outcome
}

fn merge_and_verify(
    vault: &Path,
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
        let mut body = serde_json::to_string_pretty(&doc).map_err(|_| WizardError::PhaseFailed)?;
        body.push('\n');
        atomic_write(target, body.as_bytes())?;
    }
    verify_installation(vault)?;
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
                "F8 failed and the original opencode.json could not be restored. \
                 Inspect the file before retrying.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// I11a: pure heuristic — real provider markers win; long unpunctuated
    /// tokens read as secrets; paths/format lists with punctuation or short
    /// values never do.
    /// Vault con los artefactos que F5/F6 dejan: intérprete, paquete en
    /// `site-packages` y config del runtime.
    fn installed_vault() -> tempfile::TempDir {
        let vault = tempfile::tempdir().expect("tempdir");
        let python = vault.path().join(mcp_python_command());
        std::fs::create_dir_all(python.parent().expect("venv bin")).expect("venv dir");
        std::fs::write(&python, b"python").expect("python fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
                .expect("ejecutable");
        }
        let package = vault
            .path()
            .join(super::super::installer::RUNTIME_DIR)
            .join(super::super::installer::VENV_DIR_NAME)
            .join("lib/python3.13/site-packages/tepochcalli_mcp");
        std::fs::create_dir_all(&package).expect("site-packages");
        let config = super::super::embedder_menu::config_path(vault.path());
        std::fs::write(config, "[embedding]\nprovider = \"none\"\n").expect("config");
        let entry = expected_rag_entry(super::merged_environment(None).expect("env"));
        let doc = serde_json::json!({"mcp": {"servers": {MANAGED_RAG: entry}}});
        std::fs::write(
            vault.path().join(OPENCODE_JSON),
            serde_json::to_vec_pretty(&doc).expect("json"),
        )
        .expect("opencode.json");
        vault
    }

    fn verify_error(vault: &Path) -> (WizardError, String) {
        let _ = crate::domain::error::take_phase_detail();
        let err = super::verify_installation(vault).expect_err("la verificación falla");
        let detail = crate::domain::error::take_phase_detail().expect("detalle");
        (err, detail.tail)
    }

    #[test]
    fn verify_installation_accepts_the_artifacts_the_installer_leaves() {
        let vault = installed_vault();
        super::verify_installation(vault.path()).expect("todo presente ⇒ ok");
        // El sidecar del índice es opcional y, si existe, debe ser legible.
        let meta = super::super::phase7::index_meta_path(vault.path());
        std::fs::create_dir_all(meta.parent().expect("db dir")).expect("db dir");
        std::fs::write(&meta, b"{\"model\":null,\"dims\":null}\n").expect("index-meta");
        super::verify_installation(vault.path()).expect("index-meta legible ⇒ ok");
    }

    /// `(nombre, daño del documento, fragmento del motivo)`.
    type EntryCase = (&'static str, fn(&mut serde_json::Value), &'static str);

    #[test]
    fn verify_installation_rejects_an_entry_the_harness_cannot_start() {
        let cases: [EntryCase; 4] = [
            (
                "sin entrada gestionada",
                |doc| {
                    doc["mcp"]["servers"] = serde_json::json!({});
                },
                "no mcp.servers",
            ),
            (
                "command sin `-m`",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["command"] = serde_json::json!(["python"]);
                },
                "does not run",
            ),
            (
                "sin cwd",
                |doc| {
                    let entry = doc["mcp"]["servers"][MANAGED_RAG]
                        .as_object_mut()
                        .expect("entry");
                    entry.remove("cwd");
                },
                ".cwd is missing",
            ),
            (
                "sin TEPOCHCALLI_ROOT",
                |doc| {
                    doc["mcp"]["servers"][MANAGED_RAG]["environment"] = serde_json::json!({});
                },
                "lacks TEPOCHCALLI_ROOT",
            ),
        ];
        for (name, damage, expected) in cases {
            let vault = installed_vault();
            let path = vault.path().join(OPENCODE_JSON);
            let mut doc: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("parse");
            damage(&mut doc);
            std::fs::write(&path, serde_json::to_vec(&doc).expect("json")).expect("write");
            let (err, tail) = verify_error(vault.path());
            assert_eq!(err, WizardError::PhaseFailed, "case: {name}");
            assert!(tail.contains(expected), "case {name}: {tail}");
        }
    }

    #[test]
    fn verify_installation_rejects_missing_artifacts() {
        // Intérprete ausente.
        let vault = installed_vault();
        std::fs::remove_file(vault.path().join(mcp_python_command())).expect("remove python");
        let (err, tail) = verify_error(vault.path());
        assert_eq!(err, WizardError::PhaseFailed);
        assert!(tail.contains("python: missing"), "{tail}");

        // Paquete ausente (el intérprete sigue en su sitio).
        let vault = installed_vault();
        let site = vault
            .path()
            .join(super::super::installer::RUNTIME_DIR)
            .join(super::super::installer::VENV_DIR_NAME)
            .join("lib/python3.13/site-packages");
        std::fs::remove_dir_all(&site).expect("remove site-packages");
        let (_, tail) = verify_error(vault.path());
        assert!(tail.contains("tepochcalli_mcp not found"), "{tail}");

        // Config del runtime ausente.
        let vault = installed_vault();
        std::fs::remove_file(super::super::embedder_menu::config_path(vault.path()))
            .expect("remove config");
        let (_, tail) = verify_error(vault.path());
        assert!(tail.contains("tepochcalli.toml"), "{tail}");
    }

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
