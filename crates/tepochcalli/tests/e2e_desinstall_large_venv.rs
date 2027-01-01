//! T19: uninstall over a large synthetic venv (many nested entries and
//! an outgoing symlink). RED-first: the deterministic counters
//! `entries_removed`/`workers_used` do not exist yet in `UninstallReport`.
//!
//! Two complementary checks: the real binary completes R1–R4 without touching
//! user material or the external destination, and the library call
//! exposes the numeric evidence of the bounded deletion. The third covers the
//! finish-removal path: a SIGINT in R3 leaves the staging pending and the next
//! run finishes it (R3–R4) instead of discarding it.

mod common;

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::helpers::{bin, stderr_text};
use common::UiEvent;
use common::{LogSink, TapUi};
use tepochcalli::application::maintenance::run_uninstall;

/// Vault with three scopes, a synthetic venv of hundreds of entries and an
/// outgoing symlink; also returns the material that must stay intact.
struct Fixture {
    vault: tempfile::TempDir,
    outside: tempfile::TempDir,
    outside_bytes: Vec<u8>,
    user_files: Vec<(String, Vec<u8>)>,
    scope_entries: u64,
}

/// Counts real entries without following symlinks (a link counts as one).
fn count_entries(path: &Path) -> u64 {
    let kind = std::fs::symlink_metadata(path)
        .expect("fixture entry")
        .file_type();
    if !kind.is_dir() {
        return 1;
    }
    std::fs::read_dir(path)
        .expect("fixture reading")
        .map(|entry| count_entries(&entry.expect("dir entry").path()))
        .sum::<u64>()
        + 1
}

/// Ordered snapshot of the user's files (no scopes nor backup).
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
            (rel.to_string(), std::fs::read(&path).expect("user file"))
        })
        .collect()
}

fn assert_aftermath(fixture: &Fixture) {
    let vault = fixture.vault.path();
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(!vault.join(scope).exists(), "{scope} must disappear");
    }
    assert_eq!(
        user_snapshot(vault),
        fixture.user_files,
        "notes, PDF, .obsidian/ and AGENTS.md byte-identical"
    );
    assert_eq!(
        std::fs::read(fixture.outside.path().join("secreto.txt")).expect("destino externo intacto"),
        fixture.outside_bytes,
        "the outgoing symlink is never followed"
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
        "remove creates no named backups: {names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with(tepochcalli::STAGING_DIR)),
        "the staging is deleted after remove: {names:?}"
    );
}

fn fixture() -> Fixture {
    let vault = tempfile::tempdir().expect("vault temporal");
    let outside = tempfile::tempdir().expect("destination outside the vault");
    let outside_bytes = b"material externo: no se toca\n".to_vec();
    std::fs::write(outside.path().join("secreto.txt"), &outside_bytes).expect("destino externo");

    // .opencode/ with nesting.
    let agents = vault.path().join(".opencode/agents");
    std::fs::create_dir_all(&agents).expect("fixture .opencode");
    for name in ["kukulkan.md", "tlacuilo.md"] {
        std::fs::write(agents.join(name), "# agente\n").expect("agente");
    }

    // .tepochcalli/ with a synthetic venv: 4 packages × 8 modules × 8 files.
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
                std::fs::write(dir.join(format!("f{file}.py")), b"# modulo\n").expect("venv file");
            }
        }
    }
    // `MODEL_DIR` with a materialized snapshot: R1 lists it with the `delete` badge
    // and R3 deletes it (the R2→R4 partition keeps the total counter).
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

    // User material: never enters the scope of H8.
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
        .args(["remove", "--vault", vault, "--confirm", "--non-interactive"])
        .stdin(Stdio::null())
        .output()
        .expect("binary spawn");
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
        "deterministic counter: the two directory scopes + opencode.json + the staging"
    );
    assert_eq!(
        report.workers_used, 8,
        "parallelism bounded to 8 workers with plenty of work"
    );
}

/// Panels of the run, in order: titles and bodies to assert the R1→V-17 order
/// and the honesty of V-18 without coupling to the real `Ui`.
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

/// R1 lists `MODEL_DIR` with the `delete` badge in <3 s: the listing is only
/// metadata (names, directories, weights), no hashing nor network.
#[test]
fn r1_lista_modelos_con_badge_delete_en_menos_de_3s() {
    let fixture = fixture();
    let ui = TapUi::new(vec![], vec![]);
    let sink = LogSink::install();
    let started = Instant::now();
    run_uninstall(&ui, fixture.vault.path()).expect("uninstall triunfa");
    LogSink::uninstall();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "R1–R4 over the small fixture: {:?}",
        started.elapsed()
    );
    // F7/F8: the R1 scan goes via log and there is no internal closing panel.
    let text = sink.text();
    assert!(
        text.contains("[delete]"),
        "R1 carries the `delete` badge in the log, got:\n{text}"
    );
    assert!(
        text.contains("paraphrase-multilingual-MiniLM-L12-v2@"),
        "R1 names the snapshot, got:\n{text}"
    );
    let titles = panel_titles(&ui);
    assert!(
        !titles.contains(&"Scanning installed models…".to_string())
            && !titles.contains(&"Remove complete".to_string()),
        "without scan/closing titled panels (F7/F8): {titles:?}"
    );
}

/// SIGINT in R3 ⇒ the next run offers "Finish removal" and finishes
/// R3–R4: the pending staging is finished, never discarded half-way. The
/// partial state is built by moving (R2 already took the harness out of the vault and
/// R3 left `models/` in the staging, with the rest of the runtime still in place).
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
    let sink = LogSink::install();
    let report = run_uninstall(&ui, vault).expect("finish removal completa R3–R4");
    LogSink::uninstall();
    assert!(report.removed, "had deleted pending work to finish");
    assert_aftermath(&fixture);

    // F7/F8: resumption is announced via log; no titled panels.
    let log = sink.text();
    assert!(
        log.contains("Completing the pending deletion"),
        "the resumed run warns via log that it finishes, not that it starts: {log}"
    );
    let titles = panel_titles(&ui);
    assert!(
        !titles.contains(&"Finish removal".to_string())
            && !titles.contains(&"Remove complete".to_string()),
        "without resumption/closing titled panels (F7/F8): {titles:?}"
    );
    let text = format!("{}\n{log}", panel_text(&ui));
    assert!(
        !text.to_lowercase().contains("restor"),
        "V-18 promises no restore in any form (there is no backup), got:\n{text}"
    );
}
