//! I5: writes the index metadata and leaves the index to the harness.
//!
//! The harness builds the index on demand now (`index_refresh`), so the only
//! observable job of this stage is the `{model, dims, revision}` sidecar that
//! `resume`, rollback, `reindex` and `swap` read back. The proof that no
//! Python runs is a real `venv/bin/python` fixture that fails if anybody
//! executes it.

mod common;

use std::path::{Path, PathBuf};

use tepochcalli::application::phase7::{run_phase7, Phase7Report};
use tepochcalli::application::Phase6Report;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for T12 fixtures")
}

/// Vault with the two I1 placeholders (D22): I5 must leave them untouched.
fn vault_with_placeholders() -> tempfile::TempDir {
    let vault = tmp();
    let dir = vault.path().join("00-resources");
    std::fs::create_dir_all(&dir).expect("00-resources fixture");
    std::fs::write(dir.join("ejemplo.md"), "# Ejemplo\n").expect("md placeholder fixture");
    std::fs::write(dir.join("ejemplo.pdf"), b"%PDF-1.4 placeholder\n").expect("pdf placeholder");
    vault
}

fn path1_report() -> Phase6Report {
    Phase6Report {
        provider: "local".to_string(),
        model: Some("paraphrase-multilingual-MiniLM-L12-v2".to_string()),
        revision: Some("e8f8c211226b894fcb81acc59f3b34ba3efd5f42".to_string()),
        device: Some("cpu".to_string()),
        vendor: None,
        dims: Some(384),
        rss_peak_bytes: Some(650_000_000),
        api_base: None,
        last_probe: None,
    }
}

fn path5_report() -> Phase6Report {
    Phase6Report {
        provider: "none".to_string(),
        model: None,
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        api_base: None,
        last_probe: None,
    }
}

fn index_meta(vault: &Path) -> PathBuf {
    vault
        .join(".tepochcalli")
        .join("db")
        .join("index-meta.json")
}

/// Interpreter fixture that leaves a marker and fails when executed: if I5
/// (or anything under it) spawns the flow, the marker appears and the stage
/// fails. The marker path travels in the script, not in the vault.
#[cfg(unix)]
fn failing_python(vault: &Path, marker: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let python = vault.join(".tepochcalli/venv/bin/python");
    std::fs::create_dir_all(python.parent().expect("venv bin parent")).expect("venv fixture dir");
    let script = format!("#!/bin/sh\necho spawn >> '{}'\nexit 1\n", marker.display());
    std::fs::write(&python, script).expect("venv python fixture");
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
        .expect("fake python executable");
    python
}

#[cfg(unix)]
#[test]
fn i5_never_executes_the_venv_interpreter_and_persists_the_metadata() {
    let vault = vault_with_placeholders();
    let marker = tmp();
    let marker_path = marker.path().join("spawned");
    failing_python(vault.path(), &marker_path);

    let report: Phase7Report =
        run_phase7(vault.path(), &path1_report()).expect("I5 must succeed with no index");

    assert!(
        !marker_path.exists(),
        "I5 must not spawn the flow CLI (the interpreter would have failed)"
    );
    assert!(report.build_deferred, "el índice lo construye el harness");
    assert_eq!((report.scanned, report.indexed), (0, 0));
    assert_eq!(report.elapsed_ms, 0, "sin tiempo de indexación inventado");
    assert_eq!(
        report.model.as_deref(),
        Some("paraphrase-multilingual-MiniLM-L12-v2")
    );
    assert_eq!(report.dims, Some(384));

    // Model + dims + revision land in the sidecar (I5 pins name + SHA for
    // the mismatch guard, ADR-023 §4.5).
    let meta = std::fs::read_to_string(index_meta(vault.path())).expect("index metadata written");
    assert!(
        meta.contains("paraphrase-multilingual-MiniLM-L12-v2"),
        "got:\n{meta}"
    );
    assert!(meta.contains("384"), "got:\n{meta}");
    assert!(
        meta.contains("e8f8c211226b894fcb81acc59f3b34ba3efd5f42"),
        "revision pins the snapshot SHA, got:\n{meta}"
    );

    // The placeholders survive untouched: nothing indexed here.
    assert!(vault
        .path()
        .join("00-resources")
        .join("ejemplo.md")
        .is_file());
    assert!(vault
        .path()
        .join("00-resources")
        .join("ejemplo.pdf")
        .is_file());
}

#[test]
fn i5_second_run_rewrites_the_same_sidecar_without_temp_leaks() {
    let vault = vault_with_placeholders();

    run_phase7(vault.path(), &path1_report()).expect("first I5 must succeed");
    let first = std::fs::read(index_meta(vault.path())).expect("metadata after first run");
    run_phase7(vault.path(), &path1_report()).expect("second I5 must succeed");
    let second = std::fs::read(index_meta(vault.path())).expect("metadata after second run");

    assert_eq!(first, second, "metadata must be byte-identical");
    assert!(
        !vault
            .path()
            .join(".tepochcalli")
            .join("db")
            .join("index-meta.json.tmp")
            .exists(),
        "no temp file may leak after the atomic rename"
    );
}

#[test]
fn i5_path5_skips_everything_without_spawning() {
    let vault = vault_with_placeholders();

    let report: Phase7Report =
        run_phase7(vault.path(), &path5_report()).expect("path 5 must skip I5 cleanly");

    assert!(report.build_deferred);
    assert_eq!(report.model, None);
    assert_eq!(report.dims, None);
    assert!(
        !vault.path().join(".tepochcalli").join("db").exists(),
        "skipped I5 must not create any index dir"
    );
}

#[test]
fn i5_external_provider_persists_model_with_null_dims_and_null_revision() {
    // Path 4 (`litellm`) has no gate-measured dims: the sidecar records the
    // model with `dims: null` for the mismatch guard to interpret.
    let vault = vault_with_placeholders();
    let path4 = Phase6Report {
        provider: "litellm".to_string(),
        model: Some("openai/text-embedding-3-small".to_string()),
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        api_base: None,
        last_probe: None,
    };

    let report: Phase7Report =
        run_phase7(vault.path(), &path4).expect("path 4 must persist its metadata");
    assert!(report.build_deferred);
    assert_eq!(report.dims, None);

    let meta = std::fs::read_to_string(index_meta(vault.path())).expect("index metadata written");
    assert!(
        meta.contains("openai/text-embedding-3-small"),
        "got:\n{meta}"
    );
    assert!(
        meta.contains("\"dims\":null") && meta.contains("\"revision\":null"),
        "dims and revision must be explicit null, got:\n{meta}"
    );
}
