//! Ciclo de vida del install (split de `install.rs`, S3): primer write,
//! compensación V-18 y reporte del rollback. `install.rs` conserva el
//! composition root (flags, gates, destino); aquí vive lo que corre DESPUÉS
//! de la preparación, tal como anticipaba la cabecera de `install.rs`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    ensure_vault_dir, home_view, installed_version, rollback_install, InstallSnapshot,
    RollbackReport,
};
use tepochcalli::domain::{CancelToken, VaultPath, WizardError};
use tepochcalli::ports::{set_active_progress, ProgressSpec, Ui};

use super::install::PreparedInstall;
use super::install_phases::run_phases;
use super::report::report_failure;

/// R-offline-3 (T15): huella read-only del vault ANTES del primer write.
pub(crate) fn capture_and_ensure(
    ui: &dyn tepochcalli::ports::Ui,
    raw: &str,
    stderr: &mut dyn std::io::Write,
    prompt: &CancelToken,
    prompt_guard: &mut Option<SigintGuard>,
) -> Result<(VaultPath, InstallSnapshot), u8> {
    // Un config/fichero vivo ilegible aborta AQUÍ, antes del primer write:
    // sin snapshot no hay rollback fiable y el rollback no puede borrar lo
    // que el snapshot no pudo leer.
    let snapshot = match InstallSnapshot::capture(Path::new(raw)) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            return Err(report_failure(
                ui,
                None,
                "install: could not read the previous vault state",
                err,
                None,
            ))
        }
    };
    // Alcance prompt: un Ctrl+C apenas antes del primer write no toca nada.
    if prompt.is_cancelled() {
        return Err(WizardError::UserAborted.exit_code());
    }
    match ensure_vault_dir(Path::new(raw)) {
        Ok(path) => Ok((path, snapshot)),
        Err(err) => {
            // Orden: causa (panel tipado) → estado MEDIDO del rollback → exit.
            // El panel se emite SIEMPRE: sin causa, el 42 no explica nada.
            let code = report_failure(ui, None, "install: vault directory failed", err, None);
            // V-18 aplica también aquí: retirar el guard antes de compensar
            // deja el manejador por omisión para una salida forzada.
            drop(prompt_guard.take());
            allow_forced_exit(stderr);
            if !compensate_and_announce(ui, stderr, Path::new(raw), &snapshot, false) {
                return Err(WizardError::PhaseFailed.exit_code());
            }
            Err(code)
        }
    }
}

/// V-18: `signal-hook` mantiene su handler global aunque se dropee el guard,
/// así que un SIGINT sin acción registrada se DESCARTA. Registrar el shutdown
/// condicional devuelve al usuario la salida forzada (130, como SIGINT).
pub(crate) fn allow_forced_exit(stderr: &mut dyn std::io::Write) {
    let forced = Arc::new(AtomicBool::new(true));
    if signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        Arc::clone(&forced),
    )
    .is_err()
    {
        // Sin registro, un segundo SIGINT se descarta: el aviso no puede
        // prometer una salida que no existe.
        let _ = writeln!(
            stderr,
            "install: warning: could not register the forced V-18 exit"
        );
    }
}

/// Una línea de anuncio: a la consola (stderr) y, con el mismo texto, al
/// log de la corrida (S2: el archivo no debe acabar en «stage failed»).
fn emit(stderr: &mut dyn std::io::Write, line: &str) {
    let _ = writeln!(stderr, "{line}");
    log_milestone(line);
}

/// V-18: aviso ANTES de la compensación. Disuade de interrumpir, pero no lo
/// impide: una salida forzada a mitad puede dejar restos y no se promete lo
/// contrario en ese camino.
pub(crate) fn cancel_notice(stderr: &mut dyn std::io::Write) {
    emit(
        stderr,
        "install: do not close the terminal during compensation (V-18)",
    );
}

/// Alcance FASE (I1–I5): el token se comparte con la UI, los gates y el
/// watcher de `kill_group`. El guard se retira ANTES de V-18: el aviso se
/// imprime primero y un segundo SIGINT permite la salida forzada (decisión
/// del dueño 2026-12-02), con el riesgo de restos que el aviso disuade.
pub(crate) fn run_phases_and_rollback(
    prepared: &PreparedInstall,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let cancel = CancelToken::new();
    let sigint = SigintGuard::new(&cancel);
    let mut code = run_phases(
        &prepared.vault,
        &prepared.payload,
        prepared.flags.clone(),
        prepared.ui.as_ref(),
        stdout,
        stderr,
        &cancel,
    );
    // I-3: una señal tardía no reetiqueta un fallo de fase ya decidido.
    if code == 0 && cancel.is_cancelled() {
        code = WizardError::UserAborted.exit_code();
    }
    // V-18 (decisión del dueño 2026-12-02): el guard de fase se retira ANTES
    // de compensar; un segundo SIGINT llega al manejador por omisión y puede
    // terminar la aplicación. El aviso disuade, pero no impide la salida.
    drop(sigint);
    allow_forced_exit(stderr);

    // La evidencia de escritura decide si un 41 compensa (ADR-019: «vault
    // byte-idéntico» solo vale si no se escribió nada). Esc en V-10 sale 41
    // sin rollback; Esc tras I1 (V-19 incluida) compensa.
    let wrote = prepared.snapshot.wrote_phases(prepared.vault.as_path());
    if cancel.should_compensate(code, wrote) {
        // El motivo se captura ANTES del rollback (I-3): un Ctrl+C durante la
        // compensación no puede decir «revertida tras cancelar» cuando la
        // fase ya había fallado con otro código.
        let cancelled = cancel.is_cancelled() && code == WizardError::UserAborted.exit_code();
        if !compensate_and_announce(
            prepared.ui.as_ref(),
            stderr,
            prepared.vault.as_path(),
            &prepared.snapshot,
            cancelled,
        ) {
            // P0-1: no se afirma lo que no se midió; si quedan restos, se
            // devuelve el código de fase fallida, no el del fallo original.
            return WizardError::PhaseFailed.exit_code();
        }
    }
    code
}

/// Compensación V-18 compartida por `run_phases_and_rollback` y
/// `capture_and_ensure`: aviso → pantalla V‑18 PREDICHA bajo la barra (entra
/// ANTES de compensar, con cronómetro vivo y avance por bloque) → rollback
/// medido → reporte MEDIDO. Devuelve `false` si quedan restos; el llamador
/// decide el 42. La barra de rollback es la ÚNICA durante la compensación:
/// sin ella, un borrado largo parecía un cuelgue con la barra congelada.
fn compensate_and_announce(
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    vault: &Path,
    snapshot: &InstallSnapshot,
    cancelled: bool,
) -> bool {
    cancel_notice(stderr);
    let plan = snapshot.restore_plan(vault);
    let screen = tepochcalli::adapters::ui_wizard::rollback_screen(&home_view(vault), &plan);
    let spec = ProgressSpec {
        title: "Rollback (V-18)".to_string(),
        steps: plan.len().max(1),
        eta: None,
        stage: None,
        header: Some(screen.render()),
        banner: "Rollback",
    };
    let cancel = CancelToken::new();
    let mut report: Option<RollbackReport> = None;
    ui.run_stages(&spec, &cancel, &mut |progress| {
        set_active_progress(Some(progress));
        progress.set_stage(Some("Rollback"));
        report = Some(rollback_install(vault, snapshot));
        set_active_progress(None);
    });
    let report = report.unwrap_or_default();
    announce_rollback(stderr, vault, cancelled, &report)
}

/// Escribe el resultado MEDIDO del rollback (P0-1). Devuelve `true` cuando no
/// quedó ningún resto; `preserved` nunca cuenta como resto. `elapsed_ms` va
/// primero para que una compensación larga deje de parecer un cuelgue.
pub(crate) fn announce_rollback(
    stderr: &mut dyn std::io::Write,
    vault: &Path,
    cancelled: bool,
    report: &RollbackReport,
) -> bool {
    let RollbackReport {
        compensated,
        leftovers,
        preserved,
        elapsed_ms,
        error,
    } = report;
    // V-18 entra limpia con el bloque común; la lista de restaurados es la
    // evidencia MEDIDA del rollback, no una promesa (P0-1). F10: clear
    // antes de reescribirla — la pantalla del plan ya se pintó como
    // cabecera del rollback y no debe quedar duplicada en pantalla.
    let screen = tepochcalli::adapters::ui_wizard::rollback_screen(&home_view(vault), compensated);
    let rendered = screen.render();
    tepochcalli::ports::clear_screen();
    let _ = writeln!(stderr, "{rendered}");
    for line in rendered.lines() {
        log_milestone(line);
    }
    emit(
        stderr,
        &format!("install: rollback elapsed_ms={elapsed_ms}"),
    );
    if cancelled && installed_version(vault).is_none() {
        let target = std::path::absolute(vault).unwrap_or_else(|_| vault.to_path_buf());
        emit(
            stderr,
            &format!(
                "install: reverted after cancel — inspect {}",
                target.display()
            ),
        );
    }
    if !compensated.is_empty() {
        emit(
            stderr,
            &format!("install: undone: {}", compensated.join(", ")),
        );
    }
    if let Some(err) = error {
        emit(stderr, &format!("install: error while undoing: {err}"));
    }
    if !preserved.is_empty() {
        emit(stderr, &format!("install: kept {}", preserved.join(", ")));
    }
    if leftovers.is_empty() {
        emit(
            stderr,
            "install: rollback applied — the vault is as it was (verified)",
        );
        true
    } else {
        emit(
            stderr,
            &format!(
                "install: rollback INCOMPLETE — leftovers remain: {}",
                leftovers.join(", ")
            ),
        );
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{announce_rollback, RollbackReport};

    fn report(compensated: &[&str], error: Option<&str>) -> RollbackReport {
        RollbackReport {
            compensated: compensated.iter().map(|s| (*s).to_string()).collect(),
            leftovers: Vec::new(),
            preserved: Vec::new(),
            elapsed_ms: 1,
            error: error.map(str::to_string),
        }
    }

    #[test]
    fn un_fallo_de_fase_no_se_afirma_revertido_tras_cancelar() {
        let vault = tempfile::tempdir().expect("tempdir del vault");
        let mut stderr = Vec::new();
        assert!(announce_rollback(
            &mut stderr,
            vault.path(),
            false,
            &report(&[], None)
        ));
        let text = String::from_utf8(stderr).expect("utf-8");
        assert!(
            !text.contains("reverted after cancel"),
            "sin motivo de cancelación no se afirma: {text}"
        );
        assert!(text.contains("rollback applied"), "{text}");
    }

    /// S2: cada línea del anuncio llega también al log de la corrida, con
    /// el mismo texto que vio la consola (pid 47: único en esta suite).
    #[test]
    fn el_anuncio_de_rollback_queda_en_el_log_de_la_corrida() {
        use tepochcalli::application::failure::{begin_run_log_in, end_run_log, run_log_path_in};

        let vault = tempfile::tempdir().expect("tempdir del vault");
        let dir = tempfile::tempdir().expect("tempdir del log");
        end_run_log();
        begin_run_log_in(dir.path(), 47);
        let mut stderr = Vec::new();
        assert!(announce_rollback(
            &mut stderr,
            vault.path(),
            false,
            &report(&["I1"], None)
        ));
        end_run_log();

        let body =
            std::fs::read_to_string(run_log_path_in(dir.path(), 47)).expect("log de la corrida");
        assert!(body.contains("install: rollback elapsed_ms=1"), "{body}");
        assert!(body.contains("install: undone: I1"), "{body}");
        assert!(body.contains("rollback applied"), "{body}");
    }

    #[test]
    fn un_error_de_compensacion_tiene_su_propia_clave() {
        let vault = tempfile::tempdir().expect("tempdir del vault");
        let mut stderr = Vec::new();
        assert!(announce_rollback(
            &mut stderr,
            vault.path(),
            false,
            &report(&["I1"], Some("permission denied"))
        ));
        let text = String::from_utf8(stderr).expect("utf-8");
        assert!(text.contains("install: undone: I1"), "{text}");
        assert!(
            !text.contains("undone: error while undoing"),
            "el error no es una fase deshecha: {text}"
        );
        assert!(
            text.contains("install: error while undoing: permission denied"),
            "{text}"
        );
    }
}
