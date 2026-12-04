//! F6b: V-10 menu + test-embed gate + materialización verificada del snapshot
//! + atomic config (T11, T6/D59).
//!
//! Umbral 501-700 justificado (CODE_STYLE): el buzón de preselección de
//! V-14/V-11/V-12 y el cambio de device de V-08 viven aquí para que F6 y el
//! swap consuman la MISMA respuesta sin duplicar prompts ni estado.
//!
//! Single-responsibility orchestrator over ports only (`Ui`, `HostProbe`,
//! `CommandRunner`, `HttpClient`) plus `domain` — never `adapters/`. The menu
//! rows are [`embedder_rows`] (V-10: modo de ejecución, sin catálogo de
//! modelos); the gate contract
//! (`venv python -m tepochcalli_flow embed-check --model <id> --revision
//! <sha>` returning `{ok,…}`) is implemented by the flow in T12 — aquí
//! `FakeProc` stands in. El wizard NO descarga modelos (D25): invoca el CLI
//! del flow y luego **verifica** que `<models>/<slug>@<sha>/` existe y no
//! está vacío antes de escribir la config.
//!
//! Este módulo es el orquestador y el modelo de datos; las cuatro
//! responsabilidades que antes vivían aquí siguen al lado, por tema:
//! `embedder_gate` (gate + snapshot), `embedder_estimate` (estimación HF),
//! `embedder_options` (filas del menú e inputs) y `embedder_config`
//! (artefactos `[embedding]` y escritura atómica). Los `pub use` de abajo
//! conservan los caminos que ya consumían `swap`, `installer` y `main`.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::{CancelToken, EmbedderChoice, Provider, WizardError};
use crate::ports::{CommandRunner, HostFacts, HostProbe, HttpClient, Ui, NO_DEFAULT};

use super::embedder_config::{
    with_trust_remote_code, F6_EXTERNAL_HEADER, F6_LOCAL_HEADER, F6_NONE_HEADER,
};
use super::embedder_estimate::{badge_row, download_line, probe_free_id, probe_free_id_named};
use super::embedder_gate::{gate_and_report, take_remote_code_consent, GateRequest};
use super::text::config_value;

pub use super::embedder_config::{
    compensate_phase6, config_path, litellm_config_present, read_completed_report,
};
pub(super) use super::embedder_config::{external_config, local_config, none_config, write_config};
pub use super::embedder_options::embedder_rows;
pub(super) use super::embedder_options::{
    ask_confirm, ask_non_empty, ask_secret_non_empty, CANCEL_LABEL,
};

/// Figure provenance shown on every menu row (D8.1: never present an
/// estimate as a promise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Sampled RSS peak during the gate test-embed on this host.
    Measured,
    /// Formula over HF API metadata (`params × 4 B × 1.3`).
    Estimated,
    /// Sin cifra de este host: la ruta no mide (API externa / degradada).
    Declared,
}

impl Provenance {
    /// Label rendered next to the figure it qualifies (English UI).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Estimated => "estimated",
            Self::Declared => "declared",
        }
    }
}

/// Borrowed collaborators for F6 (ports only — the orchestrator owns no I/O).
pub struct Phase6Deps<'a> {
    /// Menu, inputs, failure panels.
    pub ui: &'a dyn Ui,
    /// RAM/GPU facts for badges (D8.2).
    pub host: &'a dyn HostProbe,
    /// Runs the venv `embed-check` gate (T12 implements the CLI).
    pub proc: &'a dyn CommandRunner,
    /// HF API estimates for free ids (D8.1).
    pub http: &'a dyn HttpClient,
    /// Cancelación de la descarga en curso (R-offline-2): la dispara el
    /// watcher de `Ui::run_cancellable`; la UI no decide el resultado.
    /// Clon del token de la corrida.
    pub cancel: CancelToken,
    /// Flag `--non-interactive` del CLI (explícito, nunca argv global): sin
    /// TTY el guard de `custom_code` deniega en vez de preguntar (ADR-020 §4.4).
    pub non_interactive: bool,
}

/// What F6 established: the `[embedding]` choice plus gate evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase6Report {
    /// `"local"` | `"litellm"` | `"none"`.
    pub provider: String,
    /// HF id or external model name (`None` for path 5).
    pub model: Option<String>,
    /// SHA de la revisión pineada (`[embedding].revision`, D59): es la que el
    /// gate materializó y la que el read path necesita para resolver el MISMO
    /// snapshot. `None` cuando no se conoce (la API de HF no respondió) o no
    /// aplica (paths 4-5).
    pub revision: Option<String>,
    /// Dispositivo escrito en `[embedding].device` (H9, ADR-015): `None` para
    /// los paths 4-5, que no llevan embedder local.
    pub device: Option<String>,
    /// Gate-measured dims (`None` for paths 4-5).
    pub dims: Option<u32>,
    /// Gate-measured RSS peak in bytes (`None` for paths 4-5).
    pub rss_peak_bytes: Option<u64>,
}

/// La elección del embedder, separada del gate: se pregunta al arrancar el
/// install (antes de F3) bajo la barra única de `run_stages`, y F6 la reutiliza
/// cuando el venv ya existe. Un probe de host por corrida (L5-1). El swap
/// también la reutiliza (`super::swap`).
pub(super) fn select_embedder(
    ui: &dyn Ui,
    host: &dyn HostProbe,
) -> Result<(EmbedderChoice, HostFacts), WizardError> {
    // Un solo snapshot por corrida (L5-1): alimenta las filas y la
    // clasificación del modelo en la confirmación de descarga.
    let facts = host.snapshot();
    let rows = embedder_rows(&facts);
    let mut options: Vec<&str> = rows.iter().map(|(_, label)| *label).collect();
    options.push(CANCEL_LABEL);
    let index = ui.select("Embedding provider", &options, NO_DEFAULT)?;
    // La última fila (y cualquier índice fuera de rango) cancela: no hay
    // elección que escribir.
    let choice = rows
        .get(index)
        .map(|(choice, _)| *choice)
        .ok_or(WizardError::UserAborted)?;
    Ok((choice, facts))
}

thread_local! {
    /// Buzón de una sola lectura para la elección temprana: el mismo patrón
    /// que `take_gate_stage`, para no cambiar la firma pública de `run_phase6`
    /// ni la de `run_f6_or_degraded`. Lo vacían el install y el swap.
    static PRESELECTED: RefCell<Option<Preselected>> = const {
        RefCell::new(None)
    };
}

/// Modelo ya decidido por `--model` (install y `config embedder`): el ID no
/// se pregunta y la revisión explícita gana al SHA que sirva la API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetModel {
    /// Id de HuggingFace, validado en el borde del CLI.
    pub model: String,
    /// `--revision` (40 hex) o `None` para que la metadata fije el SHA.
    pub revision: Option<String>,
    /// Dispositivo resuelto (`cuda[:N]` configurado, o `cpu`).
    pub device: String,
    /// Clave de V-12: viaja solo en memoria hasta la config gitignored.
    pub api_key: Option<String>,
}

/// Contenido del buzón: la fila de V-10 con sus hechos y, si `--model` llegó
/// por flag, el modelo ya decidido (sin menú ni prompt de ID).
#[derive(Debug, Clone, PartialEq)]
pub struct Preselected {
    /// Fila de V-10 (con GPU el device puede ser CUDA).
    pub choice: EmbedderChoice,
    /// Hechos del host de la corrida (L5-1: un probe por ejecución).
    pub facts: HostFacts,
    /// `--model`, si el usuario ya decidió el ID.
    pub preset: Option<PresetModel>,
}

/// Primera interacción del install (V-10/V-11): elige embedder y guarda la
/// elección para F6. Se ejecuta dentro de `run_stages`, antes de F3, para que
/// la barra de hitos sea la dueña de la pantalla; desde C2 no hay watcher de
/// teclas ni pantalla alternativa. V-05 es otra cosa: la confirmación previa
/// de `cli/home.rs`.
pub fn preselect_embedder(ui: &dyn Ui, host: &dyn HostProbe) -> Result<(), WizardError> {
    let (choice, facts) = select_embedder(ui, host)?;
    PRESELECTED.with(|cell| {
        *cell.borrow_mut() = Some(Preselected {
            choice,
            facts,
            preset: None,
        });
    });
    Ok(())
}

/// V-14/V-10 ya respondida: guarda la fila elegida SIN volver a preguntar.
/// El llamador (CLI) es quien pintó la pantalla y recogió la tecla.
pub fn preselect_choice(choice: EmbedderChoice, host: &dyn HostProbe) {
    PRESELECTED.with(|cell| {
        *cell.borrow_mut() = Some(Preselected {
            choice,
            facts: host.snapshot(),
            preset: None,
        });
    });
}

/// V-12 ya respondida: ID y clave viajan en memoria (`api_key` nunca se
/// imprime ni se escribe antes de V-05). `run_phase6` y el swap consumen el
/// buzón en vez de volver a preguntar bajo la barra de progreso.
pub fn preselect_external_model(model: &str, api_key: &str, host: &dyn HostProbe) {
    PRESELECTED.with(|cell| {
        *cell.borrow_mut() = Some(Preselected {
            choice: EmbedderChoice::ExternalApi,
            facts: host.snapshot(),
            preset: Some(PresetModel {
                model: model.to_string(),
                revision: None,
                device: "cpu".to_string(),
                api_key: Some(api_key.to_string()),
            }),
        });
    });
}

/// V-11 ya respondida: fija el ID local con el dispositivo de la fila V-14.
pub fn preselect_local_model(model: &str, device: &str, host: &dyn HostProbe) {
    PRESELECTED.with(|cell| {
        *cell.borrow_mut() = Some(Preselected {
            choice: if device.starts_with("cuda") {
                EmbedderChoice::LocalCuda
            } else {
                EmbedderChoice::LocalCpu
            },
            facts: host.snapshot(),
            preset: Some(PresetModel {
                model: model.to_string(),
                revision: None,
                device: device.to_string(),
                api_key: None,
            }),
        });
    });
}

/// V-08: cambiar SOLO `[embedding].device`; sin descarga, sin re-index y sin
/// tocar el modelo ni la clave. Reescritura atómica con permisos 600.
pub fn set_embedder_device(vault: &Path, device: &str) -> Result<(), WizardError> {
    if !matches!(device, "cpu" | "cuda") && !device.starts_with("cuda:") {
        return Err(WizardError::ModelInvalid);
    }
    let path = config_path(vault);
    let body = std::fs::read_to_string(&path).map_err(|_| WizardError::Internal)?;
    let mut out = String::new();
    let mut replaced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("device") && line.contains('=') {
            out.push_str(&format!("device = \"{device}\"\n"));
            replaced = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        if !out.contains("[embedding]") {
            out.push_str("[embedding]\n");
        }
        out.push_str(&format!("device = \"{device}\"\n"));
    }
    write_config(vault, &out)
}

/// `--model`: fija la fila local con el device ya configurado (o `cpu`) y
/// encola el ID/revisión explícitos. No pregunta nada; el gate sigue siendo
/// quien materializa y verifica antes de escribir la config.
pub fn preselect_model(vault: &Path, model: &str, revision: Option<&str>, host: &dyn HostProbe) {
    // Read-only: la config puede no existir todavía (install nuevo ⇒ cpu).
    let body = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let existing = config_value(&body, "device");
    let (choice, device) = match existing
        .as_deref()
        .filter(|device| device.starts_with("cuda"))
    {
        Some(device) => (EmbedderChoice::LocalCuda, device.to_string()),
        None => (EmbedderChoice::LocalCpu, "cpu".to_string()),
    };
    PRESELECTED.with(|cell| {
        *cell.borrow_mut() = Some(Preselected {
            choice,
            facts: host.snapshot(),
            preset: Some(PresetModel {
                model: model.to_string(),
                revision: revision.map(str::to_string),
                device,
                api_key: None,
            }),
        });
    });
}

/// Toma (y vacía) la elección hecha antes de F3; `None` si no hubo preselección
/// (resume con F6 hecha, o llamada directa a `run_phase6`).
#[must_use]
pub fn take_preselected() -> Option<Preselected> {
    PRESELECTED.with(RefCell::take)
}

/// `true` cuando el CLI ya pintó V-14/V-10 y dejó la respuesta en el buzón.
/// Se consulta sin consumir: `run_phases` decide así si debe preguntar.
#[must_use]
pub fn has_preselected() -> bool {
    PRESELECTED.with(|cell| cell.borrow().is_some())
}

thread_local! {
    /// Línea de descarga calculada en V-11/V-12 para que la confirmación V-05
    /// de la MISMA corrida la muestre sin repetir la sonda de red.
    static DOWNLOAD_PREVIEW: RefCell<Option<String>> = const {
        RefCell::new(None)
    };
}

/// Guarda la línea de descarga de V-11/V-12 para la confirmación V-05.
pub fn remember_download_preview(line: String) {
    DOWNLOAD_PREVIEW.with(|cell| *cell.borrow_mut() = Some(line));
}

/// Línea de descarga ya calculada en esta corrida, si la hay.
#[must_use]
pub fn download_preview() -> Option<String> {
    DOWNLOAD_PREVIEW.with(|cell| cell.borrow().clone())
}

/// Sonda el modelo tecleado en V-11 y devuelve su línea de descarga (filtrada,
/// del modelo y revisión elegidos) para mostrarla ANTES de confirmar.
#[must_use]
pub fn probe_download_line(http: &dyn HttpClient, model: &str) -> String {
    super::embedder_estimate::probe_download_line(http, model)
}

/// `true` cuando el buzón trae un `--model` (sin consumirlo): un modelo
/// explícito no degrada a `none`, porque el usuario pidió ese modelo.
#[must_use]
pub fn preset_requested() -> bool {
    PRESELECTED.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|preselected| preselected.preset.is_some())
    })
}

/// F6b: menu → gate → atomic config. Un id rechazado (`E_MODEL_INVALID` del
/// pre-filtro o del gate) vuelve al menú sin escribir nada; cualquier otro
/// fallo propaga tipado (§5.4).
pub fn run_phase6(deps: &Phase6Deps<'_>, vault: &Path) -> Result<Phase6Report, WizardError> {
    loop {
        // El re-enter por id inválido vuelve a preguntar: el buzón solo se
        // consume una vez (L5-1: un probe real por corrida).
        let preselected = match take_preselected() {
            Some(preselected) => preselected,
            None => {
                let (choice, facts) = select_embedder(deps.ui, deps.host)?;
                Preselected {
                    choice,
                    facts,
                    preset: None,
                }
            }
        };
        match preselected.choice {
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda => {
                // La fila de V-10 decide el device: no hay segundo prompt (H9).
                // `--model` ya lo resolvió (configurado o cpu) en el buzón.
                let device = match preselected.preset.as_ref() {
                    Some(preset) => preset.device.as_str(),
                    None => preselected.choice.device(None).unwrap_or("cpu"),
                };
                match finish_free_id(
                    deps,
                    vault,
                    device,
                    &preselected.facts,
                    preselected.preset.as_ref(),
                ) {
                    // En headless no hay menú al que volver: propagar el
                    // rechazo tipado para que el panel correctivo nombre la
                    // re-entrada.
                    Err(WizardError::ModelInvalid) if !deps.non_interactive => {
                        deps.ui.panel(
                            "E_MODEL_INVALID",
                            "The ID was rejected; returning to the menu without writing config. \
                             Re-enter with: `tepochcalli config embedder`.",
                        );
                        continue;
                    }
                    outcome => return outcome,
                }
            }
            EmbedderChoice::ExternalApi => {
                return finish_external(deps, vault, preselected.preset.as_ref())
            }
            EmbedderChoice::ConfigureLater => return finish_later(vault),
        }
    }
}

/// Escribe la config local con la constancia de la concesión (si la hubo).
/// El writer es el mismo de siempre (tmp+rename, permisos 600); la clave
/// `trust_remote_code` solo aparece tras un «Sí» explícito en interactivo.
fn write_local_config(
    vault: &Path,
    header: &str,
    model: &str,
    revision: Option<&str>,
    device: &str,
) -> Result<(), WizardError> {
    let body = local_config(header, model, revision, device);
    let body = if take_remote_code_consent() {
        with_trust_remote_code(&body)
    } else {
        body
    };
    write_config(vault, &body)
}

fn finish_free_id(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    device: &str,
    facts: &HostFacts,
    preset: Option<&PresetModel>,
) -> Result<Phase6Report, WizardError> {
    let free = match preset {
        Some(preset) => probe_free_id_named(
            deps.ui,
            deps.http,
            device,
            &preset.model,
            preset.revision.as_deref(),
        )?,
        None => probe_free_id(deps.ui, deps.http, device)?,
    };
    // La clasificación va en la confirmación PREVIA a la descarga: el gate es
    // quien baja el modelo. «No» no escribe config ni materializa nada.
    deps.ui
        .panel("Model recommendation", &badge_row(&free.estimate, facts));
    // El peso a descargar (filtrado, del modelo y revisión elegidos) se dice
    // ANTES de tocar la red de descarga: entre la confirmación y el primer
    // byte. Sin metadatos ⇒ `unknown (offline)`, nunca un cero.
    deps.ui.panel("Download", &download_line(&free.estimate));
    // `--model` ya es la decisión explícita del usuario: sin confirmación.
    if preset.is_none()
        && !deps.non_interactive
        && !ask_confirm(deps.ui, "Download the model and continue?")?
    {
        return Err(WizardError::UserAborted);
    }
    let gate = gate_and_report(
        deps.ui,
        deps.proc,
        vault,
        GateRequest {
            model_id: &free.id,
            revision: Some(&free.revision),
            token: free.token.as_deref(),
            verify: true,
        },
        &deps.cancel,
        deps.non_interactive,
    )?;
    write_local_config(
        vault,
        F6_LOCAL_HEADER,
        &free.id,
        Some(&free.revision),
        &free.device,
    )?;
    Ok(Phase6Report {
        provider: Provider::Local.as_str().to_string(),
        model: Some(free.id),
        revision: Some(free.revision),
        device: Some(free.device),
        dims: Some(gate.dims),
        rss_peak_bytes: Some(gate.rss_peak_bytes),
    })
}

fn finish_external(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    preset: Option<&PresetModel>,
) -> Result<Phase6Report, WizardError> {
    // V-12 ya respondió antes de V-05: el ID y la clave viven en el buzón y
    // no se vuelven a pedir bajo la barra (grafo del dueño).
    let (model, api_key) = match preset {
        Some(preset) => (
            preset.model.clone(),
            preset.api_key.clone().ok_or(WizardError::UserAborted)?,
        ),
        None => {
            let model = ask_non_empty(
                deps.ui,
                "External model (e.g. openai/text-embedding-3-small)",
            )?;
            // shortcut: no provider-wide key check exists; a mistyped key
            // surfaces as E_API_AUTH at first embed (spec-embeddings edge table).
            let key =
                ask_secret_non_empty(deps.ui, "API key (only stored in the gitignored config)")?;
            (model, key)
        }
    };
    write_config(
        vault,
        &external_config(F6_EXTERNAL_HEADER, &model, &api_key),
    )?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(model),
        revision: None,
        device: None,
        dims: None,
        rss_peak_bytes: None,
    })
}

fn finish_later(vault: &Path) -> Result<Phase6Report, WizardError> {
    write_config(vault, &none_config(F6_NONE_HEADER))?;
    Ok(Phase6Report::configure_later())
}

impl Phase6Report {
    /// Path-5 report (degraded, no embedder): the exact value `finish_later`
    /// writes, reused by the T14 F6 compensation and `--resume` reconstruction.
    #[must_use]
    pub fn configure_later() -> Self {
        Self {
            provider: Provider::None.as_str().to_string(),
            model: None,
            revision: None,
            device: None,
            dims: None,
            rss_peak_bytes: None,
        }
    }
}
