//! I-3: un SIGINT durante la compensación no puede convertir un timeout (46)
//! en aborto (41) ni afirmar «revertida tras cancelar» si la causa fue un fallo.

const INSTALL_SRC: &str = include_str!("../src/cli/install_lifecycle.rs");

fn section(start: &str, end: &str) -> String {
    let from = INSTALL_SRC
        .find(start)
        .unwrap_or_else(|| panic!("sin inicio {start:?}"));
    let tail = &INSTALL_SRC[from..];
    let to = tail[end.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("sin fin {end:?}"));
    tail[..end.len() + to].to_string()
}

#[test]
fn int_rollback_cause_el_motivo_se_captura_antes_de_deshacer() {
    let run = section("fn run_phases_and_rollback(", "fn announce_rollback(");
    let reason_at = run
        .find("cancel.is_cancelled()")
        .unwrap_or_else(|| panic!("no se captura el motivo antes del rollback:\n{run}"));
    let rollback_at = run
        .find("rollback_install(")
        .expect("el punto único de rollback sigue en run_phases_and_rollback");
    assert!(
        reason_at < rollback_at,
        "leer el token DESPUÉS de deshacer reetiqueta un fallo como cancelación:\n{run}"
    );
    assert!(
        !run[rollback_at..].contains("cancel.is_cancelled()"),
        "`announce_rollback` debe recibir el motivo capturado, no releer el token:\n{run}"
    );
}

#[test]
fn int_rollback_cause_una_senal_tardia_no_reetiqueta_la_salida_de_fase() {
    // I-3 vive en el alcance FASE: el token de prompt ya no está aquí, así
    // que el sondeo tardío se hace tras `run_phases`, antes de compensar.
    let run = section("fn run_phases_and_rollback(", "fn announce_rollback(");
    let phase_at = run
        .find("run_phases(")
        .unwrap_or_else(|| panic!("falta la fase en el alcance:\n{run}"));
    let late_at = run
        .find("code == 0")
        .unwrap_or_else(|| panic!("solo una corrida que iba bien pasa a 41:\n{run}"));
    assert!(
        phase_at < late_at,
        "la señal tardía se sondea DESPUÉS de la fase, no reetiqueta su fallo:\n{run}"
    );
}
