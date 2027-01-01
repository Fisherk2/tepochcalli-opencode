//! Stages I2/I3: menu → gate → atomic config (split of `embedder_menu.rs`,
//! S3). The preset mailbox and the V-10 menu are located in
//! `embedder_menu.rs`; The resolved plan, the per-path finishing touches and
//! the gates live here. It is re-exported from `embedder_menu.rs` to preserve
//! its public paths.

use std::path::Path;

use crate::domain::{EmbedderChoice, Provider, WizardError};
use crate::ports::HostFacts;

use super::embedder_config::{
    config_text, external_config, local_config, none_config, with_trust_remote_code, write_config,
    I3_EXTERNAL_HEADER, I3_LOCAL_HEADER, I3_NONE_HEADER,
};
use super::embedder_estimate::{badge_row, download_line, probe_free_id, probe_free_id_named};
use super::embedder_gate::{gate_and_report, take_remote_code_consent, GateRequest};
use super::embedder_options::{ask_confirm, ask_non_empty, ask_secret_non_empty, select_embedder};
use super::embedder_types::{take_preselected, Phase6Deps, Phase6Report, Preselected, PresetModel};

/// Install (I2/I3): menu → gate → atomic config. A rejected id (`E_MODEL_INVALID` from
/// the pre-filter or gate) returns to the menu without typing anything; any other fault
/// propagates typed (§5.4).
pub fn run_phase6(deps: &Phase6Deps<'_>, vault: &Path) -> Result<Phase6Report, WizardError> {
    // S7: explicit device of the cuda:N row of the menu of this call. It
    // travels outside the mailbox (row+facts+preset) because the mailbox is
    // consumed first.
    let mut menu_device: Option<String> = None;
    loop {
        // Re-enter for invalid id prompts again: mailbox is only consumed
        // once (L5-1: one real probe per run).
        let preselected = match take_preselected() {
            Some(preselected) => preselected,
            None => {
                let (choice, facts, device) = select_embedder(deps.ui, deps.host)?;
                menu_device = device;
                Preselected {
                    choice,
                    facts,
                    preset: None,
                }
            }
        };
        match preselected.choice {
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda | EmbedderChoice::LocalRocm => {
                // The V-10 row decides the device: there is no second prompt
                // (H9). `--model` already resolved it (configured or cpu) in
                // the mailbox; the cuda:N row of the menu makes it explicit in
                // `menu_device`.
                let owned;
                let device = match preselected.preset.as_ref() {
                    Some(preset) => preset.device.as_str(),
                    None => {
                        owned = menu_device
                            .clone()
                            .or_else(|| preselected.choice.device(None).map(str::to_string));
                        owned.as_deref().unwrap_or("cpu")
                    }
                };
                match finish_free_id(
                    deps,
                    vault,
                    device,
                    &preselected.facts,
                    preselected.preset.as_ref(),
                ) {
                    // In headless there is no menu to return to: propagate
                    // the typed rejection so that the corrective panel
                    // names the re-entry.
                    Err(WizardError::ModelInvalid) if !deps.non_interactive => {
                        deps.ui.panel(
                            "E_MODEL_INVALID",
                            "The ID was rejected; returning to the menu without writing config. \
                             Re-enter with: `uvx tepochcalli config embedder`.",
                        );
                        continue;
                    }
                    Ok(mut report) => {
                        // ADR-028: the queue vendor travels in the report
                        // (memory only) until I5 sync.
                        report.vendor = super::embedder_options::choice_vendor(preselected.choice);
                        return Ok(report);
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

/// Write the local config with the record of the grant (if there was one).
/// The writer is the same as always (tmp+rename, permissions 600); the
/// `trust_remote_code` key only appears after an explicit "Yes" in
/// interactive.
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
    // The classification goes into the confirmation PRIOR to the download:
    // the gate is the one who downloads the model. "No" does not write config
    // or materialize anything.
    deps.ui
        .panel("Model recommendation", &badge_row(&free.estimate, facts));
    // The weight to download (filtered, of the chosen model and revision) is
    // said BEFORE touching the download network: between the confirmation
    // and the first byte. No metadata ⇒ `unknown (offline)`, never a zero.
    deps.ui.panel("Download", &download_line(&free.estimate));
    // `--model` is already the user's explicit decision: no confirmation.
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
            device: Some(&free.device),
            token: free.token.as_deref(),
            verify: true,
        },
        &deps.cancel,
        deps.non_interactive,
    )?;
    write_local_config(
        vault,
        I3_LOCAL_HEADER,
        &free.id,
        Some(&free.revision),
        &free.device,
    )?;
    let mut report = Phase6Report::pending_local(free.id, Some(free.revision), Some(free.device));
    report.dims = Some(gate.dims);
    report.rss_peak_bytes = Some(gate.rss_peak_bytes);
    Ok(report)
}

fn finish_external(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    preset: Option<&PresetModel>,
) -> Result<Phase6Report, WizardError> {
    // V-12 already responded before V-05: the ID and password live in the
    // mailbox and are not requested again under the bar (owner graph).
    let (model, api_key, api_base, last_probe) = match preset {
        Some(preset) => (
            preset.model.clone(),
            preset.api_key.clone().ok_or(WizardError::UserAborted)?,
            preset.api_base.clone(),
            preset.last_probe,
        ),
        None => {
            let model = ask_non_empty(
                deps.ui,
                "External model (e.g. openai/text-embedding-3-small)",
            )?;
            // shortcut: the path without mailbox (scripted) does not ask for
            // base: it passes `None` and the config remains as before beta.17;
            // The V-12 screen with its three fields is the wizard's path.
            // shortcut: no provider-wide key check exists; a mistyped key
            // surfaces as E_API_AUTH at first embed (spec-embeddings edge table).
            let key =
                ask_secret_non_empty(deps.ui, "API key (only stored in the gitignored config)")?;
            (model, key, None, None)
        }
    };
    write_config(
        vault,
        &external_config(
            I3_EXTERNAL_HEADER,
            &model,
            &api_key,
            api_base.as_deref(),
            last_probe,
        ),
    )?;
    Ok(Phase6Report {
        provider: Provider::Api.as_str().to_string(),
        model: Some(model),
        revision: None,
        device: None,
        vendor: None,
        dims: None,
        rss_peak_bytes: None,
        api_base,
        last_probe,
    })
}

fn finish_later(vault: &Path) -> Result<Phase6Report, WizardError> {
    write_config(vault, &none_config(I3_NONE_HEADER))?;
    Ok(Phase6Report::configure_later())
}

/// Resolved plan for I2/I3: what the mailbox (V-14/V-11/V-12, `--model`)
/// decided, without asking again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPlan {
    /// Download this model to I2 and write it to I3.
    Local {
        model: String,
        revision: Option<String>,
        device: String,
        /// Vendor of the chosen row (ADR-028): in memory only; the TOML
        /// saves `device` and the I5 sync reads it from here via the
        /// report.
        vendor: Option<crate::ports::GpuVendor>,
    },
    /// Without local weights: I3 writes the config with the key, its
    /// `api_base` if the user gave it in V-12 (beta.17) and the evidence of
    /// the successful probe (S8; `None` = without those keys in the TOML).
    External {
        model: String,
        api_key: String,
        api_base: Option<String>,
        last_probe: Option<super::embedder_types::LastProbe>,
    },
    /// Path 5: `none` config, no model and no gate.
    Later,
}

/// Takes the mailbox ONE time and returns it as a plan (`None` = empty
/// mailbox or local choice without model — the caller diagnoses it as
/// use, never as silent degrade).
#[must_use]
pub fn take_install_plan() -> Option<InstallPlan> {
    let preselected = take_preselected()?;
    match (preselected.choice, preselected.preset) {
        (EmbedderChoice::ConfigureLater, _) => Some(InstallPlan::Later),
        (EmbedderChoice::ExternalApi, Some(preset)) => Some(InstallPlan::External {
            model: preset.model,
            api_key: preset.api_key?,
            api_base: preset.api_base,
            last_probe: preset.last_probe,
        }),
        (
            EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda | EmbedderChoice::LocalRocm,
            Some(preset),
        ) => {
            let vendor = super::embedder_options::choice_vendor(preselected.choice);
            Some(InstallPlan::Local {
                model: preset.model,
                revision: preset.revision,
                device: preset.device,
                vendor,
            })
        }
        _ => None,
    }
}

/// I3: write ONLY `tepochcalli.toml` from the already resolved plan — no
/// prompts, no download, no gate. The `trust_remote_code` record arrives in
/// I5 (`apply_trust_consent`), after the gate's consent.
pub fn write_install_config(vault: &Path, plan: &InstallPlan) -> Result<(), WizardError> {
    match plan {
        InstallPlan::Local {
            model,
            revision,
            device,
            vendor: _,
        } => write_config(
            vault,
            &local_config(I3_LOCAL_HEADER, model, revision.as_deref(), device),
        ),
        InstallPlan::External {
            model,
            api_key,
            api_base,
            last_probe,
        } => write_config(
            vault,
            &external_config(
                I3_EXTERNAL_HEADER,
                model,
                api_key,
                api_base.as_deref(),
                *last_probe,
            ),
        ),
        InstallPlan::Later => write_config(vault, &none_config(I3_NONE_HEADER)),
    }
}

/// I5: gate `test-embed` on the already built venv and the snapshot left by
/// I2 — without asking, without writing config. Verify the materialized
/// snapshot and publish the “Embedding OK” panel.
pub fn run_install_gate(
    deps: &Phase6Deps<'_>,
    vault: &Path,
    model: &str,
    revision: Option<&str>,
    device: &str,
    token: Option<&str>,
) -> Result<Phase6Report, WizardError> {
    let gate = gate_and_report(
        deps.ui,
        deps.proc,
        vault,
        GateRequest {
            model_id: model,
            revision,
            device: Some(device),
            token,
            verify: true,
        },
        &deps.cancel,
        deps.non_interactive,
    )?;
    Ok(Phase6Report {
        provider: Provider::Local.as_str().to_string(),
        model: Some(model.to_string()),
        revision: revision.map(str::to_string),
        device: Some(device.to_string()),
        vendor: None,
        dims: Some(gate.dims),
        rss_peak_bytes: Some(gate.rss_peak_bytes),
        api_base: None,
        last_probe: None,
    })
}

/// I5: applies the `trust_remote_code` constancy that the gate allowed
/// for interactive (`true` = added). Without concession it does not
/// touch the config.
pub fn apply_trust_consent(vault: &Path) -> Result<bool, WizardError> {
    if !take_remote_code_consent() {
        return Ok(false);
    }
    let body = config_text(vault).ok_or(WizardError::Internal)?;
    write_config(vault, &with_trust_remote_code(&body))?;
    Ok(true)
}
