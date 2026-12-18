//! Install life cycle (split of `install.rs`, S3): first write, V-18
//! compensation and rollback reporting. `install.rs` preserves the root
//! composition (flags, gates, destination); Here is what runs AFTER
//! preparation, just as the `install.rs` header anticipated.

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

/// R-offline-3 (T15): read-only fingerprint of the vault BEFORE the
/// first write.
pub(crate) fn capture_and_ensure(
    ui: &dyn tepochcalli::ports::Ui,
    raw: &str,
    stderr: &mut dyn std::io::Write,
    prompt: &CancelToken,
    prompt_guard: &mut Option<SigintGuard>,
) -> Result<(VaultPath, InstallSnapshot), u8> {
    // An unreadable config/live file aborts HERE, before the first write:
    // without snapshot there is no reliable rollback and rollback cannot
    // erase what the snapshot could not read.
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
    // Scope prompt: a Ctrl+C just before the first write does not touch
    // anything.
    if prompt.is_cancelled() {
        return Err(WizardError::UserAborted.exit_code());
    }
    match ensure_vault_dir(Path::new(raw)) {
        Ok(path) => Ok((path, snapshot)),
        Err(err) => {
            // Order: cause (typed panel) → MEASURED rollback status → exit.
            // The panel is ALWAYS issued: without cause, 42 explains nothing.
            let code = report_failure(ui, None, "install: vault directory failed", err, None);
            // V-18 applies here too: removing the guard before compensating
            // leaves the default handler for a forced exit.
            drop(prompt_guard.take());
            allow_forced_exit(stderr);
            if !compensate_and_announce(ui, stderr, Path::new(raw), &snapshot, false) {
                return Err(WizardError::PhaseFailed.exit_code());
            }
            Err(code)
        }
    }
}

/// V-18: `signal-hook` keeps its global handler even if the guard is dropped,
/// so a SIGINT with no registered action is DISCARDED. Registering the
/// conditional shutdown returns the forced exit (130, like SIGINT) to the
/// user.
pub(crate) fn allow_forced_exit(stderr: &mut dyn std::io::Write) {
    let forced = Arc::new(AtomicBool::new(true));
    if signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        Arc::clone(&forced),
    )
    .is_err()
    {
        // Without registration, a second SIGINT is discarded: the
        // warning cannot promise output that does not exist.
        let _ = writeln!(
            stderr,
            "install: warning: could not register the forced V-18 exit"
        );
    }
}

/// An announcement line: to the console (stderr) and, with the same
/// text, to the run log (S2: the file must not end in "stage failed").
fn emit(stderr: &mut dyn std::io::Write, line: &str) {
    let _ = writeln!(stderr, "{line}");
    log_milestone(line);
}

/// V-18: notice BEFORE compensation. It discourages interruption, but it
/// does not prevent it: a forced exit halfway through can leave remains and
/// the opposite is not promised on that path.
pub(crate) fn cancel_notice(stderr: &mut dyn std::io::Write) {
    emit(
        stderr,
        "install: do not close the terminal during compensation (V-18)",
    );
}

/// PHASE Scope (I1–I5): The token is shared with the UI, gates, and
/// `kill_group` watcher. The guard leaves BEFORE V-18: the notice is
/// printed first and a second SIGINT allows forced departure (owner
/// decision 2026-12-02), with the risk of debris that the notice deters.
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
    // I-3: A late signal does not relabel an already decided phase
    // fault.
    if code == 0 && cancel.is_cancelled() {
        code = WizardError::UserAborted.exit_code();
    }
    // V-18 (owner decision 2026-12-02): phase guard removed BEFORE
    // compensating; a second SIGINT reaches the default handler and can
    // terminate the application. The warning deters, but does not prevent
    // departure.
    drop(sigint);
    allow_forced_exit(stderr);

    // The write evidence decides whether a 41 pays (ADR-019: "vault
    // byte-identical" only counts if nothing was written). Esc on V-10
    // comes out 41 without rollback; Esc after I1 (V-19 included)
    // compensates.
    let wrote = prepared.snapshot.wrote_phases(prepared.vault.as_path());
    if cancel.should_compensate(code, wrote) {
        // The reason is captured BEFORE the rollback (I-3): a Ctrl+C during
        // offset cannot say "rollback after abort" when the phase had already
        // failed with other code.
        let cancelled = cancel.is_cancelled() && code == WizardError::UserAborted.exit_code();
        if !compensate_and_announce(
            prepared.ui.as_ref(),
            stderr,
            prepared.vault.as_path(),
            &prepared.snapshot,
            cancelled,
        ) {
            // P0-1: what was not measured is not stated; If there are
            // traces left, the failed phase code is returned, not the
            // original failure code.
            return WizardError::PhaseFailed.exit_code();
        }
    }
    code
}

/// V-18 compensation shared by `run_phases_and_rollback` and
/// `capture_and_ensure`: warning → PREDICTED V-18 screen under the bar
/// (enters BEFORE compensation, with live timer and progress per block) →
/// measured rollback → MEASURED report. Returns `false` if remnants remain;
/// the caller decides 42. The rollback bar is the ONLY one during clearing:
/// without it, a long erase looked like a hang with the bar frozen.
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

/// Writes the MEASURED result of the rollback (P0-1). Returns `true` when
/// there are no remainders left; `preserved` never counts as remainder.
/// `elapsed_ms` goes first so that a long offset stops looking like a hang.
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
    // V-18 enters clean with the common block; the restored list is
    // MEASURED evidence of the rollback, not a promise (P0-1). F10: clear
    // before rewriting — the plan screen has already been painted as the
    // rollback header and should not be duplicated on the screen.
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
