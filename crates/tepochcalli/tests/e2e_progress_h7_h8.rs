//! H7/H8 sin TTY: los sub-hitos y el avance por lotes salen como TEXTO PLANO
//! equivalente (sin ANSI ni spinner), también cuando el binario corre con
//! `--non-interactive` y la barra no se dibuja.

mod common;

use std::path::Path;
use std::process::Stdio;

use common::helpers::{bin, stderr_text, write_rel};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

/// Lock real mínimo idéntico en vault y payload (beta.22: el delta vacío
/// con el venv verificado es lo que permite saltar U5 en estos fixtures).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

/// Vault instalado con material de usuario fuera de alcance.
fn installed_vault() -> tempfile::TempDir {
    let vault = tmp();
    write_rel(
        vault.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(
        vault.path(),
        ".tepochcalli/venv/bin/python",
        "fake-python\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            vault.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("python ejecutable");
    }
    write_rel(
        vault.path(),
        ".tepochcalli/venv/lib/python3.12/site-packages/tepochcalli_mcp/.keep",
        "",
    );
    write_rel(
        vault.path(),
        ".tepochcalli/venv/lib/python3.12/site-packages/torch-2.15.0+cpu.dist-info/METADATA",
        "Name: torch\n",
    );
    write_rel(vault.path(), ".tepochcalli/.installed-extra", "cpu\n");
    write_rel(
        vault.path(),
        ".tepochcalli/tepochcalli.toml",
        "[embedding]\nprovider = \"none\"\n",
    );
    write_rel(vault.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(vault.path(), ".opencode/agents/kukulkan.md", "# viejo\n");
    write_rel(vault.path(), "opencode.json", "{\"viejo\": true}\n");
    write_rel(vault.path(), "AGENTS.md", "# AGENTS del usuario\n");
    write_rel(vault.path(), "00-resources/nota.md", "# mi nota\n");
    vault
}

/// Payload de test con las entradas gestionadas S4.
fn payload() -> tempfile::TempDir {
    let dir = tmp();
    write_rel(dir.path(), ".opencode/agents/kukulkan.md", "# nuevo\n");
    write_rel(
        dir.path(),
        ".tepochcalli/pyproject.toml",
        "version = \"0.1.0\"\n",
    );
    write_rel(dir.path(), ".tepochcalli/uv.lock", LOCK);
    write_rel(dir.path(), ".gitignore", "*.bak\n");
    write_rel(dir.path(), "opencode.json", "{\"nuevo\": true}\n");
    write_rel(dir.path(), "AGENTS.md", "# AGENTS nuevo\n");
    dir
}

fn assert_plain_text(stderr: &str, what: &str) {
    assert!(
        !stderr.contains('\u{1b}'),
        "{what}: sin TTY no hay secuencias ANSI:\n{stderr:?}"
    );
}

#[test]
fn update_sin_tty_nombra_sus_sub_hitos_en_texto_plano() {
    let vault = installed_vault();
    let payload = payload();
    let out = bin()
        .args([
            "update",
            "--vault",
            vault.path().to_str().expect("utf8 tmp"),
            "--payload",
            payload.path().to_str().expect("utf8 tmp"),
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    let stderr = stderr_text(&out);
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    assert_plain_text(&stderr, "update");
    // U1–U5 S4: backup, config, staging, validación, 2 publishes (el
    // `opencode.json` lo fusiona U2, nunca el payload en crudo), tidy del
    // `.gitignore`, venv, deps y cierre.
    for expected in [
        "✔ Backing up configurations… (",
        "✔ Updating configuration… (",
        "✔ Staging payload (",
        "✔ Validating staging (",
        "✔ Publishing .opencode/ (",
        "✔ Publishing .tepochcalli/ (",
        "✔ Tidying .gitignore (",
        "✔ Updating virtual environment… (",
        "✔ Updating dependencies… (",
        "✔ Done (",
    ] {
        assert!(
            stderr.contains(expected),
            "falta el sub-hito `{expected}`:\n{stderr}"
        );
    }
    for missing in [
        "✔ Publishing opencode.json (",
        "✔ Publishing .gitignore (",
        "✔ Publishing AGENTS.md (",
    ] {
        assert!(
            !stderr.contains(missing),
            "fuera del alcance S4: `{missing}` no se publica:\n{stderr}"
        );
    }
    // El orden de los hitos es el de la publicación, no el del azar.
    let staging = stderr.find("✔ Staging payload (").expect("staging");
    let publish = stderr.find("✔ Publishing .opencode/ (").expect("publish");
    let done = stderr.find("✔ Done (").expect("done");
    assert!(
        staging < publish && publish < done,
        "orden de hitos:\n{stderr}"
    );
    // Semántica intacta: lo publicado es el payload y el usuario sobrevive.
    assert_eq!(
        std::fs::read_to_string(vault.path().join(".opencode/agents/kukulkan.md"))
            .expect("payload publicado"),
        "# nuevo\n"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS del usuario\n"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mi nota\n"
    );
}

#[test]
fn remove_sin_tty_reporta_lotes_reales_y_cierra_cada_scope() {
    let vault = installed_vault();
    let out = bin()
        .args([
            "remove",
            "--vault",
            vault.path().to_str().expect("utf8 tmp"),
            "--confirm",
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    let stderr = stderr_text(&out);
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
    assert_plain_text(&stderr, "remove");
    assert!(
        stderr.contains("Deleting .tepochcalli/ ("),
        "el borrado nombra el scope y sus entradas:\n{stderr}"
    );
    assert!(
        stderr.contains("entries"),
        "el avance cuenta entradas reales:\n{stderr}"
    );
    for scope in [".tepochcalli/", ".opencode/", "opencode.json"] {
        assert!(
            stderr.contains(&format!("✔ Removed {scope} (")),
            "falta el cierre de `{scope}`:\n{stderr}"
        );
    }
    // ADR-022 intacta: los alcances desaparecen y el usuario no se toca.
    for removed in [".tepochcalli", ".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(removed).exists(),
            "{removed} debe desaparecer"
        );
    }
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS del usuario\n"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota intacta"),
        "# mi nota\n"
    );
    assert!(!Path::new(&vault.path().join(".tepochcalli-staging")).exists());
}
