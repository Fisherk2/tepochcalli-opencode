//! Etapas I2/I3: V-10 menu + test-embed gate + materialización verificada del snapshot
//! + atomic config (T11, T6/D59).
//!
//! Este módulo es el orquestador y el modelo de datos: el buzón de preselección de
//! V-14/V-11/V-12 y el cambio de device de V-08 viven aquí para que I2/I3 y el
//! cambio C1–C3 consuman la MISMA respuesta sin duplicar prompts ni estado. El plan
//! resuelto y los remates por ruta viven al lado, en `embedder_flow.rs`.
//!
//! Los `pub use` de abajo conservan los caminos que ya consumían el cambio,
//! `installer` y `main`.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::{CancelToken, EmbedderChoice, WizardError};
use crate::ports::{CommandRunner, HostFacts, HostProbe, HttpClient, Ui, NO_DEFAULT};

use super::text::config_value;

pub use super::embedder_flow::{
    apply_trust_consent, run_install_gate, run_phase6, take_install_plan, write_install_config,
    InstallPlan,
};

use super::embedder_config::write_config;
pub use super::embedder_config::{
    compensate_phase6, config_path, litellm_config_present, read_completed_report,
};
pub use super::embedder_options::embedder_rows;
pub use super::embedder_options::{ask_cuda_device, is_cuda_n_row};
pub(super) use super::embedder_options::{ask_non_empty, ask_secret_non_empty, CANCEL_LABEL};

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

/// Borrowed collaborators for the install gate (ports only — the orchestrator owns no I/O).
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

/// What the install established: the `[embedding]` choice plus gate evidence.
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
/// install (antes de I1) bajo la barra única de `run_stages`, e I2/I3 la reutilizan
/// cuando el venv ya existe. Un probe de host por corrida (L5-1). El cambio
/// C1–C3 también la reutiliza (`super::embedder_stages`). S7: la fila cuda:N
/// devuelve el device explícito (`Some("cuda:N")`); las demás filas, `None`.
pub(super) fn select_embedder(
    ui: &dyn Ui,
    host: &dyn HostProbe,
) -> Result<(EmbedderChoice, HostFacts, Option<String>), WizardError> {
    // Un solo snapshot por corrida (L5-1): alimenta las filas y la
    // clasificación del modelo en la confirmación de descarga.
    let facts = host.snapshot();
    let rows = embedder_rows(&facts);
    let mut options: Vec<&str> = rows.iter().map(|(_, label)| *label).collect();
    options.push(CANCEL_LABEL);
    let index = ui.select("Embedding provider", &options, NO_DEFAULT)?;
    // La última fila (y cualquier índice fuera de rango) cancela: no hay
    // elección que escribir. La fila cuda:N pide su índice (S7).
    let (choice, is_cuda_n) = match rows.get(index) {
        Some((choice, _)) => (*choice, is_cuda_n_row(&rows, index)),
        None => return Err(WizardError::UserAborted),
    };
    let device = if is_cuda_n {
        Some(ask_cuda_device(ui)?)
    } else {
        None
    };
    Ok((choice, facts, device))
}

thread_local! {
    /// Buzón de una sola lectura para la elección temprana: el mismo patrón
    /// que `take_gate_stage`, para no cambiar la firma pública de `run_phase6`
    /// ni la de `run_f6_or_degraded`. Lo vacían el install y el cambio.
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
/// elección para I2/I3. Se ejecuta dentro de `run_stages`, antes de I1, para que
/// la barra de hitos sea la dueña de la pantalla; desde C2 no hay watcher de
/// teclas ni pantalla alternativa. V-05 es otra cosa: la confirmación previa
/// de `cli/home.rs`.
pub fn preselect_embedder(ui: &dyn Ui, host: &dyn HostProbe) -> Result<(), WizardError> {
    // S7: el override de la fila cuda:N se descarta aquí — este buzón es el
    // camino headless/scriptado (la fila interactiva se responde en V-14 y
    // viaja con su device en el preset).
    let (choice, facts, _) = select_embedder(ui, host)?;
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
/// imprime ni se escribe antes de V-05). `run_phase6` y el cambio consumen el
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
    if !crate::domain::is_valid_device(device) {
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
/// encola el ID/revisión explícitos. S7: `--device` gana al TOML vivo cuando
/// es válido; sin él se conserva el `cuda:N` vivo (misma regla que el install).
/// No pregunta nada; el gate sigue siendo quien materializa y verifica antes
/// de escribir la config.
pub fn preselect_model(
    vault: &Path,
    model: &str,
    revision: Option<&str>,
    device: Option<&str>,
    host: &dyn HostProbe,
) {
    // Read-only: la config puede no existir todavía (install nuevo ⇒ cpu).
    let body = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let live = config_value(&body, "device");
    let wanted = device.filter(|candidate| crate::domain::is_valid_device(candidate));
    let (choice, device) = match wanted
        .or(live.as_deref())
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

/// Toma (y vacía) la elección hecha antes de I1; `None` si no hubo preselección
/// (resume con I3 hecha, o llamada directa a `run_phase6`).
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
