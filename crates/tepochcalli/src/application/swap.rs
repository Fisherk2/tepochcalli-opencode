//! D8.4 atomic embedder swap (T16): `tepochcalli config embedder` on a vault
//! that already has an embedder.
//!
//! Six steps in order: (1) current-state display (model, dims, db usage,
//! `rag_status` shape); (2) el mismo menú V-10 del install (modo de ejecución,
//! sin catálogo de modelos); (3) explicit full-reindex warning + time estimate with mandatory
//! `--confirm`; (4) new-model download + test-embed gate (measured RSS) then
//! re-index; (5) atomic config/metadata switch; (6) auto-GC of the previous
//! model cache unless `--keep-previous`.
//!
//! Single-responsibility orchestrator over ports only — never `adapters/`.
//! (4) materializa el modelo con el gate, (4b) escribe la config viva DESPUÉS
//! de materializarlo y ANTES del refresh (que la lee para embeber), y el
//! commit final conmuta SOLO el index-meta. El índice (los ficheros de db/)
//! no se toca antes del commit, así cualquier fallo se arrolla con el
//! snapshot byte-identical (rollback + temps fuera, cero estado).
//!
//! Umbral de líneas (tramo 701-1000, justificado): dominio único — el swap
//! atómico D8.4 con su rollback por snapshot y ~25 % de unit tests Tier 1; el
//! paso 6 (GC del cache) quedó fuera, en `embedder_gc`.

use std::path::Path;
use std::time::Duration;

use crate::domain::{CancelToken, EmbedderChoice, Provider, WizardError};
use crate::ports::{CommandRunner, HostProbe, HttpClient, Progress, ProgressSpec, Ui};

use super::embedder_config::with_trust_remote_code;
use super::embedder_estimate::{
    badge_row, measured_mb, probe_free_id, probe_free_id_named, HF_API_BASE,
};
use super::embedder_gate::{gate_and_report, take_remote_code_consent, GateRequest};
use super::embedder_gc::gc_old_model;
use super::embedder_menu::{
    ask_non_empty, ask_secret_non_empty, config_path, external_config, local_config, none_config,
    select_embedder, take_preselected, write_config, Phase6Report, PresetModel, Provenance,
};
use super::flow_contract::spawn_refresh_with_cancel;
use super::installer::{set_user_private, RUNTIME_DIR};
use super::phase7::index_meta_path;
use super::phase8::RagHealth;
use super::rollback::restore_or_remove;
use super::text::{config_value, json_escape, json_string, json_u32, or_fallback, provider_of};

/// Header lines of the swap-written `[embedding]` configs (D8.4): identical
/// shape to the F6 ones via the shared builders — the bytes stay the ones
/// the swap has always written (trazabilidad del artefacto).
const SWAP_LOCAL_HEADER: &str = "generado por `tepochcalli config embedder` (swap D8.4)";
const SWAP_EXTERNAL_HEADER: &str =
    "generado por `tepochcalli config embedder` (swap D8.4) — gitignored, nunca commitear";
const SWAP_NONE_HEADER: &str =
    "generado por `tepochcalli config embedder` (swap D8.4, salida 5) — re-entrada con el mismo comando";

/// Staged sidecar (not yet live): renamed into place only on success.
const META_SWAP_SUFFIX: &str = "index-meta.json.swap";

/// Los cuatro collaborators que el swap pide prestados (ports; ellos hacen
/// el I/O, el swap solo orquesta).
pub struct SwapDeps<'a> {
    /// Menu, inputs, failure panels.
    pub ui: &'a dyn Ui,
    /// GPU del host: decide si V-10 ofrece la fila CUDA.
    pub host: &'a dyn HostProbe,
    /// Runs the venv `embed-check` gate and `refresh` (T11/T12).
    pub proc: &'a dyn CommandRunner,
    /// HF API pre-check for free ids (D8.1).
    pub http: &'a dyn HttpClient,
    /// Cancelación de la descarga en curso (R-offline-2). El watcher de
    /// `Ui::run_cancellable` dispara el token; la UI no decide el resultado.
    /// Clon del token de la corrida.
    pub cancel: CancelToken,
    /// Flag `--non-interactive` del CLI: ante `custom_code` el guard deniega
    /// sin descargar ni escribir (ADR-020 §4.4).
    pub non_interactive: bool,
}

/// Swap flags (`tepochcalli config embedder [--confirm] [--keep-previous]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwapOptions {
    /// Mandatory: without it the swap explains itself and mutates nothing.
    pub confirm: bool,
    /// When true the previous model cache survives (no auto-GC).
    pub keep_previous: bool,
}

/// What the swap established: the new embedder plus the replaced index size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapReport {
    /// New HF id or external model name.
    pub model: String,
    /// Gate-measured dims (`None` for the external-API path).
    pub dims: Option<u32>,
    /// Gate-measured RSS peak in bytes (`None` for external-API/`none` paths).
    pub rss_peak_bytes: Option<u64>,
    /// Index rows after the re-index (`scanned` of the replacement pass).
    pub rows: u64,
    /// Live db size in bytes at swap time (basis of the time estimate).
    pub db_bytes: u64,
    /// Post-swap health in `rag_status` terms.
    pub health: RagHealth,
}

/// Live files read before anything is staged (basis of the zero-state rollback).
struct Snapshot {
    config: Option<Vec<u8>>,
    meta: Option<Vec<u8>>,
}

/// Current embedder + index facts for step 1 (all `None`/zero when absent).
struct CurrentState {
    provider: Option<Provider>,
    model: Option<String>,
    /// `[embedding].device` vivo: preselección de la re-entrada (ADR-015 (c)).
    device: Option<String>,
    dims: Option<u32>,
    /// Ficheros de datos bajo `db/` (`db_usage`); no son filas del índice.
    db_file_count: u64,
    db_bytes: u64,
}

impl CurrentState {
    fn describe(&self) -> String {
        let (state, mode): (&'static str, &'static str) = match self.provider {
            Some(Provider::Local) => ("ok", "local"),
            // Contrato real de phase8 (§rag_status): el provider interno es
            // `litellm`, el modo público es `api`.
            Some(Provider::Api) => ("ok", "api"),
            _ => ("degraded", "none"),
        };
        format!(
            "model: {}\ndims: {}\nficheros en db/: {}\ntamaño de db: {} bytes\n\
             rag_status: {{\"state\":\"{state}\",\"mode\":\"{mode}\"}}",
            self.model.as_deref().unwrap_or("(sin configurar)"),
            or_fallback(self.dims),
            self.db_file_count,
            self.db_bytes,
        )
    }
}

/// D8.4 six-step swap with zero-state rollback on any failure. Six milestones
/// feed the progress bar; the ETA is the figure already declared by `warning`.
pub fn run_swap(
    deps: &SwapDeps<'_>,
    vault: &Path,
    opts: &SwapOptions,
) -> Result<SwapReport, WizardError> {
    run_swap_inner(deps, vault, opts, None)
}

/// Seam de test (no lo usa el CLI): ejecuta los pasos posteriores a la
/// elección con un pick ya construido, bajo el mismo snapshot y rollback.
/// Permite fijar la guarda P0-1 con un pick que el menú no puede producir.
#[doc(hidden)]
pub fn run_swap_with_pick(
    deps: &SwapDeps<'_>,
    vault: &Path,
    opts: &SwapOptions,
    picked: Phase6Report,
) -> Result<SwapReport, WizardError> {
    run_swap_inner(deps, vault, opts, Some(picked))
}

fn run_swap_inner(
    deps: &SwapDeps<'_>,
    vault: &Path,
    opts: &SwapOptions,
    preset: Option<Phase6Report>,
) -> Result<SwapReport, WizardError> {
    let before = snapshot(vault)?;
    let current = current_state(vault);
    let spec = ProgressSpec {
        title: "Cambiando embedder (swap D8.4)".to_string(),
        steps: 6,
        eta: Some(Duration::from_secs(estimate_secs(current.db_bytes))),
    };
    let mut result = None;
    deps.ui.run_stages(&spec, &deps.cancel, &mut |progress| {
        result = Some(match preset.clone() {
            Some(picked) => {
                swap_from_pick(deps, vault, opts, &before, &current, progress, picked, None)
            }
            None => swap_stages(deps, vault, opts, &before, &current, progress),
        });
    });
    result.unwrap_or(Err(WizardError::Internal))
}

/// Los seis hitos del swap, en orden; el último `advance()` solo se alcanza
/// tras el panel de éxito, así un rollback nunca muestra un 100 % falso.
fn swap_stages(
    deps: &SwapDeps<'_>,
    vault: &Path,
    opts: &SwapOptions,
    before: &Snapshot,
    current: &CurrentState,
    progress: &Progress,
) -> Result<SwapReport, WizardError> {
    // (1) Show the current state (reads only — never a mutation).
    deps.ui
        .panel("Estado actual del embedder", &current.describe());
    progress.advance();
    // (2) Pick the new embedder: the same D7.1 menu with D8 badges.
    // The optional HF token travels alongside (never in a panel or file).
    let (picked, token) = pick_embedder(deps, current.device.as_deref())?;
    progress.advance();
    swap_from_pick(deps, vault, opts, before, current, progress, picked, token)
}

/// Pasos (3)-(6) sobre un pick ya elegido: advertencia + `--confirm`, sonda
/// local, gate/re-index, commit atómico y GC.
#[allow(clippy::too_many_arguments)]
fn swap_from_pick(
    deps: &SwapDeps<'_>,
    vault: &Path,
    opts: &SwapOptions,
    before: &Snapshot,
    current: &CurrentState,
    progress: &Progress,
    picked: Phase6Report,
    token: Option<String>,
) -> Result<SwapReport, WizardError> {
    // (3) Explicit full-reindex warning + estimate; `--confirm` is mandatory.
    deps.ui
        .panel("Advertencia de re-index", &warning(&picked, current));
    confirm_or_abort(deps.ui, opts.confirm)?;
    progress.advance();
    // P0-1: la guarda del modelo corre antes de cualquier sonda, proceso o
    // escritura; un pick sin modelo aborta con `ModelInvalid` y cero estado.
    let packed = unpack_model(&picked)?;
    // C1: sin red no se escribe ni la config elegida.
    probe_local_model(deps.http, &picked)?;
    let outcome =
        materialize_configure_and_reindex(deps, vault, &picked, packed, token.as_deref(), current);
    match outcome {
        Err(err) => {
            abort_swap(vault, before);
            Err(err)
        }
        Ok(partial) => {
            // Un SIGINT tras el refresh no se disfraza de swap completo: las
            // escrituras vivas (config) vuelven al snapshot y sale 41.
            if deps.cancel.is_cancelled() {
                abort_swap(vault, before);
                return Err(WizardError::UserAborted);
            }
            // (4) gate + re-index terminados.
            progress.advance();
            if commit_meta(vault, &picked).is_err() {
                abort_swap(vault, before);
                return Err(WizardError::PermissionDenied);
            }
            cleanup_staged(vault);
            // (5) conmutación atómica confirmada.
            progress.advance();
            // (6) Auto-GC, only after the atomic switch — and only then.
            gc_old_model(
                vault,
                before.model_name(),
                picked.model.as_deref(),
                opts.keep_previous,
            );
            let health = if picked.provider == Provider::None.as_str() {
                RagHealth::Degraded
            } else {
                RagHealth::Ok
            };
            deps.ui.panel(
                "Swap completo",
                &success_panel(&partial, opts.keep_previous),
            );
            progress.advance();
            Ok(SwapReport {
                model: partial.model,
                dims: partial.dims,
                rss_peak_bytes: partial.rss_peak_bytes,
                rows: partial.rows,
                db_bytes: current.db_bytes,
                health,
            })
        }
    }
}

fn confirm_or_abort(ui: &dyn Ui, confirm: bool) -> Result<(), WizardError> {
    if !confirm {
        ui.panel(
            "Falta --confirm",
            "El swap exige un re-index completo (irreversible: LanceDB no mezcla \
             dimensiones, el índice se reconstruye con el nuevo embedder). \
             Re-ejecuta con `--confirm` para proceder; sin ese flag no se cambia nada.",
        );
        return Err(WizardError::UserAborted);
    }
    Ok(())
}

/// R-offline-1 (T13): solo modelos locales (la ruta 5 no descarga).
fn probe_local_model(http: &dyn HttpClient, picked: &Phase6Report) -> Result<(), WizardError> {
    if picked.provider == Provider::Local.as_str() {
        if let Some(model) = picked.model.as_deref() {
            // Solo `local` llega aquí: `model\0key` solo lo empaqueta el externo.
            let name = model;
            http.probe(&format!("{HF_API_BASE}{name}"))?;
        }
    }
    Ok(())
}

impl Snapshot {
    fn model_name(&self) -> Option<String> {
        let body = String::from_utf8_lossy(self.config.as_ref()?);
        config_value(&body, "model")
    }
}

fn snapshot(vault: &Path) -> Result<Snapshot, WizardError> {
    Ok(Snapshot {
        config: super::rollback::read_optional(&config_path(vault))?,
        meta: super::rollback::read_optional(&index_meta_path(vault))?,
    })
}

/// Live config + index sidecar + db usage (missing files ⇒ degraded zeros).
fn current_state(vault: &Path) -> CurrentState {
    let raw_config = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let raw_meta = std::fs::read_to_string(index_meta_path(vault)).unwrap_or_default();
    let (db_file_count, db_bytes) = db_usage(vault);
    CurrentState {
        provider: provider_of(&raw_config),
        model: config_value(&raw_config, "model").or_else(|| json_string(&raw_meta, "model")),
        device: config_value(&raw_config, "device"),
        dims: json_u32(&raw_meta, "dims"),
        db_file_count,
        db_bytes,
    }
}

/// File count + byte size of the live db dir (missing dir ⇒ zeros, e.g. a
/// degraded vault that never indexed).
fn db_usage(vault: &Path) -> (u64, u64) {
    let mut file_count = 0u64;
    let mut bytes = 0u64;
    let entries = match std::fs::read_dir(vault.join(RUNTIME_DIR).join("db")) {
        Ok(entries) => entries,
        Err(_) => return (0, 0),
    };
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                file_count += 1;
                bytes += meta.len();
            }
        }
    }
    (file_count, bytes)
}

/// ≈2 s per MB of live index, at least 1 s (display-only figure, D8.1).
fn estimate_secs(db_bytes: u64) -> u64 {
    (db_bytes / 1_000_000).saturating_mul(2).max(1)
}

fn warning(picked: &Phase6Report, current: &CurrentState) -> String {
    // El externo empaqueta `model\0api_key`: la forma empaquetada no se
    // paneliza nunca (la clave solo vive en la config gitignored).
    let name = picked.model.as_deref().unwrap_or("(sin modelo)");
    let (name, _) = unpack_external(name);
    format!(
        "El swap a {} exige un re-index COMPLETO (LanceDB no mezcla dimensiones).\n\
         Tiempo estimado: ≈{} s (ficheros en db/: {}, {} bytes).\n\
         Durante el proceso el índice viejo sigue servable; al triunfar, config y \
         metadatos conmutan atómicamente y el modelo anterior se purga de models/.\n\
         Requiere --confirm explícito.",
        name,
        estimate_secs(current.db_bytes),
        current.db_file_count,
        current.db_bytes,
    )
}

/// Step 2: the V-10 menu with the current device as re-entry memory. Selection
/// only — nothing is written here; the gate (step 4) decides. Returns the pick
/// plus an optional HF token for a gated id (child-env only, never logged).
/// Con `--model` el buzón trae la elección ya decidida: sin menú ni prompt.
fn pick_embedder(
    deps: &SwapDeps<'_>,
    existing_device: Option<&str>,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    let preselected = take_preselected();
    if let Some(chosen) = preselected.as_ref() {
        if chosen.choice == EmbedderChoice::ExternalApi {
            if let Some(preset) = chosen.preset.as_ref() {
                let key = preset.api_key.clone().ok_or(WizardError::UserAborted)?;
                return Ok((
                    Phase6Report {
                        provider: Provider::Api.as_str().to_string(),
                        model: Some(format!("{}\u{0}{key}", preset.model)),
                        revision: None,
                        device: None,
                        dims: None,
                        rss_peak_bytes: None,
                    },
                    None,
                ));
            }
        }
        if let Some(preset) = chosen.preset.as_ref() {
            let facts = deps.host.snapshot();
            return pending_free_id_named(deps, preset, &facts);
        }
    }
    let (choice, facts) = match preselected {
        Some(preselected) => (preselected.choice, preselected.facts),
        None => select_embedder(deps.ui, deps.host)?,
    };
    // shortcut: single-shot menu (no T11 retry loop) — an invalid id
    // fails the swap with zero state instead of re-asking.
    match choice {
        EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda => {
            // La fila de V-10 fija el device; un `cuda:N` vivo se conserva.
            let device = choice.device(existing_device).unwrap_or("cpu");
            pending_free_id(deps, device, &facts)
        }
        EmbedderChoice::ExternalApi => pending_external(deps).map(|report| (report, None)),
        EmbedderChoice::ConfigureLater => Ok((Phase6Report::configure_later(), None)),
    }
}

fn pending_free_id(
    deps: &SwapDeps<'_>,
    device: &str,
    facts: &crate::ports::HostFacts,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    let free = probe_free_id(deps.ui, deps.http, device).inspect_err(|err| {
        if *err == WizardError::ModelInvalid {
            deps.ui.panel(
                "E_MODEL_INVALID",
                "El ID se rechazó; el swap se aborta sin escribir nada.",
            );
        }
    })?;
    // Clasificación del modelo elegido, antes de la descarga: el swap pide su
    // consentimiento con `--confirm` (paso 3), que precede al gate.
    deps.ui.panel(
        "Recomendación del modelo",
        &badge_row(&free.estimate, facts),
    );
    Ok((
        Phase6Report {
            provider: Provider::Local.as_str().to_string(),
            model: Some(free.id),
            revision: Some(free.revision),
            device: Some(free.device),
            dims: None,
            rss_peak_bytes: None,
        },
        free.token,
    ))
}

/// `--model`: mismo pick local con el id ya decidido (validado en el CLI) y
/// `--revision` opcional; la sonda de metadata solo aporta el badge.
fn pending_free_id_named(
    deps: &SwapDeps<'_>,
    preset: &PresetModel,
    facts: &crate::ports::HostFacts,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    let free = probe_free_id_named(
        deps.ui,
        deps.http,
        &preset.device,
        &preset.model,
        preset.revision.as_deref(),
    )?;
    deps.ui.panel(
        "Recomendación del modelo",
        &badge_row(&free.estimate, facts),
    );
    Ok((
        Phase6Report {
            provider: Provider::Local.as_str().to_string(),
            model: Some(free.id),
            revision: Some(free.revision),
            device: Some(free.device),
            dims: None,
            rss_peak_bytes: None,
        },
        free.token,
    ))
}

fn pending_external(deps: &SwapDeps<'_>) -> Result<Phase6Report, WizardError> {
    let model = ask_non_empty(
        deps.ui,
        "Modelo externo (p. ej. openai/text-embedding-3-small)",
    )?;
    // shortcut: the key is asked WITHOUT echo (input_secret, L2-7 — the
    // comment "never echoed" is now literally true); a mistyped key
    // surfaces as E_API_AUTH at first embed (same edge-table rule as T11
    // path 4).
    let api_key = ask_secret_non_empty(deps.ui, "API key (solo se guarda en config gitignored)")?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(format!("{model}\u{0}{api_key}")),
        revision: None,
        device: None,
        dims: None,
        rss_peak_bytes: None,
    })
}

/// The arm of both failure branches: live bytes back to the snapshot first
/// (rollback), then the staged temps go away — zero-state, in that order.
fn abort_swap(vault: &Path, before: &Snapshot) {
    rollback(vault, before);
    cleanup_staged(vault);
}

/// Lectura única del par que empaqueta el externo (`model\0api_key`): la
/// clave viaja solo en memoria hasta la config gitignored. Sin separador no
/// hay clave (el caller decide si eso es un rechazo tipado).
fn unpack_external(packed: &str) -> (&str, Option<&str>) {
    match packed.split_once('\u{0}') {
        Some((model, key)) => (model, Some(key)),
        None => (packed, None),
    }
}

/// Pick ya validado: el modelo vivo (nunca vacío) y, para `litellm`, la clave
/// que viajaba empaquetada como `model\0api_key`.
struct Unpacked<'a> {
    model: &'a str,
    key: &'a str,
}

/// Guarda P0-1: un provider con embedder nunca puede quedar sin modelo vivo.
/// `Ok(None)` es la ruta 5 (`none`, sin modelo legítimo); cualquier otro
/// provider con modelo faltante/vacío (o un `litellm` sin el par `\0`) es
/// `ModelInvalid` — el mismo tipado del pre-filtro HF, nunca `model = ""`.
fn unpack_model(picked: &Phase6Report) -> Result<Option<Unpacked<'_>>, WizardError> {
    if picked.provider == Provider::None.as_str() {
        return Ok(None);
    }
    let packed = picked.model.as_deref().ok_or(WizardError::ModelInvalid)?;
    if picked.provider == Provider::Api.as_str() {
        let (model, key) = unpack_external(packed);
        let key = key.ok_or(WizardError::ModelInvalid)?;
        if model.is_empty() || key.is_empty() {
            return Err(WizardError::ModelInvalid);
        }
        return Ok(Some(Unpacked { model, key }));
    }
    if packed.is_empty() {
        return Err(WizardError::ModelInvalid);
    }
    Ok(Some(Unpacked {
        model: packed,
        key: "",
    }))
}

/// Config body for an ALREADY-validated pick: [`unpack_model`] split the
/// external `model\0api_key` and guaranteed a non-empty model, so this builder
/// cannot invent `model = ""`. El device sale de la elección del pick; si no
/// la trae (defensivo), del valor vivo del vault y, en último término, del
/// default del flow — nunca se pisa un `cuda:0` escrito a mano (ADR-015 §4.4 (c)).
fn picked_config_body(
    picked: &Phase6Report,
    packed: Option<&Unpacked<'_>>,
    existing_device: Option<&str>,
) -> String {
    let Some(packed) = packed else {
        return none_config(SWAP_NONE_HEADER);
    };
    if picked.provider == Provider::Api.as_str() {
        external_config(SWAP_EXTERNAL_HEADER, packed.model, packed.key)
    } else {
        local_config(
            SWAP_LOCAL_HEADER,
            packed.model,
            picked.revision.as_deref(),
            picked
                .device
                .as_deref()
                .or(existing_device)
                .unwrap_or("cpu"),
        )
    }
}

/// Step 4, in the honest order: materialize (gate) → write config → re-index.
/// The live config is only written once the model the gate names is on disk,
/// and before the refresh that needs to read it. The live index stays
/// servable: the replacement metadata is staged on a `.swap` temp, never
/// written live here.
struct PartialReport {
    model: String,
    dims: Option<u32>,
    rss_peak_bytes: Option<u64>,
    rows: u64,
}

fn success_panel(partial: &PartialReport, keep_previous: bool) -> String {
    let previous = if keep_previous {
        "; modelo anterior retenido (--keep-previous)"
    } else {
        "; modelo anterior purgado de models/"
    };
    // D8.1: solo el camino local corre el gate y puede decir «medido»; el
    // externo y `none` no traen cifra medida y se presentan como declaradas.
    let provenance = if partial.dims.is_some() {
        Provenance::Measured
    } else {
        Provenance::Declared
    };
    format!(
        "modelo {} · dims {} · RSS pico {}MB ({})\n\
         config y metadatos conmutados atómicamente{previous}",
        partial.model,
        or_fallback(partial.dims),
        or_fallback(partial.rss_peak_bytes.map(measured_mb)),
        provenance.label(),
    )
}

/// (4a) materializa con el gate, (4b) escribe la config y (4c) re-indexa.
/// `packed` llega ya validado por [`unpack_model`]: la config viva nunca
/// nombra un modelo ausente, y nunca se escribe antes de que el gate lo
/// materialice (P0-2).
fn materialize_configure_and_reindex(
    deps: &SwapDeps<'_>,
    vault: &Path,
    picked: &Phase6Report,
    packed: Option<Unpacked<'_>>,
    token: Option<&str>,
    current: &CurrentState,
) -> Result<PartialReport, WizardError> {
    let Some(packed) = packed else {
        // Path 5 (`none`): no download, no gate, no re-index — degraded. La
        // config degradada es lo único que se escribe.
        write_config(vault, &none_config(SWAP_NONE_HEADER))?;
        return Ok(PartialReport {
            model: String::new(),
            dims: None,
            rss_peak_bytes: None,
            rows: current.db_file_count,
        });
    };
    // (4a) Materializar PRIMERO: el gate descarga y mide (dims/RSS) antes de
    // que ninguna config viva nombre el modelo.
    let (dims, rss) = if picked.provider == Provider::Local.as_str() {
        let gate = gate_and_report(
            deps.ui,
            deps.proc,
            vault,
            GateRequest {
                model_id: packed.model,
                revision: picked.revision.as_deref(),
                token,
                verify: false,
            },
            &deps.cancel,
            deps.non_interactive,
        )?;
        (Some(gate.dims), Some(gate.rss_peak_bytes))
    } else {
        (None, None)
    };
    // (4b) La config se escribe DESPUÉS de materializar y ANTES del refresh,
    // que la lee para embeber con el modelo nuevo. La concesión interactiva de
    // `trust_remote_code` se consume solo en la rama local.
    let mut body = picked_config_body(picked, Some(&packed), current.device.as_deref());
    if picked.provider == Provider::Local.as_str() && take_remote_code_consent() {
        body = with_trust_remote_code(&body);
    }
    write_config(vault, &body)?;
    // (4c) Re-index con el embedder que la config viva ya nombra.
    let rows = run_refresh(deps.proc, vault, &deps.cancel)?;
    // Stage the replacement sidecar (live meta untouched until the commit).
    let body = format!(
        "{{\"model\":\"{}\",\"dims\":{}}}\n",
        json_escape(packed.model),
        dims.map(|dims| dims.to_string())
            .unwrap_or_else(|| "null".to_string())
    );
    let dir = vault.join(RUNTIME_DIR).join("db");
    std::fs::create_dir_all(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let staged_meta = dir.join(META_SWAP_SUFFIX);
    std::fs::write(&staged_meta, body).map_err(|_| WizardError::PermissionDenied)?;
    set_user_private(&staged_meta)?;
    Ok(PartialReport {
        model: packed.model.to_string(),
        dims,
        rss_peak_bytes: rss,
        rows,
    })
}

/// Step 5: conmutar SOLO el sidecar (C1: la config ya vive desde antes del
/// refresh). La meta staged via rename en el mismo dir. A meta-rename fallido
/// el caller clama el abortSwap (config al snapshot, temps fuera).
fn commit_meta(vault: &Path, picked: &Phase6Report) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention).
    if picked.provider != Provider::None.as_str() {
        let meta_live = index_meta_path(vault);
        let staged_meta = vault.join(RUNTIME_DIR).join("db").join(META_SWAP_SUFFIX);
        std::fs::rename(&staged_meta, &meta_live).map_err(map_fs_err)?;
    }
    Ok(())
}

fn map_fs_err(_: std::io::Error) -> WizardError {
    WizardError::PermissionDenied
}

/// Zero-state rollback: staged temps are removed by the caller; live config
/// and sidecar return to their snapshotted bytes (absent stays absent). The
/// live index and model caches were never touched before the commit, so they
/// need no restore.
fn rollback(vault: &Path, before: &Snapshot) {
    restore_or_remove(&config_path(vault), before.config.as_deref());
    restore_or_remove(&index_meta_path(vault), before.meta.as_deref());
}

fn cleanup_staged(vault: &Path) {
    let _ = std::fs::remove_file(vault.join(RUNTIME_DIR).join("db").join(META_SWAP_SUFFIX));
    let _ = std::fs::remove_file(config_path(vault).with_extension("toml.tmp"));
    let _ = std::fs::remove_file(index_meta_path(vault).with_extension("json.tmp"));
}

/// `venv python -m tepochcalli_flow refresh` (T12 contract): returns the
/// replacement `scanned` count. `ok:false` maps to `ModelInvalid`, matching
/// the F7 portero parity.
fn run_refresh(
    proc: &dyn CommandRunner,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<u64, WizardError> {
    let out = spawn_refresh_with_cancel(proc, vault, cancel)?;
    parse_refresh(&out.stdout)
}

/// Los otros tres contadores comparten el parser del contrato; al swap solo
/// le importa el `scanned` del reemplazo.
fn parse_refresh(body: &str) -> Result<u64, WizardError> {
    super::flow_contract::parse_refresh(body).map(|refreshed| refreshed.scanned)
}

#[cfg(test)]
mod tests {
    use crate::application::flow_contract::parse_gate;

    use super::*;

    fn temp_vault() -> tempfile::TempDir {
        match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        }
    }

    // ---- CLI contract parsers -------------------------------------------

    #[test]
    fn parse_gate_ok_yields_measured_fields() {
        match parse_gate("{\"ok\":true,\"model\":\"m\",\"dims\":384,\"rss_peak_bytes\":650000000}")
        {
            Ok(gate) => {
                assert_eq!(gate.model, "m");
                assert_eq!(gate.dims, 384);
                assert_eq!(gate.rss_peak_bytes, 650_000_000);
            }
            Err(err) => panic!("gate válido debe parsear, got: {err:?}"),
        }
    }

    #[test]
    fn parse_gate_refuses_aborts_and_missing_fields() {
        assert_eq!(
            parse_gate("{\"ok\":false,\"code\":\"E_MODEL_INVALID\"}"),
            Err(WizardError::ModelLoadFailed),
            "el gate nunca es el pre-filtro HF de la ruta 3"
        );
        assert_eq!(parse_gate("garabato"), Err(WizardError::PhaseFailed));
        assert_eq!(
            parse_gate("{\"ok\":true,\"model\":\"m\",\"rss_peak_bytes\":1}"),
            Err(WizardError::Internal),
            "campo faltante no puede inventarse las dims"
        );
    }

    #[test]
    fn parse_refresh_returns_scanned_and_types_its_failures() {
        assert_eq!(
            parse_refresh(
                "{\"ok\":true,\"scanned\":10,\"indexed\":3,\"skipped\":7,\"elapsed_ms\":120}"
            ),
            Ok(10)
        );
        // `ok` ausente con los cuatro contadores: el contrato T12 lo admite.
        assert_eq!(
            parse_refresh("{\"scanned\":1,\"indexed\":0,\"skipped\":1,\"elapsed_ms\":5}"),
            Ok(1)
        );
        assert_eq!(
            parse_refresh("{\"ok\":false,\"code\":\"E_MODEL_INVALID\"}"),
            Err(WizardError::ModelInvalid)
        );
        assert_eq!(
            parse_refresh("{\"scanned\":1,\"indexed\":0,\"elapsed_ms\":5}"),
            Err(WizardError::PhaseFailed),
            "sin `skipped` no hay reporte"
        );
    }

    // ---- display helpers -------------------------------------------------

    #[test]
    fn estimate_secs_has_a_floor_and_grows_with_the_index() {
        assert_eq!(estimate_secs(0), 1);
        assert_eq!(estimate_secs(999_999), 1);
        assert_eq!(estimate_secs(1_000_000), 2);
        assert_eq!(estimate_secs(5_000_000), 10);
        assert_eq!(estimate_secs(10_000_000), 20);
        let monotonic = [0, 1_000_000, 2_500_000, 9_999_999, 10_000_000]
            .iter()
            .map(|bytes| estimate_secs(*bytes))
            .collect::<Vec<_>>();
        assert!(monotonic.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn warning_names_the_model_and_the_estimate_without_the_api_key() {
        let picked = Phase6Report {
            provider: Provider::Api.as_str().to_string(),
            model: Some("openai/text-embedding-3-small\u{0}sk-SECRETO".to_string()),
            revision: None,
            device: None,
            dims: None,
            rss_peak_bytes: None,
        };
        let current = CurrentState {
            provider: Some(Provider::Local),
            model: Some("viejo".to_string()),
            device: None,
            dims: Some(384),
            db_file_count: 7,
            db_bytes: 4_000_000,
        };
        let text = warning(&picked, &current);
        assert!(
            !text.contains("sk-SECRETO"),
            "la clave no puede llegar a un panel:\n{text}"
        );
        assert!(
            text.contains("openai/text-embedding-3-small"),
            "got:\n{text}"
        );
        assert!(text.contains("≈8 s"), "4MB ⇒ 8 s, got:\n{text}");
        assert!(text.contains("ficheros en db/: 7"), "got:\n{text}");
    }

    // ---- commit: estado final tras un fallo ------------------------------

    fn picked_local() -> Phase6Report {
        Phase6Report {
            provider: Provider::Local.as_str().to_string(),
            model: Some("BAAI/bge-m3".to_string()),
            revision: Some("5617a9f61b028005a4858fdac845db406aefb181".to_string()),
            device: Some("cpu".to_string()),
            dims: Some(1024),
            rss_peak_bytes: None,
        }
    }

    /// Config staged lista y destino del sidecar ocupado por un directorio no
    /// vacío: el segundo rename del `commit` falla con cualquier uid (`EISDIR`;
    /// un `chmod 0555` no vale porque root lo atraviesa).
    fn vault_with_failing_meta_rename(config: Option<&[u8]>) -> tempfile::TempDir {
        let vault = temp_vault();
        let runtime = vault.path().join(RUNTIME_DIR);
        if let Err(err) = std::fs::create_dir_all(runtime.join("db")) {
            panic!("fixture db: {err}");
        }
        if let Some(bytes) = config {
            if let Err(err) = std::fs::write(config_path(vault.path()), bytes) {
                panic!("fixture config: {err}");
            }
        }
        if let Err(err) = std::fs::write(
            runtime.join("db").join(META_SWAP_SUFFIX),
            b"{\"model\":\"m\",\"dims\":1}\n",
        ) {
            panic!("fixture staged meta: {err}");
        }
        let meta = index_meta_path(vault.path());
        if let Err(err) = std::fs::create_dir_all(meta.join("occupied")) {
            panic!("fixture meta dir: {err}");
        }
        if let Err(err) = std::fs::write(meta.join("marker"), b"sidecar-ilegible") {
            panic!("fixture marker: {err}");
        }
        vault
    }

    /// C1: el commit solo conmuta la meta. Un rename de meta que falla
    /// devuelve el tipado y NO toca la config viva (el rollback es labor del
    /// caller via abort_swap — más arriba en run_swap).
    #[test]
    fn failed_meta_commit_types_the_failure_and_leaves_the_live_config() {
        let previous: &[u8] = b"# previa\n[embedding]\nprovider = \"local\"\n";
        let vault = vault_with_failing_meta_rename(Some(previous));
        assert_eq!(
            commit_meta(vault.path(), &picked_local()),
            Err(WizardError::PermissionDenied)
        );
        assert_eq!(
            std::fs::read(config_path(vault.path())).ok().as_deref(),
            Some(previous),
            "el commit_meta no toca la config viva"
        );
        assert_eq!(
            std::fs::read(index_meta_path(vault.path()).join("marker")).ok(),
            Some(b"sidecar-ilegible".to_vec()),
            "el rollback no destruye lo que no conmutó"
        );
    }
}
