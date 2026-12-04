//! `PayloadSource`: where the vault payload comes from.

use std::path::{Path, PathBuf};

use crate::domain::{CancelToken, WizardError};

/// What a merge wrote vs. left untouched (pre-existing user files,
/// `.obsidian/`, symlinks). Paths are absolute under the vault `dest`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Files newly written by this merge (basis of `.install-intent`).
    pub written: Vec<PathBuf>,
    /// Files left byte-intact ("ya estaba") or skipped by policy.
    pub skipped: Vec<PathBuf>,
}

/// Materializes the workspace payload: `LocalPayload` serving the tree
/// embedded in the wheel (default) or `--payload`, and `ReleasePayload` for
/// the explicit `--payload-url` override.
pub trait PayloadSource {
    /// Copy/extract the payload under `dest`, never overwriting an existing
    /// file; return written + skipped.
    fn materialize_report(&self, dest: &Path) -> Result<MergeReport, WizardError>;
    /// Copy ONLY the entries whose first component is in `scopes` into `dest`
    /// (an empty staging dir), skipping `excludes` and `.obsidian/`. No merge
    /// semantics: the destination is staging, published later by `rename`.
    fn stage_scopes(
        &self,
        dest: &Path,
        scopes: &[&str],
        excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError>;
}
