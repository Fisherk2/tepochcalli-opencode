//! Tipos compartidos del embedder (S3/S6): evidencia del gate, plan resuelto y
//! buzón de preselección. Rompe el ciclo `embedder_menu ↔ embedder_flow`:
//! ambos dependen de estos tipos y ninguno del otro.

use std::cell::RefCell;

use crate::domain::{CancelToken, EmbedderChoice, Provider};
use crate::ports::{CommandRunner, GpuVendor, HostFacts, HostProbe, HttpClient, Ui};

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

/// Evidencia del último probe manual con éxito (beta.17 S8): dims y latencia
/// medidas de la única llamada F1.3. Viaja del buzón al builder
/// (`external_config`), que la persiste como `last_probe_dims`/
/// `last_probe_latency_ms` para que `rag_status.last_probe` la publique.
/// `None` en toda la cadena = nunca se probó (o se saltó/falló): sin claves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastProbe {
    /// Dimensiones del primer vector devuelto por el endpoint.
    pub dims: u32,
    /// Latencia medida de la llamada, en milisegundos.
    pub latency_ms: u64,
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
    /// Vendor GPU de la fila elegida (ADR-028): SOLO en memoria (el TOML no
    /// lo guarda; `device = "cuda"` cubre NVIDIA y AMD vía HIP). `None` en
    /// CPU/API/diferida y en los reportes releídos del TOML (resume/Update
    /// resuelven por precedencia de sonda en el caller del sync).
    pub vendor: Option<GpuVendor>,
    /// Gate-measured dims (`None` for paths 4-5).
    pub dims: Option<u32>,
    /// Gate-measured RSS peak in bytes (`None` for paths 4-5).
    pub rss_peak_bytes: Option<u64>,
    /// URL base del endpoint API (beta.17, F1.1): solo en memoria entre el
    /// pick externo y la escritura de la config; `None` = sin base (LiteLLM
    /// deriva por el prefijo del id, comportamiento previo intacto).
    pub api_base: Option<String>,
    /// Evidencia del probe manual con éxito (S8): se persiste en el TOML;
    /// `None` = sin probe (skip/fallo/sin UI), cero claves `last_probe_*`.
    pub last_probe: Option<LastProbe>,
}

impl Phase6Report {
    /// Ruta local ya decidida, sin evidencia de gate: `dims`/`rss_peak_bytes`
    /// quedan a `None` hasta que I5 (o el propio flujo) los mida. `Phase6Report`
    /// vive en `application` (no en `domain`), así que el constructor vive aquí.
    #[must_use]
    pub fn pending_local(model: String, revision: Option<String>, device: Option<String>) -> Self {
        Self {
            provider: Provider::Local.as_str().to_string(),
            model: Some(model),
            revision,
            device,
            vendor: None,
            dims: None,
            rss_peak_bytes: None,
            api_base: None,
            last_probe: None,
        }
    }

    /// Path-5 report (degraded, no embedder): the exact value `finish_later`
    /// writes, reused by the T14 I3 compensation and `--resume` reconstruction.
    #[must_use]
    pub fn configure_later() -> Self {
        Self {
            provider: Provider::None.as_str().to_string(),
            model: None,
            revision: None,
            device: None,
            vendor: None,
            dims: None,
            rss_peak_bytes: None,
            api_base: None,
            last_probe: None,
        }
    }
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
    /// URL base opcional de V-12 (beta.17): `None` = campo vacío, no se
    /// escribe `api_base` en el TOML (ausencia = comportamiento previo).
    pub api_base: Option<String>,
    /// Evidencia del probe manual con éxito (S8): `Some` solo si el usuario
    /// probó en V-12 y la llamada respondió; el builder la persiste.
    pub last_probe: Option<LastProbe>,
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

thread_local! {
    /// Buzón de una sola lectura para la elección temprana: el mismo patrón
    /// que `take_gate_stage`, para no cambiar la firma pública de `run_phase6`
    /// ni la de `run_f6_or_degraded`. Lo vacían el install y el cambio.
    static PRESELECTED: RefCell<Option<Preselected>> = const {
        RefCell::new(None)
    };
}

/// Guarda la elección para que I2/I3 (o el cambio C1–C3) la consuman una vez.
pub(super) fn store_preselected(preselected: Preselected) {
    PRESELECTED.with(|cell| *cell.borrow_mut() = Some(preselected));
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
