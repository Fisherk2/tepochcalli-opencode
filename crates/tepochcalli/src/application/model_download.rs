//! Downloading models via HuggingFace CLI (S2, ADR-023 §4.4): facade.
//!
//! The code lives in two sibling modules per line threshold
//! (`docs/CODE_STYLE.md`, which no longer supports 704): `hf_cli` (pin, argv
//! of the three subprocesses and their parsers) and `snapshots` (layout
//! `<slug>@<sha>`, materialization and purge). This file only preserves the
//! public `model_download::…` paths that were already used by the callers;
//! does not add behavior.

pub use super::hf_cli::{
    download_argv, dry_run_argv, dry_run_total_bytes, models_info_argv, resolve_head_sha,
    resolve_uvx, run_download, DownloadSpec, EXCLUDE_GLOBS, HF_PIN,
};
pub(super) use super::snapshots::MODEL_CACHE_DIR;
pub use super::snapshots::{
    model_slug, purge_new_snapshots, retain_complete_purge_new, snapshot_dir,
    snapshot_is_materialized, snapshot_names, snapshot_prefix,
};
