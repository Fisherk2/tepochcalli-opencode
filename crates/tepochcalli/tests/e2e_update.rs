//! H7 `update` end to end: the binary is spawned against a real vault.
//!
//! Pins the user-visible contract: exactly 5 scopes are published by
//! staging + rename (no `.bak`), `.obsidian/`, `00-resources/`, `10-templates/`
//! and the runtime artifacts survive, and a second run is a no-op.

mod common;

use std::path::{Path, PathBuf};
use std::process::Stdio;

use common::helpers::bin;
use common::helpers::write_rel;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the H7 fixtures")
}

fn read(root: &Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).expect("fixture read")
}

/// Payload fixture: the 5 scopes plus out-of-scope trees the update must
/// never copy (`00-resources/`, `10-templates/`, `.obsidian/`).
fn payload_fixture() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), ".opencode/agents/itzamna.md", "nuevo agente\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".gitignore", "*.bak\n");
    write_rel(dir.path(), "opencode.json", "{\"nuevo\": true}\n");
    write_rel(dir.path(), "AGENTS.md", "# AGENTS nuevo\n");
    write_rel(dir.path(), "00-resources/ejemplo.md", "# placeholder\n");
    write_rel(dir.path(), "10-templates/base.md", "# plantilla\n");
    write_rel(dir.path(), ".obsidian/app.json", "{}\n");
    dir
}

/// Vault fixture: old payload files + user material + runtime artifacts.
fn vault_fixture() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), ".opencode/agents/itzamna.md", "viejo agente\n");
    write_rel(dir.path(), ".opencode/skills/vieja/SKILL.md", "solo aquí\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.0.9\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/venv/bin/python", "fake-python\n");
    write_rel(dir.path(), ".tepochcalli/db/chunks.lance", "indice\n");
    write_rel(dir.path(), ".gitignore", "/venv\n");
    write_rel(dir.path(), "opencode.json", "{\"viejo\": true}\n");
    write_rel(dir.path(), "AGENTS.md", "# AGENTS viejo\n");
    write_rel(dir.path(), "00-resources/nota.md", "# mi nota\n");
    write_rel(dir.path(), "10-templates/mia.md", "# mi plantilla\n");
    write_rel(dir.path(), ".obsidian/app.json", "{\"theme\": \"dark\"}\n");
    dir
}

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read fixture tree")
            .map(|entry| entry.expect("dir entry").path())
            .collect();
        names.sort();
        for path in names {
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .expect("rel path")
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn no_bak(root: &Path) -> bool {
    !snapshot(root).iter().any(|(rel, _)| rel.ends_with(".bak"))
}

fn run_update(vault: &Path, payload: &Path) -> std::process::Output {
    bin()
        .args([
            "update",
            "--vault",
            vault.to_str().expect("utf8 tmp"),
            "--payload",
            payload.to_str().expect("utf8 tmp"),
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary")
}

#[test]
fn update_publishes_the_five_scopes_and_keeps_everything_else() {
    let vault = vault_fixture();
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 1. Los 5 alcances quedan con el contenido del payload.
    assert_eq!(read(vault.path(), "AGENTS.md"), "# AGENTS nuevo\n");
    assert_eq!(read(vault.path(), "opencode.json"), "{\"nuevo\": true}\n");
    assert_eq!(read(vault.path(), ".gitignore"), "*.bak\n");
    assert_eq!(
        read(vault.path(), ".opencode/agents/itzamna.md"),
        "nuevo agente\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/pyproject.toml"),
        "version = \"0.1.0\"\n"
    );

    // 2. Sin backups: staging + rename no deja `.bak`.
    assert!(no_bak(vault.path()), "update must not leave .bak files");

    // 3. Un fichero que no viaja en el payload NO se borra (el update pisa
    //    ficheros, no sincroniza árboles): el runtime y las skills del usuario
    //    siguen ahí.
    assert_eq!(
        read(vault.path(), ".tepochcalli/venv/bin/python"),
        "fake-python\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/db/chunks.lance"),
        "indice\n"
    );
    assert_eq!(
        read(vault.path(), ".opencode/skills/vieja/SKILL.md"),
        "solo aquí\n"
    );

    // 4. Fuera de alcance, intacto; y lo que el payload trae fuera de alcance
    //    no se copia.
    assert_eq!(read(vault.path(), "00-resources/nota.md"), "# mi nota\n");
    assert_eq!(
        read(vault.path(), "10-templates/mia.md"),
        "# mi plantilla\n"
    );
    assert_eq!(
        read(vault.path(), ".obsidian/app.json"),
        "{\"theme\": \"dark\"}\n"
    );
    assert!(!vault.path().join("00-resources/ejemplo.md").exists());
    assert!(!vault.path().join("10-templates/base.md").exists());
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is removed after publishing"
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("update:"),
        "el resumen sale en stdout:\n{stdout}"
    );
}

#[test]
fn second_update_is_a_noop() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    assert_eq!(
        run_update(vault.path(), payload.path()).status.code(),
        Some(0)
    );
    let before = snapshot(vault.path());

    let out = run_update(vault.path(), payload.path());
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        snapshot(vault.path()),
        before,
        "un segundo update idéntico no escribe nada"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("update: 0 files published by staging + rename"),
        "el resumen declara cero escrituras:\n{stdout}"
    );
}

#[test]
fn publish_failure_is_typed_and_never_writes_bak() {
    let vault = vault_fixture();
    let payload = payload_fixture();
    // Trampa determinista: el payload trae `.opencode/agents/itzamna.md` como
    // fichero y el vault ya lo tiene como DIRECTORIO (el rename falla).
    std::fs::remove_file(vault.path().join(".opencode/agents/itzamna.md"))
        .expect("remove fixture file");
    std::fs::create_dir_all(vault.path().join(".opencode/agents/itzamna.md")).expect("trap dir");
    write_rel(
        vault.path(),
        ".opencode/agents/itzamna.md/hijo.md",
        "trampa\n",
    );

    let out = run_update(vault.path(), payload.path());
    assert!(
        out.status.code().unwrap_or(0) != 0,
        "el update fallido no puede salir 0"
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("update"),
        "el panel nombra el comando:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // ADR-022 §2.1: the entries already published are complete; the trap dir
    // and the runtime survive, and no `.bak` is ever written.
    assert!(vault.path().join(".opencode/agents/itzamna.md").is_dir());
    assert_eq!(
        read(vault.path(), ".opencode/agents/itzamna.md/hijo.md"),
        "trampa\n"
    );
    assert_eq!(
        read(vault.path(), ".tepochcalli/venv/bin/python"),
        "fake-python\n"
    );
    assert!(no_bak(vault.path()), "publish failure leaves no .bak");
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is discarded on failure"
    );
}

/// H7 es actualizar un workspace INSTALADO: sin runtime el update es un error
/// de uso y no siembra nada (un `install` es lo que instala).
#[test]
fn update_into_a_non_installed_vault_is_a_usage_error() {
    let vault = tmp();
    let payload = payload_fixture();

    let out = run_update(vault.path(), payload.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("install"),
        "el error debe guiar al `install`, got:\n{stderr}"
    );
    let entries = std::fs::read_dir(vault.path())
        .expect("vault readable")
        .count();
    assert_eq!(
        entries, 0,
        "el update no siembra nada, got {entries} entradas"
    );
}

/// Un `.tepochcalli/pyproject.toml` sin `[project] version` NO es un workspace
/// instalado para el menú H5 (`installed_version` = None): mismo gate de uso que
/// un vault vacío, exit 2 y nada del payload en el vault.
#[test]
fn update_with_a_versionless_pyproject_is_a_usage_error() {
    let vault = tmp();
    write_rel(
        vault.path(),
        ".tepochcalli/pyproject.toml",
        "[project]\nname = \"tepochcalli-flow\"\n",
    );
    let payload = payload_fixture();
    let before = snapshot(vault.path());

    let out = run_update(vault.path(), payload.path());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "stderr:\n{stderr}");
    assert!(
        stderr.contains("install"),
        "el error debe guiar al `install`, got:\n{stderr}"
    );
    assert_eq!(
        snapshot(vault.path()),
        before,
        "el vault no gana ficheros del payload"
    );
}

#[test]
fn update_help_documents_its_flags() {
    let out = bin()
        .args(["update", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in ["--vault", "--payload", "--payload-url", "--non-interactive"] {
        assert!(
            text.contains(flag),
            "update --help debe documentar `{flag}`:\n{text}"
        );
    }
}

#[test]
fn update_payload_flag_conflicts_are_usage_errors() {
    let out = bin()
        .args([
            "update",
            "--payload",
            "/tmp/x",
            "--payload-url",
            "http://127.0.0.1:1/dl",
            "--payload-sha256",
            "0",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--payload"));

    // URL sin SHA-256 (o al revés) tampoco se adivina.
    let out = bin()
        .args(["update", "--payload-url", "http://127.0.0.1:1/dl"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(2));
}
