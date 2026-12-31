//! H7/H8 with no TTY: sub-milestones and batch progress come out as equivalent PLAIN TEXT
//! (no ANSI nor spinner), also when the binary runs with
//! `--non-interactive` and the bar is not drawn.

mod common;

use std::path::Path;
use std::process::Stdio;

use common::helpers::{bin, stderr_text, write_rel};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

/// Minimal real lock, identical in vault and payload (beta.22: the empty delta
/// with the verified venv is what allows skipping U5 in these fixtures).
const LOCK: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

/// Installed vault with user material out of scope.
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

/// Test payload with the S4 managed entries.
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
        "{what}: with no TTY there are no ANSI sequences:\n{stderr:?}"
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
    // U1–U5 S4: backup, config, staging, validation, permissions update,
    // 2 publishes (the `opencode.json` is merged by U2, never the raw
    // payload), `.gitignore` tidy, venv, deps and closing.
    for expected in [
        "✔ Backing up configurations… (",
        "✔ Updating configuration… (",
        "✔ Staging payload (",
        "✔ Validating staging (",
        "✔ Updating permissions (",
        "✔ Publishing .opencode/ (",
        "✔ Publishing .tepochcalli/ (",
        "✔ Tidying .gitignore (",
        "✔ Updating virtual environment… (",
        "✔ Updating dependencies… (",
        "✔ Done (",
    ] {
        assert!(
            stderr.contains(expected),
            "the `{expected}` sub-milestone is missing:\n{stderr}"
        );
    }
    for missing in [
        "✔ Publishing opencode.json (",
        "✔ Publishing .gitignore (",
        "✔ Publishing AGENTS.md (",
    ] {
        assert!(
            !stderr.contains(missing),
            "outside the S4 scope: `{missing}` is not published:\n{stderr}"
        );
    }
    // The milestone order is the publishing order, not chance.
    let staging = stderr.find("✔ Staging payload (").expect("staging");
    let publish = stderr.find("✔ Publishing .opencode/ (").expect("publish");
    let done = stderr.find("✔ Done (").expect("done");
    assert!(
        staging < publish && publish < done,
        "milestone order:\n{stderr}"
    );
    // Semantics intact: what is published is the payload and the user survives.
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
        "the deletion names the scope and its entries:\n{stderr}"
    );
    assert!(
        stderr.contains("entries"),
        "progress counts real entries:\n{stderr}"
    );
    for scope in [".tepochcalli/", ".opencode/", "opencode.json"] {
        assert!(
            stderr.contains(&format!("✔ Removed {scope} (")),
            "the closing of `{scope}` is missing:\n{stderr}"
        );
    }
    // ADR-022 intact: the scopes disappear and the user is not touched.
    for removed in [".tepochcalli", ".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(removed).exists(),
            "{removed} must disappear"
        );
    }
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS del usuario\n"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("note intact"),
        "# mi nota\n"
    );
    assert!(!Path::new(&vault.path().join(".tepochcalli-staging")).exists());
}
