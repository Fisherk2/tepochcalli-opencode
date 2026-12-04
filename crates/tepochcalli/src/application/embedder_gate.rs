//! Gate `test-embed` y snapshot del modelo (F6/T6c, D59).
//!
//! Ejecuta `venv python -m tepochcalli_flow embed-check --model <id>
//! [--revision <sha>]` y verifica que `<models>/<slug>@<sha>/` quedó
//! materializado antes de escribir la config.
//!
//! Tramo 501-700 de CODE_STYLE (545 líneas): un solo tema — gate, snapshot
//! verificado/purgado y consentimiento one-shot del código remoto. Corte
//! natural pendiente: separar `models_snapshot` + `purge_partials`.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::{is_sha40_revision, CancelToken, WizardError};
use crate::ports::{CommandRunner, Ui};

use super::embedder_estimate::measured_mb;
use super::embedder_menu::Provenance;
use super::flow_cli::MODELS_DIR;
use super::flow_contract::{
    parse_probe, spawn_gate, spawn_gate_with_trust, spawn_probe, stash_gate_cause, GateCause,
    GateOk,
};
use super::installer::RUNTIME_DIR;

/// Guarda del borde del gate (ADR-020 §4.5): toda revisión declarada debe ser
/// commit SHA de 40 hex. Se ejecuta ANTES de `spawn_gate` y antes incluso de
/// mostrar la pantalla de descarga; nunca dentro del materializador.
fn validate_revision(revision: Option<&str>) -> Result<(), WizardError> {
    if revision.is_some_and(|revision| !is_sha40_revision(revision)) {
        Err(WizardError::ModelInvalid)
    } else {
        Ok(())
    }
}

/// Runs `venv python -m tepochcalli_flow embed-check --model <id> [--revision
/// <sha>]` (spawn trunk + parser del contrato compartido, T11/S5). `ok:false`
/// ⇒ `ModelLoadFailed`, con la causa real en `flow_contract::take_gate_cause`;
/// `ModelInvalid` queda reservado al pre-filtro HF de la ruta 3. Un gate roto o
/// ilegible es `PhaseFailed`.
pub(super) fn run_gate(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<GateOk, WizardError> {
    validate_revision(revision)?;
    let out = spawn_gate(proc, vault, model_id, revision, token, cancel)?;
    parse_gate(&out.stdout)
}

/// Igual que `run_gate`, con el flag de confianza ya concedido en interactivo.
/// El booleano explícito conserva la firma de los callers que no conceden
/// nada (mantenimiento, reindex).
pub(super) fn run_gate_with_trust(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    trust_remote_code: bool,
) -> Result<GateOk, WizardError> {
    validate_revision(revision)?;
    let out = spawn_gate_with_trust(
        proc,
        vault,
        model_id,
        revision,
        token,
        cancel,
        trust_remote_code,
    )?;
    parse_gate(&out.stdout)
}

/// Parámetros del gate que viajan juntos: id del modelo, revisión pineada
/// (opcional), token de una descarga `gated` (solo al env del hijo) y si se
/// exige snapshot materializado. Evita la firma de 8 argumentos y el error de
/// intercambiar `model_id` por `revision`.
#[derive(Debug, Clone, Copy)]
pub(super) struct GateRequest<'a> {
    pub(super) model_id: &'a str,
    pub(super) revision: Option<&'a str>,
    pub(super) token: Option<&'a str>,
    /// `true` en F6: un `ok` sin snapshot es `PhaseFailed` y NO se anuncia. El
    /// swap re-indexa a continuación y no exige el snapshot del gate.
    pub(super) verify: bool,
}

/// Gate cancelable (R-offline-2): la descarga corre bajo la pantalla de
/// cancelación de la UI (Esc/Ctrl+C disparan el token); una cancelación purga
/// los snapshots que dejó a medias y NADA MÁS. Un gate roto conserva el
/// comportamiento actual (sin purga: puede no haber descargado nada).
/// `non_interactive` llega explícitamente desde las flags del CLI: nunca se
/// adivina del argv global ni del tipo de UI.
pub(super) fn run_gate_cancellable(
    ui: &dyn Ui,
    proc: &dyn CommandRunner,
    vault: &Path,
    request: GateRequest<'_>,
    cancel: &CancelToken,
    non_interactive: bool,
) -> Result<GateOk, WizardError> {
    validate_revision(request.revision)?;
    set_remote_code_consent(false);
    let trust_remote_code = consent_custom_code(ui, proc, vault, request, cancel, non_interactive)?;
    let before = models_snapshot(vault);
    let mut outcome: Option<Result<GateOk, WizardError>> = None;
    // La ruta es la misma que `flow_cli` pasa como `HF_HOME`: así el usuario
    // ve dónde caen los ~470 MB antes de que empiece la descarga.
    let models = vault
        .join(RUNTIME_DIR)
        .join(MODELS_DIR)
        .to_string_lossy()
        .replace('\\', "/");
    ui.run_cancellable(
        &format!("Downloading model to {models}/"),
        cancel,
        &mut || {
            outcome = Some(run_gate_with_trust(
                proc,
                vault,
                request.model_id,
                request.revision,
                request.token,
                Some(cancel),
                trust_remote_code,
            ));
        },
    );
    if outcome.is_some() {
        mark_gate_stage();
    }
    match outcome {
        Some(Err(WizardError::UserAborted)) => {
            purge_partials(vault, &before);
            Err(WizardError::UserAborted)
        }
        Some(other) => other,
        None => Err(WizardError::Internal),
    }
}

/// Gate + verificación + panel «Embedding OK»: la misma lectura (dims y RSS
/// medidos) para F6 (preset e id libre) y para el swap. La verificación va
/// antes del panel: un `ok` sin snapshot no se anuncia.
pub(super) fn gate_and_report(
    ui: &dyn Ui,
    proc: &dyn CommandRunner,
    vault: &Path,
    request: GateRequest<'_>,
    cancel: &CancelToken,
    non_interactive: bool,
) -> Result<GateOk, WizardError> {
    let gate = run_gate_cancellable(ui, proc, vault, request, cancel, non_interactive)?;
    if request.verify {
        verify_materialized(vault, request.model_id, request.revision)?;
    }
    ui.panel(
        "Embedding OK",
        &format!(
            "model {} · dims {} · RSS peak {}MB ({})\n\
             Changing the embedder later requires re-indexing your materials: run \
             index_refresh from the harness (or tepochcalli reindex).",
            gate.model,
            gate.dims,
            measured_mb(gate.rss_peak_bytes),
            Provenance::Measured.label()
        ),
    );
    Ok(gate)
}

thread_local! {
    /// Constancia en memoria de UNA concesión interactiva (ADR-020 §4.4). El
    /// caller la consume al escribir la config; se pone a `false` al empezar
    /// cada gate para que una corrida no herede el «Sí» de la anterior.
    static REMOTE_CODE_CONSENT: Cell<bool> = const { Cell::new(false) };
}

fn set_remote_code_consent(value: bool) {
    REMOTE_CODE_CONSENT.with(|cell| cell.set(value));
}

/// Toma (y vacía) la concesión de esta corrida: el writer de `[embedding]`
/// añade `trust_remote_code = true` SOLO si el usuario la dio en interactivo.
#[must_use]
pub(super) fn take_remote_code_consent() -> bool {
    REMOTE_CODE_CONSENT.with(Cell::take)
}

/// Guarda de `custom_code`/`auto_map` antes de cualquier descarga o import
/// (ADR-020 §4.4: denegar por omisión). El probe es metadata-only, así que
/// puede correrse antes de saber si el usuario confía en el repo.
fn consent_custom_code(
    ui: &dyn Ui,
    proc: &dyn CommandRunner,
    vault: &Path,
    request: GateRequest<'_>,
    cancel: &CancelToken,
    non_interactive: bool,
) -> Result<bool, WizardError> {
    // shortcut: sin SHA de 40 hex no existe el contrato del probe (su argv lo
    // exige); sin veredicto no hay concesión que pedir ni constancia que
    // escribir. El gate sigue su camino previo hasta que haya SHA pineado.
    let Some(sha) = request.revision else {
        return Ok(false);
    };
    let out = spawn_probe(proc, vault, request.model_id, sha, request.token, cancel)?;
    let probe = parse_probe(&out.stdout)?;
    if !probe.custom_code {
        return Ok(false);
    }
    let files = if probe.py_files.is_empty() {
        "(no .py files declared)".to_string()
    } else {
        probe
            .py_files
            .iter()
            .map(|file| format!("  - {file}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let warning = format!(
        "repo {} @ {} declares custom code (custom_code / auto_map):\n{}\n\
         That third-party code would run INSIDE the vault's venv and could read \
         00-resources/ (your material), .tepochcalli/db/ (the index) and \
         .tepochcalli/tepochcalli.toml (the config with the API key in plaintext). \
         Denying is the default option.",
        probe.repo, probe.revision, files
    );
    ui.panel("Custom model code", &warning);

    if non_interactive {
        // Sin TTY no hay a quién advertir: la denegación es absoluta. Una
        // constancia previa NO autoriza una descarga nueva aquí; solo permite
        // al runtime cargar un snapshot ya materializado (lo resuelve el flow).
        ui.panel(
            "Model rejected in --non-interactive",
            "Without a TTY there is no possible confirmation: nothing is downloaded \
             or written. Re-run interactively and, if appropriate, use \
             `tepochcalli config embedder`.",
        );
        stash_gate_cause(Some(GateCause {
            error: WizardError::ModelInvalid,
            error_code: None,
            detail: Some(format!(
                "{} @ {} requires trust_remote_code; re-enter with: `tepochcalli config embedder`",
                probe.repo, probe.revision
            )),
        }));
        return Err(WizardError::ModelInvalid);
    }

    let choice = ui.select(
        "Trust this third-party code and continue?",
        &["No (recommended)", "Yes, run the code and continue"],
        0,
    )?;
    match choice {
        1 => {
            set_remote_code_consent(true);
            Ok(true)
        }
        // Cualquier otra respuesta (No, Esc, índice inesperado) deniega.
        _ => Err(WizardError::UserAborted),
    }
}

thread_local! {
    /// Buzón de una sola lectura para el hito de descarga: el punto de UI del
    /// gate lo marca y `install_phases` lo consume. Swap no lo lee, así que su
    /// barra de seis hitos no se adelanta.
    static GATE_STAGE: Cell<bool> = const { Cell::new(false) };
}

fn mark_gate_stage() {
    GATE_STAGE.with(|cell| cell.set(true));
}

/// Toma (y vacía) el aviso de que el gate corrió en esta hebra.
#[must_use]
pub fn take_gate_stage() -> bool {
    GATE_STAGE.with(Cell::take)
}

/// Nombres de los snapshots de `models/` antes del gate (R-offline-2).
/// `.cache/` se excluye: `purge_partials` la conserva como workspace, así que
/// compararla contra el snapshot la haría aparecer como resto (I-2).
pub(super) fn models_snapshot(vault: &Path) -> BTreeSet<String> {
    std::fs::read_dir(vault.join(RUNTIME_DIR).join(MODELS_DIR))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != MODEL_CACHE_DIR)
                .collect()
        })
        .unwrap_or_default()
}

/// Workspace `.cache/` del flow (`model_store.ensure_local_model`). NO sirve
/// para continuar una descarga: huggingface_hub 1.33.0 limpia los blobs interrumpidos
/// en su `finally`, y los reintentos con Range viven solo DENTRO de una misma
/// corrida. Se conserva como workspace del vault, no como promesa de reanudar.
const MODEL_CACHE_DIR: &str = ".cache";

/// Borra SOLO los snapshots nuevos que no estaban antes: el snapshot canónico
/// de `before` y el workspace `.cache/` nunca se tocan. Errores de fs se
/// ignoran (higiene, no dato del usuario).
pub(super) fn purge_partials(vault: &Path, before: &BTreeSet<String>) {
    let dir = vault.join(RUNTIME_DIR).join(MODELS_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != MODEL_CACHE_DIR && !before.contains(&name) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// `BAAI/bge-m3` → `BAAI__bge-m3`: un id con `/` no puede anidar el
/// directorio del snapshot. Espejo de `tepochcalli_flow.config.model_slug`.
fn model_slug(model: &str) -> String {
    model.replace('/', "__")
}

/// Snapshot estable del modelo: `<vault>/.tepochcalli/models/<slug>@<sha>/` —
/// la MISMA fórmula que `tepochcalli_flow.config.Config.embedding_model_path`
/// (write y read cargan ese path, D59).
fn model_dir(vault: &Path, model: &str, revision: &str) -> PathBuf {
    vault
        .join(RUNTIME_DIR)
        .join(MODELS_DIR)
        .join(format!("{}@{revision}", model_slug(model)))
}

/// `true` cuando el directorio existe y NO está vacío (misma regla que
/// `tepochcalli_flow.model_store.is_materialized`).
fn is_materialized(dir: &Path) -> bool {
    dir.is_dir()
        && std::fs::read_dir(dir)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
}

/// AC T6(c): tras un gate `ok`, el snapshot debe estar materializado. Sin SHA
/// (la API de HF no respondió: el CLI heredó el default del vault) no se puede
/// nombrar el directorio — basta un `<slug>@*` no vacío.
pub(super) fn verify_materialized(
    vault: &Path,
    model: &str,
    revision: Option<&str>,
) -> Result<(), WizardError> {
    let ok = match revision {
        Some(sha) => is_materialized(&model_dir(vault, model, sha)),
        None => {
            let prefix = format!("{}@", model_slug(model));
            std::fs::read_dir(vault.join(RUNTIME_DIR).join(MODELS_DIR))
                .map(|entries| {
                    entries.flatten().any(|entry| {
                        entry.file_name().to_string_lossy().starts_with(&prefix)
                            && is_materialized(&entry.path())
                    })
                })
                .unwrap_or(false)
        }
    };
    if ok {
        Ok(())
    } else {
        // El gate dijo `ok` pero no dejó snapshot: fallo de fase. `main` lo
        // compensa a la salida 5 (config `none`) — nunca media config.
        Err(WizardError::PhaseFailed)
    }
}

fn parse_gate(body: &str) -> Result<GateOk, WizardError> {
    super::flow_contract::parse_gate(body)
}

#[cfg(test)]
mod tests {
    use super::{
        is_materialized, mark_gate_stage, model_dir, models_snapshot, parse_gate, purge_partials,
        set_remote_code_consent, take_gate_stage, take_remote_code_consent,
    };

    /// La concesión es de UNA corrida: el writer la consume una sola vez y
    /// el gate la pone a `false` al empezar (sin herencia entre corridas).
    #[test]
    fn embedder_gate_remote_code_consent_is_one_shot() {
        set_remote_code_consent(false);
        assert!(!take_remote_code_consent());
        set_remote_code_consent(true);
        assert!(take_remote_code_consent(), "el Sí llega al writer");
        assert!(!take_remote_code_consent(), "una sola lectura");
    }

    #[test]
    fn gate_marca_un_solo_hito_de_descarga_para_el_install() {
        assert!(!take_gate_stage(), "buzón vacío al empezar");
        mark_gate_stage();
        assert!(take_gate_stage(), "el punto de UI del gate lo reporta");
        assert!(!take_gate_stage(), "una sola lectura");
    }

    /// R-offline-2 / T4: la purga borra SOLO lo que nació durante la descarga
    /// cancelada; el snapshot previo y el workspace `.cache/` sobreviven.
    #[test]
    fn purge_partials_removes_only_the_new_snapshot() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let models = vault.path().join(".tepochcalli").join("models");
        let old = models.join("old@sha");
        let new = models.join("new@sha");
        if let Err(err) = std::fs::create_dir_all(&old) {
            panic!("mkdir old: {err}");
        }
        // Snapshot ANTES del gate: solo `old@sha` existía.
        let before = models_snapshot(vault.path());
        if let Err(err) = std::fs::create_dir_all(&new) {
            panic!("mkdir new: {err}");
        }
        let cache = models.join(".cache");
        if let Err(err) = std::fs::create_dir_all(&cache) {
            panic!("mkdir cache: {err}");
        }
        if let Err(err) = std::fs::write(cache.join("partial.incomplete"), b"x") {
            panic!("write cache: {err}");
        }
        purge_partials(vault.path(), &before);
        assert!(old.is_dir(), "un modelo previo legítimo nunca se toca");
        assert!(
            !new.exists(),
            "el parcial de la descarga cancelada se borra"
        );
        assert!(
            cache.join("partial.incomplete").is_file(),
            "`.cache/` se conserva como workspace: huggingface_hub 1.33.0 \
             limpia los blobs interrumpidos en `finally`"
        );
    }

    /// Sin `models/` (vault recién creado) no hay nada que purgar ni que
    /// romper: el snapshot es vacío y la purga es un no-op.
    #[test]
    fn purge_partials_tolerates_a_missing_models_dir() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let before = models_snapshot(vault.path());
        assert!(before.is_empty());
        purge_partials(vault.path(), &before);
    }

    /// El path estable del snapshot es el MISMO que resuelven write y read del
    /// flow (`config.py`: `model_slug` + `embedding_model_path`). Los dos
    /// literales son SHAs reales de HF; si la fórmula cambia en un lado, este
    /// test lo dice antes de que el read path devuelva `E_MODEL_INVALID`.
    #[test]
    fn model_dir_is_the_flow_snapshot_path() {
        let vault = std::path::Path::new("/v");
        assert_eq!(
            model_dir(
                vault,
                "paraphrase-multilingual-MiniLM-L12-v2",
                "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
            ),
            vault.join(".tepochcalli").join("models").join(
                "paraphrase-multilingual-MiniLM-L12-v2@e8f8c211226b894fcb81acc59f3b34ba3efd5f42"
            )
        );
        // Un id con `/` es UN nivel de directorio, no una ruta anidada.
        assert_eq!(
            model_dir(vault, "BAAI/bge-m3", "5617a9f"),
            vault
                .join(".tepochcalli")
                .join("models")
                .join("BAAI__bge-m3@5617a9f")
        );
    }

    /// Regla de `model_store.is_materialized`: directorio presente **y** con
    /// algo dentro. El vacío (o el ausente) no cuenta.
    #[test]
    fn is_materialized_needs_a_non_empty_dir() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let dir = model_dir(
            vault.path(),
            "paraphrase-multilingual-MiniLM-L12-v2",
            "abc123",
        );
        assert!(!is_materialized(&dir), "ausente no está materializado");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            panic!("mkdir: {err}");
        }
        assert!(!is_materialized(&dir), "un directorio vacío no cuenta");
        if let Err(err) = std::fs::write(dir.join("config.json"), b"{}") {
            panic!("write: {err}");
        }
        assert!(is_materialized(&dir), "con contenido sí está materializado");
    }

    #[test]
    fn gate_ok_parses_model_dims_and_rss() {
        match parse_gate("{\"ok\":true,\"model\":\"m\",\"dims\":384,\"rss_peak_bytes\":650000000}")
        {
            Ok(gate) => {
                assert_eq!(gate.model, "m");
                assert_eq!(gate.dims, 384);
                assert_eq!(gate.rss_peak_bytes, 650_000_000);
            }
            Err(err) => panic!("valid gate must parse, got: {err:?}"),
        }
    }

    #[test]
    fn gate_false_is_a_load_failure_not_the_hf_tag_prefilter() {
        // `ModelInvalid` está reservado al pre-filtro de tags de la ruta 3;
        // un `ok:false` del gate nunca puede reclamar ese significado.
        for body in [
            "{\"ok\":false,\"code\":\"E_MODEL_INVALID\"}",
            "{\"ok\":false,\"error_code\":\"E_NET_LOAD\",\"detail\":\"cuda: no device\"}",
        ] {
            let err = parse_gate(body).expect_err("gate must reject");
            assert_ne!(
                err,
                crate::domain::WizardError::ModelInvalid,
                "gate rejection must not be labelled as the HF pre-filter: {body}"
            );
        }
        match parse_gate("not json at all") {
            Err(crate::domain::WizardError::PhaseFailed) => {}
            other => panic!("garbled gate must fail the phase, got: {other:?}"),
        }
    }
}
