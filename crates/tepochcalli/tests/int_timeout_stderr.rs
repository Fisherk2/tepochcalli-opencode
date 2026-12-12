//! El stderr real de un gate colgado llega al portador del panel (I-1).
//!
//! El doble `TIMEOUT_STATUS` de `flow_cli` bypasea `run_inner`, así que aquí
//! se usa el `StdCommandRunner` real con un hijo que escribe stderr y cuelga:
//! solo matar al grupo cierra los pipes y permite drenar lo escrito.

use std::time::{Duration, Instant};

use tepochcalli::adapters::StdCommandRunner;
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::WizardError;
use tepochcalli::ports::CommandRunner;

#[cfg(unix)]
#[test]
fn int_timeout_stderr_un_gate_que_cuelga_no_pierde_su_stderr() {
    let cwd = tempfile::tempdir().expect("tempdir del cwd");
    let marker = "gate: conexión HF reiniciada";
    let script = format!("printf '{marker}\\n' >&2; sleep 30");
    let started = Instant::now();
    let got = StdCommandRunner.run_with_timeout(
        "sh",
        &["-c", &script],
        cwd.path(),
        &[],
        Duration::from_millis(300),
    );
    assert_eq!(got, Err(WizardError::Timeout), "plazo vencido tipado");

    let stderr = take_timeout_stderr().expect("el stderr del gate viaja al portador");
    assert!(
        stderr.contains(marker),
        "el panel debe mostrar la causa real del gate, no un stderr vacío: {stderr:?}"
    );
    let context = format!(
        "{stderr} {}: gate timeout after 900 s",
        WizardError::Timeout
    );
    assert!(
        !context.contains("install phase failed (compensated)"),
        "un timeout no se aplana a fallo de fase: {context}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "el kill del grupo corta la espera: {:?}",
        started.elapsed()
    );
}

/// El portador es de un solo uso: una corrida posterior no hereda el stderr.
#[cfg(unix)]
#[test]
fn int_timeout_stderr_el_portador_se_consume_una_sola_vez() {
    let _ = take_timeout_stderr();
    let cwd = tempfile::tempdir().expect("tempdir del cwd");
    let _ = StdCommandRunner.run_with_timeout(
        "sh",
        &["-c", "printf 'segundo gate\\n' >&2; sleep 30"],
        cwd.path(),
        &[],
        Duration::from_millis(200),
    );
    assert!(take_timeout_stderr().is_some());
    assert!(take_timeout_stderr().is_none());
}
