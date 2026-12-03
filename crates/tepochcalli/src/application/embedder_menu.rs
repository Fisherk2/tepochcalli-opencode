//! F6b: V-10 menu + test-embed gate + materialización verificada del snapshot
//! + atomic config (T11, T6/D59).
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
use super::embedder_estimate::{badge_row, probe_free_id};
use super::embedder_gate::{gate_and_report, take_remote_code_consent, GateRequest};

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
    /// Spanish label rendered next to the figure it qualifies.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Measured => "medido",
            Self::Estimated => "estimado",
            Self::Declared => "declarado",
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
    /// ni la de `run_f6_or_degraded`. Swap nunca lo llena.
    static PRESELECTED: RefCell<Option<(EmbedderChoice, HostFacts)>> = const {
        RefCell::new(None)
    };
}

/// Primera interacción del install (V-10/V-11): elige embedder y guarda la
/// elección para F6. Se ejecuta dentro de `run_stages`, antes de F3, para que
/// la barra de hitos sea la dueña de la pantalla; desde C2 no hay watcher de
/// teclas ni pantalla alternativa. V-05 es otra cosa: la confirmación previa
/// de `cli/home.rs`.
pub fn preselect_embedder(ui: &dyn Ui, host: &dyn HostProbe) -> Result<(), WizardError> {
    let (choice, facts) = select_embedder(ui, host)?;
    PRESELECTED.with(|cell| *cell.borrow_mut() = Some((choice, facts)));
    Ok(())
}

/// Toma (y vacía) la elección hecha antes de F3; `None` si no hubo preselección
/// (resume con F6 hecha, o llamada directa a `run_phase6`).
#[must_use]
pub fn take_preselected() -> Option<(EmbedderChoice, HostFacts)> {
    PRESELECTED.with(RefCell::take)
}

/// F6b: menu → gate → atomic config. Un id rechazado (`E_MODEL_INVALID` del
/// pre-filtro o del gate) vuelve al menú sin escribir nada; cualquier otro
/// fallo propaga tipado (§5.4).
pub fn run_phase6(deps: &Phase6Deps<'_>, vault: &Path) -> Result<Phase6Report, WizardError> {
    loop {
        // El re-enter por id inválido vuelve a preguntar: el buzón solo se
        // consume una vez (L5-1: un probe real por corrida).
        let (choice, facts) = match take_preselected() {
            Some(pair) => pair,
            None => select_embedder(deps.ui, deps.host)?,
        };
        match choice {
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda => {
                // La fila de V-10 decide el device: no hay segundo prompt (H9).
                let device = choice.device(None).unwrap_or("cpu");
                match finish_free_id(deps, vault, device, &facts) {
                    // En headless no hay menú al que volver: propagar el
                    // rechazo tipado para que el panel correctivo nombre la
                    // re-entrada.
                    Err(WizardError::ModelInvalid) if !deps.non_interactive => {
                        deps.ui.panel(
                            "E_MODEL_INVALID",
                            "El ID se rechazó; vuelve al menú sin escribir config. \
                             Re-entrada: `tepochcalli config embedder`.",
                        );
                        continue;
                    }
                    outcome => return outcome,
                }
            }
            EmbedderChoice::ExternalApi => return finish_external(deps, vault),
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
) -> Result<Phase6Report, WizardError> {
    let free = probe_free_id(deps.ui, deps.http, device)?;
    // La clasificación va en la confirmación PREVIA a la descarga: el gate es
    // quien baja el modelo. «No» no escribe config ni materializa nada.
    deps.ui.panel(
        "Recomendación del modelo",
        &badge_row(&free.estimate, facts),
    );
    if !deps.non_interactive && !ask_confirm(deps.ui, "¿Descargar el modelo y continuar?")? {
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

fn finish_external(deps: &Phase6Deps<'_>, vault: &Path) -> Result<Phase6Report, WizardError> {
    let model = ask_non_empty(
        deps.ui,
        "Modelo externo (p. ej. openai/text-embedding-3-small)",
    )?;
    // shortcut: no provider-wide key check exists; a mistyped key surfaces as
    // E_API_AUTH at first embed (spec-embeddings edge table). Re-ask loop is
    // the retry-without-continuing the spec asks for.
    let api_key = ask_secret_non_empty(deps.ui, "API key (solo se guarda en config gitignored)")?;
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
