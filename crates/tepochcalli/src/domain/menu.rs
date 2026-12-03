//! H5 menu as a pure state machine: which button is enabled and why.
//!
//! The matrix is pinned by `specs/spec-installer-wizard.md` §Enmienda
//! 2026-12-01 — wizard CLI de consola.
//! No I/O here: T8 renders this contract, T9 wires each action to its
//! use-case. `Exit` is enabled in every state — H10 is "leave touching
//! nothing", never a blocked action.

use crate::{UNINSTALL_SCOPES, UPDATE_SCOPES};

use super::{version, WizardError};

/// One of the five H5 buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Install,
    Update,
    ChangeEmbedder,
    Desinstall,
    Exit,
}

impl MenuAction {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            MenuAction::Install => "Install",
            MenuAction::Update => "Update",
            MenuAction::ChangeEmbedder => "Change Embedder",
            MenuAction::Desinstall => "Desinstall",
            MenuAction::Exit => "Exit",
        }
    }

    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            MenuAction::Install => "🔵",
            MenuAction::Update => "🟢",
            MenuAction::ChangeEmbedder => "🟣",
            MenuAction::Desinstall => "🔴",
            MenuAction::Exit => "🟠",
        }
    }

    /// V-05: nombre de la acción en la pregunta «¿Deseas …?». La copia la
    /// congela ADR-019: moverla aquí no cambia un carácter.
    #[must_use]
    pub fn verb_phrase(self) -> &'static str {
        match self {
            MenuAction::Install => "instalar Tepochcalli",
            MenuAction::Update => "actualizar Tepochcalli",
            MenuAction::ChangeEmbedder => "cambiar el embedder",
            MenuAction::Desinstall => "desinstalar Tepochcalli",
            MenuAction::Exit => "salir",
        }
    }

    /// V-05: resumen y rutas que la acción tocará (copia congelada por
    /// ADR-019, movida byte a byte desde `cli/home.rs`).
    #[must_use]
    pub fn summary_scopes(self) -> (&'static str, &'static [&'static str]) {
        match self {
            MenuAction::Install => ("Instalar el payload y el runtime", &UPDATE_SCOPES),
            MenuAction::Update => ("Reemplazar el payload y el runtime", &UPDATE_SCOPES),
            MenuAction::ChangeEmbedder => (
                "Reescribir el embedder y reconstruir el índice",
                &[
                    ".tepochcalli/tepochcalli.toml",
                    ".tepochcalli/models/",
                    ".tepochcalli/db/",
                ],
            ),
            MenuAction::Desinstall => ("Eliminar el harness y el runtime", &UNINSTALL_SCOPES),
            MenuAction::Exit => ("Salir sin cambios", &[]),
        }
    }
}

/// Installed version vs wizard version, as drawn by the spec's stateDiagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledState {
    NotInstalled,
    UpToDate,
    Outdated,
    Ahead,
}

/// A rendered button: `reason` is `Some` exactly when it is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuButton {
    pub action: MenuAction,
    pub enabled: bool,
    pub reason: Option<&'static str>,
}

/// The whole menu: buttons in spec order, plus the state message.
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSpec {
    pub buttons: Vec<MenuButton>,
    pub notice: Option<&'static str>,
}

const NO_INSTALL: &str = "no hay instalación aún";
const UP_TO_DATE: &str = "versión al día";
const ALREADY_INSTALLED: &str = "ya existe instalación";
const AHEAD: &str = "versión instalada mayor que la del wizard";
const AHEAD_NOTICE: &str =
    "versión instalada mayor que la del wizard: refresca la caché de uvx con `uvx --refresh tepochcalli`";
const READY_NOTICE: &str = "directorio listo para instalar";

type Button = (bool, Option<&'static str>);

const ON: Button = (true, None);

const fn off(reason: &'static str) -> Button {
    (false, Some(reason))
}

/// Derives the state from the two versions. `None` (no
/// `.tepochcalli/pyproject.toml`) is the only "not installed" case. An
/// unparsable INSTALLED version is `Outdated` — Update is the action that can
/// repair it; an unparsable WIZARD version is `UpToDate` — conservative, so
/// the menu never offers Install over an existing runtime.
#[must_use]
pub fn installed_state(installed: Option<&str>, wizard: &str) -> InstalledState {
    use std::cmp::Ordering;
    let Some(installed) = installed else {
        return InstalledState::NotInstalled;
    };
    match version::compare(installed, wizard) {
        Some(Ordering::Less) => InstalledState::Outdated,
        Some(Ordering::Greater) => InstalledState::Ahead,
        Some(Ordering::Equal) => InstalledState::UpToDate,
        None if version::Version::parse(installed).is_none() => InstalledState::Outdated,
        None => InstalledState::UpToDate,
    }
}

/// The matrix, literally as the spec draws it.
pub fn menu_spec(state: InstalledState) -> MenuSpec {
    let (update, embedder, desinstall, install, notice) = match state {
        InstalledState::NotInstalled => (
            off(NO_INSTALL),
            off(NO_INSTALL),
            off(NO_INSTALL),
            ON,
            Some(READY_NOTICE),
        ),
        InstalledState::UpToDate => (off(UP_TO_DATE), ON, ON, off(UP_TO_DATE), None),
        InstalledState::Outdated => (ON, ON, ON, off(ALREADY_INSTALLED), None),
        InstalledState::Ahead => (
            off(AHEAD),
            off(AHEAD),
            off(AHEAD),
            off(AHEAD),
            Some(AHEAD_NOTICE),
        ),
    };

    let buttons = [
        (MenuAction::Update, update),
        (MenuAction::ChangeEmbedder, embedder),
        (MenuAction::Desinstall, desinstall),
        (MenuAction::Install, install),
        (MenuAction::Exit, ON),
    ]
    .into_iter()
    .map(|(action, (enabled, reason))| MenuButton {
        action,
        enabled,
        reason,
    })
    .collect();

    MenuSpec { buttons, notice }
}

/// Maps a chosen button index to its action. A disabled or out-of-range
/// index is a typed abort: the wizard never invents a selection.
pub fn choose(spec: &MenuSpec, index: usize) -> Result<MenuAction, WizardError> {
    match spec.buttons.get(index) {
        Some(button) if button.enabled => Ok(button.action),
        _ => Err(WizardError::UserAborted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_stays_enabled_in_every_state() {
        for state in [
            InstalledState::NotInstalled,
            InstalledState::UpToDate,
            InstalledState::Outdated,
            InstalledState::Ahead,
        ] {
            let exit = menu_spec(state)
                .buttons
                .into_iter()
                .find(|b| b.action == MenuAction::Exit);
            assert!(
                exit.is_some_and(|b| b.enabled && b.reason.is_none()),
                "{state:?} must keep Exit enabled"
            );
        }
    }

    #[test]
    fn choose_never_returns_a_disabled_or_missing_button() {
        let spec = menu_spec(InstalledState::NotInstalled);
        let install = spec
            .buttons
            .iter()
            .position(|button| button.action == MenuAction::Install)
            .expect("Install is enabled when nothing is installed");
        assert_eq!(choose(&spec, install), Ok(MenuAction::Install));

        let disabled = spec
            .buttons
            .iter()
            .position(|button| button.action == MenuAction::Update)
            .expect("Update is disabled when nothing is installed");
        assert_eq!(choose(&spec, disabled), Err(WizardError::UserAborted));
        assert_eq!(
            choose(&spec, spec.buttons.len()),
            Err(WizardError::UserAborted)
        );
    }

    #[test]
    fn labels_and_icons_match_the_spec_vocabulary() {
        assert_eq!(MenuAction::ChangeEmbedder.label(), "Change Embedder");
        assert_eq!(MenuAction::Install.icon(), "🔵");
        assert_eq!(MenuAction::Update.icon(), "🟢");
        assert_eq!(MenuAction::ChangeEmbedder.icon(), "🟣");
        assert_eq!(MenuAction::Desinstall.icon(), "🔴");
        assert_eq!(MenuAction::Exit.icon(), "🟠");
    }

    /// ADR-019 congela la copia de V-05: el `Move Method` no puede cambiar
    /// ni una palabra del resumen ni del verbo.
    #[test]
    fn v05_copy_matches_the_frozen_contract() {
        for (action, verb, summary) in [
            (
                MenuAction::Install,
                "instalar Tepochcalli",
                "Instalar el payload y el runtime",
            ),
            (
                MenuAction::Update,
                "actualizar Tepochcalli",
                "Reemplazar el payload y el runtime",
            ),
            (
                MenuAction::ChangeEmbedder,
                "cambiar el embedder",
                "Reescribir el embedder y reconstruir el índice",
            ),
            (
                MenuAction::Desinstall,
                "desinstalar Tepochcalli",
                "Eliminar el harness y el runtime",
            ),
            (MenuAction::Exit, "salir", "Salir sin cambios"),
        ] {
            assert_eq!(action.verb_phrase(), verb, "{action:?} verb");
            assert_eq!(action.summary_scopes().0, summary, "{action:?} summary");
        }
        assert_eq!(
            MenuAction::ChangeEmbedder.summary_scopes().1,
            &[
                ".tepochcalli/tepochcalli.toml",
                ".tepochcalli/models/",
                ".tepochcalli/db/",
            ],
            "las rutas del swap están congeladas"
        );
    }
}
