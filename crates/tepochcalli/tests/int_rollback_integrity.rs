//! R-offline-3 (T15): el rollback restaura los bytes del snapshot y borra lo
//! que la corrida añadió — notas, PDFs y `.obsidian/` nunca se tocan.
//!
//! Vaults `tempfile` reales (D26: sin puerto FS) y sin procesos hijo.

// `common` es módulo compartido: este target no toca la mayoría de fakes.
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::helpers;

use tepochcalli::adapters::LocalPayload;
use tepochcalli::application::{ensure_vault_dir, rollback_install, run_phase3, InstallSnapshot};
use tepochcalli::OPENCODE_JSON;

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
