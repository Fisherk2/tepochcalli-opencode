//! Destination of wizard models (`MODEL_DIR`, ADR-023 §4.3).
//!
//! The source is `<vault>/opencode.json → mcp.servers["tepochcalli-rag"]
//! .environment.MODEL_DIR`, the same one read by MCP and flow. Absent,
//! garbled, or broken JSON ⇒ canonical default with `tracing::debug!`
//! (never a boot failure). A value that escapes the vault by `..` or by
//! absolute path is typed error BEFORE touching disk.
//!
//! Symlink exception: if the value resolves EXACTLY to the canonical default
//! (`<vault>/.tepochcalli/models`), it is accepted and returned UNresolved, so
//! that `HF_HOME` preserves the link to the other disk (same criteria as
//! `tepochcalli_flow.config.resolve_models_dir`).
//!
//! Error: [`WizardError::PhaseFailed`] (42) is the existing variant for an
//! invalid vault config; no exit code is added.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use tracing::debug;

use crate::domain::WizardError;

use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;
use super::phase8::{MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON};

/// UNresolved canonical default (`<vault>/.tepochcalli/models`): The symlink
/// is legitimate and published by `HF_HOME`.
#[must_use]
pub fn default_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(MODELS_DIR)
}

/// Effective destination of models: the `MODEL_DIR` of `opencode.json`
/// or the default. Border B′: `..`, invalid path or vault escape is
/// `PhaseFailed`; the symlinked default is accepted unresolved.
pub fn resolve(vault: &Path) -> Result<PathBuf, WizardError> {
    resolve_with(vault, true)
}

/// Same as [`resolve`] without fallback `DEBUG`: used by rollback capture and
/// measurement, which should not add DEBUG lines to an installation trail
/// (`e2e_log_security` S7 contract).
pub(crate) fn resolve_silent(vault: &Path) -> Result<PathBuf, WizardError> {
    resolve_with(vault, false)
}

fn resolve_with(vault: &Path, log_fallback: bool) -> Result<PathBuf, WizardError> {
    let default = default_dir(vault);
    let Some(raw) = configured(vault) else {
        if log_fallback {
            debug!(
                "MODEL_DIR absent or opencode.json unreadable: default {}",
                default.display()
            );
        }
        return Ok(default);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        if log_fallback {
            debug!("MODEL_DIR empty: default {}", default.display());
        }
        return Ok(default);
    }
    let candidate = Path::new(raw);
    if candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(WizardError::PhaseFailed);
    }
    let root = vault.canonicalize().unwrap_or_else(|_| vault.to_path_buf());
    let anchored = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let Some(resolved) = resolve_lenient(&anchored) else {
        return Err(WizardError::PhaseFailed);
    };
    // The canonical value is accepted even if `models` is a symlink outside
    // the vault: it is the default contract (benchmarks/models on another
    // disk).
    if resolve_lenient(&default).is_some_and(|canonical| canonical == resolved) {
        if log_fallback {
            debug!("canonical MODEL_DIR: {raw}");
        }
        return Ok(default);
    }
    if !resolved.starts_with(&root) {
        return Err(WizardError::PhaseFailed);
    }
    if log_fallback {
        debug!("MODEL_DIR: {}", resolved.display());
    }
    Ok(resolved)
}

/// `environment.MODEL_DIR` from managed server; `None` covers missing,
/// broken JSON and any form that is not a string (fallback to default).
fn configured(vault: &Path) -> Option<String> {
    let bytes = std::fs::read(vault.join(OPENCODE_JSON)).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    doc.get("mcp")?
        .get("servers")?
        .get(MANAGED_RAG)?
        .get("environment")?
        .get(MODEL_DIR_ENV)?
        .as_str()
        .map(str::to_owned)
}

/// `canonicalize` the existing prefix (follows directory symlinks) + the
/// rest as is; a dangling link is followed by hand because `canonicalize`
/// fails and a symlink escape cannot pass the B′ border.
fn resolve_lenient(path: &Path) -> Option<PathBuf> {
    resolve_bounded(path, 40)
}

fn resolve_bounded(path: &Path, depth: u8) -> Option<PathBuf> {
    let mut cursor = path.to_path_buf();
    let mut tail: Vec<OsString> = Vec::new();
    loop {
        if let Ok(mut resolved) = cursor.canonicalize() {
            for name in tail.iter().rev() {
                resolved.push(name);
            }
            return Some(resolved);
        }
        let meta = std::fs::symlink_metadata(&cursor);
        if meta.is_ok_and(|meta| meta.file_type().is_symlink()) {
            if depth == 0 {
                return None;
            }
            let target = std::fs::read_link(&cursor).ok()?;
            let mut next = if target.is_absolute() {
                target
            } else {
                cursor.parent()?.join(target)
            };
            for name in tail.iter().rev() {
                next.push(name);
            }
            return resolve_bounded(&next, depth - 1);
        }
        let name = cursor.file_name()?.to_os_string();
        tail.push(name);
        cursor = cursor.parent()?.to_path_buf();
    }
}

#[cfg(test)]
mod tests {
    use super::{default_dir, resolve};
    use crate::domain::WizardError;
    use std::path::{Path, PathBuf};

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    fn write_config(vault: &Path, model_dir: &str) {
        let body = format!(
            "{{\"mcp\":{{\"servers\":{{\"tepochcalli-rag\":{{\"environment\":\
             {{\"MODEL_DIR\":\"{model_dir}\"}}}}}}}}}}\n"
        );
        std::fs::write(vault.join("opencode.json"), body).expect("opencode.json");
    }

    /// With no `opencode.json` (or with broken JSON) the default rules, with no failure.
    #[test]
    fn absent_or_broken_config_falls_back_to_the_default() {
        let vault = tmp();
        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
        std::fs::write(vault.path().join("opencode.json"), b"{not json").expect("broken");
        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
    }

    /// Relative to the vault and existing ⇒ returned resolved (absolute) inside.
    #[test]
    fn relative_override_inside_the_vault_is_used() {
        let vault = tmp();
        write_config(vault.path(), "custom-models");
        let root = vault.path().canonicalize().expect("canonical vault");
        assert_eq!(resolve(vault.path()), Ok(root.join("custom-models")));
    }

    /// `..` is a declared escape: typed error before touching disk.
    #[test]
    fn parent_dir_segments_are_rejected() {
        let vault = tmp();
        write_config(vault.path(), "../fuera");
        assert_eq!(resolve(vault.path()), Err(WizardError::PhaseFailed));
    }

    /// An absolute path outside the vault is also B′: typed error.
    #[test]
    fn absolute_override_outside_the_vault_is_rejected() {
        let vault = tmp();
        let outside = tmp();
        write_config(vault.path(), &outside.path().display().to_string());
        assert_eq!(resolve(vault.path()), Err(WizardError::PhaseFailed));
    }

    /// Default symlinked to another disk: accepted and the default is returned
    /// UNRESOLVED, which is the path `HF_HOME` must preserve.
    #[cfg(unix)]
    #[test]
    fn symlinked_default_is_accepted_unresolved() {
        use std::os::unix::fs::symlink;

        let vault = tmp();
        let outside = tmp();
        std::fs::create_dir_all(vault.path().join(".tepochcalli")).expect("runtime");
        symlink(outside.path(), vault.path().join(".tepochcalli/models")).expect("symlink");
        write_config(vault.path(), ".tepochcalli/models");

        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
        assert_eq!(
            resolve(vault.path()).expect("default"),
            vault.path().join(".tepochcalli/models"),
            "the link's path is not resolved"
        );
    }

    /// Non-string or absent value in the managed entry ⇒ default.
    #[test]
    fn non_string_model_dir_falls_back_to_the_default() {
        let vault = tmp();
        std::fs::write(
            vault.path().join("opencode.json"),
            b"{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{\"environment\":{\"MODEL_DIR\":7}}}}}",
        )
        .expect("opencode.json");
        let fallback: PathBuf = default_dir(vault.path());
        assert_eq!(resolve(vault.path()), Ok(fallback));
    }
}
