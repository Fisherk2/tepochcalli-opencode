//! `tepochcalli` sin subcomando: menú V-01…V-04, grafo V-07…V-17 y dispatch.
//!
//! Elegir no escribe nada. El grafo pinta cada pantalla con el bloque común
//! antes de despachar la orden; `--non-interactive` no pregunta nada y sigue
//! mandando las flags de siempre a los subcomandos.

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::ui::take_back_requested;
use tepochcalli::adapters::ui_wizard::{
    ask_device, ask_mode, ask_submenu, plan_input, v05_screen, VStep,
};
use tepochcalli::adapters::{HeadlessUi, SysHostProbe, TtyUi, UreqHttpClient};
use tepochcalli::application::embedder_menu::{
    download_preview, preselect_choice, set_embedder_device,
};
use tepochcalli::application::home_view;
use tepochcalli::domain::{CancelToken, EmbedderChoice, MenuAction, WizardError};
use tepochcalli::ports::Ui;

use super::commands::{
    resolve_vault_or_report, run_config_embedder, run_uninstall_cmd, run_update_cmd,
};
use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install::{run_install, validate_payload_flags};
use super::report::{report_cancel, report_maintenance_failure, report_usage_failure, Usage};
use tepochcalli::adapters::ui_wizard::{graph, summary_screen};

const HOME_SPEC: FlagSpec = FlagSpec {
    prefix: "tepochcalli",
    help_command: "",
    takes_value: &["--vault", "--payload", "--payload-url", "--payload-sha256"],
    boolean: &["--non-interactive"],
};

/// Menú → grafo de pantallas → dispatch. Un aborto en cualquier prompt es
/// 41 sin rollback: todavía no se ha escrito nada. `Exit` no despacha.
pub(crate) fn run_home_cmd(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let flags = match parse_flags(&args, &HOME_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let vault = flags.value("--vault").map(str::to_string);
    let payload = flags.value("--payload").map(str::to_string);
    let payload_url = flags.value("--payload-url").map(str::to_string);
    let payload_sha256 = flags.value("--payload-sha256").map(str::to_string);
    if let Err(code) = validate_payload_flags(
        "tepochcalli",
        payload.as_deref(),
        payload_url.as_deref(),
        payload_sha256.as_deref(),
        stderr,
    ) {
        return code;
    }
    if !tty_ok(stderr, non_interactive, "tepochcalli") {
        return WizardError::UserAborted.exit_code();
    }
    // V-05 y el menú son alcance prompt: SIGINT se traduce al token, no mata
    // el proceso. El guard se retira ANTES de despachar; cada comando pone el
    // suyo y V-18 registra la salida forzada (130).
    let prompt = CancelToken::new();
    let mut prompt_guard = Some(SigintGuard::new(&prompt));
    let tty = TtyUi;
    let ui: Box<dyn Ui> = if non_interactive {
        Box::new(HeadlessUi::new(Default::default(), Default::default()))
    } else {
        Box::new(tty)
    };
    let raw = match resolve_vault_or_report(
        &*ui,
        vault.as_deref(),
        "tepochcalli",
        "uvx tepochcalli --vault <directory> --non-interactive <subcommand>",
    ) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    let path = Path::new(&raw);
    let forward = Forwarded {
        vault: &raw,
        non_interactive,
        payload: payload.as_deref(),
        url: payload_url.as_deref(),
        sha: payload_sha256.as_deref(),
    };

    let http = UreqHttpClient::new();
    // Código de un fallo ya compensado en esta sesión de menú: la operación
    // fallida vuelve al menú (guía V‑18) y el código se entrega al elegir
    // Exit, para no perder el contrato de salida del subcomando (D‑B).
    let mut pending_exit: Option<u8> = None;
    'menu: loop {
        let view = home_view(path);
        let action = match ui.menu(&view.menu_view()) {
            Ok(action) => action,
            Err(err) if non_interactive => {
                return report_usage_failure(
                    &*ui,
                    &Usage {
                        command: "tepochcalli",
                        phase: None,
                        context: "menu selection failed",
                        missing: "a subcommand",
                        usage: "uvx tepochcalli install|update|remove|config embedder …",
                    },
                    err,
                    Some(path),
                );
            }
            Err(WizardError::UserAborted) => return report_cancel(&*ui, "tepochcalli"),
            Err(err) => {
                return report_maintenance_failure(
                    &*ui,
                    "tepochcalli",
                    "menu selection failed",
                    err,
                    Some(path),
                )
            }
        };
        let Some((target, args)) = route(action, &forward) else {
            break pending_exit.unwrap_or(0);
        };

        let outcome = if non_interactive {
            drop(prompt_guard.take());
            dispatch(target, args, stdout, stderr)
        } else {
            // V-07 se pregunta antes de saber el submenú: es el único paso
            // que no está en `graph` (que arranca justo después).
            let sub = if action == MenuAction::ChangeEmbedder {
                match ask_submenu(&*ui, &view) {
                    Ok(Some(sub)) => Some(sub),
                    Ok(None) => continue 'menu, // «Cancelar» ⇒ menú, sin escribir.
                    Err(_) => return report_cancel(&*ui, "tepochcalli"),
                }
            } else {
                None
            };
            let mut mode = None;
            let mut result = None;
            for step in graph(action, sub) {
                match step {
                    // V-07 se pintó antes de calcular el grafo; si aparece
                    // aquí es una ruta sin submenú: volver al menú, sin writes.
                    VStep::ChangeEmbedderMenu => continue 'menu,
                    VStep::InstallMode | VStep::ChangeMode => {
                        let install = step == VStep::InstallMode;
                        match ask_mode(&*ui, &view, install) {
                            Ok(Some(choice)) => mode = Some(choice),
                            Ok(None) => continue 'menu,
                            Err(_) => return report_cancel(&*ui, "tepochcalli"),
                        }
                    }
                    VStep::EmbedderInput => {
                        match plan_input(
                            &*ui,
                            &view,
                            mode.clone(),
                            action.summary_scopes().1,
                            &http,
                        ) {
                            Ok(true) => {}
                            Ok(false) => continue 'menu, // «Cancel» ⇒ menú.
                            // Esc en V-11/V-12 vuelve al menú sin escribir nada.
                            Err(_) if take_back_requested() => continue 'menu,
                            Err(_) => return report_cancel(&*ui, "tepochcalli"),
                        }
                    }
                    VStep::Confirm => {
                        // El peso a descargar ya se sondeó tras teclear el ID
                        // en V-11/V-12: va integrado en esta misma pantalla
                        // (sin segundo panel que limpie V-05).
                        let download_line = if matches!(
                            mode,
                            Some((
                                EmbedderChoice::LocalCpu
                                    | EmbedderChoice::LocalCuda
                                    | EmbedderChoice::LocalRocm,
                                _,
                            ))
                        ) {
                            download_preview()
                        } else {
                            None
                        };
                        let screen = v05_screen(action, &view, download_line.as_deref());
                        ui.screen_panel(&screen.render());
                        match tty
                            .confirm_action(&format!("Do you want to {}?", action.verb_phrase()))
                        {
                            Ok(true) if !prompt.is_cancelled() => {}
                            Ok(false) => continue 'menu, // «No» no toca nada.
                            _ => return report_cancel(&*ui, "tepochcalli"),
                        }
                    }
                    VStep::ChangeExecution => {
                        match ask_device(&*ui, &view) {
                            Ok(Some(device)) => {
                                if let Err(err) = set_embedder_device(path, &device) {
                                    return report_maintenance_failure(
                                        &*ui,
                                        "config embedder",
                                        "config embedder: could not change the device",
                                        err,
                                        Some(path),
                                    );
                                }
                            }
                            Ok(None) => continue 'menu,
                            Err(_) => return report_cancel(&*ui, "tepochcalli"),
                        }
                        // V-08 no descarga ni re-indexa: no hay dispatch.
                        result = Some(0);
                    }
                    VStep::DeleteModel => {
                        // «Eliminar Modelo Local»: D1–D3 (borra el snapshot
                        // activo y vacía la config, sin auto-GC que retirar).
                        // Sin panel previo: la cabecera de la operación la
                        // pinta `run_stages` (vault + ficheros + aviso) y
                        // persiste sobre la barra — pintarla aquí era doble
                        // pintado que el dispatch borraba al entrar.
                        preselect_choice(EmbedderChoice::ConfigureLater, &SysHostProbe);
                        drop(prompt_guard.take());
                        result = Some(dispatch(target, args.clone(), stdout, stderr));
                    }
                    VStep::InstallProgress
                    | VStep::UpdateProgress
                    | VStep::RemoveProgress
                    | VStep::Download => {
                        // Idem: sin doble pintado; la cabecera vive en la barra.
                        drop(prompt_guard.take());
                        result = Some(dispatch(target, args.clone(), stdout, stderr));
                    }
                    VStep::Summary => {
                        // El subcomando ya emitió su panel de fallo y compensó:
                        // pintar V-17 con «completed successfully» sería mentir.
                        let succeeded = result == Some(0);
                        if !succeeded {
                            // V‑18 compensó (o la operación falló sin tocar
                            // nada): vuelve al menú principal según el estado
                            // ya materializado en el vault, y el código queda
                            // pendiente para al salir por Exit (D‑B).
                            pending_exit = next_pending(
                                pending_exit,
                                result.unwrap_or_else(|| WizardError::Internal.exit_code()),
                            );
                            prompt_guard = Some(SigintGuard::new(&prompt));
                            continue 'menu;
                        }
                        // Éxito: lo pendiente se salda (salir ya es 0).
                        pending_exit = next_pending(pending_exit, 0);
                        // El Summary describe el estado TRAS operar: la
                        // `view` del menú es de antes (precedente:
                        // `rollback_screen` recalcula en install_lifecycle).
                        let fresh = home_view(path);
                        // Nota V-17 de la guía: solo si ESTA corrida eligió
                        // «Configure later» en V-14; el venv se comprueba en
                        // disco tras operar (la vista es fresca).
                        let configure_later = action == MenuAction::Install
                            && matches!(mode, Some((EmbedderChoice::ConfigureLater, _)));
                        let venv_present = path.join(".tepochcalli/venv").is_dir();
                        let model_dir = tepochcalli::application::model_dir::resolve(path)
                            .map(|dir| dir.display().to_string())
                            .unwrap_or_else(|_| ".tepochcalli/models".to_string());
                        let screen = summary_screen(
                            action,
                            &fresh,
                            succeeded,
                            configure_later,
                            venv_present,
                            &model_dir,
                        );
                        ui.screen_panel(&screen.render());
                        match ui.select("What do you want to do?", &["Exit", "Go to menu"], 0) {
                            Ok(1) => {
                                prompt_guard = Some(SigintGuard::new(&prompt));
                                continue 'menu;
                            }
                            Ok(_) | Err(_) => {
                                write_farewell(action, stdout);
                                break 'menu pending_exit.unwrap_or(0);
                            }
                        }
                    }
                }
            }
            result.unwrap_or(WizardError::Internal.exit_code())
        };
        if non_interactive {
            write_farewell(action, stdout);
            break outcome;
        }
        break outcome;
    }
}

/// Próximo código pendiente tras una operación del menú: un fallo lo fija
/// (sobrevive al retorno al menú hasta salir por Exit) y un éxito lo salda.
/// Pura para pinar la decisión sin conducir el menú entero.
fn next_pending(_pending: Option<u8>, result: u8) -> Option<u8> {
    (result != 0).then_some(result)
}

/// Dispatch de la orden ya confirmada. Los guardes de fase son propios de
/// cada subcomando; aquí solo se entrega el argv resuelto.
fn dispatch(
    target: Target,
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    match target {
        Target::Install => run_install(args, stdout, stderr),
        Target::Update => run_update_cmd(args, stdout, stderr),
        Target::ConfigEmbedder => run_config_embedder(args, stdout, stderr),
        Target::Remove => run_uninstall_cmd(args, stdout, stderr),
    }
}

/// H11/V-17: la despedida se imprime al cerrar, sin esperar tecla.
fn write_farewell(action: MenuAction, stdout: &mut dyn std::io::Write) {
    if action == MenuAction::Exit {
        return;
    }
    let _ = writeln!(stdout, "Thank you for using Tepochcalli.");
}

/// The subcommand a menu button routes to (H6..H9). `Exit` has none (H10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Install,
    Update,
    ConfigEmbedder,
    Remove,
}

fn route<'a>(action: MenuAction, forward: &'a Forwarded<'_>) -> Option<(Target, Vec<&'a str>)> {
    match action {
        MenuAction::Exit => None,
        MenuAction::Install => Some((Target::Install, forward.payload_args())),
        MenuAction::Update => Some((Target::Update, forward.payload_args())),
        MenuAction::ChangeEmbedder => Some((Target::ConfigEmbedder, forward.confirm_args())),
        MenuAction::Desinstall => Some((Target::Remove, forward.confirm_args())),
    }
}

struct Forwarded<'a> {
    vault: &'a str,
    non_interactive: bool,
    payload: Option<&'a str>,
    url: Option<&'a str>,
    sha: Option<&'a str>,
}

impl Forwarded<'_> {
    fn payload_args(&self) -> Vec<&str> {
        let mut args = self.base();
        for (flag, value) in [
            ("--payload", self.payload),
            ("--payload-url", self.url),
            ("--payload-sha256", self.sha),
        ] {
            if let Some(value) = value {
                args.push(flag);
                args.push(value);
            }
        }
        args
    }

    fn confirm_args(&self) -> Vec<&str> {
        let mut args = self.base();
        args.push("--confirm");
        args
    }

    fn base(&self) -> Vec<&str> {
        let mut args = vec!["--vault", self.vault];
        if self.non_interactive {
            args.push("--non-interactive");
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forwarded(non_interactive: bool) -> Forwarded<'static> {
        Forwarded {
            vault: "/vault",
            non_interactive,
            payload: None,
            url: None,
            sha: None,
        }
    }

    #[test]
    fn install_and_update_re_send_the_resolved_vault_and_the_payload_overrides() {
        let forward = Forwarded {
            vault: "/vault",
            non_interactive: false,
            payload: Some("/payload"),
            url: Some("https://example.test/p.tar.gz"),
            sha: Some("deadbeef"),
        };
        let expected = vec![
            "--vault",
            "/vault",
            "--payload",
            "/payload",
            "--payload-url",
            "https://example.test/p.tar.gz",
            "--payload-sha256",
            "deadbeef",
        ];
        for (action, target) in [
            (MenuAction::Install, Target::Install),
            (MenuAction::Update, Target::Update),
        ] {
            let (routed, args) = route(action, &forward).expect("the menu click dispatches");
            assert_eq!(routed, target, "{action:?} must route to its subcommand");
            assert_eq!(args, expected, "{action:?} argv");
        }
    }

    #[test]
    fn change_embedder_and_desinstall_add_the_confirm_the_menu_click_answered() {
        let forward = forwarded(false);
        for (action, target) in [
            (MenuAction::ChangeEmbedder, Target::ConfigEmbedder),
            (MenuAction::Desinstall, Target::Remove),
        ] {
            let (routed, args) = route(action, &forward).expect("the menu click dispatches");
            assert_eq!(routed, target, "{action:?} must route to its subcommand");
            assert_eq!(
                args,
                vec!["--vault", "/vault", "--confirm"],
                "{action:?} argv"
            );
        }
    }

    #[test]
    fn exit_dispatches_nothing() {
        let forward = forwarded(false);
        assert_eq!(route(MenuAction::Exit, &forward), None);
    }

    #[test]
    fn the_non_interactive_flag_travels_with_every_dispatch() {
        let forward = forwarded(true);
        let (routed, args) =
            route(MenuAction::Desinstall, &forward).expect("the menu click dispatches");
        assert_eq!(routed, Target::Remove);
        assert_eq!(
            args,
            vec!["--vault", "/vault", "--non-interactive", "--confirm"]
        );
    }

    #[test]
    fn every_action_but_exit_closes_with_the_farewell() {
        for action in [
            MenuAction::Install,
            MenuAction::Update,
            MenuAction::ChangeEmbedder,
            MenuAction::Desinstall,
        ] {
            let mut out = Vec::new();
            write_farewell(action, &mut out);
            let text = String::from_utf8(out).expect("utf8 farewell");
            assert!(
                text.trim_end() == "Thank you for using Tepochcalli.",
                "{action:?} farewell debe agradecer sin pedir tecla, got: {text:?}"
            );
        }
    }

    #[test]
    fn exit_leaves_without_the_farewell() {
        let mut out = Vec::new();
        write_farewell(MenuAction::Exit, &mut out);
        assert!(out.is_empty(), "Exit must write nothing, got: {out:?}");
    }

    /// D‑B: tras compensar, el menú vuelve pero el código espera a Exit;
    /// un éxito posterior lo salda y salir vuelve a ser 0.
    #[test]
    fn un_fallo_compensado_espera_en_pending_hasta_salir() {
        let after_failure = next_pending(None, WizardError::PhaseFailed.exit_code());
        assert_eq!(after_failure, Some(42));
        assert_eq!(after_failure.unwrap_or(0), 42, "Exit entrega el pendiente");
        assert_eq!(
            next_pending(after_failure, 0),
            None,
            "el éxito posterior salda la deuda"
        );
        assert_eq!(next_pending(None, 0), None);
    }
}
