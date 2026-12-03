//! Contrato del CLI del flow compartido (T11/T12): `embed-check` y
//! `refresh` consumidos por F6, F7, reindex y swap.
//!
//! Los tres orquestadores repetían el mismo trunk de spawn y los mismos
//! parsers casi byte-idénticos (S5); este módulo los define UNA vez: los
//! literales del contrato (`FLOW_MODULE`, `GATE_SUBCOMMAND`,
//! `REFRESH_SUBCOMMAND`), los payloads tipados y los parsers. Los callers
//! componen `spawn_*` + su parser (reindex y swap reutilizan el gate/variante
//! completa; el swap solo lee `scanned` del refresh) — el trunk y la lógica de
//! veredicto ya no se copian.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::{CancelToken, WizardError};
use crate::ports::{CommandOutput, CommandRunner};

use super::flow_cli::{run_flow_cli, GATE_TIMEOUT, PROBE_TIMEOUT, REFRESH_TIMEOUT};
use super::text::{json_bool, json_string, json_u32, json_u64};

/// Flow CLI module invoked through the venv interpreter (D24).
pub(super) const FLOW_MODULE: &str = "tepochcalli_flow";
/// `embed-check` measures the dims of a freshly configured model (T11 gate).
pub(super) const GATE_SUBCOMMAND: &str = "embed-check";
/// `refresh` indexes the vault and prints its `RefreshReport` as one JSON line.
pub(super) const REFRESH_SUBCOMMAND: &str = "refresh";
/// Metadata-only probe of a candidate repo: no weights, no model import.
/// Contrato C6: `{ok,custom_code,py_files,repo,revision}` on one stdout line.
pub const PROBE_SUBCOMMAND: &str = "probe-custom-code";
/// Optional gate flag, only after explicit interactive consent (ADR-020 §4.4).
const TRUST_REMOTE_CODE_ARG: &str = "--trust-remote-code";

/// Gate success payload (T12 programs the flow CLI against this shape).
#[derive(Debug, PartialEq, Eq)]
pub struct GateOk {
    pub(super) model: String,
    pub(super) dims: u32,
    pub(super) rss_peak_bytes: u64,
}

/// Causa real de un gate rechazado (T18). `WizardError` es `Copy` y no puede
/// llevar `String`: el `error_code`/`detail` del JSON viajan aquí, sin truncar,
/// hasta el panel del install degradado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateCause {
    pub error: WizardError,
    pub error_code: Option<String>,
    pub detail: Option<String>,
}

impl From<WizardError> for GateCause {
    /// Errores sin veredicto del gate (spawn, fs, cancelación): la causa es
    /// el propio error tipado, sin código ni detalle inventados.
    fn from(error: WizardError) -> Self {
        Self {
            error,
            error_code: None,
            detail: None,
        }
    }
}

/// Resultado del probe de metadatos (ADR-020 §4.4): determina si el repo
/// declara código de terceros ANTES de que el gate descargue o importe nada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOk {
    pub custom_code: bool,
    pub py_files: Vec<String>,
    pub repo: String,
    pub revision: String,
}

impl GateCause {
    /// Causa para el panel y el log: código y detalle del flow, sin recortes.
    #[must_use]
    pub fn context(&self) -> String {
        let mut out = String::new();
        if let Some(code) = &self.error_code {
            out.push_str(code);
            out.push_str(": ");
        }
        if let Some(detail) = &self.detail {
            out.push_str(detail);
        }
        if out.is_empty() {
            out.push_str(&self.error.to_string());
        }
        out
    }
}

thread_local! {
    /// Buzón de una sola lectura para el veredicto del gate: las capas
    /// intermedias están tipadas a `WizardError` (`Copy`) y no pueden portar
    /// el `detail`; `install_phases` lo toma justo después del F6.
    static LAST_GATE_CAUSE: RefCell<Option<GateCause>> = const { RefCell::new(None) };
}

/// Toma y vacía la causa del último `embed-check` de esta hebra.
#[must_use]
pub fn take_gate_cause() -> Option<GateCause> {
    LAST_GATE_CAUSE.with(|cell| cell.borrow_mut().take())
}

pub(super) fn stash_gate_cause(cause: Option<GateCause>) {
    LAST_GATE_CAUSE.with(|cell| {
        *cell.borrow_mut() = cause;
    });
}

/// Refresh success payload (T12 contract): the four counters of the pass.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Refreshed {
    pub(super) scanned: u64,
    pub(super) indexed: u64,
    pub(super) skipped: u64,
    pub(super) elapsed_ms: u64,
}

/// Spawn trunk del gate (T11): `venv python -m tepochcalli_flow embed-check
/// --model <id> [--revision <sha>]`. La revisión y el token son parámetros
/// explícitos: F7/reindex no conocen ninguna de las dos, F6/swap pueden.
pub(super) fn spawn_gate(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
) -> Result<CommandOutput, WizardError> {
    spawn_gate_with_trust(proc, vault, model_id, revision, token, cancel, false)
}

/// Igual que `spawn_gate`, pero añade el flag SOLO cuando el usuario ya
/// confirmó en interactivo (ADR-020 §4.4). El booleano es explícito: los
/// callers sin concesión conservan su firma y su argv anterior.
pub(super) fn spawn_gate_with_trust(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: Option<&str>,
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    trust_remote_code: bool,
) -> Result<CommandOutput, WizardError> {
    let mut args: Vec<&str> = vec!["-m", FLOW_MODULE, GATE_SUBCOMMAND, "--model", model_id];
    if let Some(sha) = revision {
        args.push("--revision");
        args.push(sha);
    }
    if trust_remote_code {
        args.push(TRUST_REMOTE_CODE_ARG);
    }
    run_flow_cli(proc, vault, &args, &[], token, cancel, GATE_TIMEOUT)
}

/// Probe de metadatos del repo (C6): `venv python -m tepochcalli_flow
/// probe-custom-code --model <id> --revision <sha40>`. Requiere SHA pineado;
/// no descarga pesos ni importa el modelo, así que puede correr ANTES de
/// cualquier consentimiento.
pub(super) fn spawn_probe(
    proc: &dyn CommandRunner,
    vault: &Path,
    model_id: &str,
    revision: &str,
    token: Option<&str>,
    cancel: &CancelToken,
) -> Result<CommandOutput, WizardError> {
    run_flow_cli(
        proc,
        vault,
        &[
            "-m",
            FLOW_MODULE,
            PROBE_SUBCOMMAND,
            "--model",
            model_id,
            "--revision",
            revision,
        ],
        &[],
        token,
        Some(cancel),
        PROBE_TIMEOUT,
    )
}

/// Spawn trunk del refresh (T12): `venv python -m tepochcalli_flow refresh`.
pub(super) fn spawn_refresh(
    proc: &dyn CommandRunner,
    vault: &Path,
) -> Result<CommandOutput, WizardError> {
    spawn_refresh_impl(proc, vault, None)
}

/// Igual que `spawn_refresh`, pero con la cancelación compartida (T2): el
/// watcher del runner mata al hijo cuando el usuario cancela; los plazos no
/// cambian. `run_reindex`/F7 siguen usando la variante sin token: su firma
/// pública no se toca.
pub fn spawn_refresh_with_cancel(
    proc: &dyn CommandRunner,
    vault: &Path,
    cancel: &CancelToken,
) -> Result<CommandOutput, WizardError> {
    spawn_refresh_impl(proc, vault, Some(cancel))
}

fn spawn_refresh_impl(
    proc: &dyn CommandRunner,
    vault: &Path,
    cancel: Option<&CancelToken>,
) -> Result<CommandOutput, WizardError> {
    run_flow_cli(
        proc,
        vault,
        &["-m", FLOW_MODULE, REFRESH_SUBCOMMAND],
        &[],
        None,
        cancel,
        REFRESH_TIMEOUT,
    )
}

/// Gate completo (T12/T18): `ok:false` es un fallo de carga del modelo
/// (`ModelLoadFailed`, con su causa real en [`take_gate_cause`]); un gate roto
/// o ilegible es `PhaseFailed`; un campo ausente no se inventa (`Internal`).
pub fn parse_gate(body: &str) -> Result<GateOk, WizardError> {
    gate_verdict(body)?;
    Ok(GateOk {
        model: json_string(body, "model").ok_or(WizardError::Internal)?,
        dims: json_u32(body, "dims").ok_or(WizardError::Internal)?,
        rss_peak_bytes: json_u64(body, "rss_peak_bytes").ok_or(WizardError::Internal)?,
    })
}

/// `ok:true` ⇒ sigue el parser del caller; `ok:false` ⇒ fallo de carga, con
/// `error_code`/`detail` guardados en el portador; sin `ok` ⇒ fase rota.
fn gate_verdict(body: &str) -> Result<(), WizardError> {
    match json_bool(body, "ok") {
        Some(true) => {
            stash_gate_cause(None);
            Ok(())
        }
        Some(false) => {
            let error = WizardError::ModelLoadFailed;
            stash_gate_cause(Some(GateCause {
                error,
                error_code: json_string(body, "error_code"),
                detail: json_string(body, "detail"),
            }));
            Err(error)
        }
        None => {
            stash_gate_cause(None);
            Err(WizardError::PhaseFailed)
        }
    }
}

/// Probe C6: parser estricto del metadata-only contract. `ok:false` ⇒
/// `ModelInvalid` (no se puede attest si el repo ejecuta código de terceros);
/// falta de `ok` ⇒ `PhaseFailed`; campo ausente o de tipo incorrecto ⇒
/// `Internal` — nunca un default inventado (`custom_code: false` por omisión
/// sería una concesión silenciosa, ADR-020 §4.4).
pub fn parse_probe(body: &str) -> Result<ProbeOk, WizardError> {
    match json_bool(body, "ok") {
        Some(true) => {
            stash_gate_cause(None);
            Ok(ProbeOk {
                custom_code: json_bool(body, "custom_code").ok_or(WizardError::Internal)?,
                py_files: json_string_array(body, "py_files").ok_or(WizardError::Internal)?,
                repo: non_empty_string(body, "repo").ok_or(WizardError::Internal)?,
                revision: non_empty_string(body, "revision").ok_or(WizardError::Internal)?,
            })
        }
        Some(false) => {
            stash_gate_cause(Some(GateCause {
                error: WizardError::ModelInvalid,
                error_code: json_string(body, "error"),
                detail: json_string(body, "detail"),
            }));
            Err(WizardError::ModelInvalid)
        }
        None => {
            stash_gate_cause(None);
            Err(WizardError::PhaseFailed)
        }
    }
}

fn non_empty_string(body: &str, key: &str) -> Option<String> {
    json_string(body, key).filter(|value| !value.is_empty())
}

/// Lector mínimo de `["a.py", "b.py"]` en la línea plana del contrato. Rechaza
/// un array vacío de texto, un elemento que no sea string y un corchete sin
/// cerrar; los paths con comillas escapadas se desescapen como `json_string`.
fn json_string_array(body: &str, key: &str) -> Option<Vec<String>> {
    let marker = format!("\"{key}\"");
    let after_key = body.find(&marker).map(|i| &body[i + marker.len()..])?;
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let inner = after_colon.strip_prefix('[')?.split_once(']')?.0;
    if inner.trim().is_empty() {
        return Some(Vec::new());
    }
    inner
        .split(',')
        .map(|item| {
            let quoted = item.trim();
            let raw = quoted.strip_prefix('"')?.strip_suffix('"')?;
            if raw.is_empty() {
                return None;
            }
            Some(raw.replace("\\\"", "\"").replace("\\\\", "\\"))
        })
        .collect()
}

/// Refresh (T12): `{ok:false}` se mapea a `ModelInvalid` (paridad del
/// portero F7); cualquier otra cosa ilegible es `PhaseFailed`.
pub(super) fn parse_refresh(body: &str) -> Result<Refreshed, WizardError> {
    // unreachable: el flow CLI nunca emite {ok:false} (solo embed-check); los
    // tests lo pinnean como contrato defensivo.
    if json_bool(body, "ok") == Some(false) {
        return Err(WizardError::ModelInvalid);
    }
    match (
        json_u64(body, "scanned"),
        json_u64(body, "indexed"),
        json_u64(body, "skipped"),
        json_u64(body, "elapsed_ms"),
    ) {
        (Some(scanned), Some(indexed), Some(skipped), Some(elapsed_ms)) => Ok(Refreshed {
            scanned,
            indexed,
            skipped,
            elapsed_ms,
        }),
        _ => Err(WizardError::PhaseFailed),
    }
}
