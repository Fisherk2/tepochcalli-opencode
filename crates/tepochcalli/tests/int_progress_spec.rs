//! T20 — progreso por hitos sobre la barra real: `Progress::done()` acota,
//! los hitos son monótonos y la ETA no se inventa cuando no hay declaración.

use std::cell::Cell;
use std::time::Duration;

use tepochcalli::adapters::ui_progress::stage_line;
use tepochcalli::adapters::HeadlessUi;
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::{
    advance_active_stage, has_active_progress, set_active_progress, Progress, ProgressSpec, Ui,
};

fn stage_spec(steps: usize, eta: Option<Duration>) -> ProgressSpec {
    ProgressSpec {
        title: "Cambiando embedder".to_string(),
        steps,
        eta,
        stage: Some("C"),
        header: None,
        banner: "",
    }
}

#[test]
fn progress_seis_hitos_monotonos_llenan_la_barra_en_el_ultimo() {
    let spec = stage_spec(6, Some(Duration::from_secs(12)));
    let progress = Progress::new(spec.steps);
    let mut counts = Vec::new();

    for _ in 0..=6 {
        let line = stage_line(&spec, progress.done(), Duration::ZERO);
        let done = progress.done();
        assert!(
            line.contains(&format!("{done}/6")),
            "el hito {done} debe mostrarse tal cual: {line}"
        );
        counts.push(done);
        progress.advance();
    }

    assert!(
        counts.windows(2).all(|par| par[0] <= par[1]),
        "la barra nunca retrocede: {counts:?}"
    );
    assert_eq!(counts.last(), Some(&6), "el sexto hito llena la barra");
    assert_eq!(progress.done(), 6, "advance() se acota al total");
}

#[test]
fn progress_sin_estimacion_declarada_la_eta_es_literal_y_no_hay_porcentaje() {
    let spec = stage_spec(6, None);
    let progress = Progress::new(spec.steps);
    let line = stage_line(&spec, progress.done(), Duration::ZERO);

    assert!(
        line.contains("ETA —"),
        "sin base no se inventa tiempo: {line}"
    );
    assert!(!line.contains('%'), "cero porcentajes inventados: {line}");
    assert!(!line.contains("ETA 00:"), "ninguna cifra de ETA: {line}");
}

#[test]
fn progress_la_eta_declarada_y_el_cronometro_inyectado_van_en_la_misma_linea() {
    let spec = stage_spec(6, Some(Duration::from_secs(12)));
    let line = stage_line(&spec, 3, Duration::from_secs(125));

    assert!(
        line.contains("ETA 00:12"),
        "la ETA viene del llamador: {line}"
    );
    assert!(
        line.contains("elapsed 02:05"),
        "el cronómetro es el tiempo recibido: {line}"
    );
    assert!(
        line.find("elapsed")
            .is_some_and(|clock| line.find("ETA").is_some_and(|eta| eta > clock)),
        "ETA a la derecha del cronómetro: {line}"
    );
}

#[test]
fn progress_la_linea_plana_no_tiene_escape_ansi_ni_spinner() {
    let spec = stage_spec(3, None);
    let line = stage_line(&spec, 2, Duration::from_secs(1));

    assert!(!line.contains('\u{1b}'), "texto plano: {line:?}");
    let first = line.chars().next().expect("línea no vacía");
    assert!(
        !matches!(first, '|' | '/' | '-' | '\\' | '⠋' | '⠙'),
        "sin spinner fuera del TTY: {line}"
    );
}

#[test]
fn progress_el_default_del_puerto_ejecuta_el_trabajo_sin_pantalla() {
    let ui = HeadlessUi::default();
    let spec = stage_spec(6, None);
    let cancel = CancelToken::new();
    let ran = Cell::new(false);

    ui.run_stages(&spec, &cancel, &mut |progress| {
        progress.advance();
        ran.set(true);
    });

    assert!(ran.get(), "el default corre el trabajo en línea");
    assert!(!cancel.is_cancelled(), "la UI por defecto no cancela");
}

#[test]
fn progress_el_gate_anidado_corre_en_linea_con_la_barra_activa() {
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
    tepochcalli::adapters::TtyUi.run_cancellable(
        "Descargando modelo de embeddings",
        &CancelToken::new(),
        &mut || ran = true,
    );
    set_active_progress(None);
    assert!(ran, "el gate corre aunque no haya pantalla");
    assert!(!has_active_progress(), "el guard se limpia al terminar");

    advance_active_stage();
    assert_eq!(progress.done(), 1, "fuera de la barra no se inventan hitos");
}
