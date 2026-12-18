//! Screens V-05…V-17 and transition graph of the console wizard.
//!
//! The graph is pure data ([`graph`]): the `cli/home.rs` runs through it and
//! each step paints a screen with the common `adapters/ui_screen` block. The
//! paths are those from the owner's paste and are checked here without
//! Terminal.
//!
//! Threshold 701-1000 justified with warning (CODE_STYLE): a single module
//! has the screens V-05…V-18 except V-12 (extracted to `embedder_v12` in the
//! beta.17 checker, I6: 1213 → 981 lines), the graph and the questions that
//! run through them; splitting it further would duplicate the common block
//! and break the comparison with the owner's snapshot. Going below 700
//! requires extracting the rest of the screens into their own modules
//! (remaining plan, no rush).

use std::path::Path;

use crate::adapters::ui_screen::{hardware_block, Decoration, Screen, KEYS_MENU};
use crate::adapters::{SysHostProbe, UreqHttpClient};
use crate::application::embedder_menu::{
    ask_cuda_device, ask_rocm_device, blocked_vendor_lines, cuda_cc_suffix, is_cuda_n_row,
    is_rocm_n_row, preselect_choice, preselect_local_model, probe_download_line,
    remember_download_preview, rocm_gfx_suffix,
};
use crate::application::{embedder_rows, EmbedderPresence, HomeView};
use crate::domain::{EmbedderChoice, MenuAction, WizardError};

/// V-12 lives in its module (I6): it is re-exported so as not to break
/// existing paths (`adapters::ui_wizard::api_screen` in tests and
/// callers).
pub use crate::adapters::embedder_v12::api_screen;
use crate::ports::{GpuVendor, HostFacts, HostProbe, HttpClient, Ui, NO_DEFAULT};

/// Screens that the network can go through after the menu. `EmbedderInput`
/// resolves to V-11 (HF ID) or V-12 (base+ID+API key) depending on the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VStep {
    Confirm,
    ChangeEmbedderMenu,
    ChangeExecution,
    /// V-10: choose CPU/CUDA/API (install uses V-14 instead).
    ChangeMode,
    DeleteModel,
    EmbedderInput,
    Download,
    InstallMode,
    InstallProgress,
    RemoveProgress,
    UpdateProgress,
    Summary,
}

/// Submenu of V-07.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderSub {
    ChangeModel,
    ChangeExecution,
    DeleteModel,
}

/// Exact graph of the owner (docs/backlog/wizard-cli-flow-consola.md
/// §Graph).
#[must_use]
pub fn graph(action: MenuAction, sub: Option<EmbedderSub>) -> Vec<VStep> {
    use VStep::*;
    match (action, sub) {
        (MenuAction::Install, _) => vec![
            InstallMode,
            EmbedderInput,
            Confirm,
            InstallProgress,
            Summary,
        ],
        (MenuAction::ChangeEmbedder, Some(EmbedderSub::ChangeModel)) => {
            vec![ChangeMode, EmbedderInput, Confirm, Download, Summary]
        }
        (MenuAction::ChangeEmbedder, Some(EmbedderSub::DeleteModel)) => {
            vec![Confirm, DeleteModel, Summary]
        }
        (MenuAction::ChangeEmbedder, Some(EmbedderSub::ChangeExecution)) => {
            vec![ChangeExecution, Summary]
        }
        (MenuAction::Update, _) => vec![Confirm, UpdateProgress, Summary],
        (MenuAction::Desinstall, _) => vec![Confirm, RemoveProgress, Summary],
        // V-07 is painted before knowing the submenu; the rest is the
        // menu.
        (MenuAction::ChangeEmbedder, None) => vec![ChangeEmbedderMenu, Summary],
        (MenuAction::Exit, _) => Vec::new(),
    }
}

/// Absolute vault path for line `📂` (the image, not a guess).
#[must_use]
pub fn absolute_vault(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn base(
    view: &HomeView,
    title: &str,
    notice: Option<String>,
    keys: Option<&'static str>,
    decoration: Decoration,
    body: String,
) -> Screen {
    Screen {
        title: title.to_string(),
        wizard: view.wizard.clone(),
        installed: view.installed.clone(),
        embedder: view.embedder_detail.clone(),
        vault: absolute_vault(Path::new(&view.vault)),
        keys,
        intro: None,
        notice,
        decoration,
        footer: true,
        body,
    }
}

/// Scope lines (` - {scope}`) without heading: the heading goes in
/// the `intro` field of the Screen (`📂 {vault} -> {intro}`).
pub(crate) fn scopes_lines(scopes: &[&str]) -> String {
    let mut out = String::new();
    for scope in scopes {
        out.push_str(&format!("  - {scope}\n"));
    }
    out
}

/// V-05: summary, paths and Yes/No selector visible; common footer and
/// header come from `base`. The question lives only in the `Select`
/// prompt (never duplicated in the body) and the backup prompt closes
/// the body, like the template. `download_line` (polled in V-11) goes
/// as a change list item, on this same screen.
#[must_use]
pub fn v05_screen(action: MenuAction, view: &HomeView, download_line: Option<&str>) -> Screen {
    let (summary, scopes) = action.summary_scopes();
    let mut body = scopes_lines(scopes);
    body.push_str(&format!("\n{summary}\n"));
    if let Some(line) = download_line {
        body.push_str(&format!("\n  - {line}\n"));
    }
    body.push_str("\n⚠️ Back up your vault in case of file corruption.");
    let mut screen = base(
        view,
        "❔ Confirmation ❔",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    );
    screen.intro = Some("Summary of changes:".to_string());
    screen
}

/// Active model execution for fields V-07/V-08/V-10: `API`
/// (external provider), `CUDA`/`CPU` (local device) or `not
/// configured`. Read the current TOML; Without a model he does not
/// invent a way.
fn active_execution(view: &HomeView) -> String {
    let vault = Path::new(&view.vault);
    let body = std::fs::read_to_string(crate::application::config_path(vault)).unwrap_or_default();
    let model =
        crate::application::text::config_value(&body, "model").filter(|model| !model.is_empty());
    let Some(model) = model else {
        return "not configured".to_string();
    };
    let _ = model;
    if crate::application::text::provider_of(&body) == Some(crate::domain::Provider::Api) {
        return "API".to_string();
    }
    match crate::application::text::config_value(&body, "device").as_deref() {
        Some(device) if device.starts_with("cuda") => "CUDA".to_string(),
        Some("cpu") => "CPU".to_string(),
        Some(device) => device.to_uppercase(),
        None => "not configured".to_string(),
    }
}

/// Active Model Field Block (Guide V-07/V-08/V-10, English): list of
/// installed in MODEL_DIR, model/weight/ID/execution, measured hardware.
/// The `Recommended` line is omitted on purpose: there is no estimate
/// pinned for the model ALREADY installed (`badge_for_estimate`
/// classifies polled candidates, not snapshots) and the checker prohibits
/// inventing thresholds — gap declared in the slice report.
fn model_fields_block(view: &HomeView, facts: &HostFacts) -> String {
    let vault = Path::new(&view.vault);
    let models_base = crate::application::model_dir::resolve(vault)
        .unwrap_or_else(|_| vault.join(".tepochcalli").join("models"));
    let entries = crate::application::list_snapshots(&models_base);
    let body_text =
        std::fs::read_to_string(crate::application::config_path(vault)).unwrap_or_default();
    let model = crate::application::text::config_value(&body_text, "model")
        .filter(|model| !model.is_empty());

    let mut out = String::new();
    if !entries.is_empty() {
        out.push_str("Installed models:\n");
        for entry in &entries {
            out.push_str(&format!(
                "  - {} ({})\n",
                entry.name,
                crate::application::format_gb(entry.bytes)
            ));
        }
        out.push('\n');
    }

    let weight = model.as_ref().and_then(|model| {
        let prefix = format!("{}@", crate::application::model_download::model_slug(model));
        entries
            .iter()
            .find(|entry| entry.name.starts_with(&prefix))
            .map(|entry| entry.bytes as f64 / 1_000_000.0)
    });
    out.push_str(&format!(
        "- Model: {}\n",
        model.as_deref().unwrap_or("not configured")
    ));
    out.push_str(&format!(
        "- Weight: {}\n",
        weight.map_or_else(|| "—".to_string(), |mb| format!("{mb:.1} MB"))
    ));
    out.push_str(&format!(
        "- HuggingFace ID: {}\n",
        model.as_deref().unwrap_or("—")
    ));
    out.push_str(&format!("- Execution: {}\n", active_execution(view)));
    out.push_str(&hardware_block(facts));
    out
}

/// V-14 (install) and V-10 (change model): files, hardware (and, only in
/// V-10, the field block of the active model) and question.
#[must_use]
pub fn mode_screen(view: &HomeView, facts: &HostFacts, install: bool) -> Screen {
    let (scopes, heading, title) = if install {
        (
            &crate::UPDATE_SCOPES[..],
            "The target vault will install these files:",
            "🔵 Install 🔵",
        )
    } else {
        (
            MenuAction::ChangeEmbedder.summary_scopes().1,
            "The following files/directories will be touched:",
            "🟣 Change Embedder 🟣",
        )
    };
    let mut body = scopes_lines(scopes);
    if install {
        body.push_str("\n💻 Hardware available:\n");
        body.push_str(&hardware_block(facts));
    } else {
        body.push('\n');
        body.push_str(&model_fields_block(view, facts));
    }
    // ADR-028: the wrong vendor is announced blocked in the body and
    // never enters the Select (previous V-07 / main menu).
    for line in blocked_vendor_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\nHow do you want to run the embedder model?\n");
    let mut screen = base(view, title, None, Some(KEYS_MENU), Decoration::Angles, body);
    screen.intro = Some(heading.to_string());
    screen
}

/// V-11: HuggingFace ID, with the files to touch in front; The recommended
/// model is ONLY prompt text and the prompt links the HF tags.
#[must_use]
pub fn hf_id_screen(view: &HomeView, scopes: &[&str]) -> Screen {
    let mut body = scopes_lines(scopes);
    body.push_str(
        "\nEnter the HuggingFace embedder model ID\n\
         (recommended: ibm-granite/granite-embedding-311m-multilingual-r2):\n\n\
         ▶️ Type the model ID\n\n\
         ⚠️ Only models with embedding tags are accepted; \
         the `test-embed` gate decides.\n\
         https://huggingface.co/models?other=embeddings\n\
         https://huggingface.co/models?other=text-embeddings-inference\n\
         https://huggingface.co/models?other=text-embeddings\n\
         https://huggingface.co/models?other=embedding\n",
    );
    let mut screen = base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    );
    screen.intro =
        Some("The following files/directories will be replaced and updated:".to_string());
    screen
}

/// V-07: embedder status (list + fields) and submenu outputs. Without a
/// local model, execute/delete are announced blocked in the body and are
/// **not** presented to the `Select` (main menu pattern).
#[must_use]
pub fn change_embedder_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let local = view.embedder == EmbedderPresence::LocalModel;
    let mut body = model_fields_block(view, facts);
    body.push_str("\nWhat do you want to configure?\n");
    if !local {
        body.push_str("Change execution mode - CUDA or CPU [Blocked option]\n");
        body.push_str("Delete Local Model [Blocked option]\n");
    }
    body.push_str("\n⚠️ Back up your vault in case of file corruption.");
    let mut screen = base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    );
    screen.intro = Some(
        if local {
            "Your embedder model is configured"
        } else {
            "Your embedder model is not configured"
        }
        .to_string(),
    );
    screen
}

/// V-08: change execution mode, without download or re-index.
#[must_use]
pub fn execution_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let mut body = model_fields_block(view, facts);
    for line in blocked_vendor_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\nHow do you want to run it?\n");
    let mut screen = base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    );
    screen.intro = Some(format!(
        "Your embedder model is configured as {}",
        active_execution(view)
    ));
    screen
}

/// V-06/V-09/V-13/V-15/V-16: operation view. The bar is drawn by the UI
/// after this block; The screen comes in clean with the common block. It
/// delegates to the port builder (`application` operations make up its
/// own, regardless of `adapters/`).
#[must_use]
pub fn progress_screen(view: &HomeView, title: &str, scopes: &[&str]) -> Screen {
    crate::ports::operation_screen(
        &view.wizard,
        view.installed.as_deref(),
        &view.embedder_detail,
        &absolute_vault(Path::new(&view.vault)),
        title,
        "The following files/directories will be touched:",
        scopes,
        &crate::ports::esc_rollback_warning(view.installed.as_deref().unwrap_or(&view.wizard)),
    )
}

/// V-18: rollback with warning, restored files and common block
/// (without keys or foot, like the guide). Delegate to the port
/// builder.
#[must_use]
pub fn rollback_screen(view: &HomeView, restored: &[String]) -> Screen {
    crate::ports::rollback_screen(
        &view.wizard,
        view.installed.as_deref(),
        &view.embedder_detail,
        &absolute_vault(Path::new(&view.vault)),
        restored,
    )
}

/// V-19: dependency management with the common block (F9). The body is the
/// gate's history text (`confirm_dependencies`): just the already
/// formatted old→new delta (beta.22, Fix 1), the exact sync command and
/// the local venv prompt; without readable locks, the generic text.
#[must_use]
pub fn v19_screen(
    view: &HomeView,
    delta: Option<&[String]>,
    extra: &str,
    flip: Option<(&str, &str)>,
) -> Screen {
    let sync = format!("`uv sync --frozen --no-dev --extra {extra}`");
    let change = flip.map_or_else(String::new, |(from, to)| {
        format!(
            "Dependency extra change: `{from} → {to}`: the virtual environment \
             will be reinstalled (large download and a full `uv sync` into \
             `.tepochcalli/venv/`).\n\n"
        )
    });
    let body = match delta {
        Some(delta) => {
            let mut body = format!("Dependencies that will be downloaded: ({})\n", delta.len());
            for line in delta {
                body.push_str(&format!(" - {line}\n"));
            }
            body.push_str(&format!(
                "\nLocked project dependencies will be installed with {sync} \
                 into `.tepochcalli/venv/`.\n\
                 Nothing is installed on your host."
            ));
            body
        }
        None => format!(
            "Locked project dependencies will be installed with {sync} \
             into `.tepochcalli/venv/`.\n\
             Nothing is installed on your host."
        ),
    };
    let body = format!("{change}{body}");
    base(
        view,
        "📦 Dependencies 📦",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
}

/// V-20: opt-in gate of the `embed-check` gate with the common block
/// (F9). `minutes` comes out of the gate's current budget (never a
/// literal).
#[must_use]
pub fn v20_screen(view: &HomeView, model: &str, minutes: u64) -> Screen {
    let body = format!(
        "The model {model} will be checked to see whether it works in the RAG. \
         Do you want to run these tests?:\n\n\
         ⚠️ The tests may take up to {minutes} \
         minutes depending on the installed model."
    );
    base(
        view,
        "🧪 Test Model Embedder 🧪",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
}

/// Human action name for V-17 phrase (never enum Debug:
/// `ChangeEmbedder`/`Desinstall` are not user text).
fn action_display_name(action: MenuAction) -> &'static str {
    match action {
        MenuAction::Install => "Install",
        MenuAction::Update => "Update",
        MenuAction::ChangeEmbedder => "Change Embedder",
        MenuAction::Desinstall => "Remove",
        MenuAction::Exit => "Exit",
    }
}

/// V-17: Final summary with `-> Exit` / `Go to menu` (no key wait).
/// `succeeded` is the ACTUAL result of the operation: the summary never
/// claims a success that did not occur (after a clear the failure panel has
/// already been output and this screen is not painted). The guide note is
/// composed here: warning if this run chose "Configure later" in V-14 and
/// suggestion to recreate the venv if `.tepochcalli/venv` is not detected.
#[must_use]
pub fn summary_screen(
    action: MenuAction,
    view: &HomeView,
    succeeded: bool,
    configure_later: bool,
    venv_present: bool,
    model_dir: &str,
) -> Screen {
    let (_, scopes) = action.summary_scopes();
    let mut body = scopes_lines(scopes);
    if succeeded {
        body.push_str(&format!(
            "\n🎉 You completed the {} successfully 🎉\n\nThank you for using Tepochcalli\n",
            action_display_name(action)
        ));
    } else {
        body.push_str("\n⚠️ The operation did not complete: see the failure panel above.\n");
    }
    if configure_later {
        body.push_str(&format!(
            "\n⚠️ The RAG will not work unless you add a model in {model_dir} and configure it in tepochcalli.toml (see tepochcalli.toml.example).\n"
        ));
    }
    if !venv_present {
        body.push_str(
            "\n⚠️ No .venv found in .tepochcalli/. Recreate it by re-running \
             `uvx tepochcalli update` (repairs the venv) or `uvx tepochcalli install --resume`.\n",
        );
    }
    let mut screen = base(
        view,
        "Summary",
        None,
        Some(KEYS_MENU),
        Decoration::Summary,
        body,
    );
    screen.intro = Some("The following files/directories were modified:".to_string());
    screen
}

/// Paint the screen and ask for a row: single point where V-* goes to
/// `Ui`.
pub fn select_on(
    ui: &dyn Ui,
    screen: &Screen,
    prompt: &str,
    options: &[&str],
) -> Result<usize, WizardError> {
    ui.screen_panel(&screen.render());
    ui.select(prompt, options, NO_DEFAULT)
}

/// V-07: change embedder submenu. Only enabled options are presented to
/// the `Select` (change model and always cancel; execute and delete
/// only with local model) — the blocked ones are visible in the body
/// with `[Blocked option]`, as in the main menu.
pub fn ask_submenu(ui: &dyn Ui, view: &HomeView) -> Result<Option<EmbedderSub>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = change_embedder_screen(view, &facts);
    let local = view.embedder == EmbedderPresence::LocalModel;
    let mut options = vec!["Change Model - Local or API Key"];
    let mut actions = vec![EmbedderSub::ChangeModel];
    if local {
        options.push("Change execution mode - CUDA or CPU");
        actions.push(EmbedderSub::ChangeExecution);
        options.push("Delete Local Model");
        actions.push(EmbedderSub::DeleteModel);
    }
    options.push("Cancel");
    let picked = select_on(ui, &screen, "What do you want to configure?", &options)?;
    Ok(actions.get(picked).copied())
}

/// V-14 (install) or V-10 (change model): paints the screen and returns
/// the chosen row with its explicit device (`Some("cuda:N")` only on the
/// row cuda:N — S7); "Cancel" is `None` and does not write anything.
pub fn ask_mode(
    ui: &dyn Ui,
    view: &HomeView,
    install: bool,
) -> Result<Option<(EmbedderChoice, Option<String>)>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = mode_screen(view, &facts, install);
    let rows = embedder_rows(&facts);
    let mut labels: Vec<&str> = rows.iter().map(|(_, label)| label.as_str()).collect();
    labels.push("Cancel");
    let picked = select_on(
        ui,
        &screen,
        "How do you want to run the embedder model?",
        &labels,
    )?;
    let (choice, is_cuda_n, is_rocm_n) = match rows.get(picked) {
        Some((choice, _)) => (
            *choice,
            is_cuda_n_row(&rows, picked),
            is_rocm_n_row(&rows, picked),
        ),
        None => return Ok(None),
    };
    let device = if is_cuda_n {
        Some(ask_cuda_device(ui)?)
    } else if is_rocm_n {
        Some(ask_rocm_device(ui)?)
    } else {
        None
    };
    Ok(Some((choice, device)))
}

/// V-11 (HF ID) or V-12 (base + ID + key): Everything travels to the
/// in-memory mailbox, so a “No” at V-05 hasn't written a single byte.
/// `false` = "Cancel" ⇒ menu. S7: the explicit device of the cuda:N
/// row wins the row.
pub fn plan_input(
    ui: &dyn Ui,
    view: &HomeView,
    mode: Option<(EmbedderChoice, Option<String>)>,
    scopes: &[&str],
    http: &dyn HttpClient,
) -> Result<bool, WizardError> {
    let host = SysHostProbe;
    match mode {
        Some((
            choice @ (EmbedderChoice::LocalCpu
            | EmbedderChoice::LocalCuda
            | EmbedderChoice::LocalRocm),
            device_override,
        )) => {
            let mut screen = hf_id_screen(view, scopes);
            ui.screen_panel(&screen.render());
            // Sanitization on the screen itself: an implausible id
            // repaints the same screen with the error line and requests
            // the input again (Esc continues canceling via the port).
            // The downstream test-embed tag gate does not change.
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
            let id = id.as_str();
            // The weight of the download (filtered, of the chosen model) is
            // shown BEFORE confirming V-05, integrated into this same screen
            // (repainted with the line added; without a separate panel to
            // erase it). The probe uses the port's short budget and its result
            // is saved for confirmation.
            let line = probe_download_line(http, id);
            remember_download_preview(line.clone());
            screen.body.push_str(&format!("\n{line}\n"));
            ui.screen_panel(&screen.render());
            // S7: valid override (cuda:N) wins; if not, the row decides (H9).
            let device = device_override
                .as_deref()
                .filter(|device| crate::domain::is_valid_device(device))
                .or(choice.device(None))
                .unwrap_or("cpu");
            preselect_local_model(id, device, choice, &host);
        }
        // V-12 lives in `embedder_v12` (I6); here it is only
        // delegated and the final Accept/Cancel below is still from
        // `plan_input`.
        Some((EmbedderChoice::ExternalApi, _)) => {
            crate::adapters::embedder_v12::plan_v12_input(ui, view, scopes, http, &host)?
        }
        Some((EmbedderChoice::ConfigureLater, _)) => {
            preselect_choice(EmbedderChoice::ConfigureLater, &host)
        }
        None => return Err(WizardError::UserAborted),
    }
    // V-11/V-12 offer “Yes” and “Cancel”; Cancel returns to the menu
    // without having written anything (the mailbox is already full, but
    // no one consumes it).
    Ok(ui.select("Accept?", &["Accept", "Cancel"], 0)? == 0)
}

/// V-08 options by vendor detected (ADR-028), pure to pin the matrix
/// without real probe: CPU always; NVIDIA block and/or AMD block
/// depending on the probe; Cancel at closing. The parallel classes
/// dispatch the pick.
fn v08_options(facts: &HostFacts) -> (Vec<String>, Vec<&'static str>) {
    let mut options = vec!["CPU - Use the processor".to_string()];
    let mut kinds: Vec<&'static str> = vec!["cpu"];
    if let Some(gpu) = facts.gpu_for(GpuVendor::Nvidia) {
        let suffix = cuda_cc_suffix(gpu.compute_capability);
        options.push(format!("CUDA [NVIDIA] - Use the GPU{suffix}"));
        kinds.push("cuda");
        options.push("cuda:N [NVIDIA] - Use a specific GPU".to_string());
        kinds.push("cuda:N");
    }
    if let Some(gpu) = facts.gpu_for(GpuVendor::Amd) {
        let suffix = rocm_gfx_suffix(gpu.gfx_arch.as_deref());
        options.push(format!("ROCm [AMD] - Use the GPU{suffix}"));
        kinds.push("cuda"); // HIP: ROCm row persists device "cuda"
        options.push("rocm:N [AMD] - Use a specific GPU".to_string());
        kinds.push("rocm:N");
    }
    options.push("Cancel".to_string());
    kinds.push("cancel");
    (options, kinds)
}

/// V-08: CPU and, per vendor detected, its GPU row + `:N` row (S7/ADR-028),
/// never auto-selected (ADR-015). The wrong vendor is blocked in the body
/// of the screen, never in these options. Both `:N` rows persist `cuda:N`
/// (in ROCm it is the HIP ordinal, not a ROCm device).
pub fn ask_device(ui: &dyn Ui, view: &HomeView) -> Result<Option<String>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = execution_screen(view, &facts);
    let (options, kinds) = v08_options(&facts);
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let picked = select_on(ui, &screen, "How do you want to run it?", &refs)?;
    Ok(match kinds.get(picked).copied() {
        Some("cpu") => Some("cpu".to_string()),
        Some("cuda") => Some("cuda".to_string()),
        Some("cuda:N") => Some(ask_cuda_device(ui)?),
        Some("rocm:N") => Some(ask_rocm_device(ui)?),
        _ => None,
    })
}

/// Direct `install` (without menu) runs V-14 → V-11/V-12 in the prompt
/// scope, before I1 and the slash.
pub fn plan_embedder_interactively(ui: &dyn Ui, path: &Path) -> Result<bool, WizardError> {
    let view = crate::application::home_view(path);
    let mode = ask_mode(ui, &view, true)?;
    plan_input(
        ui,
        &view,
        mode,
        &crate::UPDATE_SCOPES,
        &UreqHttpClient::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_routes_are_the_exact_graph() {
        assert_eq!(
            graph(MenuAction::Install, None),
            vec![
                VStep::InstallMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::InstallProgress,
                VStep::Summary,
            ]
        );
        assert_eq!(
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::ChangeModel)),
            vec![
                VStep::ChangeMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::Download,
                VStep::Summary,
            ]
        );
        assert_eq!(
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::DeleteModel)),
            vec![VStep::Confirm, VStep::DeleteModel, VStep::Summary]
        );
        assert_eq!(
            graph(
                MenuAction::ChangeEmbedder,
                Some(EmbedderSub::ChangeExecution)
            ),
            vec![VStep::ChangeExecution, VStep::Summary]
        );
        assert_eq!(
            graph(MenuAction::Update, None),
            vec![VStep::Confirm, VStep::UpdateProgress, VStep::Summary]
        );
        assert_eq!(
            graph(MenuAction::Desinstall, None),
            vec![VStep::Confirm, VStep::RemoveProgress, VStep::Summary]
        );
        assert!(graph(MenuAction::Exit, None).is_empty());
    }

    #[test]
    fn v14_carries_files_hardware_and_the_question_without_a_bar() {
        let dir = tempfile::tempdir().expect("vault fixture");
        let view = HomeView {
            spec: crate::domain::menu_spec(crate::domain::InstalledState::NotInstalled),
            wizard: "0.1.0-beta.7".to_string(),
            installed: None,
            embedder: crate::application::EmbedderPresence::None,
            embedder_detail: "not configured".to_string(),
            vault: dir.path().to_string_lossy().into_owned(),
        };
        let facts = HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(8.0),
            gpus: Vec::new(),
        };
        let body = mode_screen(&view, &facts, true).render();
        for expected in [
            "📂 ",
            "💻 Hardware available:",
            "- RAM: 16.0 GiB (measured)",
            "- VRAM: no GPU detected",
            "- CPU: ",
            "How do you want to run the embedder model?",
            "⭐ https://github.com/Fisherk2/tepochcalli-opencode",
        ] {
            assert!(body.contains(expected), "falta `{expected}`:\n{body}");
        }
        assert!(!body.contains("%"), "sin barra ni porcentaje: {body}");
        assert!(!body.contains("ETA"), "sin ETA antes de confirmar: {body}");
    }

    /// S7: V-08 ofrece CPU/CUDA/cuda:N (las dos últimas solo con GPU); la
    /// fila 0 es siempre CPU y la última siempre Cancelar, en cualquier host.
    #[test]
    fn v08_cpu_es_la_primera_fila_y_cancelar_es_la_ultima() {
        use crate::domain::{MenuAction, WizardError};
        use crate::ports::{MenuView, Ui};
        use std::cell::RefCell;
        use std::collections::VecDeque;

        struct Scripted {
            selects: RefCell<VecDeque<usize>>,
        }

        impl Ui for Scripted {
            fn select(
                &self,
                _prompt: &str,
                _options: &[&str],
                _default_index: usize,
            ) -> Result<usize, WizardError> {
                self.selects
                    .borrow_mut()
                    .pop_front()
                    .ok_or(WizardError::UserAborted)
            }

            fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
                Err(WizardError::UserAborted)
            }

            fn panel(&self, _title: &str, _body: &str) {}

            fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
                Err(WizardError::UserAborted)
            }
        }

        fn view() -> HomeView {
            let dir = tempfile::tempdir().expect("vault fixture");
            HomeView {
                spec: crate::domain::menu_spec(crate::domain::InstalledState::NotInstalled),
                wizard: "0.1.0-beta.7".to_string(),
                installed: None,
                embedder: crate::application::EmbedderPresence::None,
                embedder_detail: "not configured".to_string(),
                vault: dir.path().to_string_lossy().into_owned(),
            }
        }

        // `view` consume su tempdir al salir: una vista por llamada.
        let ui = Scripted {
            selects: RefCell::new(VecDeque::from([0])),
        };
        assert_eq!(
            ask_device(&ui, &view()),
            Ok(Some("cpu".to_string())),
            "fila 0 = CPU en cualquier host"
        );

        let facts = SysHostProbe.snapshot();
        // CPU + 2 filas por vendor detectado; la última es Cancel.
        let cancel = 1 + 2 * facts.gpus.len();
        let ui = Scripted {
            selects: RefCell::new(VecDeque::from([cancel])),
        };
        assert_eq!(
            ask_device(&ui, &view()),
            Ok(None),
            "la última fila cancela sin escribir"
        );
    }

    /// ADR-028: matriz V-08 por vendor — opciones con badge por bloque
    /// detectado; la línea del vendor equivocado va en el cuerpo de la
    /// pantalla (visible) y JAMÁS entre las opciones del Select.
    #[test]
    fn v08_options_are_vendor_gated_and_blocked_lines_never_offered() {
        use crate::ports::{GpuInfo, GpuVendor};
        let nv = |cc: Option<(u8, u8)>| GpuInfo {
            name: "GeForce RTX 4070".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: cc,
            gfx_arch: None,
        };
        let amd = |gfx: Option<&str>| GpuInfo {
            name: "AMD Radeon RX 7900 XTX".to_string(),
            vendor: GpuVendor::Amd,
            compute_capability: None,
            gfx_arch: gfx.map(str::to_string),
        };
        let facts = |gpus: Vec<GpuInfo>| HostFacts {
            ram_total_gb: Some(16.0),
            ram_available_gb: Some(8.0),
            gpus,
        };

        // Sin GPU: CPU + Cancel, sin bloqueadas.
        let (options, kinds) = v08_options(&facts(vec![]));
        assert_eq!(
            options,
            ["CPU - Use the processor", "Cancel"],
            "sin GPU solo CPU: {options:?}"
        );
        assert_eq!(kinds, ["cpu", "cancel"]);

        // Solo AMD: bloque ROCm con badge; CUDA bloqueada en el cuerpo.
        let only_amd = facts(vec![amd(Some("gfx1100"))]);
        let (options, _) = v08_options(&only_amd);
        assert_eq!(
            options,
            [
                "CPU - Use the processor",
                "ROCm [AMD] - Use the GPU (gfx1100, rocm7.14 wheel)",
                "rocm:N [AMD] - Use a specific GPU",
                "Cancel",
            ]
        );
        assert!(
            options
                .iter()
                .all(|o| !o.starts_with("CUDA") && !o.starts_with("cuda:N")),
            "CUDA jamás es opción en un host AMD: {options:?}"
        );
        let blocked = blocked_vendor_lines(&only_amd);
        assert_eq!(blocked.len(), 1);
        assert!(
            blocked[0].contains("[Blocked option]") && blocked[0].contains("gfx1100"),
            "la línea bloqueada nombra la GPU detectada: {blocked:?}"
        );

        // Solo NVIDIA (cc bajo 7.5): sufijo cu126 y bloqueada ROCm simétrica.
        let only_nv = facts(vec![nv(Some((6, 1)))]);
        let (options, _) = v08_options(&only_nv);
        assert_eq!(
            options[1], "CUDA [NVIDIA] - Use the GPU (cc 6.1, cu126 wheel)",
            "{options:?}"
        );
        assert!(options
            .iter()
            .all(|o| !o.starts_with("ROCm") && !o.starts_with("rocm:N")));
        let blocked = blocked_vendor_lines(&only_nv);
        assert_eq!(blocked.len(), 1);
        assert!(blocked[0].starts_with("ROCm [AMD]"), "{blocked:?}");

        // Ambos: los dos bloques, sin bloqueadas.
        let both = facts(vec![nv(Some((8, 6))), amd(None)]);
        let (options, kinds) = v08_options(&both);
        assert_eq!(
            options,
            [
                "CPU - Use the processor",
                "CUDA [NVIDIA] - Use the GPU (cc 8.6)",
                "cuda:N [NVIDIA] - Use a specific GPU",
                "ROCm [AMD] - Use the GPU (rocm7.14 wheel)",
                "rocm:N [AMD] - Use a specific GPU",
                "Cancel",
            ]
        );
        assert_eq!(kinds, ["cpu", "cuda", "cuda:N", "cuda", "rocm:N", "cancel"]);
        assert!(blocked_vendor_lines(&both).is_empty());
    }

    /// V-17 recibe el resultado: sin éxito no hay frase de logro.
    #[test]
    fn summary_screen_never_claims_a_success_it_was_not_given() {
        let dir = tempfile::tempdir().expect("vault fixture");
        let view = HomeView {
            spec: crate::domain::menu_spec(crate::domain::InstalledState::NotInstalled),
            wizard: "0.1.0-beta.7".to_string(),
            installed: None,
            embedder: crate::application::EmbedderPresence::None,
            embedder_detail: "not configured".to_string(),
            vault: dir.path().to_string_lossy().into_owned(),
        };
        let done = summary_screen(
            MenuAction::Install,
            &view,
            true,
            false,
            true,
            ".tepochcalli/models",
        )
        .render();
        assert!(
            done.contains("completed the Install successfully"),
            "{done}"
        );
        let failed = summary_screen(
            MenuAction::Install,
            &view,
            false,
            false,
            true,
            ".tepochcalli/models",
        )
        .render();
        assert!(!failed.contains("successfully"), "{failed}");
        assert!(failed.contains("did not complete"), "{failed}");
    }
}
