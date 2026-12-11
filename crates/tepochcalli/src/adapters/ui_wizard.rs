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
    ask_cuda_device, is_cuda_n_row, preselect_choice, preselect_external_model,
    preselect_local_model, probe_download_line, remember_download_preview,
};
use crate::application::{embedder_label, embedder_rows, EmbedderPresence, HomeView};
use crate::domain::{EmbedderChoice, MenuAction, WizardError};
use crate::ports::{HostFacts, HostProbe, HttpClient, Ui, NO_DEFAULT};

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

fn files_block(scopes: &[&str], heading: &str) -> String {
    let mut body = format!("{heading}\n\n");
    for scope in scopes {
        body.push_str(&format!("  - {scope}\n"));
    }
    body
}

/// V-05: resumen, rutas y selector Si/No visible; el pie y la cabecera
/// comunes salen de `base`. `download_line` (sondeada en V-11) va integrada
/// en esta misma pantalla, antes de la pregunta — nunca como panel aparte
/// que limpie V-05 (beta.13).
#[must_use]
pub fn v05_screen(action: MenuAction, view: &HomeView, download_line: Option<&str>) -> Screen {
    let (summary, scopes) = action.summary_scopes();
    let mut body = files_block(scopes, "→ Summary of changes:");
    body.push_str(&format!("\n{summary}\n"));
    if let Some(line) = download_line {
        body.push_str(&format!("\n{line}\n"));
    }
    body.push_str(&format!("\n❔ Do you want to {}?\n", action.verb_phrase()));
    base(
        view,
        "❔ Confirmation ❔",
        Some("⚠️ Back up your vault in case of file corruption".to_string()),
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
}

/// V-14 (install) y V-10 (cambiar modelo): ficheros, hardware y pregunta.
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
    let mut body = files_block(scopes, &format!("📂 -> {heading}"));
    body.push_str("\n💻 Hardware available:\n");
    body.push_str(&hardware_block(facts));
    body.push_str("\nHow do you want to run the embedder model?\n");
    base(view, title, None, Some(KEYS_MENU), Decoration::Angles, body)
}

/// V-11: ID de HuggingFace; el modelo recomendado es SOLO texto del prompt.
#[must_use]
pub fn hf_id_screen(view: &HomeView) -> Screen {
    base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        "Enter the HuggingFace embedder model ID\n\
         (recommended: ibm-granite/granite-embedding-311m-multilingual-r2):\n\n\
         ▶️ Type the model ID\n\n\
         ⚠️ Only models with embedding tags are accepted; \
         the `test-embed` gate decides.\n"
            .to_string(),
    )
}

/// V-12: ID + clave secreta, con el destino de la clave visible.
#[must_use]
pub fn api_screen(view: &HomeView) -> Screen {
    base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        "Enter your OpenAI API model ID (e.g. qwen3-embedding-8b):\n\n\
         ▶️ Type the model ID\n\n\
         API Key:\n\n\
         ▶️ Type the key (it is not shown on screen)\n\n\
         ⚠️ Only embedding-dedicated models are accepted. Your key is stored in \
         `.tepochcalli/tepochcalli.toml` (mode 600 and gitignored).\n"
            .to_string(),
    )
}

/// V-07: estado del embedder + hardware y las tres salidas del submenú.
#[must_use]
pub fn change_embedder_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let mut body = format!("Your embedder model: {}\n\n", embedder_label(view.embedder));
    body.push_str(&hardware_block(facts));
    body.push_str("\nWhat do you want to configure?\n");
    base(
        view,
        "🟣 Change Embedder 🟣",
        Some("⚠️ Back up your vault in case of file corruption".to_string()),
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
}

/// V-08: cambiar modo de ejecución, sin descarga ni re-index.
#[must_use]
pub fn execution_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let mut body = format!(
        "Your embedder model is configured as {}\n\n",
        embedder_label(view.embedder)
    );
    body.push_str(&hardware_block(facts));
    body.push_str("\nHow do you want to run it?\n");
    base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    )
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
            let mut body = format!("Dependencias que serán descargadas: ({})\n", packages.len());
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
        "📦 Dependencias 📦",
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
        "El modelo {model} sera revisado para ver si es funcional en el RAG, \
         ¿deseas ejecutar dichas pruebas?:\n\n\
         ⚠️ La duracion de las pruebas pueden alcanzar una duracion de hasta {minutes} \
         minutos dependiendo del modelo instalado."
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

/// V-17: resumen final con `-> Salir` / `Ir al menú` (sin espera de tecla).
/// `succeeded` es el resultado REAL de la operación: el resumen nunca afirma
/// un éxito que no ocurrió (tras una compensación el panel de fallo ya se
/// emitió y esta pantalla no se pinta).
#[must_use]
pub fn summary_screen(action: MenuAction, view: &HomeView, succeeded: bool) -> Screen {
    let (_, scopes) = action.summary_scopes();
    let mut body = files_block(scopes, "The following files/directories were modified:");
    if succeeded {
        body.push_str(&format!(
            "\n🎉 You completed the {:?} successfully 🎉\n\nThank you for using Tepochcalli\n",
            action
        ));
    } else {
        body.push_str("\n⚠️ The operation did not complete: see the failure panel above.\n");
    }
    base(
        view,
        "Summary",
        None,
        Some(KEYS_MENU),
        Decoration::Summary,
        body,
    )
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

/// V-07: submenú del change embedder. Sin modelo local las dos opciones que
/// lo exigen se muestran bloqueadas con la razón y devuelven al menú.
pub fn ask_submenu(ui: &dyn Ui, view: &HomeView) -> Result<Option<EmbedderSub>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = change_embedder_screen(view, &facts);
    let local = view.embedder == EmbedderPresence::LocalModel;
    let options = [
        "Change Model - Local or API Key",
        if local {
            "Change execution mode - CUDA or CPU"
        } else {
            "Change execution mode - blocked: no local model"
        },
        if local {
            "Delete Local Model"
        } else {
            "Delete Local Model - blocked: no local model"
        },
        "Cancel",
    ];
    let picked = select_on(ui, &screen, "What do you want to configure?", &options)?;
    if !local && (picked == 1 || picked == 2) {
        return Ok(None);
    }
    Ok(match picked {
        0 => Some(EmbedderSub::ChangeModel),
        1 => Some(EmbedderSub::ChangeExecution),
        2 => Some(EmbedderSub::DeleteModel),
        _ => None,
    })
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
    let mut labels: Vec<&str> = rows.iter().map(|(_, label)| *label).collect();
    labels.push("Cancel");
    let picked = select_on(
        ui,
        &screen,
        "How do you want to run the embedder model?",
        &labels,
    )?;
    let (choice, is_cuda_n) = match rows.get(picked) {
        Some((choice, _)) => (*choice, is_cuda_n_row(&rows, picked)),
        None => return Ok(None),
    };
    let device = if is_cuda_n {
        Some(ask_cuda_device(ui)?)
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
    http: &dyn HttpClient,
) -> Result<bool, WizardError> {
    let host = SysHostProbe;
    match mode {
        Some((
            choice @ (EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda),
            device_override,
        )) => {
            let mut screen = hf_id_screen(view);
            ui.screen_panel(&screen.render());
            let id = ui.input("HuggingFace embedder model ID", None)?;
            let id = id.trim();
            if id.is_empty() {
                return Err(WizardError::UserAborted);
            }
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
            preselect_local_model(id, device, &host);
        }
        Some((EmbedderChoice::ExternalApi, _)) => {
            let mut screen = api_screen(view);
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

/// V-08: CPU, CUDA o `cuda:N` (S7), nunca autoselección (ADR-015).
pub fn ask_device(ui: &dyn Ui, view: &HomeView) -> Result<Option<String>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = execution_screen(view, &facts);
    let mut options = vec!["CPU - Use the processor"];
    if facts.gpu.is_some() {
        options.push("CUDA - Use the GPU");
        options.push("cuda:N - Use a specific GPU");
    }
    options.push("Cancel");
    let picked = select_on(ui, &screen, "How do you want to run it?", &options)?;
    // Sin GPU solo hay CPU y Cancelar: el índice 1 ya es la salida.
    Ok(match picked {
        0 => Some("cpu".to_string()),
        1 if facts.gpu.is_some() => Some("cuda".to_string()),
        2 if facts.gpu.is_some() => Some(ask_cuda_device(ui)?),
        _ => None,
    })
}

/// El `install` directo (sin menú) ejecuta V-14 → V-11/V-12 en el alcance
/// prompt, antes de I1 y de la barra.
pub fn plan_embedder_interactively(ui: &dyn Ui, path: &Path) -> Result<bool, WizardError> {
    let view = crate::application::home_view(path);
    let mode = ask_mode(ui, &view, true)?;
    plan_input(ui, &view, mode, &UreqHttpClient::new())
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
            gpu: None,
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
        let cancel = 1 + if facts.gpu.is_some() { 2 } else { 0 };
        let ui = Scripted {
            selects: RefCell::new(VecDeque::from([cancel])),
        };
        assert_eq!(
            ask_device(&ui, &view()),
            Ok(None),
            "la última fila cancela sin escribir"
        );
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
        let done = summary_screen(MenuAction::Install, &view, true).render();
        assert!(
            done.contains("completed the Install successfully"),
            "{done}"
        );
        let failed = summary_screen(MenuAction::Install, &view, false).render();
        assert!(!failed.contains("successfully"), "{failed}");
        assert!(failed.contains("did not complete"), "{failed}");
    }
}
