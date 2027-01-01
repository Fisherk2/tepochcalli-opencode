//! `tepochcalli` without subcommand: menu V-01…V-04, graph V-07…V-17 and
//! dispatch.
//!
//! Choose does not write anything. The graph paints each screen with the
//! common block before dispatching the order; `--non-interactive` does not
//! ask anything and continues sending the usual flags to the subcommands.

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

/// Menu → screen graph → dispatch. An abort at any prompt is 41 without
/// rollback: nothing has been written yet. `Exit` does not dispatch.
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
    // V-05 and menu are prompt scope: SIGINT is translated to token, it does
    // not kill the process. The guard leaves BEFORE dispatching; each command
    // puts its own and V-18 registers the forced exit (130).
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
    // Code for a failure already cleared in this menu session: the failed
    // operation returns to the menu (guide V‑18) and the code is delivered
    // when choosing Exit, so as not to lose the exit contract of the
    // subcommand (D‑B).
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
            // V-07 wonders before knowing the submenu: it is the only step
            // that is not in `graph` (which starts right after).
            let sub = if action == MenuAction::ChangeEmbedder {
                match ask_submenu(&*ui, &view) {
                    Ok(Some(sub)) => Some(sub),
                    Ok(None) => continue 'menu, // "Cancel" ⇒ menu, without writing.
                    Err(_) => return report_cancel(&*ui, "tepochcalli"),
                }
            } else {
                None
            };
            let mut mode = None;
            let mut result = None;
            for step in graph(action, sub) {
                match step {
                    // V-07 was painted before calculating the graph; If it
                    // appears here it is a path without a submenu: return to
                    // the menu, without writes.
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
                            Ok(false) => continue 'menu, // "Cancel" ⇒ menu.
                            // Esc in V-11/V-12 returns to the menu without
                            // typing anything.
                            Err(_) if take_back_requested() => continue 'menu,
                            Err(_) => return report_cancel(&*ui, "tepochcalli"),
                        }
                    }
                    VStep::Confirm => {
                        // The weight to be downloaded was already polled
                        // after typing the ID in V-11/V-12: it is integrated
                        // into this same screen (without a second panel to
                        // clear V-05).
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
                            Ok(false) => continue 'menu, // “No” doesn't touch anything.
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
                        // V-08 does not download or re-index: there is no
                        // dispatch.
                        result = Some(0);
                    }
                    VStep::DeleteModel => {
                        // “Delete Local Model”: D1–D3 (delete the active
                        // snapshot and empty the config, without auto-GC to
                        // remove). Without previous panel: the header of the
                        // operation is painted by `run_stages` (vault + files
                        // + warning) and persists on the bar — painting it
                        // here was a double painting that dispatch deleted
                        // when entering.
                        preselect_choice(EmbedderChoice::ConfigureLater, &SysHostProbe);
                        drop(prompt_guard.take());
                        result = Some(dispatch(target, args.clone(), stdout, stderr));
                    }
                    VStep::InstallProgress
                    | VStep::UpdateProgress
                    | VStep::RemoveProgress
                    | VStep::Download => {
                        // Idem: without double painting; The head lives in the
                        // bar.
                        drop(prompt_guard.take());
                        result = Some(dispatch(target, args.clone(), stdout, stderr));
                    }
                    VStep::Summary => {
                        // The subcommand has already issued its failure panel
                        // and compensated: painting V-17 with “completed
                        // successfully” would be lying.
                        let succeeded = result == Some(0);
                        if !succeeded {
                            // V‑18 compensated (or the operation failed
                            // without touching anything): returns to the main
                            // menu according to the state already
                            // materialized in the vault, and the code is
                            // pending when exiting through Exit (D‑B).
                            pending_exit = next_pending(
                                pending_exit,
                                result.unwrap_or_else(|| WizardError::Internal.exit_code()),
                            );
                            prompt_guard = Some(SigintGuard::new(&prompt));
                            continue 'menu;
                        }
                        // Success: pending is settled (exit is now 0).
                        pending_exit = next_pending(pending_exit, 0);
                        // The Summary describes the state AFTER operating:
                        // the menu `view` is from before (previous:
                        // `rollback_screen` recalculates in
                        // install_lifecycle).
                        let fresh = home_view(path);
                        // Guide Note V-17: Only if THIS run chose “Configure
                        // later” in V-14; the venv is checked to disk after
                        // operating (the view is fresh).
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

/// Next pending code after a menu operation: a failure sets it (it survives
/// the return to the menu until exiting via Exit) and a success clears it.
/// Pure to make the decision without driving the entire menu.
fn next_pending(_pending: Option<u8>, result: u8) -> Option<u8> {
    (result != 0).then_some(result)
}

/// Dispatch of the order already confirmed. Phase guards are specific to
/// each subcommand; only the resolved argv is delivered here.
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

/// H11/V-17: the farewell is printed when closing, without waiting
/// for a key.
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
                "{action:?} farewell must thank without asking for a key, got: {text:?}"
            );
        }
    }

    #[test]
    fn exit_leaves_without_the_farewell() {
        let mut out = Vec::new();
        write_farewell(MenuAction::Exit, &mut out);
        assert!(out.is_empty(), "Exit must write nothing, got: {out:?}");
    }

    /// D‑B: after compensating, the menu returns but the code waits for Exit;
    /// a later success settles it and exiting returns to 0.
    #[test]
    fn un_fallo_compensado_espera_en_pending_hasta_salir() {
        let after_failure = next_pending(None, WizardError::PhaseFailed.exit_code());
        assert_eq!(after_failure, Some(42));
        assert_eq!(
            after_failure.unwrap_or(0),
            42,
            "Exit delivers the pending one"
        );
        assert_eq!(
            next_pending(after_failure, 0),
            None,
            "the later success settles the debt"
        );
        assert_eq!(next_pending(None, 0), None);
    }
}
