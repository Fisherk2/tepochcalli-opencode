//! I5 index metadata: record `{model, dims, revision}` and leave the index to the harness.
//!
//! I5 used to run the flow CLI `refresh` mid-install: a fresh Python that
//! imported cocoindex + torch and loaded the embedding model even with zero
//! files to hash. The harness now builds the index on demand
//! (`index_refresh`), so this phase only writes
//! `.tepochcalli/db/index-meta.json` (atomically, temp + rename) with the
//! embedder `Phase6Report` already measured — `resume` (I5 done ⇔ sidecar
//! exists), rollback and `reindex` keep reading it back.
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

/// What I5 established: no refresh counts (the harness indexes) plus the
/// embedder the future index must belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase7Report {
    /// Entries visited by the pass: always 0, I5 no longer walks the vault.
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

/// I5: persist `{model, dims, revision}` for the index the harness will build on demand.
pub fn run_phase7(vault: &Path, phase6: &Phase6Report) -> Result<Phase7Report, WizardError> {
    // Path 5 has no embedder: no index will ever exist, so no sidecar either.
    if phase6.provider != Provider::None.as_str() {
        write_index_meta(
            vault,
            phase6.model.as_deref(),
            phase6.dims,
            phase6.revision.as_deref(),
        )?;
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

/// I5 compensation (T14): remove the metadata sidecar (+ its temp), then
/// the `db/` dir itself when nothing else remains. This fn receives no
/// snapshot, and the dir it can remove here is exactly the one `run_phase7`
/// created holding only that sidecar (the deferred build writes nothing
/// else during install): empty ⇒ created by I5 (or already empty) ⇒ it
/// goes; any other content — a pre-existing index, placeholders, user
/// files — keeps the dir untouched (`remove_dir` refuses non-empty dirs).
/// The total rollback (`rollback_install`, runtime not pre-existing) still
/// removes the whole runtime recursively. Missing files are a no-op.
pub fn compensate_phase7(vault: &Path) {
    let meta = index_meta_path(vault);
    let _ = std::fs::remove_file(&meta);
    let _ = std::fs::remove_file(meta.with_extension("json.tmp"));
    if let Some(dir) = meta.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Temp file + rename: a failed write never leaves half a sidecar, and an
/// interrupted I5 never corrupts the metadata a previous pass wrote.
/// Shared with maintenance (I5 parity): the bytes and constants are the same
/// for both write paths — maintenance passes `Some(model)`, I5 may pass
/// `None` (external-API path). `revision` is the 40-hex pin (ADR-023 §4.5):
/// the mismatch compares by name + SHA, never by name alone.
pub(super) fn write_index_meta(
    vault: &Path,
    model: Option<&str>,
    dims: Option<u32>,
    revision: Option<&str>,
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
    let revision_json = revision
        .map(|sha| format!("\"{}\"", json_escape(sha)))
        .unwrap_or_else(|| "null".to_string());
    let body =
        format!("{{\"model\":{model_json},\"dims\":{dims_json},\"revision\":{revision_json}}}\n");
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
    fn i5_persists_the_embedder_and_defers_the_build_to_the_harness() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let phase6 = Phase6Report {
            provider: "local".to_string(),
            model: Some("org/model".to_string()),
            revision: Some("a".repeat(40)),
            device: Some("cpu".to_string()),
            vendor: None,
            dims: Some(384),
            rss_peak_bytes: Some(1),
            api_base: None,
            last_probe: None,
        };
        let report = match run_phase7(vault.path(), &phase6) {
            Ok(report) => report,
            Err(err) => panic!("I5 sin índice no puede fallar: {err:?}"),
        };
        assert_eq!((report.scanned, report.indexed, report.skipped), (0, 0, 0));
        assert_eq!(
            report.elapsed_ms, 0,
            "no se inventa un tiempo de indexación"
        );
        assert!(report.build_deferred, "el índice lo construye el harness");
        assert_eq!(report.model.as_deref(), Some("org/model"));
        assert_eq!(report.dims, Some(384));
        // El sidecar sigue existiendo: `resume`, rollback y reindex lo leen.
        let body = match std::fs::read_to_string(index_meta_path(vault.path())) {
            Ok(body) => body,
            Err(err) => panic!("leer el sidecar: {err}"),
        };
        let revision = "a".repeat(40);
        assert_eq!(
            body,
            format!("{{\"model\":\"org/model\",\"dims\":384,\"revision\":\"{revision}\"}}\n")
        );
    }

    #[test]
    fn i5_path5_writes_no_sidecar_and_no_index_dir() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let phase6 = Phase6Report {
            provider: "none".to_string(),
            model: None,
            revision: None,
            device: None,
            vendor: None,
            dims: None,
            rss_peak_bytes: None,
            api_base: None,
            last_probe: None,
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
    fn write_index_meta_escapes_the_model_and_writes_valid_json_with_revision() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        const RAW: &str = "org/weird\"name\\v2";
        if let Err(err) = write_index_meta(
            vault.path(),
            Some(RAW),
            Some(384),
            Some("b".repeat(40).as_str()),
        ) {
            panic!("write_index_meta: {err:?}");
        }
        let body = match std::fs::read_to_string(index_meta_path(vault.path())) {
            Ok(body) => body,
            Err(err) => panic!("leer el sidecar: {err}"),
        };
        let revision = "b".repeat(40);
        assert_eq!(
            body,
            format!("{{\"model\":\"org/weird\\\"name\\\\v2\",\"dims\":384,\"revision\":\"{revision}\"}}\n")
        );
        assert_eq!(json_raw(&body, "model"), Some("org/weird\\\"name\\\\v2"));
        assert_eq!(json_u64(&body, "dims"), Some(384));
        assert_eq!(json_raw(&body, "revision"), Some(revision.as_str()));
    }

    #[test]
    fn i5_compensation_removes_the_db_dir_this_run_created() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let phase6 = Phase6Report {
            provider: "local".to_string(),
            model: Some("org/model".to_string()),
            revision: Some("a".repeat(40)),
            device: Some("cpu".to_string()),
            vendor: None,
            dims: Some(384),
            rss_peak_bytes: Some(1),
            api_base: None,
            last_probe: None,
        };
        if let Err(err) = run_phase7(vault.path(), &phase6) {
            panic!("run_phase7: {err:?}");
        }
        let db = vault.path().join(RUNTIME_DIR).join(DB_DIR);
        assert!(db.is_dir(), "run_phase7 creó db/");
        compensate_phase7(vault.path());
        assert!(!index_meta_path(vault.path()).exists(), "sin sidecar");
        assert!(!db.exists(), "el db/ creado por esta corrida desaparece");
    }

    #[test]
    fn i5_compensation_keeps_a_pre_existing_db_with_content() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let db = vault.path().join(RUNTIME_DIR).join(DB_DIR);
        std::fs::create_dir_all(&db).expect("db preexistente");
        std::fs::write(db.join("sentinel.txt"), "índice previo\n".as_bytes()).expect("sentinel");
        std::fs::write(db.join(INDEX_META_FILE), b"{}\n").expect("sidecar previo");
        compensate_phase7(vault.path());
        assert!(
            !index_meta_path(vault.path()).exists(),
            "el sidecar se retira"
        );
        assert_eq!(
            std::fs::read(db.join("sentinel.txt")).expect("sentinel"),
            "índice previo\n".as_bytes(),
            "un db/ preexistente con contenido no se toca"
        );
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
        if let Err(err) = write_index_meta(vault.path(), Some("org/model"), Some(384), None) {
            panic!("write_index_meta: {err:?}");
        }
        let Ok(meta) = std::fs::metadata(index_meta_path(vault.path())) else {
            panic!("el sidecar debe existir tras write_index_meta");
        };
        let mode = meta.permissions().mode();
        assert_eq!(mode & 0o077, 0, "sin rwx para grupo/otros, mode {mode:o}");
    }
}
