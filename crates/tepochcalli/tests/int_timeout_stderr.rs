//! The real stderr of a hung gate reaches the panel carrier (I-1).
//!
//! The `flow_cli` `TIMEOUT_STATUS` double bypasses `run_inner`, so here
//! the real `StdCommandRunner` is used with a child writing stderr and hanging:
//! only killing the group closes the pipes and allows draining what was written.

use std::time::{Duration, Instant};

use tepochcalli::adapters::StdCommandRunner;
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::WizardError;
use tepochcalli::ports::CommandRunner;

#[cfg(unix)]
#[test]
fn int_timeout_stderr_un_gate_que_cuelga_no_pierde_su_stderr() {
    let cwd = tempfile::tempdir().expect("cwd tempdir");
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

    let stderr = take_timeout_stderr().expect("the gate's stderr travels to the carrier");
    assert!(
        stderr.contains(marker),
        "the panel must show the gate's real cause, not an empty stderr: {stderr:?}"
    );
    let context = format!(
        "{stderr} {}: gate timeout after 900 s",
        WizardError::Timeout
    );
    assert!(
        !context.contains("install phase failed (compensated)"),
        "a timeout does not flatten to a stage failure: {context}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the group kill cuts the wait: {:?}",
        started.elapsed()
    );
}

/// The carrier is single-use: a later run does not inherit the stderr.
#[cfg(unix)]
#[test]
fn int_timeout_stderr_el_portador_se_consume_una_sola_vez() {
    let _ = take_timeout_stderr();
    let cwd = tempfile::tempdir().expect("cwd tempdir");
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
