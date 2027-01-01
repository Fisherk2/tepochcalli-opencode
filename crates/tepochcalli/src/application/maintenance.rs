//! T17: `remove` (H8) + the shared fs-error mapping.
//!
//! Orchestrator over ports only — never `adapters/`. `remove` removes
//! `.opencode/`, `MODEL_DIR` and `.tepochcalli/` in R order (S6), backing up
//! nothing, and is idempotent. Rebuilding the index after an embedder change
//! is the harness's `index_refresh()` MCP tool, not a wizard subcommand.

use std::path::Path;

use crate::domain::{CancelToken, WizardError};
use crate::ports::Ui;

use super::installer::RUNTIME_DIR;
use super::phase8::OPENCODE_JSON;
use super::remove_stages::run_remove_stages;

pub use super::remove_stages::UninstallReport;

/// `.tepochcalli/` (runtime) is one of the three H8 scopes; the two others
/// are the harness root and its registration file.
pub const UNINSTALL_SCOPES: [&str; 3] = [".opencode", RUNTIME_DIR, OPENCODE_JSON];

/// H8 scope: remove `.opencode/`, `opencode.json`, `MODEL_DIR` and the rest of
/// `.tepochcalli/` in R order (R1 list, R2 harness, R3 models, R4 runtime) — and
/// NOTHING else (`AGENTS.md`, the notes, the trays, `10-templates/` and `.obsidian/`
/// survive by construction: they are never enumerated). Each managed entry is renamed
/// into `<vault>/.tepochcalli-staging/` (O(1), no copy) and the staging is deleted.
/// Absent scopes ⇒ no-op `Ok` (idempotence). There is no backup: V-18 never promises a
/// restore.
pub fn run_uninstall(ui: &dyn Ui, vault: &Path) -> Result<UninstallReport, WizardError> {
    run_uninstall_with_cancel(ui, vault, &CancelToken::new())
}

/// Same as [`run_uninstall`], with root composition token (SIGINT): cancel
/// before rename doesn't touch anything; In the middle of the erase, the
/// staging is left for the next run (ADR-022 §2), which ends it with
/// "Finish removal" (R3–R4).
pub fn run_uninstall_with_cancel(
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<UninstallReport, WizardError> {
    run_remove_stages(ui, vault, cancel)
}

/// ENOSPC is `DiskFull` (30), not `PermissionDenied` (31): the T7 convention
/// mapped all error to permission and lied about a full disk. The T19 delete
/// helper reuses this same mapping. An `EXDEV` (e.g. `MODEL_DIR` on another
/// device) is also not a permit: it travels as `PhaseFailed` with the detail
/// “other filesystem”.
pub(crate) fn map_fs(err: std::io::Error) -> WizardError {
    match err.kind() {
        std::io::ErrorKind::StorageFull => WizardError::DiskFull,
        std::io::ErrorKind::CrossesDevices => {
            crate::domain::error::stash_phase_detail(
                "EXDEV".to_string(),
                "rename cannot cross filesystems: the destination is on another filesystem",
            );
            WizardError::PhaseFailed
        }
        _ => WizardError::PermissionDenied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_errors_map_disk_full_apart_from_permission() {
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::StorageFull)),
            WizardError::DiskFull
        );
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            WizardError::PermissionDenied
        );
    }

    #[test]
    fn fs_cross_device_is_not_reported_as_permission() {
        assert_eq!(
            map_fs(std::io::Error::from(std::io::ErrorKind::CrossesDevices)),
            WizardError::PhaseFailed
        );
        let detail = crate::domain::error::take_phase_detail().expect("EXDEV leaves a detail");
        assert!(detail.tail.contains("filesystem"), "{detail:?}");
    }

    #[test]
    fn config_value_returns_some_empty_for_an_empty_value() {
        use super::super::text::config_value;
        // Deliberate divergence from `failure::config_value` (returning
        // `None` via filter): here the value is the model/provider, not a
        // secreto a borrar.
        assert_eq!(config_value("model = \"\"\n", "model").as_deref(), Some(""));
    }
}
