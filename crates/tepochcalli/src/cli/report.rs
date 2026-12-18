//! Failure exits shared by install (T15) and the maintenance commands
//! (T17): best-effort redacted log under the OS state dir + redacted
//! stderr panel via the `Ui` port.

use std::path::{Path, PathBuf};

use tepochcalli::application::failure::{
    current_run_log, run_log_path_in, secrets_from_vault, state_dir, write_failure_log,
};
use tepochcalli::domain::failure::{
    append_phase_detail, failure_body, failure_body_usage, failure_title, redact,
};
use tepochcalli::domain::{Stage, WizardError};
use tepochcalli::ports::Ui;

/// What the three bug reports ask for equally: the secrets to write from the
/// vault (if known) and the log under the state dir of this run.
struct ReportInputs {
    secrets: Vec<String>,
    log: PathBuf,
}

impl ReportInputs {
    fn capture(vault: Option<&Path>) -> Self {
        let secrets: Vec<String> = vault.map(secrets_from_vault).unwrap_or_default();
        // S7 M-1: common point of the three failure reports (install, maintenance, use): notes the
        // live key for the log writer.
        tepochcalli::adapters::logging::note_secrets(
            &secrets.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        Self {
            secrets,
            // The log opened at startup (install) is in charge: it is the one
            // that already has the milestones. The maintenance commands do
            // not open it and release the `run-<pid>.log` of the run (S7).
            log: current_run_log()
                .unwrap_or_else(|| run_log_path_in(&state_dir(), std::process::id())),
        }
    }

    fn masked(&self) -> Vec<&str> {
        self.secrets.iter().map(String::as_str).collect()
    }
}

/// T17 failure exit (remove): same shared `report()` shape
/// (panel on stderr + redacted log outside the vault), but the title/body
/// carry the real command — never the install retry line, which would point
/// at the wrong fix.
pub(crate) fn report_maintenance_failure(
    ui: &dyn Ui,
    command: &str,
    context: &str,
    err: WizardError,
    vault: Option<&Path>,
) -> u8 {
    let inputs = ReportInputs::capture(vault);
    let title = format!("{command} failed");
    // Deliberately does NOT use `failure_body`: it adds `retry:
    // tepochcalli install --resume`, and `e2e_failure_panel` fixes that a
    // maintenance failure does not offer a retry of install (the action is
    // different).
    let mut body = format!("cause: {context}: {err}\n");
    append_phase_detail(&mut body);
    if let Some(code) = err.e_star() {
        body.push_str(&format!("code: {code}\n"));
    }
    body.push_str(&format!("log: {}\n", inputs.log.display()));
    report(
        ui,
        &title,
        body,
        &inputs.masked(),
        &inputs.log,
        err.exit_code(),
    )
}

/// Shared T15/T17 failure exit (S-3): best-effort redacted log under the OS
/// state dir (never the vault) + redacted stderr panel via the `Ui` port.
/// `title`/`body` arrive composed by the caller (install keeps the graded
/// `failure_title/failure_body` shapes; maintenance names its own command
/// and carries no install retry line); the typed exit code is returned
/// unchanged. `log_path` is the one the caller already computed for the
/// body — the panel and the written log can never diverge.
pub(crate) fn report(
    ui: &dyn Ui,
    title: &str,
    body: String,
    secrets: &[&str],
    log_path: &Path,
    code: u8,
) -> u8 {
    // A single pass of explicit redaction: the redacted body feeds the log
    // (with the title in front) and the panel. `redact` is idempotent and the
    // title is fixed text without secrets, so the bytes do not change. The log
    // also passes - only it - through the S7 gate of the writer (`scrub_line`
    // inside `write_failure_log`), which covers short patterns that the panel
    // preserves.
    let body = redact(&body, secrets);
    write_failure_log(log_path, &format!("{title}\n{body}"));
    ui.panel(title, &body);
    code
}

/// Centralized install-failure exit (T15): log + `failure_*` panel shape.
pub(crate) fn report_failure(
    ui: &dyn Ui,
    phase: Option<Stage>,
    context: &str,
    err: WizardError,
    vault: Option<&Path>,
) -> u8 {
    let inputs = ReportInputs::capture(vault);
    let masked = inputs.masked();
    let title = failure_title(phase);
    let body = failure_body(context, phase, err, &inputs.log, &masked);
    report(ui, &title, body, &masked, &inputs.log, err.exit_code())
}

/// What a usage error needs to count: the command, the phase (if
/// known) and the corrective (absent flag + usage example).
pub(crate) struct Usage<'a> {
    pub command: &'a str,
    pub phase: Option<Stage>,
    pub context: &'a str,
    pub missing: &'a str,
    pub usage: &'a str,
}

/// Usage-failure exit (#10b, P0-2): same shared skeleton as
/// [`report_failure`] (log written under state dir + panel via port `Ui`),
/// but with [`failure_body_usage`] — a missing flag in `--non-interactive`
/// is a USAGE failure, not a cancel: no `status:` line, no Display
/// `UserAborted` and with the absent flag as a corrective (never
/// `--resume`). The typed exit code of err is preserved and the title
/// carries the phase in parentheses when known.
pub(crate) fn report_usage_failure(
    ui: &dyn Ui,
    usage: &Usage<'_>,
    err: WizardError,
    vault: Option<&Path>,
) -> u8 {
    let Usage {
        command,
        phase,
        context,
        missing,
        usage: usage_line,
    } = usage;
    let inputs = ReportInputs::capture(vault);
    let masked = inputs.masked();
    let title = match phase {
        Some(phase) => format!("{command}: invalid usage ({})", phase.name()),
        None => format!("{command}: invalid usage"),
    };
    let body = failure_body_usage(
        command,
        missing,
        usage_line,
        context,
        *phase,
        &inputs.log,
        &masked,
    );
    report(ui, &title, body, &masked, &inputs.log, err.exit_code())
}

/// Genuine Cancel (Esc / Ctrl-C in interactive): no one failed, so the panel
/// does not say "failed" or create a log. Returns the code for `UserAborted`.
pub(crate) fn report_cancel(ui: &dyn Ui, command: &str) -> u8 {
    ui.panel(
        "Cancelled",
        &format!("{command}: operation cancelled or unanswered; nothing was modified."),
    );
    WizardError::UserAborted.exit_code()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use tepochcalli::adapters::HeadlessUi;
    use tepochcalli::domain::MenuAction;
    use tepochcalli::ports::MenuView;

    use super::*;

    #[derive(Default)]
    struct CaptureUi {
        panel: RefCell<(String, String)>,
        inner: HeadlessUi,
    }

    impl Ui for CaptureUi {
        fn select(
            &self,
            prompt: &str,
            options: &[&str],
            default_index: usize,
        ) -> Result<usize, WizardError> {
            self.inner.select(prompt, options, default_index)
        }

        fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
            self.inner.input(prompt, default)
        }

        fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
            self.inner.input_secret(prompt)
        }

        fn panel(&self, title: &str, body: &str) {
            *self.panel.borrow_mut() = (title.to_string(), body.to_string());
        }

        fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
            self.inner.menu(view)
        }
    }

    /// M-1: the gate token arrives in the child's stderr and is not in the
    /// vault, so it does not appear in `secrets_from_vault`. Neither panel nor log
    /// can publish it.
    #[test]
    fn report_no_filtra_un_token_hf_del_gate_ni_en_panel_ni_en_log() {
        let dir = tempfile::tempdir().expect("tempdir of the state dir");
        let log = dir.path().join("install.log");
        let token = "hf_aBcDeF1234567890XyZ";
        let body = format!("cause: gate {token}: gate timeout after 900 s\n");
        let ui = CaptureUi::default();
        assert_eq!(report(&ui, "install failed (I2)", body, &[], &log, 46), 46);

        let (_, panel) = ui.panel.borrow().clone();
        assert!(
            !panel.contains(token),
            "token leaked into the panel: {panel}"
        );
        let written = std::fs::read_to_string(&log).expect("log escrito");
        assert!(
            !written.contains(token),
            "token leaked into the log: {written}"
        );
        assert!(panel.contains("[redacted]"), "{panel}");
    }
}
