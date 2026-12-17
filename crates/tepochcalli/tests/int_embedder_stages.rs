//! S5: Change Embedder C1–C3 y Delete D1–D3 (ADR-023 §4.5, acumulación).
//! Tier `int_`: FS real (`tempfile`), fakes de los ports (`RecordingProc`,
//! `FakeHttp`, `TapUi`) y ni un spawn del binario; el HEAD materializado ⇒ cero
//! llamadas al subprocess.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use common::hf::{hf_meta, http_serving};
use common::{
    cmd_ok, gate_ok, host_16gb, FakeHost, FakeHttp, LogSink, ProgressTapUi, RecordingProc, TapUi,
};
use tepochcalli::application::embedder_menu::{preselect_choice, preselect_model};
use tepochcalli::application::{
    format_gb, list_snapshots, run_embedder_change, ChangeDeps, ChangeOptions, ChangeOutcome,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, Stage, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner, Ui};

const OLD_MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const NEW_MODEL: &str = "BAAI/bge-m3";
const OLD_SHA: &str = "1111111111111111111111111111111111111111";
const NEW_SHA: &str = "2222222222222222222222222222222222222222";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir para fixtures de S5")
}

/// Vault con TOML local y snapshots `<slug>@<sha>` con pesos (el peso sale de la metadata).
fn vault_with(model: &str, snapshots: &[(&str, &str, usize)]) -> tempfile::TempDir {
    let vault = tmp();
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"local\"\nmodel = \"{model}\"\ndevice = \"cpu\"\n"),
    )
    .expect("config fixture");
    for (id, sha, bytes) in snapshots {
        let dir = rt
            .join("models")
            .join(format!("{}@{sha}", id.replace('/', "__")));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; *bytes]).expect("weights fixture");
    }
    vault
}

fn old_vault() -> tempfile::TempDir {
    vault_with(OLD_MODEL, &[(OLD_MODEL, OLD_SHA, 2_500_000)])
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a RecordingProc,
    http: &'a FakeHttp,
) -> ChangeDeps<'a> {
    ChangeDeps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
        non_interactive: true,
    }
}

fn confirmed() -> ChangeOptions {
    ChangeOptions { confirm: true }
}

/// C1 lista nombre, directorio y peso en GB con badge `update` (solo
/// metadata, sin spawns); el panel marca el activo.
#[test]
fn c1_lists_snapshots_with_badges_without_spawning() {
    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    let entries = list_snapshots(&models);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].name,
        format!("{OLD_MODEL}@{OLD_SHA}"),
        "el snapshot es `<slug>@<sha>`"
    );
    assert_eq!(
        entries[0].dir,
        models.join(format!("{OLD_MODEL}@{OLD_SHA}"))
    );
    assert_eq!(
        entries[0].bytes, 2_500_002,
        "peso + config.json del fixture"
    );
    assert_eq!(format_gb(2_500_000), "0.00 GB");
    assert_eq!(format_gb(1_500_000_000), "1.50 GB");
}

/// C2 acumula: el snapshot viejo sobrevive y el TOML apunta al nuevo (vía `--model` con revisión).
#[test]
fn c2_accumulates_the_old_snapshot_and_updates_the_toml() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    // Sin red no hay metadata que servir: el pin explícito la hace innecesaria.
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();

    let report = match outcome {
        ChangeOutcome::Changed(report) => report,
        ChangeOutcome::Deleted(_) => panic!("un modelo nuevo es cambio, no borrado"),
    };
    assert_eq!(report.model, NEW_MODEL);
    assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
    assert!(report.downloaded, "destino nuevo ⇒ descarga");
    let models = vault.path().join(".tepochcalli/models");
    assert_eq!(
        report.dest,
        Some(models.join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")))),
        "el reporte nombra el snapshot descargado"
    );
    assert!(
        models
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .join("model.safetensors")
            .is_file(),
        "acumulación D-015: el snapshot viejo sobrevive, sin GC"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config escrita en C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 actualiza el modelo, got:\n{body}"
    );
    assert!(body.contains(NEW_SHA), "C3 pinea la revisión, got:\n{body}");
    assert!(
        body.contains("device = \"cpu\""),
        "C3 conserva el device, got:\n{body}"
    );
    // F7: aviso y scan viven en el log, no en paneles.
    let log = sink.text();
    assert!(
        log.contains("index_refresh"),
        "el aviso por log: índice obsoleto hasta `index_refresh`, got:\n{log}"
    );
    assert!(
        log.contains("[update]") && log.contains("(active)"),
        "C1 lista por log con badge y marca del activo, got:\n{log}"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "una sola descarga, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "el `uvx` del host");
    assert!(
        calls[0].args.iter().any(|arg| arg == NEW_MODEL),
        "descarga el modelo nuevo, got: {:?}",
        calls[0].args
    );
}

/// C3 solo reescribe `[embedding]`: un `[chunking]` a mano (valores y
/// comentario incluidos) sobrevive verbatim al cambio de embedder.
#[test]
fn c3_preserves_a_handwritten_chunking_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[chunking]\nmax_chunk_size = 1024  # nota del dueño\noverlap = 128\n");
    std::fs::write(&toml, &before).expect("toml con chunking a mano");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config escrita en C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[chunking]\nmax_chunk_size = 1024  # nota del dueño\noverlap = 128\n"),
        "el chunking a mano sobrevive verbatim, got:\n{body}"
    );
    assert!(
        !body.contains("1536"),
        "sin default pisando lo a mano, got:\n{body}"
    );
}

/// ADR-031: C3 tampoco deshace la migración de U2 — un `[extraction]` a
/// mano (valores y comentario) sobrevive verbatim al cambio de embedder.
#[test]
fn c3_preserves_a_handwritten_extraction_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[extraction]\nmax_file_bytes = 2097152  # nota del dueño\n");
    std::fs::write(&toml, &before).expect("toml con extraction a mano");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config escrita en C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[extraction]\nmax_file_bytes = 2097152  # nota del dueño\n"),
        "la extraction a mano sobrevive verbatim, got:\n{body}"
    );
}

/// Elegir el SHA que ya es HEAD ⇒ cero re-descarga (destino materializado, sin subprocess).
#[test]
fn head_already_materialized_means_zero_download() {
    let vault = vault_with(NEW_MODEL, &[(NEW_MODEL, NEW_SHA, 10)]);
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    // Guion vacío: cualquier spawn revienta el test.
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(!report.downloaded, "HEAD materializado ⇒ cero re-descarga");
            assert_eq!(report.revision.as_deref(), Some(NEW_SHA));
        }
        ChangeOutcome::Deleted(_) => panic!("un modelo local es cambio, no borrado"),
    }
    assert!(proc.calls().is_empty(), "reutilizar no spawnea");
}

/// P0-1: un destino con solo `config.json` (descarga parcial, SIGKILL) NO se
/// reutiliza: C2 vuelve a descargar.
#[test]
fn partial_snapshot_with_only_config_downloads_again() {
    let vault = old_vault();
    let dest = vault
        .path()
        .join(".tepochcalli/models")
        .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")));
    std::fs::create_dir_all(&dest).expect("dest parcial");
    std::fs::write(dest.join("config.json"), b"{}").expect("config parcial");
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(
                report.downloaded,
                "solo config.json ⇒ no está materializado, se descarga"
            );
        }
        ChangeOutcome::Deleted(_) => panic!("un modelo local es cambio, no borrado"),
    }
    assert_eq!(
        proc.calls().len(),
        1,
        "el parcial fuerza la descarga de C2: {:?}",
        proc.calls()
    );
}

/// Sin `--confirm` el cambio explica y no muta nada (TOML byte-idéntico, sin snapshot, sin spawns).
#[test]
fn change_without_confirm_mutates_nothing() {
    let vault = old_vault();
    let before = std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml");
    let before_snaps = list_snapshots(&vault.path().join(".tepochcalli/models"));
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let err = run_embedder_change(&deps, vault.path(), &ChangeOptions { confirm: false })
        .expect_err("sin --confirm no hay cambio");
    LogSink::uninstall();
    assert_eq!(err, WizardError::UserAborted);
    assert_eq!(
        std::fs::read(vault.path().join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before,
        "el TOML queda byte-idéntico"
    );
    assert_eq!(
        list_snapshots(&vault.path().join(".tepochcalli/models"))
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        before_snaps
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>(),
        "ningún snapshot nuevo"
    );
    assert!(proc.calls().is_empty(), "sin --confirm no hay descarga");
    // F7: el aviso va por log (antes panel «Change warning»).
    let log = sink.text();
    assert!(
        log.contains("--confirm"),
        "el log nombra el flag, got:\n{log}"
    );
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.iter().any(|title| title == "Change warning"),
        "sin panel titulado in-bar (F7): {titles:?}"
    );
}

/// Ruta con menú V-10/V-11: fila CPU + id tecleado, metadata por HTTP fake y descarga fake.
#[test]
fn change_through_the_menu_downloads_and_accumulates() {
    let vault = old_vault();
    let ui = TapUi::new(vec![0], vec![NEW_MODEL.to_string()]);
    let http = http_serving(NEW_MODEL, &hf_meta(NEW_SHA));
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    match outcome {
        ChangeOutcome::Changed(report) => {
            assert_eq!(report.model, NEW_MODEL);
            assert!(report.downloaded);
        }
        ChangeOutcome::Deleted(_) => panic!("la fila CPU es cambio, no borrado"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "el viejo sobrevive al cambio por menú"
    );
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "una descarga, got: {calls:?}");
    assert!(
        calls[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--revision", NEW_SHA]),
        "pineada al SHA de la metadata, got: {:?}",
        calls[0].args
    );
}

/// D1–D3 local: D2 borra el snapshot activo, D3 vacía la config y V-17 nombra lo eliminado,
/// su ubicación, lo que queda y sugiere volver a Change Embedder.
#[test]
fn delete_removes_the_active_snapshot_and_clears_the_toml() {
    let vault = vault_with(
        OLD_MODEL,
        &[(OLD_MODEL, OLD_SHA, 10), (NEW_MODEL, NEW_SHA, 10)],
    );
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado");
    LogSink::uninstall();

    let report = match outcome {
        ChangeOutcome::Deleted(report) => report,
        ChangeOutcome::Changed(_) => panic!("ConfigureLater es borrado"),
    };
    assert_eq!(report.deleted.len(), 1);
    assert!(
        report.deleted[0]
            .to_string_lossy()
            .contains(&format!("{OLD_MODEL}@{OLD_SHA}")),
        "D2 borra el snapshot activo, got: {:?}",
        report.deleted
    );
    assert!(
        !vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .exists(),
        "el snapshot activo desaparece"
    );
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")))
            .is_dir(),
        "los demás snapshots sobreviven"
    );
    assert_eq!(
        report.remaining,
        vec![format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__"))],
        "V-17 coincide con D1 menos lo borrado"
    );
    // F7: el scan D1 va por log (antes panel titulado con el literal).
    let log = sink.text();
    assert!(
        log.contains(OLD_MODEL) && log.contains(&NEW_MODEL.replace('/', "__")),
        "D1 listó ambos snapshots por log, got:\n{log}"
    );
    assert!(
        log.contains(&format!("{OLD_MODEL}@{OLD_SHA}")) && log.contains(".tepochcalli/models"),
        "el scan nombra el snapshot eliminado y su ubicación, got:\n{log}"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        body.contains("provider = \"none\""),
        "D3 vacía, got:\n{body}"
    );
    assert!(
        !body.contains(OLD_MODEL),
        "sin rastro del modelo, got:\n{body}"
    );
    // F7/F8: ni el scan titulado ni el panel de cierre internos existen;
    // el cierre visible es el reporte + la línea stdout/V-17 del caller.
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.contains(&"Scanning installed models…".to_string()),
        "D1 ya no es panel titulado, got: {titles:?}"
    );
    assert!(
        !titles.contains(&"Delete complete".to_string()),
        "sin panel de cierre interno (F8), got titles: {titles:?}"
    );
}

/// P1: si el `none` no se puede escribir, D2 no corre y el snapshot sobrevive.
#[test]
fn failed_none_write_leaves_the_snapshot_intact() {
    let vault = old_vault();
    // Un `.tmp` que es directorio hace fallar `write_private` sin tocar el TOML.
    std::fs::create_dir_all(vault.path().join(".tepochcalli/tepochcalli.toml.tmp"))
        .expect("tmp blocker");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed())
        .expect_err("escribir `none` falla antes de borrar");
    assert_eq!(err, WizardError::PermissionDenied);
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "sin `none` escrito, D2 no borra el snapshot"
    );
}

/// P1: si D2 falla, la config ya dice `none` (coherente) y el snapshot queda.
#[cfg(unix)]
#[test]
fn failed_delete_leaves_the_config_at_none() {
    use std::os::unix::fs::PermissionsExt as _;

    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    let original = std::fs::metadata(&models).expect("models metadata");
    let mut readonly = original.permissions();
    readonly.set_mode(0o500);
    std::fs::set_permissions(&models, readonly).expect("models readonly");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed())
        .expect_err("D2 no puede desvincular el snapshot");
    std::fs::set_permissions(&models, original.permissions()).expect("restore models mode");

    assert_eq!(err, WizardError::PermissionDenied);
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        body.contains("provider = \"none\""),
        "el `none` ya está escrito cuando D2 falla, got:\n{body}"
    );
    assert!(
        models.join(format!("{OLD_MODEL}@{OLD_SHA}")).is_dir(),
        "el snapshot huérfano queda listado"
    );
}

/// D con API: no hay snapshot que borrar; D3 vacía ID, proveedor Y `api_key`.
#[test]
fn delete_with_api_clears_the_key_and_keeps_snapshots() {
    let vault = old_vault();
    std::fs::write(
        vault.path().join(".tepochcalli/tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\napi_key = \"sk-secreta\"\n",
    )
    .expect("config api fixture");
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("borrado api");

    match outcome {
        ChangeOutcome::Deleted(report) => assert!(report.deleted.is_empty()),
        ChangeOutcome::Changed(_) => panic!("ConfigureLater es borrado"),
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models")
            .join(format!("{OLD_MODEL}@{OLD_SHA}"))
            .is_dir(),
        "sin snapshot local no hay nada que borrar"
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config tras D3");
    assert!(
        !body.contains("sk-secreta"),
        "la clave no sobrevive, got:\n{body}"
    );
    assert!(!body.contains("openai"), "el ID tampoco, got:\n{body}");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
}

/// D sin instalación: fallo tipado sin escribir nada (ni siquiera la config).
#[test]
fn delete_without_installation_fails_without_writing() {
    let vault = tmp();
    preselect_choice(EmbedderChoice::ConfigureLater, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let err = run_embedder_change(&deps, vault.path(), &confirmed()).expect_err("nada que borrar");
    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "un borrado fallido no siembra runtime"
    );
}

/// C1 sobre un `MODEL_DIR` ausente: lista vacía, sin fallo (el cambio puede estrenarlo).
#[test]
fn c1_with_missing_models_dir_lists_empty() {
    let vault = tmp();
    let entries = list_snapshots(&vault.path().join(".tepochcalli/models"));
    assert!(entries.is_empty(), "sin dir no hay snapshots");
}

/// C1→C2→C3: tres hitos (etapa `C`), los tres avanzan, y el log ordena
/// scan C1 → aviso (previo a C2); sin cierre interno (F7/F8).
#[test]
fn change_declares_three_milestones_and_orders_c1_before_c3() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = ProgressTapUi::default();
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "un modelo nuevo es cambio"
    );

    // Hitos: UNA pantalla de tres pasos, etapa C, barra llena al terminar.
    {
        let specs = ui.specs();
        assert_eq!(specs.len(), 1, "una sola pantalla de hitos");
        assert_eq!(specs[0].title, "Changing embedder");
        assert_eq!(specs[0].steps, 3, "C1 + C2 + C3");
        assert_eq!(specs[0].stage, Some("C"));
    }
    assert_eq!(ui.done()[0], 3, "los tres hitos avanzan");

    // Orden observable en el log: el scan C1 abre → aviso (previo a C2).
    // Sin paneles titulados ni cierre interno (F7/F8).
    let log = sink.text();
    let c1 = log
        .find(&format!("{OLD_MODEL}@{OLD_SHA}"))
        .expect("el scan C1 abre el log");
    let aviso = log
        .find(&format!("Changing to {NEW_MODEL}"))
        .expect("el aviso previo a C2 va por log");
    assert!(c1 < aviso, "C1 → aviso en el log:\n{log}");
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    for banned in [Stage::C1.ui_label(), "Change warning", "Change complete"] {
        assert!(
            !titles.iter().any(|title| title == banned),
            "sin panel titulado {banned:?} (F7/F8): {titles:?}"
        );
    }
}

/// Shortcut declarado en S5 (BACKLOG 2026-12-08): Change NO corre el gate
/// `test-embed` — C2 descarga directa y un modelo corrupto lo detecta
/// `index_refresh` en el harness. Aserción de ausencia al estilo de
/// `e2e_maintenance::reindex_external_provider_writes_null_dims_without_gate`.
#[test]
fn change_never_spawns_the_test_embed_gate() {
    let vault = old_vault();
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    assert!(
        matches!(outcome, ChangeOutcome::Changed(_)),
        "un modelo nuevo es cambio"
    );

    // Solo la descarga de C2 (el `uvx` del host): ningún hijo es `embed-check`.
    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "solo la descarga de C2, got: {calls:?}");
    assert_eq!(calls[0].program, "uvx", "el `uvx` del host, no el venv");
    assert!(
        calls
            .iter()
            .all(|call| call.args.iter().all(|arg| arg != "embed-check")),
        "Change no invoca el gate test-embed (el corrupto lo detecta \
         index_refresh), got: {calls:?}"
    );
}

/// Proc fake que materializa el snapshot cuando llega la descarga `uvx`:
/// el gate verificado exige el snapshot en disco tras su `ok`.
struct DownloadMaterializes {
    inner: RecordingProc,
    dest: PathBuf,
}

impl CommandRunner for DownloadMaterializes {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        if args.contains(&"download") {
            std::fs::create_dir_all(&self.dest).expect("dest fixture");
            std::fs::write(self.dest.join("config.json"), b"{}").expect("config fixture");
            std::fs::write(self.dest.join("model.safetensors"), b"w").expect("weights fixture");
        }
        self.inner.run(program, args, cwd, env)
    }
}

fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("intérprete fixture");
}

/// Beta.13 (A): el escaneo C1 solo lista snapshots pineados; el bookkeeping
/// que HF deja en la raíz de `MODEL_DIR` (su `HF_HOME`) no es un snapshot.
#[test]
fn c1_scan_ignores_hf_home_bookkeeping_junk() {
    let vault = old_vault();
    let models = vault.path().join(".tepochcalli/models");
    for junk in [
        ".agent_harnesses.json",
        ".check_for_update_done",
        ".check_for_skill_update_done",
    ] {
        std::fs::write(models.join(junk), b"x").expect("junk fixture");
    }
    for junk_dir in ["xet", ".cache"] {
        std::fs::create_dir_all(models.join(junk_dir)).expect("junk dir fixture");
    }

    let names: Vec<String> = list_snapshots(&models)
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert_eq!(
        names,
        vec![format!("{OLD_MODEL}@{OLD_SHA}")],
        "solo el snapshot pineado es inventario"
    );

    // Y el log del C1 en una corrida real tampoco lo nombra.
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    let sink = LogSink::install();
    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");
    LogSink::uninstall();
    assert!(matches!(outcome, ChangeOutcome::Changed(_)));
    let log = sink.text();
    assert!(
        log.contains(&format!("{OLD_MODEL}@{OLD_SHA}")),
        "C1 lista el pineado:\n{log}"
    );
    assert!(
        !log.contains(".agent_harnesses"),
        "el bookkeeping de HF no se lista como snapshot:\n{log}"
    );
}

/// Beta.13 (A): con V-20 aceptado, C2 descarga UNA vez (uvx) y el gate
/// `embed-check` corre offline contra el snapshot local; el probe de
/// consentimiento sigue online. El TOML se escribe tras el gate ok.
#[test]
fn c2_gate_child_runs_offline_after_snapshot_download() {
    let vault = old_vault();
    create_venv_python(vault.path());
    let dest = vault
        .path()
        .join(".tepochcalli/models")
        .join(format!("{}@{NEW_SHA}", NEW_MODEL.replace('/', "__")));
    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![1], vec![]); // V-20: «Probar Modelo Embebido»
    let http = FakeHttp::new(HashMap::new());
    let recording = RecordingProc::scripted([cmd_ok(""), gate_ok(NEW_MODEL, 384, 650_000_000u64)]);
    let proc = DownloadMaterializes {
        inner: recording,
        dest,
    };
    let host = host_16gb();
    let deps = ChangeDeps {
        ui: &ui,
        host: &host,
        proc: &proc,
        http: &http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
        non_interactive: false,
    };

    let outcome = run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio con gate");
    match outcome {
        ChangeOutcome::Changed(report) => {
            assert!(report.downloaded, "destino nuevo ⇒ descarga C2");
        }
        ChangeOutcome::Deleted(_) => panic!("un modelo nuevo es cambio, no borrado"),
    }

    let calls = proc.inner.calls();
    let uvx_calls = calls.iter().filter(|call| call.program == "uvx").count();
    assert_eq!(uvx_calls, 1, "exactamente una descarga uvx, got: {calls:?}");
    let gate = calls
        .iter()
        .find(|call| call.args.iter().any(|arg| arg == "embed-check"))
        .expect("el gate corre tras V-20 aceptado");
    for pair in [("HF_HUB_OFFLINE", "1"), ("TRANSFORMERS_OFFLINE", "1")] {
        assert!(
            gate.env.contains(&(pair.0.to_string(), pair.1.to_string())),
            "el hijo del gate lleva {pair:?}: {:?}",
            gate.env
        );
    }
    let probes = proc.inner.probe_calls();
    assert_eq!(probes.len(), 1, "el probe de consentimiento corre igual");
    assert!(
        !probes[0].env.iter().any(|(key, _)| key == "HF_HUB_OFFLINE"),
        "el probe sigue online (metadata custom_code): {:?}",
        probes[0].env
    );
    let body = std::fs::read_to_string(vault.path().join(".tepochcalli/tepochcalli.toml"))
        .expect("config escrita en C3 tras el gate");
    assert!(body.contains(NEW_MODEL), "C3 escribe el modelo:\n{body}");
    assert!(body.contains(NEW_SHA), "C3 pinea la revisión:\n{body}");
}
