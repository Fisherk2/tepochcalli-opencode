//! Shared embedder types (S3/S6): gate evidence, resolved plan and
//! preselection mailbox. Breaks the `embedder_menu ↔ embedder_flow` cycle:
//! both depend on these types and neither on the other.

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
    /// No cipher for this host: Route not measured (external/degraded
    /// API).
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
    /// Canceling download in progress (R-offline-2): triggered by
    /// `Ui::run_cancellable` watcher; the UI does not decide the
    /// outcome. Bullfight token clone.
    pub cancel: CancelToken,
    /// CLI flag `--non-interactive` (explicit, never global argv): without TTY
    /// the `custom_code` guard denies instead of asking (ADR-020 §4.4).
    pub non_interactive: bool,
}

/// Evidence from the last successful manual probe (beta.17 S8): measured
/// dims and latency of the single F1.3 call. It travels from the mailbox to
/// the builder (`external_config`), which persists it as `last_probe_dims`/
/// `last_probe_latency_ms` for `rag_status.last_probe` to publish it. `None`
/// in entire string = never tried (or skipped/failed): no keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastProbe {
    /// Dimensions of the first vector returned by the
    /// endpoint.
    pub dims: u32,
    /// Measured call latency, in milliseconds.
    pub latency_ms: u64,
}

/// What the install established: the `[embedding]` choice plus gate evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase6Report {
    /// `"local"` | `"litellm"` | `"none"`.
    pub provider: String,
    /// HF id or external model name (`None` for path 5).
    pub model: Option<String>,
    /// SHA of the pinned revision (`[embedding].revision`, D59): it is the
    /// one that the gate materialized and the one that the read path needs to
    /// resolve the SAME snapshot. `None` when not known (HF API did not
    /// respond) or not applicable (paths 4-5).
    pub revision: Option<String>,
    /// Device written in `[embedding].device` (H9, ADR-015): `None` for paths
    /// 4-5, which do not have a local embedder.
    pub device: Option<String>,
    /// Vendor GPU of the chosen row (ADR-028): ONLY in memory (the TOML
    /// does not save it; `device = "cuda"` covers NVIDIA and AMD via HIP).
    /// `None` in CPU/API/deferred and in reread TOML reports (resume/Update
    /// resolve by probe precedence in the sync caller).
    pub vendor: Option<GpuVendor>,
    /// Gate-measured dims (`None` for paths 4-5).
    pub dims: Option<u32>,
    /// Gate-measured RSS peak in bytes (`None` for paths 4-5).
    pub rss_peak_bytes: Option<u64>,
    /// API endpoint base URL (beta.17, F1.1): only in memory between
    /// external pick and config write; `None` = no base (LiteLLM derived by
    /// id prefix, previous behavior intact).
    pub api_base: Option<String>,
    /// Evidence of successful manual probe (S8): the TOML is persisted;
    /// `None` = no probe (skip/failure/no UI), zero `last_probe_*` keys.
    pub last_probe: Option<LastProbe>,
}

impl Phase6Report {
    /// Local path already decided, without evidence of gate:
    /// `dims`/`rss_peak_bytes` are set to `None` until I5 (or the flow itself)
    /// measures them. `Phase6Report` lives in `application` (not `domain`), so
    /// the constructor lives here.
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

/// Model already decided by `--model` (install and `config embedder`): the
/// ID is not asked and the explicit revision wins over the SHA serving the
/// API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetModel {
    /// HuggingFace ID, validated at the CLI edge.
    pub model: String,
    /// `--revision` (40 hex) or `None` for the metadata to set the SHA.
    pub revision: Option<String>,
    /// Dispositivo resuelto (`cuda[:N]` configurado, o `cpu`).
    pub device: String,
    /// V-12 key: Travel only in memory to the gitignored config.
    pub api_key: Option<String>,
    /// V-12 (beta.17) optional base URL: `None` = empty field, no
    /// `api_base` is written in the TOML (absence = previous behavior).
    pub api_base: Option<String>,
    /// Evidence of successful manual probe (S8): `Some` only if the user
    /// tested on V-12 and the call answered; the builder persists it.
    pub last_probe: Option<LastProbe>,
}

/// Mailbox contents: the V-10 row with its facts and, if `--model` arrived
/// by flag, the model already decided (without menu or ID prompt).
#[derive(Debug, Clone, PartialEq)]
pub struct Preselected {
    /// Row of V-10 (with GPU the device can be CUDA).
    pub choice: EmbedderChoice,
    /// Run host facts (L5-1: one probe per run).
    pub facts: HostFacts,
    /// `--model`, if the user has already decided
    /// on the ID.
    pub preset: Option<PresetModel>,
}

thread_local! {
    /// Read-only mailbox for early election: same pattern as
    /// `take_gate_stage`, so as not to change the public signature of
    /// `run_phase6` or `run_f6_or_degraded`. The install and the change empty
    /// it.
    static PRESELECTED: RefCell<Option<Preselected>> = const {
        RefCell::new(None)
    };
}

/// Saves the election for I2/I3 (or the C1–C3 switch) to consume once.
pub(super) fn store_preselected(preselected: Preselected) {
    PRESELECTED.with(|cell| *cell.borrow_mut() = Some(preselected));
}

/// Takes (and empties) the choice made before I1; `None` if there was no
/// preselection (resume with I3 done, or direct call to `run_phase6`).
#[must_use]
pub fn take_preselected() -> Option<Preselected> {
    PRESELECTED.with(RefCell::take)
}

/// `true` when the CLI has already painted V-14/V-10 and left the response
/// in the mailbox. It is queried without consuming: `run_phases` thus
/// decides whether to ask.
#[must_use]
pub fn has_preselected() -> bool {
    PRESELECTED.with(|cell| cell.borrow().is_some())
}
