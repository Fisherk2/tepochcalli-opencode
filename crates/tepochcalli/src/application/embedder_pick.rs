//! Choice of embedder for C1–C3 change (menu V-10/V-11 or mailbox).
//!
//! Extracted from the `embedder_stages` orchestrator when applying the line
//! threshold: it is the pick decision (mailbox `--model`/V-14 already
//! answered or menu with its HF probe), without downloads or writes. Receive
//! the ports separately so as not to couple the type of caller deps.

use std::path::Path;

use super::embedder_config::config_text;
use super::embedder_estimate::{badge_row, probe_free_id, probe_free_id_named};
use super::embedder_menu::{ask_non_empty, ask_secret_non_empty, Phase6Report, Preselected};
use super::embedder_snapshots::{list_snapshots, v11_options};
use super::model_dir;
use super::model_download::{snapshot_dir, snapshot_is_materialized};
use super::text::config_value;
use crate::domain::{EmbedderChoice, Provider, WizardError};
use crate::ports::{HostFacts, HttpClient, Ui, NO_DEFAULT};

/// Mailbox already answered: external already packaged, local with id
/// decided, or row V-10 without id (typed in V-11, like install).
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
        // `--model`: id arrives decided; the device exits the live TOML
        // (CUDA is preserved, otherwise `cpu` — same rule as install).
        let device = match live_device(vault).as_deref() {
            Some(device) if device.starts_with("cuda") => device.to_string(),
            _ => "cpu".to_string(),
        };
        // S3b: an explicit pin that is already materialized needs no
        // metadata probe at all (offline-safe; no download, no network).
        if let Some(sha) = preset.revision.as_deref() {
            if let Ok(base) = model_dir::resolve(vault) {
                if snapshot_is_materialized(&snapshot_dir(&base, &preset.model, sha)) {
                    return Ok(Some((
                        Phase6Report::pending_local(
                            preset.model.clone(),
                            Some(sha.to_string()),
                            Some(device),
                        ),
                        None,
                    )));
                }
            }
        }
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

/// Row V-10 just chosen: the id is typed (local) or the key is requested
/// (API). S7: `device_override` brings index of row cuda:N; without it the row
/// sets the device and a live `cuda:N` is preserved.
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
            // The row sets the device; a live `cuda:N` is preserved (ADR-015
            // (c)).
            let live = live_device(vault);
            let device = device_override
                .or_else(|| choice.device(live.as_deref()))
                .unwrap_or("cpu")
                .to_string();
            let (mut report, proto) = pending_free_id(ui, http, vault, &device, facts)?;
            // ADR-028: the vendor of the chosen row travels in the
            // report.
            report.vendor = super::embedder_options::choice_vendor(choice);
            Ok((report, proto))
        }
        EmbedderChoice::ExternalApi => pending_external(ui).map(|report| (report, None)),
        EmbedderChoice::ConfigureLater => Ok((Phase6Report::configure_later(), None)),
    }
}

/// TOML Live Device (re-entry memory, ADR-015(c)).
fn live_device(vault: &Path) -> Option<String> {
    let body = config_text(vault)?;
    config_value(&body, "device")
}

/// V-11 choice (S3b, ADR-020 Amendment 2026-12-29): pick an installed
/// materialized snapshot, type a new HF id, or cancel.
enum V11Pick {
    Snapshot(String, String),
    TypeNew,
    Cancel,
}

/// Lists the installed materialized snapshots as V-11 rows (plus
/// "Type a new HuggingFace ID" and "Cancel", `NO_DEFAULT`). `None` when
/// nothing is installed: the caller goes straight to the typed prompt,
/// exactly as before S3b.
fn ask_installed_snapshot(ui: &dyn Ui, vault: &Path) -> Result<Option<V11Pick>, WizardError> {
    let Ok(models_base) = model_dir::resolve(vault) else {
        return Ok(None);
    };
    let entries: Vec<_> = list_snapshots(&models_base)
        .into_iter()
        .filter(|entry| snapshot_is_materialized(&entry.dir))
        .collect();
    if entries.is_empty() {
        return Ok(None);
    }
    let body = config_text(vault).unwrap_or_default();
    let active_model = config_value(&body, "model");
    let active_revision = config_value(&body, "revision");
    let options = v11_options(
        &entries,
        active_model.as_deref(),
        active_revision.as_deref(),
    );
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let index = ui.select("Installed model snapshot", &refs, NO_DEFAULT)?;
    Ok(Some(match entries.get(index) {
        Some(entry) => V11Pick::Snapshot(entry.hf_id(), entry.sha().to_string()),
        None if index == entries.len() => V11Pick::TypeNew,
        _ => V11Pick::Cancel,
    }))
}

/// Local free Id: an installed-snapshot pick (S3b: sha reused verbatim,
/// zero download/network) or a typed id in V-11, classified with the HF
/// metadata and pinned to SHA-40 (same port as I2; the caller decides
/// the fault panel).
fn pending_free_id(
    ui: &dyn Ui,
    http: &dyn HttpClient,
    vault: &Path,
    device: &str,
    facts: &HostFacts,
) -> Result<(Phase6Report, Option<String>), WizardError> {
    match ask_installed_snapshot(ui, vault)? {
        Some(V11Pick::Snapshot(model, sha)) => {
            return Ok((
                Phase6Report::pending_local(model, Some(sha), Some(device.to_string())),
                None,
            ));
        }
        Some(V11Pick::Cancel) => return Err(WizardError::UserAborted),
        Some(V11Pick::TypeNew) | None => {}
    }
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

/// `--model`: same local pick with the id already decided (validated in the
/// CLI) and optional `--revision`; The metadata probe only provides the
/// badge.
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

/// External: id + key (the key is NEVER panelized, it only lives in the
/// config).
fn pending_external(ui: &dyn Ui) -> Result<Phase6Report, WizardError> {
    let model = ask_non_empty(ui, "External model (e.g. openai/text-embedding-3-small)")?;
    // shortcut: the key is requested WITHOUT echo
    // (input_secret, L2-7).
    let api_key = ask_secret_non_empty(ui, "API key (only stored in the gitignored config)")?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(format!("{model}\u{0}{api_key}")),
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        // shortcut: V-12 screenless menu pick does not ask for base
        // (None); the change with mailbox (V-12) brings it in
        // `preset_to_pick`.
        api_base: None,
        // shortcut: without V-12 there is no probe to show (None,
        // S8).
        last_probe: None,
    })
}

/// Read-only from the pair that packages the external
/// (`model\0api_key`): the key travels only in memory to the gitignored
/// config.
fn unpack_external(packed: &str) -> (&str, Option<&str>) {
    match packed.split_once('\u{0}') {
        Some((model, key)) => (model, Some(key)),
        None => (packed, None),
    }
}

/// Pick already validated: the live model (never empty) and, for `litellm`,
/// the key that was packaged as `model\0api_key`.
pub(crate) struct Unpacked<'a> {
    pub(crate) model: &'a str,
    pub(crate) key: &'a str,
    /// Base URL of the external pick (beta.17): travels from the
    /// report to C3 without packaging in the `model\0key` (that pair
    /// remains byte by byte).
    pub(crate) api_base: Option<&'a str>,
    /// Evidence of successful probe (S8): same unpackaged trip.
    pub(crate) last_probe: Option<super::embedder_types::LastProbe>,
}

/// Save P0-1: a provider with embedder can never be left without a live model.
/// `Ok(None)` is the degraded path (`none`, no legitimate model); any other
/// provider with a missing/empty model (or a `litellm` without the `\0` pair)
/// is `ModelInvalid`.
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
