//! Descarga de modelos vía CLI de HuggingFace (S2, ADR-023 §4.4): fachada.
//!
//! El código vive en dos módulos hermanos por umbral de líneas
//! (`docs/CODE_STYLE.md`, que ya no admite 704): `hf_cli` (pin, argv de los
//! tres subprocesos y sus parsers) y `snapshots` (layout `<slug>@<sha>`,
//! materialización y purga). Este fichero solo conserva las rutas públicas
//! `model_download::…` que ya usaban los llamadores; no añade comportamiento.

pub use super::hf_cli::{
    download_argv, dry_run_argv, dry_run_total_bytes, models_info_argv, resolve_head_sha,
    resolve_uvx, run_download, DownloadSpec, EXCLUDE_GLOBS, HF_PIN,
};
pub(super) use super::snapshots::MODEL_CACHE_DIR;
pub use super::snapshots::{
    model_slug, models_base_dir, purge_new_snapshots, retain_complete_purge_new, snapshot_dir,
    snapshot_is_materialized, snapshot_names, snapshot_prefix,
};
