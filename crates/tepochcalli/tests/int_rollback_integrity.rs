//! R-offline-3 (T15): el rollback restaura los bytes del snapshot y borra lo
//! que la corrida añadió — notas, PDFs y `.obsidian/` nunca se tocan.
//!
//! Vaults `tempfile` reales (D26: sin puerto FS) y sin procesos hijo.

// `common` es módulo compartido: este target no toca la mayoría de fakes.
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::helpers;
use common::{backup_dirs, FakeHttp, FakeProc, TapUi};
use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::{ensure_vault_dir, rollback_install, run_phase3, InstallSnapshot};
use tepochcalli::domain::CancelToken;
use tepochcalli::OPENCODE_JSON;
use tepochcalli::{run_update, run_update_with_cancel, UpdateDeps};

/// Fixture mínimo de Update: TOML degradado (I5 done por `none`), venv
/// presente (I4 done) y `uv.lock` igual al del payload (U5 salta).
fn update_vault(dir: &std::path::Path) {
    write(
        &dir.join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    );
    write(
        &dir.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {}}}\n",
    );
    write(&dir.join(".tepochcalli/uv.lock"), b"lock v1\n");
    write(&dir.join(".tepochcalli/venv/bin/python"), b"python\n");
    write(
        &dir.join(".tepochcalli/pyproject.toml"),
        b"version = \"0.0.9\"\n",
    );
    write(&dir.join("00-resources/nota.md"), b"# nota del usuario\n");
}

/// Payload mínimo: cambia el lock solo cuando el test lo pide.
fn update_payload(dir: &std::path::Path, lock: &[u8]) {
    write(&dir.join(".opencode/agents/a.md"), b"# agente\n");
    write(
        &dir.join(".tepochcalli/pyproject.toml"),
        b"version = \"0.1.0\"\n",
    );
    write(&dir.join(".tepochcalli/uv.lock"), lock);
    write(&dir.join("opencode.json"), b"{\"payload\": true}\n");
}

fn update_deps<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> UpdateDeps<'a> {
    UpdateDeps {
        proc,
        http,
        host: common::no_gpu_host(),
        non_interactive: true,
    }
}

/// U3 a mitad: el rename falla tipado, el rollback restaura los 2 configs
/// byte-a-byte, el staging se purga y el backup U1 queda (ADR-024 §4.1).
#[test]
fn update_fallido_en_u3_restaura_los_2_configs() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    // Trampa: el payload trae `.tepochcalli/trap` como fichero y el vault lo
    // tiene como directorio con contenido (el rename falla, sin fallback).
    std::fs::create_dir_all(vault.join(".tepochcalli/trap")).expect("trap dir");
    write(&vault.join(".tepochcalli/trap/hijo.md"), b"trampa\n");
    let payload = dir.path().join("payload");
    update_payload(&payload, b"lock v1\n");
    write(&payload.join(".tepochcalli/trap"), b"nuevo\n");
    let before_toml =
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml fixture");
    let before_json = std::fs::read(vault.join("opencode.json")).expect("json fixture");
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let ui = TapUi::new(vec![], vec![]);

    let err = run_update(
        &common::FakePayload::new(&payload),
        &ui,
        &vault,
        &update_deps(&proc, &http),
    )
    .expect_err("el Update con trampa no puede salir 0");

    assert!(
        matches!(
            err,
            tepochcalli::WizardError::DiskFull | tepochcalli::WizardError::PermissionDenied
        ),
        "fallo tipado de publicación, got: {err:?}"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        before_toml,
        "el TOML vuelve byte-a-byte"
    );
    assert_eq!(
        std::fs::read(vault.join("opencode.json")).expect("json"),
        before_json,
        "el opencode.json vuelve byte-a-byte (deshace el merge U2)"
    );
    assert_eq!(
        std::fs::read(vault.join("00-resources/nota.md")).expect("nota"),
        b"# nota del usuario\n"
    );
    assert_eq!(backup_dirs(&vault).len(), 1, "el backup U1 sobrevive");
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "el staging se purga"
    );
}

/// SIGINT en U3 (token cancelado de entrada): U1/U2 ya corrieron, así que
/// los 2 configs quedan idénticos y el staging purgado.
#[test]
fn update_cancelado_en_u3_restaura_los_2_configs() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    let payload = dir.path().join("payload");
    update_payload(&payload, b"lock v1\n");
    let before = tree(&vault);
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let ui = TapUi::new(vec![], vec![]);
    let cancel = CancelToken::new();
    cancel.cancel();

    let err = run_update_with_cancel(
        &common::FakePayload::new(&payload),
        &ui,
        &vault,
        &update_deps(&proc, &http),
        &cancel,
    )
    .expect_err("un token cancelado aborta tipado");

    assert!(
        matches!(err, tepochcalli::WizardError::UserAborted),
        "got: {err:?}"
    );
    // El árbol gana el backup U1 y las 2 líneas P5 del `.gitignore` (se
    // aseguran antes de copiar la `api_key`); los 2 configs quedan idénticos.
    let mut after = tree(&vault);
    after.retain(|rel, _| !rel.starts_with(".tepochcalli-backup-"));
    let ignore = after.remove(".gitignore").expect("U1 siembra .gitignore");
    let mut expected = before;
    expected.retain(|rel, _| !rel.starts_with(".tepochcalli-backup-"));
    expected.remove(".gitignore");
    assert_eq!(after, expected);
    let ignore = String::from_utf8(ignore).expect("gitignore utf8");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert!(
            ignore.lines().any(|owned| owned.trim() == line),
            "`{line}` queda antes del backup, got:\n{ignore}"
        );
    }
    assert_eq!(backup_dirs(&vault).len(), 1, "U1 ya había respaldado");
    assert!(
        !vault.join(tepochcalli::STAGING_DIR).exists(),
        "el staging se purga"
    );
}

/// Alcance del rollback de Update: SOLO los 2 configs vuelven; lo ya
/// publicado por U3 se queda (el staging no es un commit global).
#[test]
fn rollback_update_solo_restaura_los_2_configs() {
    use tepochcalli::application::{backup_configs, rollback_update};

    let dir = tmp();
    let vault = dir.path().join("vault");
    update_vault(&vault);
    let saved = backup_configs(&vault)
        .expect("backup U1")
        .expect("hay configs");

    // U2/U3 pisan: merge del json, fichero publicado y staging pendiente.
    write(
        &vault.join("opencode.json"),
        b"{\"mcp\": {\"servers\": {}}}\n",
    );
    write(&vault.join(".opencode/nuevo.md"), b"# publicado\n");
    let staging = vault.join(".tepochcalli-staging");
    std::fs::create_dir_all(&staging).expect("staging pendiente");

    rollback_update(&vault, Some(&saved));

    assert_eq!(
        std::fs::read(vault.join("opencode.json")).expect("json"),
        b"{\"mcp\": {\"servers\": {}}}\n".as_slice(),
        "el json vuelve a sus bytes previos"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("toml"),
        b"[embedding]\nprovider = \"none\"\n".as_slice()
    );
    assert!(
        vault.join(".opencode/nuevo.md").is_file(),
        "lo publicado por U3 no se deshace"
    );
    assert!(!staging.exists(), "el staging se purga");
}

/// Ruta relativa → bytes, recursivo. Los directorios vacíos no aparecen en el
/// mapa: la igualdad es de FICHEROS, no de estructura vacía.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(rel) = path.strip_prefix(dir) {
                    out.insert(rel.to_string_lossy().into_owned(), bytes);
                }
            }
        }
    }
    out
}

fn write(path: &Path, body: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("fixture dir");
    }
    std::fs::write(path, body).expect("fixture file");
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

/// Payload local de 2 `.md` (uno dentro de `00-resources/`).
fn payload(dir: &Path) -> PathBuf {
    write(&dir.join("00-resources").join("nuevo.md"), b"# nuevo\n");
    write(&dir.join("AGENTS.md"), b"# agents\n");
    dir.to_path_buf()
}

/// Vault con runtime previo: config, markers y los artefactos de I4.
fn prior_vault(marker: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join("00-resources/nota.md"), b"# nota del usuario\n");
    write(&vault.join(".obsidian/app.json"), b"{\"theme\":\"dark\"}");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"viejo");
    write(
        &vault.join(".tepochcalli/.install-state"),
        marker.as_bytes(),
    );
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    (dir, vault)
}

#[test]
fn install_fresco_fallido_no_deja_ni_el_directorio() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let payload_dir = payload(&dir.path().join("payload"));
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    ensure_vault_dir(&vault).expect("vault nuevo");
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    // Etapas posteriores simuladas: marker, `bin/`, `venv/` y config.
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        report.is_complete(),
        "el rollback no deja restos del install fresco: {report:?}"
    );
    assert!(
        !vault.exists(),
        "un install fresco fallido no deja ni el directorio"
    );
}

/// Marker legacy a propósito (b10: `F1`/`F2` se ignoran, el preámbulo no
/// marca): los artefactos corroboran I3/I4, e I1 queda como etapa de ESTA
/// corrida — su journal (`.install-intent`) solo lista lo que escribe ahora.
/// Con un intent previo borrarlo destruiría el payload anterior: ese caso
/// queda fuera de la promesa (límite declarado).
#[test]
fn reinstalacion_no_toca_lo_del_usuario_y_restaura_los_bytes() {
    let (dir, vault) = prior_vault("F1\nF2\n");
    let before = tree(&vault);
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    let payload_dir = payload(&dir.path().join("payload"));
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");
    write(
        &vault.join(".tepochcalli/db/index-meta.json"),
        b"{\"model\":\"nuevo\",\"dims\":1}\n",
    );
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );

    rollback_install(&vault, &snapshot);

    assert_eq!(tree(&vault), before, "el árbol vuelve byte a byte");
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "el journal de I1 no sobrevive al rollback"
    );
}

#[test]
fn modelo_previo_sobrevive_y_el_parcial_nuevo_se_purga() {
    let (dir, vault) = prior_vault("I3\nI4\n");
    let old = vault.join(".tepochcalli/models/old@sha");
    write(&old.join("config.json"), b"{}");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    let payload_dir = payload(&dir.path().join("payload"));
    run_phase3(&LocalPayload::new(&payload_dir), &vault).expect("I1 payload");
    // Parcial de esta corrida: directorio vacío (sin pesos) ⇒ se purga.
    // Un snapshot completo nuevo se conservaría (P2, cubierto en el frame B
    // de `int_failure_frame_contract`).
    let new = vault.join(".tepochcalli/models/new@sha");
    std::fs::create_dir_all(&new).expect("snapshot parcial fixture");

    rollback_install(&vault, &snapshot);

    assert!(old.is_dir(), "un modelo previo legítimo nunca se toca");
    assert!(!new.exists(), "el parcial nacido en la corrida se purga");
}

#[test]
fn resume_no_revierte_lo_que_ya_estaba() {
    let (_dir, vault) = prior_vault("I1\nI2\nI3\nI4\n");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    // Solo I5 se escribe en esta corrida.
    write(&vault.join(".tepochcalli/tepochcalli.toml"), b"nuevo");
    write(
        &vault.join(".tepochcalli/db/index-meta.json"),
        b"{\"model\":\"nuevo\",\"dims\":1}\n",
    );
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"I1\nI2\nI3\nI4\nI5\n",
    );

    rollback_install(&vault, &snapshot);

    assert!(
        vault.join(".tepochcalli/bin/uv").is_file(),
        "lo ya instalado (I4) sobrevive a un resume"
    );
    assert!(
        vault.join(".tepochcalli/venv/bin/python").is_file(),
        "lo ya instalado (I4) sobrevive a un resume"
    );
    assert_eq!(
        std::fs::read(vault.join("00-resources/nota.md")).expect("nota"),
        b"# nota del usuario\n",
        "el payload previo y los datos del usuario quedan intactos"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/tepochcalli.toml")).expect("config"),
        b"viejo",
        "la config vuelve a sus bytes previos"
    );
    assert!(
        !vault.join(".tepochcalli/db/index-meta.json").exists(),
        "el sidecar de esta corrida se revierte (ausente antes ⇒ ausente ahora)"
    );
    assert_eq!(
        std::fs::read(vault.join(".tepochcalli/.install-state")).expect("marker"),
        b"I1\nI2\nI3\nI4\n",
        "el marker vuelve a las etapas que ya estaban"
    );
}

/// Hueco #7(a) — `rollback_install` con `executed` VACÍO: el snapshot y el
/// estado actual coinciden ⇒ no se compensa nada, no hay pánico y no se
/// crea ningún temporal.
///
/// Regresión que detecta: si `executed` se calculara mal (p. ej. metiendo
/// etapas que YA estaban en `snapshot.completed`, o compensando por
/// defecto), el rollback tocaría I4 sobre un vault que nunca cambió —
/// `compensate_phase4`/`compensate_phase5` se llevarían `bin/uv` o
/// `venv/`— y `tree()` dejaría de ser byte-idéntico. Un temporal huérfano
/// también aparecería en el mapa.
#[test]
fn rollback_sin_etapas_ejecutadas_es_un_no_op_byte_identico() {
    let (_dir, vault) = prior_vault("I3\nI4\n");
    let before = tree(&vault);
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        report.compensated.is_empty(),
        "sin etapas ejecutadas no se deshizo nada: {report:?}"
    );
    assert_eq!(
        tree(&vault),
        before,
        "sin etapas nuevas el árbol vuelve byte a byte, sin temporales"
    );
    assert!(
        vault.join(".tepochcalli/bin/uv").is_file(),
        "lo ya instalado (I4) no se compensa en una corrida que no lo tocó"
    );
    assert!(
        vault.join(".tepochcalli/venv/bin/python").is_file(),
        "lo ya instalado (I4) no se compensa en una corrida que no lo tocó"
    );
}

/// Hueco #7(b) — PRIMER brazo del orden inverso: I1 en `executed` (jamás
/// ejercitado antes). Runtime preexistente para no disparar el borrado del
/// runtime; el snapshot se captura SIN I1 completado y después I1 «corre»:
/// `opencode.json` con la key gestionada más el marcador.
///
/// Regresión que detecta: si `rollback_install` no restaurara `opencode.json`
/// desde el snapshot, el merge sobreviviría y `tree()` dejaría de ser
/// byte-idéntico. Sin `.bak`: la restauración usa los bytes del snapshot
/// (ADR-022).
#[test]
fn rollback_compensa_i1_y_restaura_opencode_json_desde_el_snapshot() {
    let (_dir, vault) = prior_vault("I3\nI4\n");
    // El fichero del USUARIO, SIN la key gestionada: I1 no está completado
    // en el momento del snapshot.
    let original: &[u8] = b"{\"mcp\":{\"servers\":{\"otro-server\":{}}}}\n";
    write(&vault.join(OPENCODE_JSON), original);
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    let before = tree(&vault);

    // I1 «corrió»: merge con la key, sin `.bak`, más su marcador.
    write(
        &vault.join(OPENCODE_JSON),
        b"{\"mcp\":{\"servers\":{\"otro-server\":{},\"tepochcalli-rag\":{\"type\":\"local\"}}}}\n",
    );
    tepochcalli::mark_phase_done(&vault, tepochcalli::Stage::I1);
    assert!(
        tepochcalli::completed_phases(&vault).contains(&tepochcalli::Stage::I1),
        "el fixture debe dejar I1 completado"
    );

    rollback_install(&vault, &snapshot);

    assert_eq!(
        std::fs::read(vault.join(OPENCODE_JSON)).expect("opencode.json"),
        original,
        "el snapshot restaura los bytes previos de opencode.json"
    );
    assert!(
        !vault.join("opencode.json.bak").exists(),
        "no hay .bak que retirar"
    );
    assert_eq!(
        tree(&vault),
        before,
        "el resto del árbol queda byte-idéntico"
    );
}

/// P0-1 (P1-2): un fichero del usuario creado DESPUÉS del snapshot (mientras
/// la instalación corría) sobrevive al rollback. Antes se hacía
/// `remove_dir_all(vault)` y se lo llevaba por delante.
#[test]
fn rollback_no_borra_el_contenido_del_usuario_creado_tras_el_snapshot() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture"); // no existía

    ensure_vault_dir(&vault).expect("vault nuevo");
    write(&vault.join(".tepochcalli/bin/uv"), b"uv");
    // El usuario guarda una nota mientras la instalación corre.
    write(&vault.join("nota-usuario.md"), "# mía\n".as_bytes());

    let report = rollback_install(&vault, &snapshot);

    assert_eq!(
        std::fs::read(vault.join("nota-usuario.md")).expect("la nota sobrevive"),
        "# mía\n".as_bytes(),
        "un fichero del usuario creado durante el install no se borra"
    );
    assert!(
        !report.preserved.is_empty(),
        "el informe debe declarar el contenido conservado: {report:?}"
    );
    assert!(
        !report.leftovers.iter().any(|p| p.contains("nota-usuario")),
        "lo conservado no es un resto: {report:?}"
    );
}

/// Hueco verificado: I1 escribe fuera del runtime (`.opencode/`,
/// `10-templates/`, `AGENTS.md`, `.gitignore`) ANTES de que exista
/// `.install-intent` (se escribe tras el ÉXITO de I1). Si I1 falla a mitad, la
/// compensación por intent no tiene qué borrar: la verificación debe declarar
/// esas raíces como resto, no afirmar «el vault quedó como estaba».
#[test]
fn rollback_declara_resto_cuando_i1_dejo_ficheros_sin_intent() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).expect("vault preexistente vacío");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    // I1 a medias: mergeó parte del payload y murió antes de write_intent.
    write(&vault.join(".opencode/agents/x.md"), b"# agente\n");

    let report = rollback_install(&vault, &snapshot);

    assert!(
        !report.is_complete(),
        "un residuo sin intent no puede darse por limpio: {report:?}"
    );
    assert!(
        report.leftovers.iter().any(|p| p == ".opencode"),
        "la raíz gestionada que sobrevivió se declara como resto: {report:?}"
    );
}

/// I1 escribe `opencode.json` FUERA del runtime; si la corrida lo pisó sin
/// dejar `.bak` (fallo antes del backup), el rollback debe medir los bytes
/// contra el snapshot y declarar el fichero como resto.
#[test]
fn rollback_detecta_opencode_json_modificado() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join(OPENCODE_JSON), b"{\"mcp\":{\"servers\":{}}}\n");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");

    // Pisado tras el snapshot sin marcar I1 ni dejar .bak.
    write(
        &vault.join(OPENCODE_JSON),
        b"{\"mcp\":{\"servers\":{\"otro\":{}}}}\n",
    );

    let report = rollback_install(&vault, &snapshot);

    assert!(!report.is_complete(), "{report:?}");
    assert!(
        report.leftovers.iter().any(|p| p == OPENCODE_JSON),
        "el opencode.json alterado se declara como resto: {report:?}"
    );
}

/// P0-1: el informe es honesto — si el runtime no se puede borrar, lo declara
/// incompleto en vez de afirmar que el vault quedó como estaba.
#[cfg(unix)]
#[test]
fn rollback_incompleto_cuando_el_runtime_no_se_puede_borrar() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("snapshot del vault fixture");
    ensure_vault_dir(&vault).expect("vault nuevo");
    let runtime = vault.join(".tepochcalli");
    write(&runtime.join("bin/uv"), b"uv");
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o555))
        .expect("runtime de solo lectura");

    let report = rollback_install(&vault, &snapshot);

    // Restaurar permisos para que `tempfile` pueda limpiar su directorio.
    let _ = std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755));

    assert!(
        runtime.is_dir(),
        "fixture: el runtime no se pudo borrar (0o555), así que sigue ahí"
    );
    assert!(
        !report.is_complete(),
        "un runtime que no se pudo borrar deja resto: {report:?}"
    );
    assert!(!report.leftovers.is_empty(), "{report:?}");
}

/// Mapa legacy b10: un `.install-state` con ids F1–F8 no aborta la
/// re-entrada — se traduce a etapas (`F3`→I1, `F4`/`F5`→I4, `F6`→I2+I3,
/// `F7`→I5, `F8`→I1+I5; `F1`/`F2` eran preámbulo). Sin artefactos que lo
/// corroboren, el marker solo no salta etapas con probe `Missing`.
#[test]
fn el_install_state_legacy_se_mapea_a_etapas_sin_abortar() {
    use tepochcalli::{completed_phases, is_phase_done, Stage};

    // Solo marker, sin artefactos: el mapa traduce, el probe manda.
    let dir = tmp();
    let vault = dir.path().join("vault");
    write(&vault.join(".tepochcalli/.install-state"), b"F6\n");
    let done = completed_phases(&vault);
    assert!(done.contains(&Stage::I2), "F6 mapea a I2: {done:?}");
    assert!(done.contains(&Stage::I3), "F6 mapea a I3: {done:?}");
    assert!(
        !is_phase_done(&vault, Stage::I2),
        "sin snapshot no hay skip de I2 aunque el marker lo diga"
    );

    // Fichero legacy completo + artefactos: todo resuelto, sin abortar.
    let dir = tmp();
    let vault = dir.path().join("vault");
    // Artefactos que corroboran el mapa: intent (I1), config (I3), venv (I4).
    write(&vault.join(".tepochcalli/.install-intent"), b"done\n");
    write(
        &vault.join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    );
    write(&vault.join(".tepochcalli/venv/bin/python"), b"python");
    write(
        &vault.join(".tepochcalli/.install-state"),
        b"F1\nF2\nF3\nF4\nF5\nF6\nF7\nF8\n",
    );

    let done = completed_phases(&vault);
    for stage in [Stage::I1, Stage::I2, Stage::I3, Stage::I4, Stage::I5] {
        assert!(
            done.contains(&stage),
            "{stage:?} debe venir del mapa legacy: {done:?}"
        );
        assert!(is_phase_done(&vault, stage));
    }
}
/// P0 (pérdida de datos): un `tepochcalli.toml` que EXISTE y no se puede leer
/// (`EISDIR`, sin permisos ni root) aborta el snapshot con error tipado. Sin
/// snapshot no hay compensación posible — y por tanto el fichero ilegible
/// nunca se borra «porque no existía».
#[cfg(unix)]
#[test]
fn capture_aborta_con_un_config_ilegible_y_no_lo_borra() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let config = vault.join(".tepochcalli/tepochcalli.toml");
    std::fs::create_dir_all(&config).expect("config ilegible (EISDIR)");
    std::fs::write(config.join("api-key"), b"secreto").expect("marca del fixture");

    let got = InstallSnapshot::capture(&vault);

    assert_eq!(
        got.err(),
        Some(tepochcalli::WizardError::PermissionDenied),
        "un fichero ilegible es un error tipado, no «ausente»"
    );
    assert!(
        config.join("api-key").is_file(),
        "el snapshot abortado no borra el config ilegible"
    );
}
