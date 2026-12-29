//! Model field block and V-11 local input (extracted from `ui_wizard`
//! in Phase 6.15 S3: `ui_wizard.rs` must not grow past its 1006-line
//! mandatory-refactor band; the final Accept/Cancel select stays in
//! `plan_input`, like V-12 in `embedder_v12`).

use std::path::Path;

use crate::adapters::ui_wizard::hf_id_screen;
use crate::adapters::SysHostProbe;
use crate::application::embedder_menu::{
    preselect_local_model, preselect_local_model_with_revision, probe_download_line,
    remember_download_preview,
};
use crate::application::{list_snapshots, model_dir, snapshot_row, v11_options, HomeView};
use crate::domain::{EmbedderChoice, Provider, WizardError};
use crate::ports::{cuda_unavailable_note, hardware_block, HostFacts, HttpClient, Ui, NO_DEFAULT};

/// Outcome of the V-11 local branch: preselected (the caller still asks
/// Accept/Cancel) or cancelled back to the menu without writing.
pub(crate) enum V11Local {
    Preselected,
    Cancel,
}

/// Active model execution for fields V-07/V-08/V-10: `API` (external
/// provider), `CUDA`/`CPU` (local device) or `not configured`. A
/// persisted `cuda*` with no NVIDIA GPU probed is annotated unavailable
/// (S3c, display only — the config is never rewritten here).
pub(crate) fn active_execution(view: &HomeView, facts: &HostFacts) -> String {
    let vault = Path::new(&view.vault);
    let body = std::fs::read_to_string(crate::application::config_path(vault)).unwrap_or_default();
    let model =
        crate::application::text::config_value(&body, "model").filter(|model| !model.is_empty());
    let Some(model) = model else {
        return "not configured".to_string();
    };
    let _ = model;
    if crate::application::text::provider_of(&body) == Some(Provider::Api) {
        return "API".to_string();
    }
    let device = crate::application::text::config_value(&body, "device");
    match device.as_deref() {
        Some(device) if device.starts_with("cuda") => match cuda_unavailable_note(device, facts) {
            Some(note) => format!("CUDA ({note})"),
            None => "CUDA".to_string(),
        },
        Some("cpu") => "CPU".to_string(),
        Some(device) => device.to_uppercase(),
        None => "not configured".to_string(),
    }
}

/// Active Model Field Block (Guide V-07/V-08/V-10, English): list of
/// installed in MODEL_DIR (V-11 rows, S3b), model/preferred-format
/// "Weights"/ID/execution, measured hardware.
pub(crate) fn model_fields_block(view: &HomeView, facts: &HostFacts) -> String {
    let vault = Path::new(&view.vault);
    let models_base =
        model_dir::resolve(vault).unwrap_or_else(|_| vault.join(".tepochcalli").join("models"));
    let entries = list_snapshots(&models_base);
    let body_text =
        std::fs::read_to_string(crate::application::config_path(vault)).unwrap_or_default();
    let model = crate::application::text::config_value(&body_text, "model")
        .filter(|model| !model.is_empty());
    let revision = crate::application::text::config_value(&body_text, "revision");

    let mut out = String::new();
    if !entries.is_empty() {
        out.push_str("Installed models:\n");
        for entry in &entries {
            out.push_str(&format!(
                "  - {}\n",
                snapshot_row(entry, model.as_deref(), revision.as_deref())
            ));
        }
        out.push('\n');
    }

    let weight = model.as_ref().and_then(|model| {
        let prefix = format!("{}@", crate::application::model_download::model_slug(model));
        entries
            .iter()
            .find(|entry| entry.name.starts_with(&prefix))
            .map(|entry| crate::application::format_weights(entry.bytes))
    });
    out.push_str(&format!(
        "- Model: {}\n",
        model.as_deref().unwrap_or("not configured")
    ));
    out.push_str(&format!(
        "- {}\n",
        weight.unwrap_or_else(|| "Weights unknown".to_string())
    ));
    out.push_str(&format!(
        "- HuggingFace ID: {}\n",
        model.as_deref().unwrap_or("—")
    ));
    out.push_str(&format!("- Execution: {}\n", active_execution(view, facts)));
    out.push_str(&hardware_block(facts));
    out
}

/// Materialized snapshots offered by V-11 (S3b): pinned `MODEL_DIR`
/// entries whose snapshot is complete. Empty = no select, typed prompt
/// only (the pre-S3 behaviour, byte for byte).
fn pickable_snapshots(view: &HomeView) -> Vec<crate::application::SnapshotEntry> {
    let vault = Path::new(&view.vault);
    let models_base =
        model_dir::resolve(vault).unwrap_or_else(|_| vault.join(".tepochcalli").join("models"));
    list_snapshots(&models_base)
        .into_iter()
        .filter(|entry| crate::application::model_download::snapshot_is_materialized(&entry.dir))
        .collect()
}

/// V-11 local branch of `plan_input` (S3b): when installed materialized
/// snapshots exist, offer them first (`NO_DEFAULT`); a pick preselects
/// model+sha verbatim with no typed input, no HTTP probe and no
/// download. "Type a new HuggingFace ID" (or no snapshots) keeps the
/// typed path exactly: sanitizing loop + download-size probe line.
pub(crate) fn plan_v11_local(
    ui: &dyn Ui,
    view: &HomeView,
    choice: EmbedderChoice,
    device_override: &Option<String>,
    scopes: &[&str],
    http: &dyn HttpClient,
) -> Result<V11Local, WizardError> {
    let host = SysHostProbe;
    // Scan BEFORE painting: the screen marker must appear only when the
    // prompt (select/input) is imminent, or a Ctrl+C sent on the marker
    // is eaten by the line discipline while the scan runs and the read
    // then blocks forever (e2e_install_tty_ctrl_c_en_v11_sale_41).
    let device = device_override
        .as_deref()
        .filter(|device| crate::domain::is_valid_device(device))
        .or(choice.device(None))
        .unwrap_or("cpu")
        .to_string();
    let entries = pickable_snapshots(view);
    let mut screen = hf_id_screen(view, scopes);
    ui.screen_panel(&screen.render());
    if !entries.is_empty() {
        let vault = Path::new(&view.vault);
        let body =
            std::fs::read_to_string(crate::application::config_path(vault)).unwrap_or_default();
        let active_model = crate::application::text::config_value(&body, "model");
        let active_revision = crate::application::text::config_value(&body, "revision");
        let options = v11_options(
            &entries,
            active_model.as_deref(),
            active_revision.as_deref(),
        );
        let refs: Vec<&str> = options.iter().map(String::as_str).collect();
        let index = ui.select("Installed model snapshot", &refs, NO_DEFAULT)?;
        match entries.get(index) {
            Some(entry) => {
                preselect_local_model_with_revision(
                    &entry.hf_id(),
                    entry.sha(),
                    &device,
                    choice,
                    &host,
                );
                let line = format!(
                    "Installed snapshot {} @ {}: no download",
                    entry.hf_id(),
                    entry.sha7()
                );
                remember_download_preview(line.clone());
                screen.body.push_str(&format!("\n{line}\n"));
                ui.screen_panel(&screen.render());
                return Ok(V11Local::Preselected);
            }
            None if index == entries.len() => {}
            _ => return Ok(V11Local::Cancel),
        }
    }
    // Sanitization on the screen itself: an implausible id repaints the
    // same screen with the error line and requests the input again (Esc
    // continues canceling via the port).
    let id = loop {
        let raw = ui.input("HuggingFace embedder model ID", None)?;
        let id = raw.trim();
        if crate::application::text::is_plausible_hf_id(id) {
            break id.to_string();
        }
        let mut retry = hf_id_screen(view, scopes);
        retry.body.push_str(
            "\n⚠️ Invalid HuggingFace model ID: use an `org/model` id with \
             letters, numbers, '.', '_' or '-' (no spaces, no leading '-').\n",
        );
        ui.screen_panel(&retry.render());
    };
    // The weight of the download (filtered, of the chosen model) is
    // shown BEFORE confirming V-05, integrated into this same screen.
    let line = probe_download_line(http, &id);
    remember_download_preview(line.clone());
    screen.body.push_str(&format!("\n{line}\n"));
    ui.screen_panel(&screen.render());
    preselect_local_model(&id, &device, choice, &host);
    Ok(V11Local::Preselected)
}
