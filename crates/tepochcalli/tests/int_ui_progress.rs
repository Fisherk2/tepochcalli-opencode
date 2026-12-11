//! Contrato del progreso honesto: la barra usa hitos reales de `Progress`,
//! el cronómetro es real y la ETA solo se muestra si el llamador la declaró.
//! Sin TTY todo son líneas de texto: ni ANSI ni spinner.

use std::cell::Cell;
use std::time::Duration;

use tepochcalli::adapters::ui_progress::{stage_header, stage_line};
use tepochcalli::adapters::{HeadlessUi, TtyUi};
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::{ProgressSpec, Ui};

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
fn progress_run_cancellable_ejecuta_work_en_linea_sin_tocar_el_token() {
    let ui = HeadlessUi::default();
    let cancel = CancelToken::new();
    let ran = Cell::new(false);
    ui.run_cancellable("Descargando", &cancel, &mut || ran.set(true));

    assert!(ran.get(), "el default debe ejecutar `work`");
    assert!(
        !cancel.is_cancelled(),
        "sin respuesta interactiva el token sigue vivo"
    );
}

#[test]
fn progress_tty_run_cancellable_ejecuta_work_en_linea_sin_tocar_el_token() {
    let cancel = CancelToken::new();
    let ran = Cell::new(false);
    TtyUi.run_cancellable("Descargando", &cancel, &mut || ran.set(true));

    assert!(ran.get(), "la costura anidada corre en línea");
    assert!(
        !cancel.is_cancelled(),
        "la UI no dispara cancelación: el token es del llamador"
    );
}

#[test]
fn progress_run_stages_entrega_el_mismo_progress_y_no_cancela() {
    let spec = stage_spec(4, None);
    let cancel = CancelToken::new();
    let observed = Cell::new(None);

    TtyUi.run_stages(&spec, &cancel, &mut |progress| {
        observed.set(Some(progress.done()));
        progress.advance();
        progress.advance();
        assert_eq!(
            progress.done(),
            2,
            "los hitos del trabajo llegan a la barra"
        );
    });

    assert_eq!(
        observed.get(),
        Some(0),
        "el trabajo recibe el contador en cero"
    );
    assert!(!cancel.is_cancelled(), "mostrar progreso no cancela nada");
}

#[test]
fn progress_run_stages_acota_los_hitos_al_total_declarado() {
    let spec = stage_spec(3, Some(Duration::from_secs(6)));
    let cancel = CancelToken::new();
    let mut seen = Vec::new();

    TtyUi.run_stages(&spec, &cancel, &mut |progress| {
        for _ in 0..10 {
            progress.advance();
            seen.push(progress.done());
        }
    });

    assert_eq!(seen.last(), Some(&3), "el décimo avance no pasa del total");
    assert!(
        seen.windows(2).all(|par| par[0] <= par[1]),
        "los hitos nunca retroceden: {seen:?}"
    );
}

#[test]
fn progress_sin_eta_la_linea_dice_eta_dash_y_nunca_un_porcentaje() {
    let spec = stage_spec(6, None);
    let line = stage_line(&spec, 3, Duration::from_secs(4));

    assert!(
        line.contains("ETA —"),
        "sin base no se inventa tiempo: {line}"
    );
    assert!(
        !line.contains('%'),
        "sin total declarado no hay porcentaje: {line}"
    );
    assert!(!line.contains("ETA 00:"), "la ETA no es una cifra: {line}");
    assert!(line.contains("3/6"), "el hito real sigue visible: {line}");
}

#[test]
fn progress_con_eta_la_linea_muestra_la_estimacion_y_el_cronometro() {
    let spec = stage_spec(6, Some(Duration::from_secs(12)));
    let line = stage_line(&spec, 6, Duration::from_secs(125));

    assert!(line.contains("ETA 00:12"), "la ETA es la declarada: {line}");
    assert!(
        line.contains("elapsed 02:05"),
        "el cronómetro usa el tiempo recibido: {line}"
    );
    assert!(line.contains("6/6"), "el último hito se marca: {line}");
}

#[test]
fn progress_la_cabecera_persistente_viaja_en_el_spec_y_llega_al_encabezado() {
    // Corrector 2026-12-10: la cabecera es una Screen de operación
    // completa (marco + intro + scopes + aviso + logs) más el banner.
    let mut spec = stage_spec(2, None);
    let warning = tepochcalli::ports::esc_rollback_warning("0.1.0");
    spec.header = Some(
        tepochcalli::ports::operation_screen(
            "0.1.0",
            None,
            "not configured",
            "/vault",
            "🟣 Change Embedder 🟣",
            "The following files/directories will be replaced and updated:",
            &[".tepochcalli/"],
            &warning,
        )
        .render(),
    );
    spec.banner = "Downloading";

    let header = stage_header(&spec);

    assert!(header.contains("⎡ 🟣 Change Embedder 🟣 ⎦"), "{header}");
    assert!(header.contains("📂 /vault ->"), "{header}");
    assert!(header.contains("  - .tepochcalli/"), "{header}");
    assert!(header.contains(&warning), "{header}");
    assert!(header.contains("[Logs del instalador]"), "{header}");
    assert!(
        header.contains("▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Downloading ▉"),
        "banner de verbo tras la cabecera: {header}"
    );
    assert!(
        !header.contains("== 🟣"),
        "sin envoltura de panel: {header}"
    );
    assert!(!header.contains('\u{1b}'), "sin ANSI en pipe: {header:?}");
}

#[test]
fn progress_las_lineas_son_texto_plano_sin_ansi() {
    let with_eta = stage_spec(2, Some(Duration::from_secs(3)));
    let without_eta = stage_spec(2, None);
    let lines = [
        stage_header(&with_eta),
        stage_line(&with_eta, 1, Duration::from_secs(1)),
        stage_header(&without_eta),
        stage_line(&without_eta, 1, Duration::from_secs(1)),
    ];

    for line in &lines {
        assert!(!line.contains('\u{1b}'), "sin TTY, cero ANSI: {line:?}");
        assert!(
            !line.contains('\r'),
            "sin TTY, ni retornos de carro: {line:?}"
        );
    }
}
