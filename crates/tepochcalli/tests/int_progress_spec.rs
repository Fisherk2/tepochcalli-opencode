//! T20 — progreso por hitos: el contador `Progress` avanza de 0 a `steps`, se
//! acota al total y el trabajo corre en línea mientras la barra está activa.

use std::cell::Cell;

use tepochcalli::adapters::{HeadlessUi, TtyUi};
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::{
    advance_active_stage, has_active_progress, set_active_progress, Progress, ProgressSpec, Ui,
};

fn stage_spec(steps: usize, eta: Option<std::time::Duration>) -> ProgressSpec {
    ProgressSpec {
        title: "Cambiando embedder".to_string(),
        steps,
        eta,
    }
}

#[test]
fn int_progress_spec_el_default_del_puerto_ejecuta_el_trabajo_sin_pantalla() {
    let ui = HeadlessUi::default();
    let spec = stage_spec(6, None);
    let cancel = CancelToken::new();
    let ran = Cell::new(false);

    ui.run_stages(&spec, &cancel, &mut |progress| {
        progress.advance();
        ran.set(true);
    });

    assert!(ran.get(), "el default no-op corre el trabajo en línea");
    assert!(
        !cancel.is_cancelled(),
        "la UI por defecto no dispara cancelación"
    );
}

#[test]
fn int_progress_spec_el_gate_anidado_corre_en_linea_con_la_barra_activa() {
    // El gate llama a `run_cancellable` DENTRO de `run_stages`: con la barra
    // exterior activa, esa pantalla en línea no debe tocar el progreso ni el
    // token; solo el hito anidado cuenta.
    let progress = Progress::new(7);
    set_active_progress(Some(&progress));
    assert!(has_active_progress());
    advance_active_stage();
    assert_eq!(
        progress.done(),
        1,
        "el hito anidado cuenta en la barra activa"
    );
    let mut ran = false;
    TtyUi.run_cancellable(
        "Descargando modelo de embeddings",
        &CancelToken::new(),
        &mut || ran = true,
    );
    set_active_progress(None);
    assert!(ran, "el trabajo del gate corre aunque la UI sea en línea");
    assert!(!has_active_progress(), "el guard se limpia al terminar");

    // El hito anidado (gate del install / scope del desinstall) solo cuenta
    // mientras hay una corrida con barra; fuera de ella es no-op.
    advance_active_stage();
    assert_eq!(
        progress.done(),
        1,
        "sin barra activa no se inventan hitos (sigue el único aviso de arriba)"
    );
}
