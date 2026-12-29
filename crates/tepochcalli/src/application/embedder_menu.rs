//! Stages I2/I3: V-10 menu + test-embed gate + verified snapshot materialization +
//! atomic config (T11, T6/D59).
//!
//! This module is the orchestrator and data model: the V-14/V-11/V-12 preset
//! mailbox and the V-08 device switch live here so that I2/I3 and the C1–C3 switch
//! consume the SAME response without duplicating prompts or state. The resolved
//! plan and the per-path finishing touches live next door, in `embedder_flow.rs`.
//!
//! The `pub use` below preserves the paths that already consumed the
//! change, `installer` and `main`.

use std::cell::RefCell;
use std::path::Path;

use crate::domain::{EmbedderChoice, WizardError};
use crate::ports::{HostProbe, HttpClient, Ui};

use super::embedder_types::store_preselected;
pub use super::embedder_types::{LastProbe, Preselected, PresetModel};
use super::text::config_value;

pub use super::embedder_flow::{
    apply_trust_consent, run_install_gate, run_phase6, take_install_plan, write_install_config,
    InstallPlan,
};
pub use super::embedder_types::{
    has_preselected, take_preselected, Phase6Deps, Phase6Report, Provenance,
};

use super::embedder_config::write_config;
pub use super::embedder_config::{
    compensate_phase6, config_path, litellm_config_present, read_completed_report,
};
pub use super::embedder_options::embedder_rows;
pub(crate) use super::embedder_options::select_embedder;
pub use super::embedder_options::{
    ask_cuda_device, ask_rocm_device, blocked_vendor_lines, choice_vendor, is_cuda_n_row,
    is_rocm_n_row,
};
pub(super) use super::embedder_options::{ask_non_empty, ask_secret_non_empty};
pub(crate) use super::embedder_options::{cuda_cc_suffix, rocm_gfx_suffix};
pub use super::embedder_snapshots::{
    format_weights, snapshot_row, snapshot_rows, v11_options, SnapshotEntry,
};

/// First interaction of install (V-10/V-11): choose embedder and save the choice
/// for I2/I3. It is run inside `run_stages`, before I1, so that the milestone
/// bar owns the screen; Since C2 there is no key watcher or alternative screen.
/// V-05 is something else: the pre-commit of `cli/home.rs`.
pub fn preselect_embedder(ui: &dyn Ui, host: &dyn HostProbe) -> Result<(), WizardError> {
    // S7: the cuda:N queue override is discarded here — this mailbox is the
    // headless/scripted path (the interactive queue is responded to in V-14
    // and travels with its device in the preset).
    let (choice, facts, _) = select_embedder(ui, host)?;
    store_preselected(Preselected {
        choice,
        facts,
        preset: None,
    });
    Ok(())
}

/// V-14/V-10 already answered: save the chosen row WITHOUT asking again.
/// The caller (CLI) is the one who painted the screen and picked up the
/// key.
pub fn preselect_choice(choice: EmbedderChoice, host: &dyn HostProbe) {
    store_preselected(Preselected {
        choice,
        facts: host.snapshot(),
        preset: None,
    });
}

/// V-12 already answered: ID, key, optional base and probe evidence
/// successfully travel in memory (`api_key` is never printed or written
/// before V-05). `run_phase6` and the change consume the mailbox instead
/// of prompting again under the progress bar. `api_base = None` (or empty)
/// = no base: key is not written. `last_probe = None` = skip/fail/no UI:
/// Builder does not write `last_probe_*` keys.
pub fn preselect_external_model(
    model: &str,
    api_base: Option<&str>,
    api_key: &str,
    last_probe: Option<LastProbe>,
    host: &dyn HostProbe,
) {
    store_preselected(Preselected {
        choice: EmbedderChoice::ExternalApi,
        facts: host.snapshot(),
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: None,
            device: "cpu".to_string(),
            api_key: Some(api_key.to_string()),
            api_base: api_base
                .map(str::trim)
                .filter(|base| !base.is_empty())
                .map(str::to_string),
            last_probe,
        }),
    });
}

/// V-11 already answered: Set the local ID with the device in row V-14.
/// ADR-028: The chosen row rules (`LocalRocm` persists `device = "cuda"`
/// just like CUDA; without the row, the device alone does not distinguish
/// the vendor).
pub fn preselect_local_model(
    model: &str,
    device: &str,
    choice: EmbedderChoice,
    host: &dyn HostProbe,
) {
    store_preselected(Preselected {
        choice,
        facts: host.snapshot(),
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: None,
            device: device.to_string(),
            api_key: None,
            api_base: None,
            last_probe: None,
        }),
    });
}

/// V-11 snapshot pick already answered (S3b): the model and its
/// materialized sha travel verbatim — no HEAD re-pin, no download.
pub fn preselect_local_model_with_revision(
    model: &str,
    revision: &str,
    device: &str,
    choice: EmbedderChoice,
    host: &dyn HostProbe,
) {
    store_preselected(Preselected {
        choice,
        facts: host.snapshot(),
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: Some(revision.to_string()),
            device: device.to_string(),
            api_key: None,
            api_base: None,
            last_probe: None,
        }),
    });
}

/// V-08: change ONLY `[embedding].device`; without downloading, without
/// re-index and without touching the model or the key. Atomic rewrite with
/// permissions 600.
pub fn set_embedder_device(vault: &Path, device: &str) -> Result<(), WizardError> {
    if !crate::domain::is_valid_device(device) {
        return Err(WizardError::ModelInvalid);
    }
    // TD-92 (V-08): never persist a `cuda*` device over a CPU torch venv.
    if super::installed_extra::device_extra_incompatible(
        Some(device),
        super::installed_extra::derived_from_venv(vault),
    ) {
        crate::domain::error::stash_phase_detail(
            "device change rejected".to_string(),
            &format!(
                "device `{device}` requires a CUDA/ROCm torch build but the installed \
                 torch is the `cpu` extra; {}",
                super::installed_extra::DEVICE_REMEDY
            ),
        );
        return Err(WizardError::PhaseFailed);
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

/// `--model`: sets the local queue with the device already configured (or
/// `cpu`) and enqueues the explicit ID/revision. S7: `--device` beats live TOML
/// when valid; without it the `cuda:N` is kept alive (same rule as install). He
/// doesn't ask anything; The gate is still the one who materializes and
/// verifies before writing the config.
pub fn preselect_model(
    vault: &Path,
    model: &str,
    revision: Option<&str>,
    device: Option<&str>,
    host: &dyn HostProbe,
) {
    // Read-only: the config may not exist yet (install new ⇒ cpu).
    let body = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let live = config_value(&body, "device");
    let wanted = device.filter(|candidate| crate::domain::is_valid_device(candidate));
    let facts = host.snapshot();
    // ADR-028: no row (path `--model`), vendor exits probe: AMD only ⇒
    // LocalRocm; with NVIDIA present sends CUDA (declared precedence,
    // Update/resume mirror).
    let amd_only = facts.gpu_for(crate::ports::GpuVendor::Amd).is_some()
        && facts.gpu_for(crate::ports::GpuVendor::Nvidia).is_none();
    let (choice, device) = match wanted
        .or(live.as_deref())
        .filter(|device| device.starts_with("cuda"))
    {
        Some(device) => (
            if amd_only {
                EmbedderChoice::LocalRocm
            } else {
                EmbedderChoice::LocalCuda
            },
            device.to_string(),
        ),
        None => (EmbedderChoice::LocalCpu, "cpu".to_string()),
    };
    store_preselected(Preselected {
        choice,
        facts,
        preset: Some(PresetModel {
            model: model.to_string(),
            revision: revision.map(str::to_string),
            device,
            api_key: None,
            api_base: None,
            last_probe: None,
        }),
    });
}

thread_local! {
    /// Discharge line calculated at V-11/V-12 for confirmation V-05 of the
    /// SAME run to be displayed without repeating the network probe.
    static DOWNLOAD_PREVIEW: RefCell<Option<String>> = const {
        RefCell::new(None)
    };
}

/// Save the V-11/V-12 download line for V-05 confirmation.
pub fn remember_download_preview(line: String) {
    DOWNLOAD_PREVIEW.with(|cell| *cell.borrow_mut() = Some(line));
}

/// Discharge line already calculated in this run, if any.
#[must_use]
pub fn download_preview() -> Option<String> {
    DOWNLOAD_PREVIEW.with(|cell| cell.borrow().clone())
}

/// Probes the model typed in V-11 and returns its download line (filtered, of
/// the chosen model and revision) to display BEFORE confirming.
#[must_use]
pub fn probe_download_line(http: &dyn HttpClient, model: &str) -> String {
    super::embedder_estimate::probe_download_line(http, model)
}
