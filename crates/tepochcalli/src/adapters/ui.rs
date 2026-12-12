//! `Ui` adapters (T6/T8): [`TtyUi`] renders the H5 menu with `dialoguer` in
//! natural scroll; [`HeadlessUi`] answers from a script for
//! `--non-interactive` (CI/pipes).
//!
//! Both keep messages on stderr; the panel uses color only on a terminal.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};

use dialoguer::console::{Key, Term};

use crate::adapters::ui_screen::{self, menu_screen};
use crate::domain::{choose, CancelToken, MenuAction, WizardError};
use crate::ports::{MenuView, Progress, ProgressSpec, Ui, NO_DEFAULT};

/// Marca que el último `Input`/`input_secret` se cerró con Esc (volver al
/// menú) y no con Ctrl+C (cancelación/41). `cli/home.rs` la consulta para
/// distinguir «volver» de «salir».
static BACK_REQUESTED: AtomicBool = AtomicBool::new(false);

/// `true` si el usuario pulsó Esc en un campo de texto; limpia la marca.
#[must_use]
pub fn take_back_requested() -> bool {
    BACK_REQUESTED.swap(false, Ordering::SeqCst)
}

/// Interactive dialogue: `dialoguer` line-based menu, no alternate screen.
///
/// Every prompt failure (no TTY, EOF, Esc, Ctrl-C) is
/// [`WizardError::UserAborted`]: without a terminal the caller must use
/// [`HeadlessUi`] instead.
#[derive(Debug, Default, Clone, Copy)]
pub struct TtyUi;

/// Filas de V-05: «Yes» es la inicial, «No» devuelve al menú sin escribir.
const CONFIRM_ROWS: [&str; 2] = ["Yes", "No"];

/// Corre un prompt interactivo con la barra SUSPENDIDA si hay salida viva:
/// `dialoguer` dibuja sobre el mismo stderr que indicatif, así que sin
/// suspender ambos se pisan. Sin barra (menús, pipes), corre directo.
fn with_suspended<T>(work: impl FnOnce() -> T) -> T {
    let live = crate::ports::current_live_output();
    if let Some(live) = &live {
        live.set_suspended(true);
    }
    let out = work();
    if let Some(live) = &live {
        live.set_suspended(false);
    }
    out
}

impl Ui for TtyUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        if options.is_empty() || (default_index != NO_DEFAULT && default_index >= options.len()) {
            return Err(WizardError::UserAborted);
        }
        // `NO_DEFAULT` sigue significando «ningún modelo preseleccionado»
        // (ADR-020), pero en pantalla la primera fila debe aparecer marcada
        // desde el primer render: dialoguer 0.12 solo la marca con `default`.
        let initial = if default_index == NO_DEFAULT {
            0
        } else {
            default_index
        };
        with_suspended(|| {
            dialoguer::Select::new()
                .with_prompt(prompt)
                .items(options)
                .default(initial)
                .interact()
                .map_err(|_| WizardError::UserAborted)
        })
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        with_suspended(|| read_line(prompt, default, false))
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        // Sin eco: la clave no se repite en el terminal (L2-7).
        with_suspended(|| read_line(prompt, None, true))
    }

    fn panel(&self, title: &str, body: &str) {
        // Con barra viva el panel NO limpia la pantalla: se suspende la
        // barra, se pinta el bloque y ella se redibuja debajo intacta.
        match crate::ports::current_live_output() {
            Some(live) => live.suspended_print(&panel_text(title, body)),
            None => render_panel(title, body),
        }
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.line_menu(view)
    }

    fn run_stages(
        &self,
        spec: &ProgressSpec,
        cancel: &CancelToken,
        work: &mut dyn FnMut(&Progress),
    ) {
        crate::adapters::ui_progress::run_stages(spec, cancel, work);
    }
}

impl TtyUi {
    /// V-05: selector visible `Si`/`No` (nada de `[Y/n]` oculto). Fila 0 es
    /// «Si»; Esc/q/Err ⇒ aborto tipado (exit 41, sin rollback y sin escrituras).
    pub fn confirm_action(&self, prompt: &str) -> Result<bool, WizardError> {
        match with_suspended(|| {
            dialoguer::Select::new()
                .with_prompt(prompt)
                .items(CONFIRM_ROWS)
                .default(0)
                .interact_opt()
        }) {
            Ok(Some(0)) => Ok(true),
            Ok(Some(_)) => Ok(false),
            Ok(None) | Err(_) => Err(WizardError::UserAborted),
        }
    }

    /// Fallback sin full-screen: cabecera con las versiones y el embedder,
    /// razones de los deshabilitados, luego un `Select` que ofrece solo los
    /// habilitados.
    fn line_menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        let Some(plan) = line_menu_plan(view) else {
            return Err(WizardError::UserAborted);
        };
        // El menú es una Screen más: sin envoltura `== Tepochcalli ==`.
        render_panel("", &menu_screen(view, plan.body).render());

        let items: Vec<&str> = plan.labels.iter().map(String::as_str).collect();
        // `interact_opt` (dialoguer 0.12.0) devuelve `None` con Esc/q; antes
        // el menú full-screen lo mapeaba a `MenuAction::Exit`.
        let picked = with_suspended(|| {
            dialoguer::Select::new()
                .with_prompt("What do you want to do?")
                .items(&items)
                .default(plan.default)
                .interact_opt()
                .map_err(|_| WizardError::UserAborted)
        })?;
        let Some(picked) = picked else {
            return Ok(MenuAction::Exit);
        };
        choose(view.spec, plan.enabled[picked])
    }
}

/// What the line-based menu shows: the rows the `Select` offers (only
/// enabled buttons, in spec order) plus the panel text printed before asking
/// — the header, every disabled reason and the state notice. `None` when
/// nothing is enabled: there is nothing to offer, so nothing is drawn.
pub struct LineMenuPlan {
    /// Indices into `spec.buttons`, in spec order.
    pub enabled: Vec<usize>,
    /// `icon label` per enabled button, in the same order.
    pub labels: Vec<String>,
    /// Fila inicial dentro de `labels` (cursor según estado, corrector
    /// 2026-12-10: Install sin instalar; Remove instalado; Exit futuro).
    pub default: usize,
    /// Header + disabled reasons + notice, as the panel prints it.
    pub body: String,
}

/// Construye las razones del panel y las filas del `Select` sin tocar el
/// terminal: el primer habilitado es la fila inicial (`default(0)`), sin
/// cursor guardado. La cabecera, el aviso y el pie los añade `menu_screen`.
#[must_use]
pub fn line_menu_plan(view: &MenuView<'_>) -> Option<LineMenuPlan> {
    let spec = view.spec;
    let enabled: Vec<usize> = spec
        .buttons
        .iter()
        .enumerate()
        .filter(|(_, button)| button.enabled)
        .map(|(index, _)| index)
        .collect();
    if enabled.is_empty() {
        return None;
    }

    let mut body = String::new();
    for button in spec.buttons.iter().filter(|button| !button.enabled) {
        if let Some(reason) = button.reason {
            body.push_str(&format!(
                "{} {}: {reason} [Blocked option]\n",
                button.action.icon(),
                button.action.label()
            ));
        }
    }

    // Sufijos de las filas habilitadas (guía, en inglés): versión en
    // Update/Remove, modelo o aviso en Change Embedder.
    let labels = enabled
        .iter()
        .map(|&index| {
            let action = spec.buttons[index].action;
            let suffix = match action {
                crate::domain::MenuAction::Update => format!(" - {}", view.wizard),
                crate::domain::MenuAction::ChangeEmbedder => {
                    if view.embedder == "not configured" {
                        " - ⚠️ No embedder model".to_string()
                    } else {
                        format!(" - {}", view.embedder)
                    }
                }
                crate::domain::MenuAction::Desinstall => {
                    format!(" - {}", view.installed.unwrap_or_default())
                }
                crate::domain::MenuAction::Install | crate::domain::MenuAction::Exit => {
                    String::new()
                }
            };
            format!("{} {}{suffix}", action.icon(), action.label())
        })
        .collect();

    // Cursor inicial por estado (índice dentro de las habilitadas).
    let preferred = match crate::domain::installed_state(view.installed, view.wizard) {
        crate::domain::InstalledState::NotInstalled => crate::domain::MenuAction::Install,
        crate::domain::InstalledState::Outdated | crate::domain::InstalledState::UpToDate => {
            crate::domain::MenuAction::Desinstall
        }
        crate::domain::InstalledState::Ahead => crate::domain::MenuAction::Exit,
    };
    let default = enabled
        .iter()
        .position(|&index| spec.buttons[index].action == preferred)
        .unwrap_or(0);

    Some(LineMenuPlan {
        enabled,
        labels,
        default,
        body,
    })
}

/// Scripted dialogue for `--non-interactive`: answers come from flags, in
/// call order. An exhausted script is [`WizardError::UserAborted`] — never a
/// guess, never a stdin read.
#[derive(Debug, Default)]
pub struct HeadlessUi {
    selects: RefCell<VecDeque<usize>>,
    inputs: RefCell<VecDeque<String>>,
}

impl HeadlessUi {
    /// Answers in call order per question kind.
    #[must_use]
    pub fn new(selects: VecDeque<usize>, inputs: VecDeque<String>) -> Self {
        Self {
            selects: RefCell::new(selects),
            inputs: RefCell::new(inputs),
        }
    }

    /// Answers derived from `install` flags (L3-4): rows come from `main` as
    /// real V-10 indices (`embedder_rows`), not a hardcoded numbering, and the
    /// device is not a second prompt (H9/ADR-015: the row decides it).
    /// `skip_row` answers the single configure-later row under `--skip-model`;
    /// `default_row` (`LocalCpu`) otherwise. The former vault param was dead:
    /// the vault comes from `--vault` or the process cwd, so no queue entry
    /// ever helped.
    #[must_use]
    pub fn for_install(skip_row: usize, default_row: usize, skip_model: bool) -> Self {
        let rows = if skip_model {
            vec![skip_row]
        } else {
            vec![default_row]
        };
        Self {
            selects: RefCell::new(VecDeque::from(rows)),
            inputs: RefCell::new(VecDeque::new()),
        }
    }
}

impl Ui for HeadlessUi {
    fn select(
        &self,
        _prompt: &str,
        options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        let chosen = self
            .selects
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)?;
        if chosen >= options.len() {
            return Err(WizardError::UserAborted);
        }
        Ok(chosen)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        // The offered `default` is deliberately ignored: without a scripted
        // answer there is nothing to fall back to, and guessing is forbidden.
        self.inputs
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        // Misma cola que `input`: un script no distingue eco.
        self.inputs
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        render_panel(title, body);
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        // El guion elige por índice de botón: un índice deshabilitado o una
        // cola agotada aborta tipado — nunca se adivina. Las versiones y el
        // embedder solo alimentan el header del render, que aquí no se dibuja.
        let index = self
            .selects
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)?;
        choose(view.spec, index)
    }
}

/// Lee una línea del terminal con Eco opcional (secreto). Esc devuelve
/// `UserAborted` y marca «volver»; Ctrl+C llega como error del terminal
/// (SIGINT lo traduce el guard al token de cancelación ⇒ 41).
///
/// Por qué no `dialoguer::Input`: en `dialoguer 0.12.0` la tecla Esc cae en
/// `_ => ()` (`src/prompts/input.rs:566`, tras `Key::Enter => break`) y se
/// ignora; `console 0.16.6` sí la entrega como `Key::Escape`
/// (`src/unix_term.rs:300`), así que el wizard lee las teclas aquí.
fn read_line(prompt: &str, default: Option<&str>, secret: bool) -> Result<String, WizardError> {
    let term = Term::stderr();
    if !term.is_term() {
        return Err(WizardError::UserAborted);
    }
    term.write_str(&format!("{prompt}: "))
        .and_then(|()| term.flush())
        .map_err(|_| WizardError::UserAborted)?;
    let mut buffer = default.map(str::to_string).unwrap_or_default();
    if !secret && !buffer.is_empty() {
        let _ = term.write_str(&buffer);
    }
    loop {
        match term.read_key() {
            Ok(Key::Enter) => {
                let _ = term.write_line("");
                return Ok(buffer);
            }
            Ok(Key::Escape) => {
                BACK_REQUESTED.store(true, Ordering::SeqCst);
                let _ = term.write_line("");
                return Err(WizardError::UserAborted);
            }
            Ok(Key::Backspace) => {
                if buffer.pop().is_some() && !secret {
                    let _ = term.clear_chars(1);
                    let _ = term.flush();
                }
            }
            Ok(Key::Char(c)) if !c.is_control() => {
                buffer.push(c);
                if !secret {
                    let _ = term.write_str(&c.to_string());
                    let _ = term.flush();
                }
            }
            // Ctrl+C y cierres del terminal: cancelación global (41).
            Ok(_) => {}
            Err(_) => return Err(WizardError::UserAborted),
        }
    }
}

/// Error/failure block on stderr; ANSI only on a real terminal (and never
/// with `NO_COLOR` set), plain text otherwise so pipes stay parseable.
fn render_panel(title: &str, body: &str) {
    // Cada transición V-* entra limpia: `clear` sobre la misma terminal,
    // nunca alternate-screen (decisión del dueño 2026-12-03).
    ui_screen::clear_screen();
    eprintln!("{}", panel_text(title, body));
}

/// Texto del panel (marco + cuerpo, con color solo en terminal real — el
/// panel vive en stderr aunque stdout esté en un pipe). Compartido por el
/// render con limpieza y por `suspended_print` con la barra activa.
/// Con título vacío es una [`Screen`](crate::ports::Screen) ya renderizada
/// (`Ui::screen_panel`): se pinta tal cual, sin envoltura `== … ==` —
/// el marco, si lo hay, ya viene dentro del render de la pantalla.
fn panel_text(title: &str, body: &str) -> String {
    if title.is_empty() {
        return body.to_string();
    }
    let color = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let frame = ui_screen::frame(title);
    if color {
        format!("\x1b[1;31m{frame}\x1b[0m\n{body}")
    } else {
        format!("{frame}\n{body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{menu_spec, InstalledState, MenuButton, MenuSpec};

    fn view(spec: &MenuSpec) -> MenuView<'_> {
        MenuView {
            spec,
            wizard: "0.1.0",
            installed: Some("0.1.0"),
            embedder: "not configured",
            vault: "/vault",
        }
    }

    #[test]
    fn offers_the_select_only_the_enabled_buttons_in_spec_order() {
        // Outdated: Update/Change Embedder/Desinstall/Exit enabled, Install off.
        let spec = menu_spec(InstalledState::Outdated);
        let plan = line_menu_plan(&view(&spec)).expect("Exit keeps the menu alive");

        // Corrector 2026-12-10: sufijos de info de la guía en las filas
        // habilitadas y cursor sobre Remove (tercera fila presentada).
        assert_eq!(
            plan.labels,
            vec![
                "🟢 Update - 0.1.0",
                "🟣 Change Embedder - ⚠️ No embedder model",
                "🔴 Remove - 0.1.0",
                "🟠 Exit"
            ],
            "the Select must not offer the disabled Install row"
        );
        assert_eq!(plan.default, 2, "cursor inicial sobre Remove (V-02)");
        for (index, label) in plan.enabled.iter().zip(&plan.labels) {
            let button = &spec.buttons[*index];
            assert!(button.enabled, "only enabled rows are offered");
            assert!(
                label.starts_with(&format!(
                    "{} {}",
                    button.action.icon(),
                    button.action.label()
                )),
                "label sin sufijo inválido: {label}"
            );
        }

        // V-03 (UpToDate): habilitadas Change/Remove/Exit, cursor en Remove.
        let up_to_date = menu_spec(InstalledState::UpToDate);
        let plan = line_menu_plan(&view(&up_to_date)).expect("Exit keeps the menu alive");
        assert_eq!(plan.default, 1, "cursor sobre Remove también en V-03");
    }

    #[test]
    fn prints_every_disabled_reason_before_asking() {
        // NotInstalled: three disabled buttons, each with its own reason.
        let spec = menu_spec(InstalledState::NotInstalled);
        let plan = line_menu_plan(&view(&spec)).expect("Install keeps the menu alive");
        assert_eq!(
            plan.default, 0,
            "V-01: cursor sobre Install (única habilitada útil)"
        );

        for button in spec.buttons.iter().filter(|button| !button.enabled) {
            let reason = button
                .reason
                .expect("a disabled button always carries a reason");
            let line = format!(
                "{} {}: {reason} [Blocked option]",
                button.action.icon(),
                button.action.label()
            );
            assert!(
                plan.body.contains(&line),
                "the panel must print `{line}` before asking:\n{}",
                plan.body
            );
        }
    }

    #[test]
    fn carries_the_header_and_the_state_notice_to_the_panel() {
        let spec = menu_spec(InstalledState::NotInstalled);
        let view = view(&spec);
        let plan = line_menu_plan(&view).expect("Install keeps the menu alive");
        let rendered = menu_screen(&view, plan.body).render();
        assert!(
            rendered.starts_with(
                "Tepochcalli 0.1.0 · Installed version 0.1.0 · embedder: \
                 ⚠️ Not configured, select Change Embedder to set up a model for RAG embeddings"
            ),
            "header first:\n{rendered}"
        );

        let absent = MenuView {
            spec: &spec,
            wizard: "0.1.0",
            installed: None,
            embedder: "not configured",
            vault: "/vault",
        };
        let plan = line_menu_plan(&absent).expect("Install keeps the menu alive");
        let rendered = menu_screen(&absent, plan.body).render();
        assert!(
            rendered.starts_with(
                "Tepochcalli 0.1.0 · not installed · embedder: \
                 ⚠️ Not configured, select Change Embedder to set up a model for RAG embeddings"
            ),
            "no installed version is named honestly, never a dash:\n{rendered}"
        );
        assert!(
            rendered.contains("✅ Directory ready to install"),
            "the notice reaches the panel:\n{rendered}"
        );
    }

    #[test]
    fn v05_rows_are_visible_yes_first_and_no_returns_to_the_menu() {
        assert_eq!(CONFIRM_ROWS, ["Yes", "No"]);
    }

    #[test]
    fn a_menu_with_nothing_enabled_has_no_plan() {
        // The typed abort behind an empty `Select`: nothing to offer, nothing
        // to ask — the panel is never drawn either.
        let spec = MenuSpec {
            buttons: vec![MenuButton {
                action: MenuAction::Exit,
                enabled: false,
                reason: Some("nothing enabled"),
            }],
            notice: None,
        };
        assert!(line_menu_plan(&view(&spec)).is_none());
    }
}
