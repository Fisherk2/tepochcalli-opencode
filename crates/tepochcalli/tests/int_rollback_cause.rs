//! I-3: a SIGINT during compensation cannot turn a timeout (46) into an
//! abort (41) nor claim "reverted after cancelling" if the cause was a failure.

const INSTALL_SRC: &str = include_str!("../src/cli/install_lifecycle.rs");

fn section(start: &str, end: &str) -> String {
    let from = INSTALL_SRC
        .find(start)
        .unwrap_or_else(|| panic!("no start {start:?}"));
    let tail = &INSTALL_SRC[from..];
    let to = tail[end.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("no end {end:?}"));
    tail[..end.len() + to].to_string()
}

#[test]
fn int_rollback_cause_el_motivo_se_captura_antes_de_deshacer() {
    let run = section("fn run_phases_and_rollback(", "fn announce_rollback(");
    let reason_at = run
        .find("cancel.is_cancelled()")
        .unwrap_or_else(|| panic!("the reason is not captured before the rollback:\n{run}"));
    let rollback_at = run
        .find("rollback_install(")
        .expect("the single rollback point stays in run_phases_and_rollback");
    assert!(
        reason_at < rollback_at,
        "reading the token AFTER undoing relabels a failure as a cancellation:\n{run}"
    );
    assert!(
        !run[rollback_at..].contains("cancel.is_cancelled()"),
        "`announce_rollback` must receive the captured reason, not re-read the token:\n{run}"
    );
}

#[test]
fn int_rollback_cause_una_senal_tardia_no_reetiqueta_la_salida_de_fase() {
    // I-3 lives in the PHASE scope: the prompt token is no longer here, so
    // the late polling happens after `run_phases`, before compensating.
    let run = section("fn run_phases_and_rollback(", "fn announce_rollback(");
    let phase_at = run
        .find("run_phases(")
        .unwrap_or_else(|| panic!("the phase is missing in the scope:\n{run}"));
    let late_at = run
        .find("code == 0")
        .unwrap_or_else(|| panic!("only a run that was going well goes to 41:\n{run}"));
    assert!(
        phase_at < late_at,
        "the late signal is polled AFTER the phase, it does not relabel its failure:\n{run}"
    );
}
