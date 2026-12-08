//! T19: desinstall sobre un venv sintético grande (muchas entradas anidadas y
//! un symlink que sale del vault). RED-first: los contadores deterministas
//! `entries_removed`/`workers_used` no existen todavía en `UninstallReport`.
//!
//! Dos pruebas complementarias: el binario real completa R1–R4 sin tocar el
//! material del usuario ni el destino externo, y la llamada de biblioteca
//! expone la evidencia numérica del borrado acotado. La tercera cubre la ruta
//! finish-removal: un SIGINT en R3 deja el staging pendiente y la siguiente
//! corrida lo completa (R3–R4) en vez de descartarlo.

mod common;

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::helpers::{bin, stderr_text};
use common::TapUi;
use common::UiEvent;
use tepochcalli::application::maintenance::run_uninstall;

/// Vault con tres scopes, un venv sintético de cientos de entradas y un
/// symlink saliente; devuelve también el material que debe quedar intacto.
struct Fixture {
    vault: tempfile::TempDir,
    outside: tempfile::TempDir,
    outside_bytes: Vec<u8>,
    user_files: Vec<(String, Vec<u8>)>,
    scope_entries: u64,
}

/// Cuenta entradas reales sin seguir symlinks (un enlace cuenta como una).
fn count_entries(path: &Path) -> u64 {
    let kind = std::fs::symlink_metadata(path)
        .expect("entrada del fixture")
        .file_type();
    if !kind.is_dir() {
        return 1;
    }
    std::fs::read_dir(path)
        .expect("lectura del fixture")
        .map(|entry| count_entries(&entry.expect("dir entry").path()))
        .sum::<u64>()
        + 1
}

/// Instantánea ordenada de los ficheros del usuario (nada de scopes ni backup).
fn user_snapshot(vault: &Path) -> Vec<(String, Vec<u8>)> {
    let watched = [
        "AGENTS.md",
        "00-resources/nota.md",
        "00-resources/paper.pdf",
        ".obsidian/app.json",
        "10-templates/mia.md",
    ];
    watched
        .iter()
        .map(|rel| {
            let path = vault.join(rel);
            (
                rel.to_string(),
                std::fs::read(&path).expect("fichero de usuario"),
            )
        })
        .collect()
}

fn assert_aftermath(fixture: &Fixture) {
    let vault = fixture.vault.path();
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(!vault.join(scope).exists(), "{scope} debe desaparecer");
    }
    assert_eq!(
        user_snapshot(vault),
        fixture.user_files,
        "notas, PDF, .obsidian/ y AGENTS.md byte-idénticos"
    );
    assert_eq!(
        std::fs::read(fixture.outside.path().join("secreto.txt")).expect("destino externo intacto"),
        fixture.outside_bytes,
        "el symlink saliente nunca se sigue"
    );
    let names: Vec<String> = std::fs::read_dir(vault)
        .expect("vault legible")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with(".tepochcalli-backup-")),
        "el remove no crea backups con nombre: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with(tepochcalli::STAGING_DIR)),
        "el staging se borra tras el remove: {names:?}"
    );
}

fn fixture() -> Fixture {
    let vault = tempfile::tempdir().expect("vault temporal");
    let outside = tempfile::tempdir().expect("destino externo al vault");
    let outside_bytes = b"material externo: no se toca\n".to_vec();
    std::fs::write(outside.path().join("secreto.txt"), &outside_bytes).expect("destino externo");

    // .opencode/ con anidamiento.
    let agents = vault.path().join(".opencode/agents");
    std::fs::create_dir_all(&agents).expect("fixture .opencode");
    for name in ["itzamna.md", "tlacuilo.md"] {
        std::fs::write(agents.join(name), "# agente\n").expect("agente");
    }

    // .tepochcalli/ con venv sintético: 4 paquetes × 8 módulos × 8 ficheros.
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("fixture runtime");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config fixture");
    std::fs::write(runtime.join("pyproject.toml"), "version = \"0.1.0\"\n")
        .expect("manifest fixture");
    let packages = runtime.join("venv/lib/python3.12/site-packages");
    for package in 0..4 {
        for module in 0..8 {
            let dir = packages.join(format!("pkg{package}/mod{module}"));
            std::fs::create_dir_all(&dir).expect("fixture venv");
            for file in 0..8 {
                std::fs::write(dir.join(format!("f{file}.py")), b"# modulo\n")
                    .expect("fichero venv");
            }
        }
    }
    // `MODEL_DIR` con un snapshot materializado: R1 lo lista con badge
    // `delete` y R3 lo borra (la partición R2→R4 conserva el contador total).
    let models = runtime.join(
        "models/paraphrase-multilingual-MiniLM-L12-v2@abc123abc123abc123abc123abc123abc123abcd",
    );
    std::fs::create_dir_all(&models).expect("fixture models");
    for file in 0..4 {
        std::fs::write(models.join(format!("f{file}.bin")), b"pesos\n").expect("peso fixture");
    }

    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), runtime.join("venv/enlace-saliente"))
        .expect("symlink saliente");

    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");

    // Material del usuario: jamás entra en el alcance de H8.
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("resources");
    std::fs::write(vault.path().join("00-resources/nota.md"), "# nota\n").expect("nota");
    std::fs::write(
        vault.path().join("00-resources/paper.pdf"),
        b"%PDF-1.4\npaper binario\n",
    )
    .expect("pdf");
    std::fs::create_dir_all(vault.path().join(".obsidian")).expect("obsidian");
    std::fs::write(vault.path().join(".obsidian/app.json"), "{}\n").expect("app.json");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS\n").expect("AGENTS");
    std::fs::create_dir_all(vault.path().join("10-templates")).expect("templates");
    std::fs::write(vault.path().join("10-templates/mia.md"), "# plantilla\n").expect("plantilla");

    let user_files = user_snapshot(vault.path());
    let scope_entries =
        count_entries(vault.path().join(".opencode").as_path()) + count_entries(runtime.as_path());
    Fixture {
        vault,
        outside,
        outside_bytes,
        user_files,
        scope_entries,
    }
}

#[test]
fn e2e_desinstall_large_venv_through_binary_keeps_user_and_external_files() {
    let fixture = fixture();
    let vault = fixture.vault.path().to_str().expect("utf8 tmp");
    let out = bin()
        .args([
            "uninstall",
            "--vault",
            vault,
            "--confirm",
            "--non-interactive",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("spawn del binario");
    assert_eq!(out.status.code(), Some(0), "{}", stderr_text(&out));
    assert_aftermath(&fixture);
}

#[test]
fn e2e_desinstall_large_venv_reports_deterministic_removal_counters() {
    let fixture = fixture();
    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, fixture.vault.path()).expect("uninstall triunfa");
    assert!(report.removed);
    assert_aftermath(&fixture);
    assert_eq!(
        report.entries_removed,
        fixture.scope_entries + 2,
        "contador determinista: los dos scopes directorio + opencode.json + el staging"
    );
    assert_eq!(
        report.workers_used, 8,
        "paralelismo acotado a 8 workers con trabajo de sobra"
    );
}

/// Paneles de la corrida, en orden: títulos y cuerpos para afirmar el orden
/// R1→V-17 y la honestidad de V-18 sin acoplarse al `Ui` real.
fn panel_titles(ui: &TapUi) -> Vec<String> {
    ui.events()
        .iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

fn panel_text(ui: &TapUi) -> String {
    ui.events()
        .iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, body } => Some(format!("{title}\n{body}")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// R1 lista `MODEL_DIR` con badge `delete` en <3 s: el listado es solo
/// metadata (nombres, directorios, pesos), sin hash ni red.
#[test]
fn r1_lista_modelos_con_badge_delete_en_menos_de_3s() {
    let fixture = fixture();
    let ui = TapUi::new(vec![], vec![]);
    let started = Instant::now();
    run_uninstall(&ui, fixture.vault.path()).expect("uninstall triunfa");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "R1–R4 sobre el fixture pequeño: {:?}",
        started.elapsed()
    );
    let titles = panel_titles(&ui);
    let r1 = titles
        .iter()
        .position(|title| title == "Scanning installed models…")
        .expect("R1 se paneliza con el literal de la etapa");
    let done = titles
        .iter()
        .position(|title| title == "Remove complete")
        .expect("V-17 cierra la corrida");
    assert!(r1 < done, "R1 lista antes de borrar: {titles:?}");
    let text = panel_text(&ui);
    assert!(
        text.contains("[delete]"),
        "R1 lleva badge `delete`, got:\n{text}"
    );
    assert!(
        text.contains("paraphrase-multilingual-MiniLM-L12-v2@"),
        "R1 nombra el snapshot, got:\n{text}"
    );
}

/// SIGINT en R3 ⇒ la siguiente corrida ofrece «Finish removal» y completa
/// R3–R4: el staging pendiente se termina, nunca se descarta a medias. El
/// estado parcial se construye moviendo (R2 ya sacó el harness del vault y
/// R3 dejó `models/` en el staging, con el resto del runtime aún en su sitio).
#[test]
fn remove_interrumpido_en_r3_se_completa_con_finish_removal() {
    let fixture = fixture();
    let vault = fixture.vault.path();
    let staging = vault.join(tepochcalli::STAGING_DIR);
    std::fs::create_dir(&staging).expect("staging pendiente");
    for scope in [".opencode", "opencode.json"] {
        std::fs::rename(vault.join(scope), staging.join(scope)).expect("mueve R2");
    }
    std::fs::rename(vault.join(".tepochcalli/models"), staging.join("models")).expect("mueve R3");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault).expect("finish removal completa R3–R4");
    assert!(report.removed, "había borrado pendiente que terminar");
    assert_aftermath(&fixture);

    let titles = panel_titles(&ui);
    assert!(
        titles.contains(&"Finish removal".to_string()),
        "la corrida reanudada avisa que termina, no que empieza: {titles:?}"
    );
    assert!(
        titles.contains(&"Remove complete".to_string()),
        "V-17 cierra también la reanudación: {titles:?}"
    );
    let text = panel_text(&ui);
    for witness in [
        ".opencode",
        "models",
        ".tepochcalli",
        "00-resources/",
        "AGENTS.md",
    ] {
        assert!(
            text.contains(witness),
            "V-17 lista lo borrado y lo conservado ({witness}), got:\n{text}"
        );
    }
    assert!(
        !text.to_lowercase().contains("restor"),
        "V-18 no promete restore en ninguna forma (no existe backup), got:\n{text}"
    );
}
