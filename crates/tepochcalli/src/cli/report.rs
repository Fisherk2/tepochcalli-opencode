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

/// Lo que los tres informes de fallo piden por igual: los secretos a redactar
/// del vault (si se conoce) y el log bajo el state dir de esta corrida.
struct ReportInputs {
    secrets: Vec<String>,
    log: PathBuf,
}

impl ReportInputs {
    fn capture(vault: Option<&Path>) -> Self {
        let secrets: Vec<String> = vault.map(secrets_from_vault).unwrap_or_default();
        // S7 M-1: punto común de los tres informes de fallo (install, mantenimiento, uso): anota la clave viva para el escritor del log.
        tepochcalli::adapters::logging::note_secrets(
            &secrets.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        Self {
            secrets,
            // El log abierto al arrancar (install) manda: es el que ya lleva
            // los hitos. Los comandos de mantenimiento no lo abren y estrenan
            // el `run-<pid>.log` de la corrida (S7).
            log: current_run_log()
                .unwrap_or_else(|| run_log_path_in(&state_dir(), std::process::id())),
        }
    }

    fn masked(&self) -> Vec<&str> {
        self.secrets.iter().map(String::as_str).collect()
    }
}

/// T17 failure exit (reindex/uninstall): same shared `report()` shape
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
    // Deliberadamente NO usa `failure_body`: ése añade `retry: tepochcalli
    // install --resume`, y `e2e_failure_panel` fija que un fallo de
    // mantenimiento no ofrece el reintento de install (la acción es otra).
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
    // Una sola pasada de redacción explícita: el cuerpo redactado alimenta
    // el log (con el título delante) y el panel. `redact` es idempotente y
    // el título es texto fijo sin secretos, así los bytes no cambian. El log
    // pasa además — solo él — por el gate S7 del writer (`scrub_line` dentro
    // de `write_failure_log`), que tapa patrones cortos que el panel conserva.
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

/// Lo que un fallo de uso necesita contar: el comando, la fase (si se
/// conoce) y el correctivo (flag ausente + ejemplo de uso).
pub(crate) struct Usage<'a> {
    pub command: &'a str,
    pub phase: Option<Stage>,
    pub context: &'a str,
    pub missing: &'a str,
    pub usage: &'a str,
}

/// Usage-failure exit (#10b, P0-2): mismo esqueleto compartido que
/// [`report_failure`] (log redactado bajo el state dir + panel vía el puerto
/// `Ui`), pero con [`failure_body_usage`] — un flag ausente en
/// `--non-interactive` es un fallo de USO, no una cancelación: sin línea
/// `estado:`, sin el Display de `UserAborted` y con el flag ausente como
/// correctivo (nunca `--resume`). El código de salida tipado del err se
/// conserva y el título lleva la fase entre paréntesis cuando se conoce.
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

/// Cancelación genuina (Esc / Ctrl-C en interactivo): nadie falló, así que el
/// panel no dice «failed» ni inventa un log. Devuelve el código de
/// `UserAborted`.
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

    /// M-1: el token del gate llega en el stderr del hijo y no está en el
    /// vault, así que no aparece en `secrets_from_vault`. Ni panel ni log
    /// pueden publicarlo.
    #[test]
    fn report_no_filtra_un_token_hf_del_gate_ni_en_panel_ni_en_log() {
        let dir = tempfile::tempdir().expect("tempdir del state dir");
        let log = dir.path().join("install.log");
        let token = "hf_aBcDeF1234567890XyZ";
        let body = format!("cause: gate {token}: gate timeout after 900 s\n");
        let ui = CaptureUi::default();
        assert_eq!(report(&ui, "install failed (I2)", body, &[], &log, 46), 46);

        let (_, panel) = ui.panel.borrow().clone();
        assert!(
            !panel.contains(token),
            "token filtrado en el panel: {panel}"
        );
        let written = std::fs::read_to_string(&log).expect("log escrito");
        assert!(
            !written.contains(token),
            "token filtrado en el log: {written}"
        );
        assert!(panel.contains("[redacted]"), "{panel}");
    }
}
