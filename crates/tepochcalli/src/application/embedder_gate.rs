//! Gate `test-embed` and model snapshot (I5/T6c, D59).
//!
//! Run `venv python -m tepochcalli_flow embed-check --model <id>
//! [--revision <sha>]` and verify that `<models>/<slug>@<sha>/` was
//! materialized before writing the config.
//!
//! CODE_STYLE span ≤500: single topic — gate, verified/purged snapshot, and
//! remote code one-shot consent.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::{is_sha40_revision, CancelToken, WizardError};
use crate::ports::{CommandRunner, Ui};

use super::embedder_estimate::measured_mb;
use super::embedder_types::Provenance;
use super::flow_cli::MODELS_DIR;
use super::flow_contract::{
    parse_probe, spawn_gate_with_trust, spawn_probe, stash_gate_cause, GateCause, GateOk,
};
use super::installer::RUNTIME_DIR;
use super::model_download::{
    model_slug, purge_new_snapshots, snapshot_is_materialized, snapshot_names, snapshot_prefix,
};

/// Gate Edge Guard (ADR-020 §4.5): Any revision declared must be a 40 hex SHA commit.
/// It runs BEFORE `spawn_gate_with_trust` and before even showing the download screen;
/// never inside the materializer.
fn validate_revision(revision: Option<&str>) -> Result<(), WizardError> {
    if revision.is_some_and(|revision| !is_sha40_revision(revision)) {
        Err(WizardError::ModelInvalid)
    } else {
        Ok(())
    }
}

/// Verified gate offline environment (`GateRequest.verify`): the model has
/// already been downloaded by C2/I2 only once via HF CLI; the gate validates
/// it LOCALLY and never loses weight. The consent probe (`spawn_probe`) does
/// not have it: it is still online to read the `custom_code` metadata.
const GATE_OFFLINE_ENV: [(&str, &str); 2] =
    [("HF_HUB_OFFLINE", "1"), ("TRANSFORMERS_OFFLINE", "1")];

/// Runs `venv python -m tepochcalli_flow embed-check --model <id> [--revision
/// <sha>]` (spawn trunk + shared contract parser, T11/S5), with the trust flag
/// only when the user has already granted it in interactive. `offline` (from
/// `GateRequest.verify`) forces gate child without hub network.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_gate_with_trust(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    trust_remote_code: bool,
    device: Option<&str>,
    offline: bool,
) -> Result<GateOk, WizardError> {
    validate_revision(revision)?;
    let extra_env: &[(&str, &str)] = if offline { &GATE_OFFLINE_ENV } else { &[] };
    let out = spawn_gate_with_trust(
        proc,
        vault,
        model_id,
        revision,
        token,
        cancel,
        trust_remote_code,
        device,
        extra_env,
    )?;
    parse_gate(&out.stdout)
}

/// Gate parameters that travel together: model id, pinned revision
/// (optional), token of a `gated` download (only to the child env) and
/// whether a materialized snapshot is required. Avoids signing 8 arguments
/// and the error of exchanging `model_id` for `revision`.
#[derive(Debug, Clone, Copy)]
pub(super) struct GateRequest<'a> {
    pub(super) model_id: &'a str,
    pub(super) revision: Option<&'a str>,
    /// Device persisted to load in the gate (ADR-026); `None` only on
    /// paths without a local provider (a fallback is never invented).
    pub(super) device: Option<&'a str>,
    pub(super) token: Option<&'a str>,
    /// `true` on I5: an `ok` without snapshot is `PhaseFailed` and is NOT
    /// announced.
    pub(super) verify: bool,
}

/// Gate cancelable (R-offline-2): download runs under UI cancellation screen
/// (Esc/Ctrl+C triggers token); A cancellation purges the snapshots you left
/// half-done and NOTHING ELSE. A broken gate retains the current behavior (no
/// purge: it may not have flushed anything). `non_interactive` comes
/// explicitly from the CLI flags: it is never guessed from the global argv or
/// the UI type.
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
    // The path is the same as what `flow_cli` passes as `HF_HOME`: so the
    // user sees where the ~470MB lands before the download starts.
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
                request.device,
                request.verify,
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

/// Gate + verification + “Embedding OK” announcement as log lines (F7): the
/// same reading (measured dims and RSS) for I2 (preset and free id) and I5.
/// The verification goes before the announcement: an `ok` without snapshot
/// is not announced.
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
    // F7: informative announcement through the log seam, without a
    // titled screen within the operation bar.
    let announcement = format!(
        "Embedding OK: model {} · dims {} · RSS peak {}MB ({})\n\
         Changing the embedder later requires re-indexing your materials: run \
         index_refresh from the harness.",
        gate.model,
        gate.dims,
        measured_mb(gate.rss_peak_bytes),
        Provenance::Measured.label()
    );
    for line in announcement.lines() {
        crate::ports::emit_log(line);
    }
    Ok(gate)
}

thread_local! {
    /// Record in memory of ONE interactive concession (ADR-020 §4.4). The
    /// caller consumes it when writing the config; It is set to `false` at
    /// the beginning of each gate so that a run does not inherit the "Yes"
    /// of the previous one.
    static REMOTE_CODE_CONSENT: Cell<bool> = const { Cell::new(false) };
}

fn set_remote_code_consent(value: bool) {
    REMOTE_CODE_CONSENT.with(|cell| cell.set(value));
}

/// Takes (and empties) the grant for this run: the `[embedding]` writer adds
/// `trust_remote_code = true` ONLY if the user gave it interactively.
#[must_use]
pub(super) fn take_remote_code_consent() -> bool {
    REMOTE_CODE_CONSENT.with(Cell::take)
}

/// Save `custom_code`/`auto_map` before any download or import (ADR-020
/// §4.4: deny by default). The probe is metadata-only, so it can be run
/// before knowing if the user trusts the repo.
fn consent_custom_code(
    ui: &dyn Ui,
    proc: &dyn CommandRunner,
    vault: &Path,
    request: GateRequest<'_>,
    cancel: &CancelToken,
    non_interactive: bool,
) -> Result<bool, WizardError> {
    // shortcut: without 40 hex SHA the probe contract does not exist (its
    // argv requires it); Without a verdict there is no concession to ask for
    // and no record to write. The gate continues its previous path until the
    // SHA has been pinned.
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
        // Without TTY there is no one to warn: the denial is absolute. A
        // previous record does NOT authorize a new download here; It only
        // allows the runtime to load an already materialized snapshot (resolved
        // by flow).
        ui.panel(
            "Model rejected in --non-interactive",
            "Without a TTY there is no possible confirmation: nothing is downloaded \
             or written. Re-run interactively and, if appropriate, use \
             `uvx tepochcalli config embedder`.",
        );
        stash_gate_cause(Some(GateCause {
            error: WizardError::ModelInvalid,
            error_code: None,
            detail: Some(format!(
                "{} @ {} requires trust_remote_code; re-enter with: `uvx tepochcalli config embedder`",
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
        // Any other response (No, Esc, unexpected index) denies.
        _ => Err(WizardError::UserAborted),
    }
}

thread_local! {
    /// Read-only mailbox for download milestone: marked by gate UI point and
    /// consumed by `install_phases`. Swap doesn't read it, so his six
    /// milestone bar doesn't come forward.
    static GATE_STAGE: Cell<bool> = const { Cell::new(false) };
}

fn mark_gate_stage() {
    GATE_STAGE.with(|cell| cell.set(true));
}

/// Takes (and empties) the notice that the gate ran on this
/// thread.
#[must_use]
pub fn take_gate_stage() -> bool {
    GATE_STAGE.with(Cell::take)
}

/// Names of the `models/` snapshots before the gate (R-offline-2). Fine
/// delegation in `model_download`: the gate and the rollback share the same
/// photo without duplicating the walk (S2 separates download from gate; the
/// bookkeeping `.cache/` is excluded by the owner, not this wrapper).
pub(super) fn models_snapshot(vault: &Path) -> BTreeSet<String> {
    snapshot_names(&vault.join(RUNTIME_DIR).join(MODELS_DIR))
}

/// Delete ONLY new snapshots that were not in `before` (fine delegation to
/// `model_download`; the canonical snapshot and `.cache/` are never touched).
/// No promise to continue between processes: huggingface_hub 1.33.0 cleans up
/// interrupted blobs in its `finally` and retries with Range live only within
/// a single run.
pub(super) fn purge_partials(vault: &Path, before: &BTreeSet<String>) {
    purge_new_snapshots(&vault.join(RUNTIME_DIR).join(MODELS_DIR), before);
}

/// Stable model snapshot: `<vault>/.tepochcalli/models/<slug>@<sha>/` — the
/// SAME formula as `tepochcalli_flow.config.Config.embedding_model_path`
/// (write and read load that path, D59).
fn model_dir(vault: &Path, model: &str, revision: &str) -> PathBuf {
    vault
        .join(RUNTIME_DIR)
        .join(MODELS_DIR)
        .join(format!("{}@{revision}", model_slug(model)))
}

/// AC T6(c): after an 'ok' gate, the snapshot must be materialized. Without
/// SHA (the HF API did not respond: the CLI inherited the default from the
/// vault) you cannot name the directory — a `<slug>@*` with weights outside of
/// `.cache/` is enough.
pub(super) fn verify_materialized(
    vault: &Path,
    model: &str,
    revision: Option<&str>,
) -> Result<(), WizardError> {
    let ok = match revision {
        Some(sha) => snapshot_is_materialized(&model_dir(vault, model, sha)),
        None => {
            let prefix = snapshot_prefix(model);
            std::fs::read_dir(vault.join(RUNTIME_DIR).join(MODELS_DIR))
                .map(|entries| {
                    entries.flatten().any(|entry| {
                        entry.file_name().to_string_lossy().starts_with(&prefix)
                            && snapshot_is_materialized(&entry.path())
                    })
                })
                .unwrap_or(false)
        }
    };
    if ok {
        Ok(())
    } else {
        // The gate said 'ok' but did not leave a snapshot: phase failure.
        // `main` offsets it to output 5 (config `none`) — never media
        // config.
        Err(WizardError::PhaseFailed)
    }
}

fn parse_gate(body: &str) -> Result<GateOk, WizardError> {
    super::flow_contract::parse_gate(body)
}

#[cfg(test)]
mod tests {
    use super::{
        mark_gate_stage, model_dir, models_snapshot, parse_gate, purge_partials,
        set_remote_code_consent, take_gate_stage, take_remote_code_consent, verify_materialized,
    };
    use crate::domain::WizardError;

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

    /// R-offline-2 vive en `model_download` (dueño de la descarga desde S2):
    /// la purga del gate delega en `purge_new_snapshots` y se pinnea allí.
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

    /// El `.cache/` de HF no es un snapshot cargable (el read path lo
    /// descarta en `model_store.snapshot_defect`): ni ausente, ni vacío, ni
    /// con solo bookkeeping pasan el gate; con pesos sí.
    #[test]
    fn verify_materialized_requires_weights_outside_the_cache() {
        let vault = tempfile::tempdir().expect("tempdir");
        let dir = model_dir(vault.path(), "m", "abc123");
        let check = || verify_materialized(vault.path(), "m", Some("abc123"));
        assert_eq!(check(), Err(WizardError::PhaseFailed), "ausente");
        std::fs::create_dir_all(&dir).expect("mkdir");
        assert_eq!(check(), Err(WizardError::PhaseFailed), "vacío");
        let cache = dir.join(".cache").join("huggingface");
        std::fs::create_dir_all(&cache).expect("mkdir cache");
        std::fs::write(cache.join("blob"), b"x").expect("write cache");
        assert_eq!(check(), Err(WizardError::PhaseFailed), "solo `.cache/`");
        std::fs::write(dir.join("config.json"), b"{}").expect("write config");
        std::fs::write(dir.join("model.safetensors"), b"w").expect("write weights");
        assert!(check().is_ok(), "con pesos sí está materializado");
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
