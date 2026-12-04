//! F7 index metadata: record `{model, dims}` and leave the index to the harness.
//!
//! F7 used to run the flow CLI `refresh` mid-install: a fresh Python that
//! imported cocoindex + torch and loaded the embedding model even with zero
//! files to hash. The harness now builds the index on demand
//! (`index_refresh`), so this phase only writes
//! `.tepochcalli/db/index-meta.json` (atomically, temp + rename) with the
//! embedder `Phase6Report` already measured — `resume` (F7 done ⇔ sidecar
//! exists), rollback, `reindex` and `swap` keep reading it back.
//!
//! Path 5 (`provider == "none"`, degraded install) writes nothing: without an
//! embedder no index will ever exist, so there is no metadata to name.

use std::path::{Path, PathBuf};

use crate::domain::{Provider, WizardError};

use super::embedder_menu::Phase6Report;
use super::installer::{set_user_private, RUNTIME_DIR};
use super::text::json_escape;

/// Index dir holding LanceDB plus the metadata sidecar.
const DB_DIR: &str = "db";
/// Sidecar with the embedder that produced the index (T17 reads it back).
const INDEX_META_FILE: &str = "index-meta.json";

/// What F7 established: no refresh counts (the harness indexes) plus the
/// embedder the future index must belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase7Report {
    /// Entries visited by the pass: always 0, F7 no longer walks the vault.
    pub scanned: u64,
    /// Files whose chunks were (re)written: always 0 (harness-owned).
    pub indexed: u64,
    /// Visited entries that needed no rewrite: always 0 (harness-owned).
    pub skipped: u64,
    /// Pass duration in milliseconds: always 0 — nothing is indexed here.
    pub elapsed_ms: u64,
    /// Embedder that produced the index (`None` for the path-5 skip).
    pub model: Option<String>,
    /// Its vector width (`None` for path 5 and the external-API path).
    pub dims: Option<u32>,
    /// `true`: the index build was deferred to the harness (`index_refresh`).
    pub build_deferred: bool,
}

/// F7: persist `{model, dims}` for the index the harness will build on demand.
pub fn run_phase7(vault: &Path, phase6: &Phase6Report) -> Result<Phase7Report, WizardError> {
    // Path 5 has no embedder: no index will ever exist, so no sidecar either.
    if phase6.provider != Provider::None.as_str() {
        write_index_meta(vault, phase6.model.as_deref(), phase6.dims)?;
    }
    Ok(Phase7Report {
        scanned: 0,
        indexed: 0,
        skipped: 0,
        elapsed_ms: 0,
        model: phase6.model.clone(),
        dims: phase6.dims,
        build_deferred: true,
    })
}

/// Vault-absolute metadata sidecar path (T14 artifact check + compensation).
#[must_use]
pub fn index_meta_path(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(DB_DIR).join(INDEX_META_FILE)
}

/// F7 compensation (T14): remove the metadata sidecar (+ its temp). The index
/// dir itself stays when other passes wrote it; placeholders and user files
/// are never touched; missing files are a no-op.
pub fn compensate_phase7(vault: &Path) {
    let meta = index_meta_path(vault);
    let _ = std::fs::remove_file(&meta);
    let _ = std::fs::remove_file(meta.with_extension("json.tmp"));
}

/// Temp file + rename: a failed write never leaves half a sidecar, and an
/// interrupted F7 never corrupts the metadata a previous pass wrote.
/// Shared with maintenance (F7 parity): the bytes and constants are the same
/// for both write paths — maintenance passes `Some(model)`, F7 may pass
/// `None` (external-API path).
pub(super) fn write_index_meta(
    vault: &Path,
    model: Option<&str>,
    dims: Option<u32>,
) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention;
    // T15 refines the panel).
    let dir = vault.join(RUNTIME_DIR).join(DB_DIR);
    std::fs::create_dir_all(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let model_json = model
        .map(|name| format!("\"{}\"", json_escape(name)))
        .unwrap_or_else(|| "null".to_string());
    let dims_json = dims
        .map(|width| width.to_string())
        .unwrap_or_else(|| "null".to_string());
    let body = format!("{{\"model\":{model_json},\"dims\":{dims_json}}}\n");
    let tmp = dir.join(format!("{INDEX_META_FILE}.tmp"));
    std::fs::write(&tmp, body).map_err(|_| WizardError::PermissionDenied)?;
    set_user_private(&tmp)?;
    std::fs::rename(&tmp, dir.join(INDEX_META_FILE)).map_err(|_| WizardError::PermissionDenied)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::text::{json_raw, json_u64};
    use super::*;

    #[test]
    fn f7_persists_the_embedder_and_defers_the_build_to_the_harness() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let phase6 = Phase6Report {
            provider: "local".to_string(),
            model: Some("org/model".to_string()),
            revision: Some("a".repeat(40)),
            device: Some("cpu".to_string()),
            dims: Some(384),
            rss_peak_bytes: Some(1),
        };
        let report = match run_phase7(vault.path(), &phase6) {
            Ok(report) => report,
            Err(err) => panic!("F7 sin índice no puede fallar: {err:?}"),
        };
        assert_eq!((report.scanned, report.indexed, report.skipped), (0, 0, 0));
        assert_eq!(
            report.elapsed_ms, 0,
            "no se inventa un tiempo de indexación"
        );
        assert!(report.build_deferred, "el índice lo construye el harness");
        assert_eq!(report.model.as_deref(), Some("org/model"));
        assert_eq!(report.dims, Some(384));
        // El sidecar sigue existiendo: `resume`, rollback, reindex y swap lo leen.
        let body = match std::fs::read_to_string(index_meta_path(vault.path())) {
            Ok(body) => body,
            Err(err) => panic!("leer el sidecar: {err}"),
        };
        assert_eq!(body, "{\"model\":\"org/model\",\"dims\":384}\n");
    }

    #[test]
    fn f7_path5_writes_no_sidecar_and_no_index_dir() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let phase6 = Phase6Report {
            provider: "none".to_string(),
            model: None,
            revision: None,
            device: None,
            dims: None,
            rss_peak_bytes: None,
        };
        let report = match run_phase7(vault.path(), &phase6) {
            Ok(report) => report,
            Err(err) => panic!("la ruta 5 no puede fallar: {err:?}"),
        };
        assert!(report.build_deferred);
        assert!(!index_meta_path(vault.path()).exists(), "sin sidecar");
        assert!(
            !vault.path().join(RUNTIME_DIR).join(DB_DIR).exists(),
            "sin embedder no se crea el directorio del índice"
        );
    }

    #[test]
    fn write_index_meta_escapes_the_model_and_writes_valid_json() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        const RAW: &str = "org/weird\"name\\v2";
        if let Err(err) = write_index_meta(vault.path(), Some(RAW), Some(384)) {
            panic!("write_index_meta: {err:?}");
        }
        let body = match std::fs::read_to_string(index_meta_path(vault.path())) {
            Ok(body) => body,
            Err(err) => panic!("leer el sidecar: {err}"),
        };
        assert_eq!(
            body,
            "{\"model\":\"org/weird\\\"name\\\\v2\",\"dims\":384}\n"
        );
        assert_eq!(json_raw(&body, "model"), Some("org/weird\\\"name\\\\v2"));
        assert_eq!(json_u64(&body, "dims"), Some(384));
    }

    /// El sidecar lleva el model id en claro: usuario-privado aunque la
    /// umask del proceso sea abierta (L2-1).
    #[cfg(unix)]
    #[test]
    fn write_index_meta_leaves_the_sidecar_user_private() {
        use std::os::unix::fs::PermissionsExt;
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        if let Err(err) = write_index_meta(vault.path(), Some("org/model"), Some(384)) {
            panic!("write_index_meta: {err:?}");
        }
        let Ok(meta) = std::fs::metadata(index_meta_path(vault.path())) else {
            panic!("el sidecar debe existir tras write_index_meta");
        };
        let mode = meta.permissions().mode();
        assert_eq!(mode & 0o077, 0, "sin rwx para grupo/otros, mode {mode:o}");
    }
}
