//! Pantallas V-05…V-17 y grafo de transiciones del wizard de consola.
//!
//! El grafo es dato puro ([`graph`]): el `cli/home.rs` lo recorre y cada paso
//! pinta una pantalla con el bloque común de `adapters/ui_screen`. Las rutas
//! son las del pegado del dueño y se comprueban aquí sin Terminal.
//!
//! Umbral 501-700 justificado (CODE_STYLE): un solo módulo tiene las 12
//! pantallas V-05…V-18, el grafo y las preguntas que las recorren; partirlo
//! por pantallas duplicaría el bloque común y rompería la comparación con la
//! instantánea del dueño.

use std::path::Path;

use crate::adapters::ui_screen::{hardware_block, Decoration, Screen, KEYS_MENU};
use crate::adapters::SysHostProbe;
use crate::adapters::UreqHttpClient;
use crate::application::embedder_menu::{
    ask_cuda_device, ask_rocm_device, blocked_vendor_lines, cuda_cc_suffix, is_cuda_n_row,
    is_rocm_n_row, preselect_choice, preselect_external_model, preselect_local_model,
    probe_download_line, remember_download_preview, rocm_gfx_suffix,
};
use crate::application::{embedder_rows, EmbedderPresence, HomeView};
use crate::domain::{EmbedderChoice, MenuAction, WizardError};
use crate::ports::{GpuVendor, HostFacts, HostProbe, HttpClient, Ui, NO_DEFAULT};

/// Pantallas que el grafo puede recorrer después del menú. `EmbedderInput`
/// se resuelve en V-11 (ID de HF) o V-12 (ID + clave de API) según la fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VStep {
    Confirm,
    ChangeEmbedderMenu,
    ChangeExecution,
    /// V-10: elegir CPU/CUDA/API (el install usa V-14 en su lugar).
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

/// Submenú de V-07.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderSub {
    ChangeModel,
    ChangeExecution,
    DeleteModel,
}

/// Grafo exacto del dueño (docs/backlog/wizard-cli-flujo-consola.md §Grafo).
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
        // V-07 se pinta antes de conocer el submenú; el resto es el menú.
        (MenuAction::ChangeEmbedder, None) => vec![ChangeEmbedderMenu, Summary],
        (MenuAction::Exit, _) => Vec::new(),
    }
}

/// Ruta absoluta del vault para la línea `📂` (la imagen, no un guess).
#[must_use]
pub fn absolute_vault(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn base(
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

/// Líneas de scopes (`  - {scope}`) sin heading: el heading va en el
/// campo `intro` de la Screen (`📂 {vault} -> {intro}`).
fn scopes_lines(scopes: &[&str]) -> String {
    let mut out = String::new();
    for scope in scopes {
        out.push_str(&format!("  - {scope}\n"));
    }
    out
}

/// V-05: resumen, rutas y selector Si/No visible; el pie y la cabecera
/// comunes salen de `base`. La pregunta vive solo en el prompt del
/// `Select` (nunca duplicada en el cuerpo) y el aviso de backup cierra
/// el cuerpo, como la plantilla. `download_line` (sondeada en V-11) va
/// como ítem de la lista de cambios, en esta misma pantalla.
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

/// Ejecución del modelo activo para los campos V-07/V-08/V-10:
/// `API` (provider externo), `CUDA`/`CPU` (device local) o
/// `not configured`. Lee el TOML real; sin modelo no inventa modo.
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

/// Bloque de campos del modelo activo (guía V-07/V-08/V-10, en inglés):
/// lista de instalados en MODEL_DIR, modelo/peso/ID/ejecución, hardware
/// medido. La línea `Recommended` se omite a propósito: no hay estimación
/// pineada para el modelo YA instalado (`badge_for_estimate` clasifica
/// candidatas sondeadas, no snapshots) y el corrector prohibe inventar
/// umbrales — hueco declarado en el informe del slice.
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

/// V-14 (install) y V-10 (cambiar modelo): ficheros, hardware (y, solo en
/// V-10, el bloque de campos del modelo activo) y pregunta.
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
    // ADR-028: el vendor equivocado se anuncia bloqueado en el cuerpo y
    // nunca entra al Select (precedente V-07 / menú principal).
    for line in blocked_vendor_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\nHow do you want to run the embedder model?\n");
    let mut screen = base(view, title, None, Some(KEYS_MENU), Decoration::Angles, body);
    screen.intro = Some(heading.to_string());
    screen
}

/// V-11: ID de HuggingFace, con los ficheros a tocar al frente; el modelo
/// recomendado es SOLO texto del prompt y el aviso enlaza las etiquetas HF.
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

/// V-12: ID + clave secreta, con los ficheros a tocar al frente y el
/// destino de la clave visible.
#[must_use]
pub fn api_screen(view: &HomeView, scopes: &[&str]) -> Screen {
    let mut body = scopes_lines(scopes);
    body.push_str(
        "\nEnter your OpenAI API model ID (e.g. qwen3-embedding-8b):\n\n\
         ▶️ Type the model ID\n\n\
         API Key:\n\n\
         ▶️ Type the key (it is not shown on screen)\n\n\
         ⚠️ Only embedding-dedicated models are accepted. Your key is stored in \
         `.tepochcalli/tepochcalli.toml` (mode 600 and gitignored).\n",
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

/// V-07: estado del embedder (lista + campos) y las salidas del submenú.
/// Sin modelo local, ejecución/eliminar se anuncian bloqueadas en el
/// cuerpo y **no** se presentan al `Select` (patrón del menú principal).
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

/// V-08: cambiar modo de ejecución, sin descarga ni re-index.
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

/// V-06/V-09/V-13/V-15/V-16: vista de operación. La barra la dibuja la UI
/// después de este bloque; la pantalla entra limpia con el bloque común.
/// Delega en el builder del puerto (las operaciones de `application`
/// componen la suya igual, sin importar `adapters/`).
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

/// V-18: rollback con aviso, ficheros restaurados y bloque común (sin
/// teclas ni pie, como la guía). Delega en el builder del puerto.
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

/// V-19: gestión de dependencias con el bloque común (F9). El cuerpo es el
/// texto histórico de la puerta (`confirm_dependencies`): lista completa del
/// lock si la hay, el comando de sync exacto y el aviso de venv local.
#[must_use]
pub fn v19_screen(view: &HomeView, packages: Option<&[(String, String)]>, extra: &str) -> Screen {
    let sync = format!("`uv sync --frozen --no-dev --extra {extra}`");
    let body = match packages {
        Some(packages) => {
            let mut body = format!(
                "Dependencies that will be downloaded: ({})\n",
                packages.len()
            );
            for (name, version) in packages {
                body.push_str(&format!(" - {name} {version}\n"));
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
    base(
        view,
        "📦 Dependencies 📦",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
}

/// V-20: puerta opt-in del gate `embed-check` con el bloque común (F9).
/// `minutes` sale del presupuesto real del gate (nunca un literal).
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

/// Nombre humano de la acción para la frase de V-17 (nunca el Debug del
/// enum: `ChangeEmbedder`/`Desinstall` no son texto de usuario).
fn action_display_name(action: MenuAction) -> &'static str {
    match action {
        MenuAction::Install => "Install",
        MenuAction::Update => "Update",
        MenuAction::ChangeEmbedder => "Change Embedder",
        MenuAction::Desinstall => "Remove",
        MenuAction::Exit => "Exit",
    }
}

/// V-17: resumen final con `-> Salir` / `Ir al menú` (sin espera de tecla).
/// `succeeded` es el resultado REAL de la operación: el resumen nunca afirma
/// un éxito que no ocurrió (tras una compensación el panel de fallo ya se
/// emitió y esta pantalla no se pinta). La nota de la guía se compone aquí:
/// aviso si esta corrida eligió «Configure later» en V-14 y sugerencia de
/// recreación del venv si no se detecta `.tepochcalli/venv`.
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
             `tepochcalli update` (repairs the venv) or `tepochcalli install --resume`.\n",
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

/// Pinta la pantalla y pide una fila: único punto donde V-* pasa a `Ui`.
pub fn select_on(
    ui: &dyn Ui,
    screen: &Screen,
    prompt: &str,
    options: &[&str],
) -> Result<usize, WizardError> {
    ui.screen_panel(&screen.render());
    ui.select(prompt, options, NO_DEFAULT)
}

/// V-07: submenú del change embedder. Solo se presentan al `Select` las
/// opciones habilitadas (cambiar modelo y cancelar siempre; ejecución y
/// eliminar solo con modelo local) — las bloqueadas quedan visibles en
/// el cuerpo con `[Blocked option]`, como en el menú principal.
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

/// V-14 (install) o V-10 (cambiar modelo): pinta la pantalla y devuelve la
/// fila elegida con su device explícito (`Some("cuda:N")` solo en la fila
/// cuda:N — S7); «Cancelar» es `None` y no escribe nada.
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

/// V-11 (ID de HF) o V-12 (ID + clave): todo viaja al buzón en memoria, así
/// que un «No» en V-05 no ha escrito ni un byte. `false` = «Cancelar» ⇒ menú.
/// S7: el device explícito de la fila cuda:N gana a la fila.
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
            // Sanitización en la propia pantalla: un id no plausible
            // repinta la misma pantalla con la línea de error y vuelve a
            // pedir el input (Esc sigue cancelando vía el puerto). El
            // gate de etiquetas test-embed aguas abajo no cambia.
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
            // El peso de la descarga (filtrado, del modelo elegido) se muestra
            // ANTES de confirmar V-05, integrado en esta misma pantalla
            // (repintada con la línea añadida; sin panel aparte que la
            // borre). La sonda usa el presupuesto corto del puerto y su
            // resultado se guarda para la confirmación.
            let line = probe_download_line(http, id);
            remember_download_preview(line.clone());
            screen.body.push_str(&format!("\n{line}\n"));
            ui.screen_panel(&screen.render());
            // S7: el override válido (cuda:N) gana; si no, la fila decide (H9).
            let device = device_override
                .as_deref()
                .filter(|device| crate::domain::is_valid_device(device))
                .or(choice.device(None))
                .unwrap_or("cpu");
            preselect_local_model(id, device, choice, &host);
        }
        Some((EmbedderChoice::ExternalApi, _)) => {
            let mut screen = api_screen(view, scopes);
            ui.screen_panel(&screen.render());
            let id = ui.input("Embedding model ID of your API", None)?;
            let key = ui.input_secret("API Key")?;
            if id.trim().is_empty() || key.trim().is_empty() {
                return Err(WizardError::UserAborted);
            }
            // Un proveedor API no descarga pesos locales: la línea va
            // integrada en esta misma pantalla repintada (sin panel aparte).
            screen.body.push_str("\nDownload: none (API model)\n");
            ui.screen_panel(&screen.render());
            preselect_external_model(id.trim(), key.trim(), &host);
        }
        Some((EmbedderChoice::ConfigureLater, _)) => {
            preselect_choice(EmbedderChoice::ConfigureLater, &host)
        }
        None => return Err(WizardError::UserAborted),
    }
    // V-11/V-12 ofrecen «Yes» y «Cancel»; Cancel vuelve al menú sin haber
    // escrito nada (el buzón ya está lleno, pero nadie lo consume).
    Ok(ui.select("Accept?", &["Accept", "Cancel"], 0)? == 0)
}

/// Opciones de V-08 por vendor detectado (ADR-028), puras para pinar la
/// matriz sin sonda real: CPU siempre; bloque NVIDIA y/o bloque AMD según
/// la sonda; Cancel al cierre. Los kinds paralelos despachan el pick.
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
        kinds.push("cuda"); // HIP: la fila ROCm persiste device "cuda"
        options.push("rocm:N [AMD] - Use a specific GPU".to_string());
        kinds.push("rocm:N");
    }
    options.push("Cancel".to_string());
    kinds.push("cancel");
    (options, kinds)
}

/// V-08: CPU y, por vendor detectado, su fila GPU + fila `:N` (S7/ADR-028),
/// nunca autoselección (ADR-015). El vendor equivocado queda bloqueado en
/// el cuerpo de la pantalla, jamás en estas opciones. Ambas filas `:N`
/// persisten `cuda:N` (en ROCm es el ordinal HIP, no un device ROCm).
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

/// El `install` directo (sin menú) ejecuta V-14 → V-11/V-12 en el alcance
/// prompt, antes de I1 y de la barra.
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
