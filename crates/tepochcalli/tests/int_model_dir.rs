//! `MODEL_DIR` del `opencode.json` gobierna el wizard (ADR-023 §4.3): R3
//! borra el directorio del override, no el default.
//!
//! Tier `int_`: FS real (`tempfile`) + `TapUi`; sin proceso.

mod common;

use std::path::Path;

use common::TapUi;
use tepochcalli::application::maintenance::run_uninstall;
use tepochcalli::application::model_dir::{default_dir, resolve};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, body).expect("file");
}

/// Sin `opencode.json` el wizard usa el default canónico.
#[test]
fn resolve_defaults_when_the_config_is_absent() {
    let vault = tmp();
    assert_eq!(
        resolve(vault.path()).expect("default"),
        default_dir(vault.path())
    );
}

/// El override gobierna el layout del snapshot (I2) y el listado (C1/D1/R1).
#[test]
fn resolved_override_drives_listing_and_snapshot_layout() {
    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let vault = tmp();
    write(
        vault.path(),
        "opencode.json",
        "{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{\"environment\":\
         {\"MODEL_DIR\":\"custom-models\"}}}}}",
    );
    let base = resolve(vault.path()).expect("override");
    write(
        vault.path(),
        &format!("custom-models/BAAI__bge-m3@{SHA}/config.json"),
        "{}\n",
    );

    let names: Vec<String> = tepochcalli::application::model_download::snapshot_names(&base)
        .into_iter()
        .collect();
    assert_eq!(names, vec![format!("BAAI__bge-m3@{SHA}")]);
    assert_eq!(
        tepochcalli::application::model_download::snapshot_dir(&base, "BAAI/bge-m3", SHA),
        base.join(format!("BAAI__bge-m3@{SHA}"))
    );
}

/// R3 borra el directorio del override (fuera de `.tepochcalli/`), no el
/// default que el vault nunca usó.
#[test]
fn remove_deletes_the_override_models_dir_not_the_default() {
    let vault = tmp();
    write(
        vault.path(),
        "opencode.json",
        "{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{\"environment\":\
         {\"MODEL_DIR\":\"custom-models\"}}}}}",
    );
    write(vault.path(), ".opencode/agents/x.md", "# x\n");
    write(
        vault.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\n",
    );
    write(
        vault.path(),
        "custom-models/slug@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/config.json",
        "{}\n",
    );

    let ui = TapUi::new(vec![], vec![]);
    run_uninstall(&ui, vault.path()).expect("remove");

    assert!(
        !vault.path().join("custom-models").exists(),
        "R3 borró el MODEL_DIR del override"
    );
    assert!(!vault.path().join(".opencode").exists());
    assert!(!vault.path().join(".tepochcalli").exists());
}
