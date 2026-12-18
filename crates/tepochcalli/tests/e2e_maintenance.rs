//! T17: `remove` (formerly `uninstall`) and the retired subcommands.
//!
//! `application::maintenance::run_uninstall` and its wiring in `main.rs`,
//! against real `tempfile` vaults (D26: no FS port) and the `common` `TapUi`.
//! The `--confirm` gate and the `--vault`/`--non-interactive` flags
//! are tested against the real binary; `reindex`/`uninstall`/`desinstall`
//! are unknown (exit 2) and mutate nothing.

mod common;

use std::path::{Path, PathBuf};
use std::process::Stdio;

use common::helpers::bin;
use common::helpers::{stderr_text, stdout_text};
use common::{seed_runtime, TapUi};
use tepochcalli::application::maintenance::run_uninstall;

const OLD_MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for T17 fixtures")
}

/// Already-installed vault: local config + sidecar + live index + interpreter +
/// user files (notes, payload, `opencode.json`, `.obsidian`) that
/// no maintenance command may touch.
fn installed_vault() -> tempfile::TempDir {
    installed_vault_with(OLD_MODEL, OLD_MODEL)
}

/// Config with `config_model`, sidecar with `meta_model` (to force the
/// drift `E_MODEL_MISMATCH` basta pedirlos distintos).
fn installed_vault_with(config_model: &str, meta_model: &str) -> tempfile::TempDir {
    let vault = tmp();
    seed_runtime(vault.path(), config_model, meta_model);
    // User files: outside `.tepochcalli/`, untouchable.
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("resources fixture");
    std::fs::write(
        vault.path().join("00-resources").join("ejemplo.md"),
        "# Ejemplo\n",
    )
    .expect("md fixture");
    std::fs::create_dir_all(vault.path().join("notes")).expect("notes fixture");
    std::fs::write(
        vault.path().join("notes").join("diaria.md"),
        "# nota del usuario\n",
    )
    .expect("note fixture");
    std::fs::write(
        vault.path().join("opencode.json"),
        "{\"mcp\": {\"servers\": {\"tepochcalli-rag\": {}}}}\n",
    )
    .expect("opencode.json fixture");
    // Harness payload (H8: `.opencode/` + `AGENTS.md`) and a template:
    // uninstall deletes the first, never the second.
    std::fs::create_dir_all(vault.path().join(".opencode").join("agents"))
        .expect("opencode payload fixture");
    std::fs::write(
        vault
            .path()
            .join(".opencode")
            .join("agents")
            .join("kukulkan.md"),
        "# agente\n",
    )
    .expect("agent fixture");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS del usuario\n")
        .expect("AGENTS fixture");
    // Runtime manifest: also irreplaceable (canonical version, D-007).
    std::fs::write(
        vault.path().join(".tepochcalli").join("pyproject.toml"),
        "version = \"0.1.0\"\n",
    )
    .expect("pyproject fixture");
    std::fs::create_dir_all(vault.path().join("10-templates")).expect("templates fixture");
    std::fs::write(
        vault.path().join("10-templates").join("mia.md"),
        "# plantilla\n",
    )
    .expect("template fixture");
    std::fs::create_dir_all(vault.path().join(".obsidian")).expect("obsidian fixture");
    std::fs::write(vault.path().join(".obsidian").join("app.json"), "{}\n")
        .expect("obsidian fixture");
    vault
}

/// Ordered snapshot `(relative path, bytes)` of the whole tree: the
/// scope proof of `uninstall` and of the `--confirm` gate.
fn tree_snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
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

#[test]
fn uninstall_removes_the_three_scopes_and_keeps_the_notes() {
    let vault = installed_vault();
    let user_files = |root: &Path| -> Vec<(String, Vec<u8>)> {
        tree_snapshot(root)
            .into_iter()
            .filter(|(rel, _)| {
                !rel.starts_with(".tepochcalli/")
                    && !rel.starts_with(".opencode/")
                    && !rel.starts_with(".tepochcalli-backup-")
                    && rel != "opencode.json"
            })
            .collect()
    };
    let before = user_files(vault.path());
    assert!(!before.is_empty(), "the fixture brings user files");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("uninstall must succeed");
    assert!(report.removed, "there were scopes to remove");

    // The 3 paths of the scope disappear.
    for removed in [".tepochcalli", ".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(removed).exists(),
            "{removed} is part of the uninstall scope"
        );
    }
    // `AGENTS.md` is NOT in scope (US-H8) and survives with its bytes.
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS del usuario\n"
    );
    assert_eq!(
        user_files(vault.path()),
        before,
        "notes, AGENTS.md, 10-templates/ and .obsidian/ intact"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is deleted after remove"
    );
    assert!(
        std::fs::read_dir(vault.path())
            .expect("vault readable")
            .filter_map(Result::ok)
            .all(|entry| !entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-")),
        "remove no longer creates named backups"
    );
}

#[test]
fn uninstall_without_scopes_is_noop_ok() {
    let vault = tmp();
    std::fs::write(vault.path().join("nota.md"), "# mía\n").expect("note fixture");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS\n").expect("AGENTS fixture");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("no scopes is a no-op, not an error");
    assert!(!report.removed);
    assert_eq!(
        std::fs::read(vault.path().join("nota.md")).expect("note survives"),
        "# mía\n".as_bytes()
    );
    assert_eq!(
        std::fs::read(vault.path().join("AGENTS.md")).expect("AGENTS survives"),
        "# AGENTS\n".as_bytes()
    );
}

#[test]
fn second_uninstall_is_a_noop() {
    let vault = installed_vault();
    let ui = TapUi::new(vec![], vec![]);
    assert!(
        run_uninstall(&ui, vault.path())
            .expect("primer uninstall")
            .removed
    );
    let after_first = tree_snapshot(vault.path());

    let second = run_uninstall(&ui, vault.path()).expect("segundo uninstall");
    assert!(!second.removed, "there is nothing left to remove");
    assert_eq!(
        tree_snapshot(vault.path()),
        after_first,
        "the second uninstall creates no backups nor touches anything"
    );
}

#[test]
fn removed_reindex_and_aliases_are_unknown_and_mutate_nothing() {
    for sub in ["reindex", "uninstall", "desinstall"] {
        let vault = installed_vault();
        let before = tree_snapshot(vault.path());

        let out = bin()
            .args([
                sub,
                "--vault",
                vault.path().to_str().expect("utf8 tmp"),
                "--confirm",
                "--non-interactive",
            ])
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        assert_eq!(
            out.status.code(),
            Some(2),
            "`{sub}` is no longer a subcommand (unknown, exit 2):\n{}",
            stderr_text(&out)
        );
        assert!(
            stderr_text(&out).contains(&format!("unknown subcommand: {sub}")),
            "must name the unknown subcommand:\n{}",
            stderr_text(&out)
        );
        assert_eq!(
            tree_snapshot(vault.path()),
            before,
            "`{sub}` does not touch the vault"
        );
    }
}

#[test]
fn remove_vault_forms_remove_runtime_and_keep_user_files() {
    for form in ["--vault", "--vault="] {
        let vault = installed_vault();
        let arg = if form == "--vault" {
            vault.path().to_str().expect("utf8 tmp").to_string()
        } else {
            format!("--vault={}", vault.path().to_str().expect("utf8 tmp"))
        };
        let args = if form == "--vault" {
            vec![
                "remove".to_string(),
                "--vault".to_string(),
                arg,
                "--confirm".to_string(),
                "--non-interactive".to_string(),
            ]
        } else {
            vec![
                "remove".to_string(),
                arg,
                "--confirm".to_string(),
                "--non-interactive".to_string(),
            ]
        };
        let out = bin()
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        assert_eq!(
            out.status.code(),
            Some(0),
            "args {args:?}: {:?}",
            stderr_text(&out)
        );
        for removed in [".tepochcalli", ".opencode", "opencode.json"] {
            assert!(
                !vault.path().join(removed).exists(),
                "args {args:?}: {removed} desaparece"
            );
        }
        for witness in [
            "00-resources/ejemplo.md",
            "notes/diaria.md",
            "AGENTS.md",
            "10-templates/mia.md",
            ".obsidian/app.json",
        ] {
            assert!(
                vault.path().join(witness).is_file(),
                "args {args:?}: {witness} sobrevive"
            );
        }
        assert!(
            !stderr_text(&out).contains("not yet implemented"),
            "the T17 stub no longer exists"
        );
    }
}

/// P1: a synthetic `$HOME` with a foreign `.opencode/` is not a vault; `remove`
/// aborts with exit 2, names the absolute paths and deletes nothing.
#[test]
fn remove_refuses_a_non_vault_with_foreign_harness_entries() {
    let home = tmp();
    let harness = home.path().join(".opencode");
    std::fs::create_dir_all(&harness).expect("foreign harness fixture");
    std::fs::write(harness.join("ajeno.json"), "{}\n").expect("foreign file");

    let out = bin()
        .args([
            "remove",
            "--vault",
            home.path().to_str().expect("utf8 tmp"),
            "--confirm",
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    assert_eq!(out.status.code(), Some(2), "stderr:\n{}", stderr_text(&out));
    let err = stderr_text(&out);
    assert!(
        err.contains(&harness.display().to_string()),
        "names the absolute path that would have been deleted:\n{err}"
    );
    assert!(err.contains("--vault"), "sugiere `--vault`:\n{err}");
    assert!(
        harness.join("ajeno.json").is_file(),
        "the foreign harness stays intact"
    );
}

/// With nothing managed, remove is still the idempotent no-op (exit 0).
#[test]
fn remove_with_nothing_managed_is_a_noop_exit_zero() {
    let empty = tmp();
    let out = bin()
        .args([
            "remove",
            "--vault",
            empty.path().to_str().expect("utf8 tmp"),
            "--confirm",
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");

    assert_eq!(out.status.code(), Some(0), "stderr:\n{}", stderr_text(&out));
    assert!(
        stdout_text(&out).contains("nothing to remove"),
        "stdout:\n{}",
        stdout_text(&out)
    );
}

/// Same contract for `remove`: `--vault` with no value is exit 2 (the two
/// valued forms are already pinned in the previous test).
#[test]
fn remove_rejects_valueless_vault_flag() {
    let vault = installed_vault();
    let before = tree_snapshot(vault.path());
    let out = bin()
        .args(["remove", "--confirm", "--non-interactive", "--vault"])
        .stdin(Stdio::null())
        .output()
        .expect("spawn binary");
    assert_eq!(
        out.status.code(),
        Some(2),
        "a --vault with no value is a usage error:\n{}",
        stderr_text(&out)
    );
    let err = stderr_text(&out);
    assert!(
        err.contains("--vault") && err.contains("needs a value"),
        "explains the valueless flag, got:\n{err}"
    );
    assert!(
        stdout_text(&out).is_empty(),
        "a usage error prints nothing to stdout"
    );
    assert_eq!(
        tree_snapshot(vault.path()),
        before,
        "a usage error does not touch the vault"
    );
}

#[test]
fn remove_help_documents_its_flags() {
    let out = bin()
        .args(["remove", "--help"])
        .output()
        .expect("spawn binary");
    assert_eq!(out.status.code(), Some(0));
    let text = stdout_text(&out);
    for flag in ["--confirm", "--vault", "--non-interactive"] {
        assert!(
            text.contains(flag),
            "remove --help must document `{flag}`:\n{text}"
        );
    }
    let args = vec!["remove", "--bogus"];
    let out = bin().args(&args).output().expect("spawn binary");
    assert_eq!(
        out.status.code(),
        Some(2),
        "args {args:?} must remain a usage error"
    );
}
