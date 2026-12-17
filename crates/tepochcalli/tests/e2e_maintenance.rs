//! T17: `remove` (antes `uninstall`) y los subcomandos retirados.
//!
//! `application::maintenance::run_uninstall` y su cableado en `main.rs`,
//! contra vaults `tempfile` reales (D26: sin puerto FS) y `TapUi` de
//! `common`. El gate `--confirm` y los flags `--vault`/`--non-interactive`
//! se prueban contra el binario real; `reindex`/`uninstall`/`desinstall`
//! son unknown (exit 2) y no mutan nada.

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

/// Vault ya instalado: config local + sidecar + índice vivo + intérprete +
/// ficheros de usuario (notas, payload, `opencode.json`, `.obsidian`) que
/// ningún comando de mantenimiento puede tocar.
fn installed_vault() -> tempfile::TempDir {
    installed_vault_with(OLD_MODEL, OLD_MODEL)
}

/// Config con `config_model`, sidecar con `meta_model` (para forzar el
/// drift `E_MODEL_MISMATCH` basta pedirlos distintos).
fn installed_vault_with(config_model: &str, meta_model: &str) -> tempfile::TempDir {
    let vault = tmp();
    seed_runtime(vault.path(), config_model, meta_model);
    // Ficheros del usuario: fuera de `.tepochcalli/`, intocables.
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
    // Payload del harness (H8: `.opencode/` + `AGENTS.md`) y una plantilla:
    // el uninstall borra el primero, jamás los segundos.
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
    // Manifest del runtime: también es irreemplazable (versión canónica, D-007).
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

/// Instantánea ordenada `(ruta relativa, bytes)` de todo el árbol: la
/// prueba de alcance del `uninstall` y del gate `--confirm`.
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
    assert!(!before.is_empty(), "el fixture trae ficheros de usuario");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("uninstall debe triunfar");
    assert!(report.removed, "había scopes que quitar");

    // Las 3 rutas del alcance desaparecen.
    for removed in [".tepochcalli", ".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(removed).exists(),
            "{removed} es parte del alcance del uninstall"
        );
    }
    // `AGENTS.md` NO está en el alcance (US-H8) y sobrevive con sus bytes.
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("AGENTS intacto"),
        "# AGENTS del usuario\n"
    );
    assert_eq!(
        user_files(vault.path()),
        before,
        "notas, AGENTS.md, 10-templates/ y .obsidian/ intactos"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "el staging se borra tras el remove"
    );
    assert!(
        std::fs::read_dir(vault.path())
            .expect("vault readable")
            .filter_map(Result::ok)
            .all(|entry| !entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tepochcalli-backup-")),
        "el remove ya no crea backups con nombre"
    );
}

#[test]
fn uninstall_without_scopes_is_noop_ok() {
    let vault = tmp();
    std::fs::write(vault.path().join("nota.md"), "# mía\n").expect("note fixture");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS\n").expect("AGENTS fixture");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("sin scopes es no-op, no error");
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
    assert!(!second.removed, "ya no hay nada que quitar");
    assert_eq!(
        tree_snapshot(vault.path()),
        after_first,
        "el segundo uninstall no crea backups ni toca nada"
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
            "`{sub}` ya no es un subcomando (unknown, exit 2):\n{}",
            stderr_text(&out)
        );
        assert!(
            stderr_text(&out).contains(&format!("unknown subcommand: {sub}")),
            "debe nombrar el subcomando desconocido:\n{}",
            stderr_text(&out)
        );
        assert_eq!(
            tree_snapshot(vault.path()),
            before,
            "`{sub}` no toca el vault"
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
            "el stub de T17 ya no existe"
        );
    }
}

/// P1: un `$HOME` sintético con `.opencode/` ajeno no es vault; `remove`
/// aborta con exit 2, nombra las rutas absolutas y no borra nada.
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
        "nombra la ruta absoluta que se habría borrado:\n{err}"
    );
    assert!(err.contains("--vault"), "sugiere `--vault`:\n{err}");
    assert!(
        harness.join("ajeno.json").is_file(),
        "el harness ajeno queda intacto"
    );
}

/// Sin nada gestionado el remove sigue siendo el no-op idempotente (exit 0).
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

/// Mismo contrato para `remove`: `--vault` sin valor es exit 2 (las dos
/// formas con valor ya están fijadas en el test anterior).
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
        "un --vault sin valor es error de uso:\n{}",
        stderr_text(&out)
    );
    let err = stderr_text(&out);
    assert!(
        err.contains("--vault") && err.contains("needs a value"),
        "explica el flag sin valor, got:\n{err}"
    );
    assert!(
        stdout_text(&out).is_empty(),
        "un error de uso no imprime nada en stdout"
    );
    assert_eq!(
        tree_snapshot(vault.path()),
        before,
        "un error de uso no toca el vault"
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
            "remove --help debe documentar `{flag}`:\n{text}"
        );
    }
    let args = vec!["remove", "--bogus"];
    let out = bin().args(&args).output().expect("spawn binary");
    assert_eq!(
        out.status.code(),
        Some(2),
        "args {args:?} deben seguir siendo error de uso"
    );
}
