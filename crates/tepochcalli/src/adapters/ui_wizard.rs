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

use crate::adapters::ui_screen::{hardware_lines, Decoration, Screen, KEYS_MENU, KEYS_OPERATION};
use crate::adapters::SysHostProbe;
use crate::application::embedder_menu::{
    preselect_choice, preselect_external_model, preselect_local_model,
};
use crate::application::{embedder_label, embedder_rows, EmbedderPresence, HomeView};
use crate::domain::{EmbedderChoice, MenuAction, WizardError};
use crate::ports::{HostFacts, HostProbe, Ui, NO_DEFAULT};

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
    keys: &'static str,
    decoration: Decoration,
    body: String,
) -> Screen {
    Screen {
        title: title.to_string(),
        wizard: view.wizard.clone(),
        installed: view.installed.clone(),
        embedder: embedder_label(view.embedder).to_string(),
        vault: absolute_vault(Path::new(&view.vault)),
        keys,
        notice,
        decoration,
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
/// comunes salen de `base`.
#[must_use]
pub fn v05_screen(action: MenuAction, view: &HomeView) -> Screen {
    let (summary, scopes) = action.summary_scopes();
    let mut body = files_block(scopes, "→ Resumen de cambios:");
    body.push_str(&format!(
        "\n{summary}\n\n❔ ¿Deseas {}?\n",
        action.verb_phrase()
    ));
    base(
        view,
        "❔ Confirmación ❔",
        Some("⚠️ Realiza backup de tu vault en caso de corrupción de ficheros".to_string()),
        KEYS_MENU,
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
            "El vault destino instalara los siguientes ficheros:",
            "🔵 Install 🔵",
        )
    } else {
        (
            &[
                ".tepochcalli/tepochcalli.toml",
                ".tepochcalli/models/",
                ".tepochcalli/db/",
            ][..],
            "Los siguientes ficheros/directorios seran tocados:",
            "🟣 Change Embedder 🟣",
        )
    };
    let mut body = files_block(scopes, &format!("📂 -> {heading}"));
    body.push_str("\n💻 Hardware disponible:\n");
    for line in hardware_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\n¿Como deseas correr el modelo embedder?\n");
    base(view, title, None, KEYS_MENU, Decoration::Angles, body)
}

/// V-11: ID de HuggingFace; el modelo recomendado es SOLO texto del prompt.
#[must_use]
pub fn hf_id_screen(view: &HomeView) -> Screen {
    base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        KEYS_MENU,
        Decoration::Angles,
        "Ingrese ID del modelo embedder de HuggingFace\n\
         (recomendado: ibm-granite/granite-embedding-311m-multilingual-r2):\n\n\
         ▶️ Escribe el ID del modelo\n\n\
         ⚠️ Solo se aceptan modelos con etiquetas de embedding; \
         el gate `test-embed` decide.\n"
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
        KEYS_MENU,
        Decoration::Angles,
        "Ingrese ID del modelo de tu OpenAI API (e.g. qwen3-embedding-8b):\n\n\
         ▶️ Escribe el ID del modelo\n\n\
         API Key:\n\n\
         ▶️ Escribe la clave (no se muestra en pantalla)\n\n\
         ⚠️ Solo se aceptan modelos dedicados al embedding. Tu clave queda en \
         `.tepochcalli/tepochcalli.toml` (permisos 600 y gitignored).\n"
            .to_string(),
    )
}

/// V-07: estado del embedder + hardware y las tres salidas del submenú.
#[must_use]
pub fn change_embedder_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let mut body = format!("Tu modelo embedder: {}\n\n", embedder_label(view.embedder));
    for line in hardware_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\n¿Que desea configurar?\n");
    base(
        view,
        "🟣 Change Embedder 🟣",
        Some("⚠️ Realiza backup de tu vault en caso de corrupción de ficheros".to_string()),
        KEYS_MENU,
        Decoration::Angles,
        body,
    )
}

/// V-08: cambiar modo de ejecución, sin descarga ni re-index.
#[must_use]
pub fn execution_screen(view: &HomeView, facts: &HostFacts) -> Screen {
    let mut body = format!(
        "Tu modelo embedder esta configurado como {}\n\n",
        embedder_label(view.embedder)
    );
    for line in hardware_lines(facts) {
        body.push_str(&line);
        body.push('\n');
    }
    body.push_str("\n¿Como deseas correrlo?\n");
    base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        KEYS_MENU,
        Decoration::Angles,
        body,
    )
}

/// V-06/V-09/V-13/V-15/V-16: vista de operación. La barra la dibuja la UI
/// después de este bloque; la pantalla entra limpia con el bloque común.
#[must_use]
pub fn progress_screen(view: &HomeView, title: &str, scopes: &[&str]) -> Screen {
    base(
        view,
        title,
        Some(
            "⚠️ Si cancelas con ESC, el instalador entrará en modo rollback \
             y descartará todos los cambios realizados."
                .to_string(),
        ),
        KEYS_OPERATION,
        Decoration::Angles,
        files_block(scopes, "Los siguientes ficheros/directorios seran tocados:"),
    )
}

/// V-18: rollback con aviso, ficheros restaurados y bloque común.
#[must_use]
pub fn rollback_screen(view: &HomeView, restored: &[String]) -> Screen {
    let mut body = String::from(
        "Los siguientes ficheros/directorios serán restaurados a su version original:\n\n",
    );
    if restored.is_empty() {
        body.push_str("  - (nada que restaurar)\n");
    } else {
        for path in restored {
            body.push_str(&format!("  - {path}\n"));
        }
    }
    body.push_str("\n⚠️ En caso de corrupción, restaura el vault con tu backup.");
    base(
        view,
        "⚠️ Rollback ⚠️",
        Some("⚠️ No cierres la terminal durante la compensación (V-18)".to_string()),
        KEYS_OPERATION,
        Decoration::Angles,
        body,
    )
}

/// V-17: resumen final con `-> Salir` / `Ir al menú` (sin espera de tecla).
#[must_use]
pub fn summary_screen(action: MenuAction, view: &HomeView) -> Screen {
    let (_, scopes) = action.summary_scopes();
    let mut body = files_block(
        scopes,
        "Los siguientes ficheros/directorios fueron modificados:",
    );
    body.push_str(&format!(
        "\n🎉 Realizaste el {:?} exitosamente 🎉\n\nGracias por usar Tepochcalli\n",
        action
    ));
    base(view, "Resumen", None, KEYS_MENU, Decoration::Summary, body)
}

/// Pinta la pantalla y pide una fila: único punto donde V-* pasa a `Ui`.
pub fn select_on(
    ui: &dyn Ui,
    screen: &Screen,
    prompt: &str,
    options: &[&str],
) -> Result<usize, WizardError> {
    ui.panel(&screen.title, &screen.render());
    ui.select(prompt, options, NO_DEFAULT)
}

/// V-07: submenú del change embedder. Sin modelo local las dos opciones que
/// lo exigen se muestran bloqueadas con la razón y devuelven al menú.
pub fn ask_submenu(ui: &dyn Ui, view: &HomeView) -> Result<Option<EmbedderSub>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = change_embedder_screen(view, &facts);
    let local = view.embedder == EmbedderPresence::LocalModel;
    let options = [
        "Cambiar Modelo - Local o API Key",
        if local {
            "Cambiar modo de ejecución - CUDA o CPU"
        } else {
            "Cambiar modo de ejecución - bloqueado: sin modelo local"
        },
        if local {
            "Eliminar Modelo Local"
        } else {
            "Eliminar Modelo Local - bloqueado: sin modelo local"
        },
        "Cancelar",
    ];
    let picked = select_on(ui, &screen, "¿Que desea configurar?", &options)?;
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
/// fila elegida; «Cancelar» es `None` y no escribe nada.
pub fn ask_mode(
    ui: &dyn Ui,
    view: &HomeView,
    install: bool,
) -> Result<Option<EmbedderChoice>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = mode_screen(view, &facts, install);
    let rows = embedder_rows(&facts);
    let mut labels: Vec<&str> = rows.iter().map(|(_, label)| *label).collect();
    labels.push("Cancelar");
    let picked = select_on(
        ui,
        &screen,
        "¿Como deseas correr el modelo embedder?",
        &labels,
    )?;
    Ok(rows.get(picked).map(|(choice, _)| *choice))
}

/// V-11 (ID de HF) o V-12 (ID + clave): todo viaja al buzón en memoria, así
/// que un «No» en V-05 no ha escrito ni un byte. `false` = «Cancelar» ⇒ menú.
pub fn plan_input(
    ui: &dyn Ui,
    view: &HomeView,
    mode: Option<EmbedderChoice>,
) -> Result<bool, WizardError> {
    let host = SysHostProbe;
    match mode {
        Some(EmbedderChoice::LocalCpu | EmbedderChoice::LocalCuda) => {
            let screen = hf_id_screen(view);
            ui.panel(&screen.title, &screen.render());
            let id = ui.input("ID del modelo embedder de HuggingFace", None)?;
            let id = id.trim();
            if id.is_empty() {
                return Err(WizardError::UserAborted);
            }
            let device = mode.and_then(|choice| choice.device(None)).unwrap_or("cpu");
            preselect_local_model(id, device, &host);
        }
        Some(EmbedderChoice::ExternalApi) => {
            let screen = api_screen(view);
            ui.panel(&screen.title, &screen.render());
            let id = ui.input("ID del modelo de tu API", None)?;
            let key = ui.input_secret("API Key")?;
            if id.trim().is_empty() || key.trim().is_empty() {
                return Err(WizardError::UserAborted);
            }
            preselect_external_model(id.trim(), key.trim(), &host);
        }
        Some(EmbedderChoice::ConfigureLater) => {
            preselect_choice(EmbedderChoice::ConfigureLater, &host)
        }
        None => return Err(WizardError::UserAborted),
    }
    // V-11/V-12 ofrecen «Aceptar» y «Cancelar»; Cancelar vuelve al menú sin
    // haber escrito nada (el buzón ya está lleno, pero nadie lo consume).
    Ok(ui.select("¿Aceptar?", &["Aceptar", "Cancelar"], 0)? == 0)
}

/// V-08: CPU o CUDA, nunca autoselección (ADR-015).
pub fn ask_device(ui: &dyn Ui, view: &HomeView) -> Result<Option<&'static str>, WizardError> {
    let facts = SysHostProbe.snapshot();
    let screen = execution_screen(view, &facts);
    let mut options = vec!["CPU - Usar procesador"];
    if facts.gpu.is_some() {
        options.push("CUDA - Usar GPU");
    }
    options.push("Cancelar");
    let picked = select_on(ui, &screen, "¿Como deseas correrlo?", &options)?;
    Ok(match picked {
        0 => Some("cpu"),
        1 if facts.gpu.is_some() => Some("cuda"),
        _ => None,
    })
}

/// El `install` directo (sin menú) ejecuta V-14 → V-11/V-12 en el alcance
/// prompt, antes de F3 y de la barra.
pub fn plan_embedder_interactively(ui: &dyn Ui, path: &Path) -> Result<bool, WizardError> {
    let view = crate::application::home_view(path);
    let mode = ask_mode(ui, &view, true)?;
    plan_input(ui, &view, mode)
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
            "💻 Hardware disponible:",
            "- RAM: 16.0 GiB (medido)",
            "- VRAM: sin GPU detectada",
            "- CPU: ",
            "¿Como deseas correr el modelo embedder?",
            "⭐ https://github.com/Fisherk2/tepochcalli-opencode",
        ] {
            assert!(body.contains(expected), "falta `{expected}`:\n{body}");
        }
        assert!(!body.contains("%"), "sin barra ni porcentaje: {body}");
        assert!(!body.contains("ETA"), "sin ETA antes de confirmar: {body}");
    }
}
