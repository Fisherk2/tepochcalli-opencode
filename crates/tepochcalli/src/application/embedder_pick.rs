//! Elección del embedder para el cambio C1–C3 (menú V-10/V-11 o buzón).
//!
//! Extraído del orquestador `embedder_stages` al aplicar el umbral de líneas:
//! es la decisión del pick (buzón `--model`/V-14 ya respondido o menú con su
//! sonda HF), sin descargas ni escrituras. Recibe los ports por separado
//! para no acoplar el tipo de deps del caller.

use std::path::Path;

use super::embedder_config::config_text;
use super::embedder_estimate::{badge_row, probe_free_id, probe_free_id_named};
use super::embedder_menu::{ask_non_empty, ask_secret_non_empty, Phase6Report, Preselected};
use super::text::config_value;
use crate::domain::{EmbedderChoice, Provider, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui};

/// Buzón ya respondido: externo ya empaquetado, local con id decidido, o fila
/// V-10 sin id (se teclea en V-11, como el install).
pub(crate) fn preset_to_pick(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    vault: &Path,
    preselected: Preselected,
) -> Result<Option<(Phase6Report, Option<String>)>, WizardError> {
    if preselected.choice == EmbedderChoice::ExternalApi {
        if let Some(preset) = preselected.preset.as_ref() {
            let key = preset.api_key.clone().ok_or(WizardError::UserAborted)?;
            return Ok(Some((
                Phase6Report {
                    provider: Provider::Api.as_str().to_string(),
                    model: Some(format!("{}\u{0}{key}", preset.model)),
                    revision: None,
                    device: None,
                    vendor: None,
                    dims: None,
                    rss_peak_bytes: None,
                    api_base: preset.api_base.clone(),
                    last_probe: preset.last_probe,
                },
                None,
            )));
        }
    }
    if let Some(preset) = preselected.preset.as_ref() {
        let facts = preselected.facts;
        // `--model`: el id llega decidido; el device sale del TOML vivo
        // (CUDA se conserva, si no `cpu` — misma regla que el install).
        let device = match live_device(vault).as_deref() {
            Some(device) if device.starts_with("cuda") => device.to_string(),
            _ => "cpu".to_string(),
        };
        return pending_free_id_named(
            ui,
            http,
            &device,
            &preset.model,
            preset.revision.as_deref(),
            &facts,
        )
        .map(Some);
    }
    menu_pick(
        ui,
        http,
        vault,
        preselected.choice,
        &preselected.facts,
        None,
    )
    .map(Some)
}

/// Fila V-10 recién elegida: el id se teclea (local) o se pide la clave (API).
/// S7: `device_override` trae el índice de la fila cuda:N; sin él la fila
/// fija el device y un `cuda:N` vivo se conserva.
pub(crate) fn menu_pick(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    vault: &Path,
    choice: EmbedderChoice,
    facts: &HostFacts,
    device_override: Option<&str>,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    match choice {
        EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda | EmbedderChoice::LocalRocm => {
            // La fila fija el device; un `cuda:N` vivo se conserva (ADR-015 (c)).
            let live = live_device(vault);
            let device = device_override
                .or_else(|| choice.device(live.as_deref()))
                .unwrap_or("cpu")
                .to_string();
            let (mut report, proto) = pending_free_id(ui, http, &device, facts)?;
            // ADR-028: el vendor de la fila elegida viaja en el reporte.
            report.vendor = super::embedder_options::choice_vendor(choice);
            Ok((report, proto))
        }
        EmbedderChoice::ExternalApi => pending_external(ui).map(|report| (report, None)),
        EmbedderChoice::ConfigureLater => Ok((Phase6Report::configure_later(), None)),
    }
}

/// Device vivo del TOML (memoria de re-entrada, ADR-015 (c)).
fn live_device(vault: &Path) -> Option<String> {
    let body = config_text(vault)?;
    config_value(&body, "device")
}

/// Id libre local: se teclea en V-11, se clasifica con la metadata HF y se
/// pinea al SHA-40 (misma puerta que I2; el caller decide el panel de fallo).
fn pending_free_id(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    device: &str,
    facts: &HostFacts,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    let free = probe_free_id(ui, http, device).inspect_err(|err| {
        if *err == WizardError::ModelInvalid {
            ui.panel(
                "E_MODEL_INVALID",
                "The ID was rejected; the change is aborted without writing anything.",
            );
        }
    })?;
    ui.panel("Model recommendation", &badge_row(&free.estimate, facts));
    Ok((
        Phase6Report::pending_local(free.id, Some(free.revision), Some(free.device)),
        free.token,
    ))
}

/// `--model`: mismo pick local con el id ya decidido (validado en el CLI) y
/// `--revision` opcional; la sonda de metadata solo aporta el badge.
fn pending_free_id_named(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    device: &str,
    id: &str,
    revision: Option<&str>,
    facts: &HostFacts,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    let free = probe_free_id_named(ui, http, device, id, revision)?;
    ui.panel("Model recommendation", &badge_row(&free.estimate, facts));
    Ok((
        Phase6Report::pending_local(free.id, Some(free.revision), Some(free.device)),
        free.token,
    ))
}

/// Externo: id + clave (la clave NUNCA se paneliza, solo vive en la config).
fn pending_external(ui: &dyn Ui) -> Result<Phase6Report, WizardError> {
    let model = ask_non_empty(ui, "External model (e.g. openai/text-embedding-3-small)")?;
    // shortcut: la clave se pide SIN eco (input_secret, L2-7).
    let api_key = ask_secret_non_empty(ui, "API key (only stored in the gitignored config)")?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(format!("{model}\u{0}{api_key}")),
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        // shortcut: el pick de menú sin pantalla V-12 no pide base (None);
        // el cambio con buzón (V-12) la trae en `preset_to_pick`.
        api_base: None,
        // shortcut: sin V-12 no hay probe que evidenciar (None, S8).
        last_probe: None,
    })
}

/// Lectura única del par que empaqueta el externo (`model\0api_key`): la
/// clave viaja solo en memoria hasta la config gitignored.
fn unpack_external(packed: &str) -> (&str, Option<&str>) {
    match packed.split_once('\u{0}') {
        Some((model, key)) => (model, Some(key)),
        None => (packed, None),
    }
}

/// Pick ya validado: el modelo vivo (nunca vacío) y, para `litellm`, la clave
/// que viajaba empaquetada como `model\0api_key`.
pub(crate) struct Unpacked<'a> {
    pub(crate) model: &'a str,
    pub(crate) key: &'a str,
    /// Base URL del pick externo (beta.17): viaja del reporte a C3 sin
    /// empaquetar en el `model\0key` (ese par queda byte a byte).
    pub(crate) api_base: Option<&'a str>,
    /// Evidencia del probe con éxito (S8): mismo viaje sin empaquetar.
    pub(crate) last_probe: Option<super::embedder_types::LastProbe>,
}

/// Guarda P0-1: un provider con embedder nunca puede quedar sin modelo vivo.
/// `Ok(None)` es la ruta degradada (`none`, sin modelo legítimo); cualquier
/// otro provider con modelo faltante/vacío (o un `litellm` sin el par `\0`) es
/// `ModelInvalid`.
pub(crate) fn unpack_model(picked: &Phase6Report) -> Result<Option<Unpacked<'_>>, WizardError> {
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
        return Ok(Some(Unpacked {
            model,
            key,
            api_base: picked.api_base.as_deref(),
            last_probe: picked.last_probe,
        }));
    }
    if packed.is_empty() {
        return Err(WizardError::ModelInvalid);
    }
    Ok(Some(Unpacked {
        model: packed,
        key: "",
        api_base: None,
        last_probe: None,
    }))
}

pub(crate) fn confirm_or_abort(ui: &dyn Ui, confirm: bool) -> Result<(), WizardError> {
    if !confirm {
        ui.panel(
            "Missing --confirm",
            "Changing the embedder leaves the index stale until `index_refresh` \
             (the harness rebuilds it with the new model). Re-run with `--confirm` \
             to proceed; without that flag nothing changes.",
        );
        return Err(WizardError::UserAborted);
    }
    Ok(())
}
