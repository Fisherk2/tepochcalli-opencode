//! Swap atómico D8.4 (T16): el `commit` de la conmutación — fallos de
//! escritura/rename con rollback, salidas «Configurar después» y el mismo
//! modelo, y la conservación del `device` manual (TD-47/ADR-015).
//! Fakes y fixtures en `common/swap_support.rs`.

mod common;

use common::gate_ok;
use common::swap_support::{
    assert_byte_identical, assert_gc_outcome, assert_no_spawns, assert_old_slug_dirs_present,
    confirmed, deps, empty_http, gated, host_with_gpu, installed_vault, local_http, no_stray_temps,
    refresh_ok, refreshed, run_swap_case, sidecar_becomes_nonempty_dir, snapshot, NEW_MODEL,
    OLD_MODEL,
};
use common::{RecordingProc, TapUi};
use tepochcalli::application::swap::run_swap;
use tepochcalli::domain::WizardError;
use tepochcalli::RagHealth;

/// E1-S3 (C1): un sabotaje de la escritura VIVA de la config (el `.tmp`
/// ocupado por un directorio ⇒ rename falla) comparte el mismo abort del
/// resto de ramas: rollback a los bytes previos y cero estado, jamás un
/// half-swap. P0-2: la escritura ya ocurre DESPUÉS del gate, así que el gate
/// corre y solo el refresh queda fuera.
#[test]
fn swap_live_config_write_failure_rolls_back_to_zero_state_like_the_other_branches() {
    let vault = installed_vault();
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir(rt.join("tepochcalli.toml.tmp")).expect("sabotaje del staging .tmp");
    let before = snapshot(vault.path());
    // El gate debe pasar para llegar a la escritura; el fallo es del staging.
    let (result, _ui, proc) = run_swap_case(
        vault.path(),
        vec![0],
        vec![OLD_MODEL.to_string()],
        vec![gate_ok(OLD_MODEL, 384, 1_000_000_000)],
        local_http(OLD_MODEL),
        &confirmed(),
    );
    let err = result.expect_err("el staging saboteado debe abortar el swap");
    assert_eq!(err, WizardError::PermissionDenied);
    assert_byte_identical(vault.path(), &before);
    // P0-2: la materialización precede a la escritura; el refresh nunca corre.
    assert!(
        gated(&proc),
        "el gate materializa antes de escribir la config, argv: {:?}",
        proc.calls()
            .iter()
            .map(|call| &call.args)
            .collect::<Vec<_>>()
    );
    assert!(
        !refreshed(&proc),
        "una escritura de config fallida nunca llega al refresh"
    );
    // El dir saboteador sobrevive por construcción (`remove_file` no borra
    // dirs); los demás temporales no quedan.
    for candidate in [
        rt.join("db").join("index-meta.json").with_extension("tmp"),
        rt.join("db").join("index-meta.json.swap"),
    ] {
        assert!(
            !candidate.exists(),
            "temporal fugado: {}",
            candidate.display()
        );
    }
}

/// GAP 3: «Configurar después» (índice 4) nunca se ejercitaba en el swap.
///
/// Estado que deja, pineado explícitamente: **no** hay gate ni refresh (el
/// índice vivo queda byte-idéntico, servible), la config pasa a
/// `provider = "none"` y el sidecar `index-meta.json` SIGUE describiendo el
/// índice viejo (modelo y dims). Eso es deliberado y correcto: el sidecar
/// describe las filas que hay en disco, que nadie reconstruyó; quien decide
/// el estado RAG es la config (`none` ⇒ `rag_status` degraded / E_NO_EMBEDDER),
/// así que un lector no lee el sidecar como si hubiera un embedder activo.
#[test]
fn swap_to_configure_later_keeps_meta_describing_the_old_index_and_never_refreshes() {
    let vault = installed_vault();
    let rt = vault.path().join(".tepochcalli");
    let before = snapshot(vault.path());
    let (result, _ui, proc) = run_swap_case(
        vault.path(),
        vec![2],
        vec![],
        vec![],
        empty_http(),
        &confirmed(),
    );
    let report = result.expect("«Configurar después» debe completarse sin índice");

    // (a) nada se descarga ni se reindexa: el índice vivo queda intacto.
    assert_no_spawns(&proc, "la salida 5 no lanza gate ni refresh");
    assert!(!gated(&proc) && !refreshed(&proc));
    assert_eq!(
        std::fs::read(rt.join("db").join("chunks.lance")).expect("índice vivo"),
        before.2,
        "el índice vivo no se toca"
    );

    // (b) la config refleja la salida 5: sin provider local y sin modelo.
    let config = std::fs::read_to_string(rt.join("tepochcalli.toml")).expect("config tras el swap");
    assert!(
        config.contains("provider = \"none\""),
        "config en modo none, got:\n{config}"
    );
    assert!(
        !config.contains("model ="),
        "ningún modelo a medias en la config, got:\n{config}"
    );
    assert_eq!(report.health, RagHealth::Degraded);
    assert_eq!(report.dims, None);
    assert_eq!(report.model, "", "la salida 5 no nombra modelo");
    assert_eq!(
        report.rows, 2,
        "sin re-index el conteo sigue siendo el del db previo (2 ficheros)"
    );

    // (c) el sidecar sigue describiendo el índice viejo (pin del estado real).
    let meta = std::fs::read_to_string(rt.join("db").join("index-meta.json"))
        .expect("sidecar tras el swap");
    assert_eq!(
        meta,
        String::from_utf8(before.1).expect("meta utf8"),
        "sin re-index el sidecar sigue describiendo el índice viejo (modelo y dims): \
         la config `none` es la que manda para rag_status"
    );
    assert!(
        meta.contains(OLD_MODEL) && meta.contains("384"),
        "pin explícito del estado que un lector de rag_status encontraría, got:\n{meta}"
    );
    no_stray_temps(vault.path());
}

/// GAP 4: la ventana entre los dos renames del `commit`. La config ya
/// conmutada no puede sobrevivir a un fallo del segundo rename: `run_swap`
/// hace rollback y la config vuelve byte-idéntica (el índice y los modelos ni
/// se tocaron, así que siguen intactos por construcción).
///
/// Fallo forzado elegido: el destino del sidecar es un **directorio no vacío**
/// ⇒ `rename(2)` devuelve `EISDIR` y la operación falla igual como uid 1000 y
/// como root (un `chmod 0555` no vale: root lo atraviesa; y montar un FS de
/// solo lectura no es portable en CI).
#[test]
fn swap_meta_rename_failure_restores_config_byte_identical() {
    let vault = installed_vault();
    let rt = vault.path().join(".tepochcalli");
    let config_before = std::fs::read(rt.join("tepochcalli.toml")).expect("config");
    let index_before = std::fs::read(rt.join("db").join("chunks.lance")).expect("índice vivo");
    // El sidecar pasa a ser un directorio con contenido: el rename final muere.
    sidecar_becomes_nonempty_dir(&rt);
    let meta_path = rt.join("db").join("index-meta.json");

    let (result, _ui, _proc) = run_swap_case(
        vault.path(),
        vec![0],
        vec![NEW_MODEL.to_string()],
        vec![gate_ok(NEW_MODEL, 1024, 3_000_000_000), refresh_ok(2)],
        local_http(NEW_MODEL),
        &confirmed(),
    );
    let err = result.expect_err("un fallo en el segundo rename debe fallar el swap");
    assert_eq!(
        err,
        WizardError::PermissionDenied,
        "error tipado, no un Ok a medias"
    );
    assert!(
        (30..=39).contains(&err.exit_code()),
        "un fallo de FS cae en el rango 30-39, got {}",
        err.exit_code()
    );

    // Cero cambio de estado en lo vivo: config byte-idéntica, índice servable.
    assert_eq!(
        std::fs::read(rt.join("tepochcalli.toml")).unwrap_or_default(),
        config_before,
        "la config debe volver byte-idéntica al snapshot pre-swap (ausente ⇒ difiere)"
    );
    assert_eq!(
        std::fs::read(rt.join("db").join("chunks.lance")).expect("índice tras el fallo"),
        index_before,
        "el índice viejo sigue servable"
    );
    assert_eq!(
        std::fs::read(meta_path.join("marker")).expect("sidecar tras el fallo"),
        b"unreadable-sidecar",
        "el rollback no destruye lo que no pudo fotografiar"
    );
    assert_old_slug_dirs_present(vault.path(), OLD_MODEL);
    no_stray_temps(vault.path());
}

/// Mismo fallo del segundo rename, pero con la config **ausente** de partida
/// (vault degradado al que se le añade por primera vez un embedder): el rollback
/// no puede inventarse un fichero. Estado final: sin config, sidecar intacto y
/// cero `.swap` en el vault.
#[test]
fn swap_meta_rename_failure_keeps_an_absent_config_absent() {
    let vault = installed_vault();
    let rt = vault.path().join(".tepochcalli");
    std::fs::remove_file(rt.join("tepochcalli.toml")).expect("config fuera");
    sidecar_becomes_nonempty_dir(&rt);
    let meta_path = rt.join("db").join("index-meta.json");

    let (result, _ui, _proc) = run_swap_case(
        vault.path(),
        vec![0],
        vec![NEW_MODEL.to_string()],
        vec![gate_ok(NEW_MODEL, 1024, 3_000_000_000), refresh_ok(2)],
        local_http(NEW_MODEL),
        &confirmed(),
    );
    let err = result.expect_err("un fallo en el segundo rename debe fallar el swap");
    assert_eq!(err, WizardError::PermissionDenied);
    assert!(
        !rt.join("tepochcalli.toml").exists(),
        "config ausente antes del swap debe seguir ausente"
    );
    assert_eq!(
        std::fs::read(meta_path.join("marker")).expect("sidecar tras el fallo"),
        b"unreadable-sidecar",
        "el rollback no destruye lo que no pudo fotografiar"
    );
    no_stray_temps(vault.path());
}

/// GAP 11a: swap al MISMO modelo (el preset default ya vigente y cacheado).
/// Intencionado: `docs/APPFLOW.md` journey (f) paso 5 y
/// `specs/spec-embeddings.md` §Procedimiento de swap purgan el modelo
/// **anterior** tras un re-index exitoso; si el "anterior" es el vigente,
/// borrarlo dejaría el índice vivo sin embedder de consulta (otra descarga de
/// 470MB, o `E_OFFLINE_NO_CACHE` sin red).
#[test]
fn swap_to_the_same_model_does_not_purge_models() {
    let vault = installed_vault();
    let rt = vault.path().join(".tepochcalli");
    let (result, _ui, _proc) = run_swap_case(
        vault.path(),
        vec![0],
        vec![OLD_MODEL.to_string()],
        vec![gate_ok(OLD_MODEL, 384, 1_000_000_000), refresh_ok(2)],
        local_http(OLD_MODEL),
        &confirmed(),
    );
    let report = result.expect("re-elegir el mismo modelo debe completar el swap");

    assert_eq!(report.model, OLD_MODEL);
    // El swap se completa igual (conmutación), solo se salta la purga.
    assert_gc_outcome(vault.path(), OLD_MODEL, OLD_MODEL, false);
    assert!(
        std::fs::read_to_string(rt.join("tepochcalli.toml"))
            .expect("config tras el swap")
            .contains(OLD_MODEL),
        "el swap se completa igual (conmutación, no purga)"
    );
}

/// GAP 11b: swap a `none` («Configurar después»). Intencionado que la caché
/// del modelo viejo sobreviva: el journey (f) de `docs/APPFLOW.md` y
/// `specs/spec-embeddings.md` §Procedimiento de swap solo purgan tras un
/// re-index exitoso con el modelo nuevo, y aquí no hubo re-index
/// (`swap_to_configure_later_...` pinea que el sidecar sigue describiendo el
/// índice viejo). `models/` sigue siendo el embedder que `search` necesita
/// para embeber consultas: purgarlo rompería las lecturas del índice vivo.
#[test]
fn swap_to_none_keeps_the_previous_model_cache() {
    let vault = installed_vault();
    let (result, _ui, _proc) = run_swap_case(
        vault.path(),
        vec![2],
        vec![],
        vec![],
        empty_http(),
        &confirmed(),
    );
    let report = result.expect("«Configurar después» debe completarse sin índice");
    assert_eq!(report.health, RagHealth::Degraded);
    assert_gc_outcome(vault.path(), OLD_MODEL, OLD_MODEL, false);
}

/// TD-47 / ADR-015 §4.4 (c): un `device` escrito a mano sobrevive a la
/// re-entrada `config embedder`. Elegir la fila CUDA de V-10 reescribe el
/// MISMO valor (`cuda:0`, no `cuda`) y no hay segundo prompt de device.
#[test]
fn swap_preserves_a_hand_written_device() {
    let vault = installed_vault();
    let config = vault.path().join(".tepochcalli").join("tepochcalli.toml");
    // Elección manual con índice de GPU: el caso que ADR-015 cita.
    std::fs::write(
        &config,
        "[embedding]\nprovider = \"local\"\nmodel = \"paraphrase-multilingual-MiniLM-L12-v2\"\ndevice = \"cuda:0\"\n",
    )
    .expect("config con device manual");
    // Fila 1 de V-10 con GPU = CUDA.
    let ui = TapUi::new(vec![1], vec![OLD_MODEL.to_string()]);
    let host = host_with_gpu();
    let proc = RecordingProc::scripted([gate_ok(OLD_MODEL, 384, 1_000_000_000), refresh_ok(2)]);
    run_swap(
        &deps(&ui, &host, &proc, &local_http(OLD_MODEL)),
        vault.path(),
        &confirmed(),
    )
    .expect("el swap local debe completarse conservando el device");

    // Sin segundo prompt: la fila de V-10 ya decidió el dispositivo.
    assert!(
        !ui.events().into_iter().any(|event| matches!(
            event,
            common::UiEvent::Select { ref prompt, .. } if prompt.contains("Dispositivo")
        )),
        "el device no se vuelve a preguntar: {:?}",
        ui.events()
    );
    let after = std::fs::read_to_string(&config).expect("config tras el swap");
    assert!(
        after.contains("device = \"cuda:0\""),
        "el device manual sobrevive a la re-entrada, got:\n{after}"
    );
}
