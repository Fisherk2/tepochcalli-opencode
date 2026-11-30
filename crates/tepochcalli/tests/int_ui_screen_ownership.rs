//! T1 — un único dueño de la terminal en F6: con la barra activa el watcher
//! pinta y lee; `select`/`input`/`panel` delegan en él sin abrir un segundo
//! prompt ni una segunda pantalla. Sin barra, el comportamiento en línea
//! (`dialoguer`) sigue intacto.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::helpers::buffer_text;
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;

use tepochcalli::adapters::{ui_ratatui, TtyUi};
use tepochcalli::domain::failure::failure_body;
use tepochcalli::domain::{CancelToken, Phase, WizardError};
use tepochcalli::ports::{
    advance_active_stage, has_active_dialog, has_active_progress, set_active_dialog,
    set_active_progress, Dialog, DialogHandle, DialogKey, DialogOutcome, Progress, ProgressSpec,
    Ui,
};

fn stage_spec() -> ProgressSpec {
    ProgressSpec {
        title: "Instalando".to_string(),
        steps: 7,
        eta: None,
    }
}

fn dialog_frame(handle: &DialogHandle, tick: u64) -> Buffer {
    let spec = stage_spec();
    let progress = Progress::new(spec.steps);
    let mut terminal = Terminal::new(TestBackend::new(90, 24)).expect("in-memory test backend");
    terminal
        .draw(|frame| {
            ui_ratatui::render_stages_with_dialog(
                frame,
                &spec,
                &progress,
                Duration::ZERO,
                tick,
                handle.snapshot().as_ref(),
            )
        })
        .expect("draw into the test buffer");
    terminal.backend().buffer().clone()
}

#[test]
fn int_ui_screen_ownership_con_barra_activa_no_hay_un_segundo_dueño() {
    // Espejo de int_progress_spec.rs:161-184: el gate cede el frame con la
    // barra activa y el hito anidado cuenta en el contador exterior.
    let handle = Arc::new(DialogHandle::default());
    let progress = Progress::new(7);
    set_active_progress(Some(&progress));
    set_active_dialog(Some(&handle));
    assert!(has_active_progress());
    assert!(has_active_dialog(), "el watcher publicó su diálogo");
    advance_active_stage();
    assert_eq!(progress.done(), 1);

    let mut gate_ran = false;
    ui_ratatui::run_progress("Descargando modelo", &CancelToken::new(), &mut || {
        gate_ran = true
    });
    assert!(gate_ran, "el gate corre sin tomar una segunda pantalla");

    // `select` responde desde el watcher: bajo cargo test no hay TTY, así que
    // un `dialoguer::Select` devolvería `UserAborted`. La respuesta tipada
    // prueba que no se abrió un segundo prompt.
    let ui = TtyUi;
    let cancel = CancelToken::new();
    let picked = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let request = handle
                .wait_for_request()
                .expect("el watcher ve la petición");
            assert!(matches!(request, Dialog::Select { .. }));
            handle.handle(DialogKey::Next, &cancel);
            handle.handle(DialogKey::Confirm, &cancel);
        });
        let picked = ui.select("Embedding provider", &["MiniLM", "bge-m3"], 0);
        watcher.join().expect("watcher");
        picked
    });
    assert_eq!(
        picked.expect("respuesta tipada"),
        1,
        "↓ + Enter elige bge-m3"
    );

    // `input` y `panel` también ceden el TTY al watcher.
    let typed = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let request = handle.wait_for_request().expect("el watcher ve el texto");
            assert!(matches!(request, Dialog::Input { .. }));
            for ch in "hf-id".chars() {
                handle.handle(DialogKey::Char(ch), &cancel);
            }
            handle.handle(DialogKey::Confirm, &cancel);
        });
        let typed = ui.input("HF id", None);
        watcher.join().expect("watcher");
        typed
    });
    assert_eq!(typed.expect("respuesta tipada"), "hf-id");

    let mut notice_frame = String::new();
    std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let request = handle
                .wait_for_request()
                .expect("el watcher ve el aviso del panel");
            assert!(
                matches!(request, Dialog::Notice { .. }),
                "el panel se pinta en el frame, no se escribe en el TTY: {request:?}"
            );
            notice_frame = buffer_text(&dialog_frame(&handle, 0));
            assert!(
                handle.handle(DialogKey::Confirm, &cancel),
                "Enter debe acusar recibo del aviso"
            );
        });
        ui.panel("E_MODEL_INVALID", "vuelve al menú");
        watcher.join().expect("watcher");
    });
    assert!(
        notice_frame.contains("E_MODEL_INVALID"),
        "el aviso estuvo visible en el frame antes del ack:\n{notice_frame}"
    );
    assert!(
        handle.snapshot().is_none(),
        "el ack retira el aviso del frame"
    );

    handle.clear();
    set_active_dialog(None);
    set_active_progress(None);
    assert!(!has_active_progress(), "el guard se limpia al terminar");
    assert!(!has_active_dialog());
    assert!(handle.snapshot().is_none(), "no queda estado de diálogo");
}

#[test]
fn int_ui_screen_ownership_la_seleccion_se_pinta_y_una_tecla_del_watcher_responde() {
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Select {
        prompt: "Embedding provider".to_string(),
        options: vec!["MiniLM".to_string(), "bge-m3".to_string()],
        cursor: 0,
    });

    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(
        text.contains("Embedding provider"),
        "prompt en la zona central:\n{text}"
    );
    assert!(
        text.contains("› MiniLM"),
        "fila preseleccionada visible:\n{text}"
    );
    assert!(text.contains("bge-m3"), "segunda opción ofrecida:\n{text}");

    assert!(
        handle.handle(DialogKey::Next, &cancel),
        "↓ la consume el watcher"
    );
    let text = buffer_text(&dialog_frame(&handle, 1));
    assert!(
        text.contains("› bge-m3"),
        "el cursor sigue la tecla:\n{text}"
    );

    assert!(
        handle.handle(DialogKey::Confirm, &cancel),
        "Enter la consume el watcher"
    );
    assert_eq!(handle.wait(), DialogOutcome::Index(1), "respuesta tipada");
    assert!(handle.snapshot().is_none(), "el frame vuelve a la barra");
    assert!(!cancel.is_cancelled(), "elegir no cancela la instalación");
}

#[test]
fn int_ui_screen_ownership_esc_y_ctrl_c_abortan_y_limpian_el_estado() {
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();

    assert!(ui_ratatui::is_cancel_key(KeyCode::Esc, KeyModifiers::NONE));
    assert!(ui_ratatui::is_cancel_key(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL
    ));

    handle.request(Dialog::Select {
        prompt: "Embedding provider".to_string(),
        options: vec!["MiniLM".to_string()],
        cursor: 0,
    });
    assert!(handle.handle(DialogKey::Cancel, &cancel));
    assert!(cancel.is_cancelled(), "la cancelación sigue compartida");
    assert_eq!(handle.wait(), DialogOutcome::Aborted);
    assert!(
        handle.snapshot().is_none(),
        "Esc limpia el estado del frame"
    );

    // Salida del watcher con una petición pendiente: nadie se queda esperando.
    let cancel_2 = CancelToken::new();
    handle.request(Dialog::Input {
        prompt: "HF id".to_string(),
        value: String::new(),
        secret: false,
    });
    handle.clear();
    assert_eq!(
        handle.wait(),
        DialogOutcome::Aborted,
        "clear despierta a select"
    );
    assert!(handle.snapshot().is_none());
    assert!(
        !cancel_2.is_cancelled(),
        "clear del watcher no inventa cancelación"
    );
}

#[test]
fn int_ui_screen_ownership_input_secret_no_hace_eco_del_valor_bajo_el_watcher() {
    const SECRET: &str = "sk-NO-ECO-9f3a7b";
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    let progress = Progress::new(7);
    set_active_progress(Some(&progress));
    set_active_dialog(Some(&handle));

    // Los frames se recogen en el watcher y se asertan en la hebra principal:
    // un fallo allí no debe dejar a `input_secret` esperando una respuesta.
    let mut frames: Vec<String> = Vec::new();
    let answered = std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            let request = handle
                .wait_for_request()
                .expect("el watcher ve la petición");
            assert!(
                matches!(request, Dialog::Input { secret: true, .. }),
                "input_secret debe pedir un diálogo sin eco: {request:?}"
            );
            for ch in SECRET.chars() {
                assert!(handle.handle(DialogKey::Char(ch), &cancel));
                frames.push(buffer_text(&dialog_frame(&handle, 0)));
            }
            assert!(handle.handle(DialogKey::Confirm, &cancel));
        });
        let answered = TtyUi.input_secret("HF_TOKEN");
        watcher.join().expect("watcher");
        answered
    });
    let mut typed = String::new();
    for (index, ch) in SECRET.chars().enumerate() {
        typed.push(ch);
        let text = frames.get(index).expect("un frame por carácter tecleado");
        assert!(
            typed.len() < 4 || !text.contains(&typed),
            "el secreto nunca debe aparecer en el frame, ni parcialmente:\n{text}"
        );
        assert!(
            text.contains("<oculto>"),
            "el frame debe avisar de que hay contenido:\n{text}"
        );
        assert!(
            text.contains("HF_TOKEN"),
            "el enunciado sigue visible:\n{text}"
        );
    }
    assert_eq!(answered.expect("respuesta tipada"), SECRET);
    assert!(!cancel.is_cancelled(), "confirmar un secreto no cancela");
    handle.clear();
    set_active_dialog(None);
    set_active_progress(None);
}

#[test]
fn int_ui_screen_ownership_las_teclas_del_puerto_mueven_el_cursor_y_borran_texto() {
    // Se ejerce el contrato del puerto que alimenta: ↑/k/BackTab → Previous,
    // ↓/j/Tab → Next, Enter → Confirm, Backspace → Backspace (documentado en
    // `DialogKey`). El mapeo crossterm→DialogKey se comprueba más abajo con
    // `ui_ratatui::dialog_key`, reexportado para ese fin.
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Select {
        prompt: "Embedding provider".to_string(),
        options: vec![
            "MiniLM".to_string(),
            "bge-m3".to_string(),
            "Configure later".to_string(),
        ],
        cursor: 0,
    });

    assert!(handle.handle(DialogKey::Previous, &cancel));
    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(
        text.contains("› Configure later"),
        "Previous envuelve a la última fila:\n{text}"
    );

    assert!(handle.handle(DialogKey::Next, &cancel));
    let text = buffer_text(&dialog_frame(&handle, 1));
    assert!(
        text.contains("› MiniLM"),
        "Next envuelve a la primera fila:\n{text}"
    );
    assert!(handle.handle(DialogKey::Confirm, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Index(0));

    handle.request(Dialog::Input {
        prompt: "HF id".to_string(),
        value: String::new(),
        secret: false,
    });
    for ch in "hf-k".chars() {
        assert!(handle.handle(DialogKey::Char(ch), &cancel));
    }
    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(
        text.contains("> hf-k"),
        "las teclas de texto llegan al valor:\n{text}"
    );
    assert!(handle.handle(DialogKey::Backspace, &cancel));
    let text = buffer_text(&dialog_frame(&handle, 1));
    assert!(
        text.contains("> hf-"),
        "Backspace quita el último carácter:\n{text}"
    );
    assert!(
        !text.contains("hf-k"),
        "el carácter borrado desaparece:\n{text}"
    );
    assert!(handle.handle(DialogKey::Confirm, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Text("hf-".to_string()));
    assert!(!cancel.is_cancelled(), "editar y confirmar no cancela");
}

#[test]
fn int_ui_screen_ownership_clear_del_watcher_despierta_al_esperador_y_no_cancela() {
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Input {
        prompt: "HF id".to_string(),
        value: "parcial".to_string(),
        secret: false,
    });

    // `ClearDialogOnDrop::drop` (ui_ratatui.rs) llama a este `clear`. Es privado
    // y solo vive en el watcher TTY: aquí se comprueba el contrato que invoca.
    handle.clear();
    assert!(
        handle.snapshot().is_none(),
        "clear (lo que hace el Drop del watcher) retira el diálogo"
    );
    assert_eq!(handle.wait(), DialogOutcome::Aborted);
    assert!(
        !cancel.is_cancelled(),
        "clear del watcher no inventa cancelación"
    );
    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(
        !text.contains("HF id"),
        "el frame ya no pinta el diálogo:\n{text}"
    );
    assert!(
        !text.contains("parcial"),
        "el valor pendiente no queda en el frame:\n{text}"
    );

    // Un clear no envenena la cola: el siguiente diálogo se responde igual.
    handle.request(Dialog::Select {
        prompt: "Embedding provider".to_string(),
        options: vec!["MiniLM".to_string()],
        cursor: 0,
    });
    assert!(handle.handle(DialogKey::Confirm, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Index(0));
}

#[test]
fn int_ui_screen_ownership_las_letras_k_y_j_son_texto_tambien_en_selecciones() {
    let input = Dialog::Input {
        prompt: "HF id".to_string(),
        value: String::new(),
        secret: false,
    };
    let select = Dialog::Select {
        prompt: "Embedding provider".to_string(),
        options: vec!["MiniLM".to_string(), "bge-m3".to_string()],
        cursor: 0,
    };

    assert_eq!(
        ui_ratatui::dialog_key(KeyCode::Char('k'), KeyModifiers::NONE, Some(&input)),
        Some(DialogKey::Char('k')),
        "k debe ser texto en un input"
    );
    assert_eq!(
        ui_ratatui::dialog_key(KeyCode::Char('j'), KeyModifiers::NONE, Some(&input)),
        Some(DialogKey::Char('j')),
        "j debe ser texto en un input"
    );
    assert_eq!(
        ui_ratatui::dialog_key(KeyCode::Char('k'), KeyModifiers::NONE, Some(&select)),
        Some(DialogKey::Char('k')),
        "k no navega ni en una selección: cae en texto"
    );
    assert_eq!(
        ui_ratatui::dialog_key(KeyCode::Char('j'), KeyModifiers::NONE, Some(&select)),
        Some(DialogKey::Char('j')),
        "j no navega ni en una selección: cae en texto"
    );

    // La navegación con flechas y Tab sigue disponible también en texto.
    for (code, expected) in [
        (KeyCode::Up, DialogKey::Previous),
        (KeyCode::BackTab, DialogKey::Previous),
        (KeyCode::Down, DialogKey::Next),
        (KeyCode::Tab, DialogKey::Next),
    ] {
        assert_eq!(
            ui_ratatui::dialog_key(code, KeyModifiers::NONE, Some(&input)),
            Some(expected),
            "las flechas y Tab siguen navegando: {code:?}"
        );
    }
    assert_eq!(
        ui_ratatui::dialog_key(KeyCode::Char('j'), KeyModifiers::NONE, None),
        Some(DialogKey::Char('j')),
        "sin diálogo la tecla no se pierde"
    );

    // Camino completo: el watcher traduce, `handle` escribe y el frame pinta.
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Input {
        prompt: "HF id".to_string(),
        value: String::new(),
        secret: false,
    });
    for ch in ['k', 'j'] {
        let mapped = ui_ratatui::dialog_key(
            KeyCode::Char(ch),
            KeyModifiers::NONE,
            handle.snapshot().as_ref(),
        );
        assert_eq!(mapped, Some(DialogKey::Char(ch)));
        assert!(handle.handle(mapped.expect("tecla del watcher"), &cancel));
    }
    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(text.contains("> kj"), "las letras llegan al valor:\n{text}");
    assert!(handle.handle(DialogKey::Confirm, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Text("kj".to_string()));

    // Un secreto con k/j se escribe y tampoco hace eco en el frame.
    handle.request(Dialog::Input {
        prompt: "HF_TOKEN".to_string(),
        value: String::new(),
        secret: true,
    });
    for ch in ['k', 'j'] {
        let mapped = ui_ratatui::dialog_key(
            KeyCode::Char(ch),
            KeyModifiers::NONE,
            handle.snapshot().as_ref(),
        );
        assert!(handle.handle(mapped.expect("tecla del watcher"), &cancel));
    }
    let text = buffer_text(&dialog_frame(&handle, 0));
    assert!(
        text.contains("<oculto>"),
        "el secreto avisa de contenido:\n{text}"
    );
    assert!(
        !text.contains("kj"),
        "el secreto con k/j no hace eco:\n{text}"
    );
    assert!(handle.handle(DialogKey::Confirm, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Text("kj".to_string()));
    assert!(!cancel.is_cancelled(), "confirmar no cancela");
}

/// B2: un `Notice` pendiente cuando llega la cancelación no puede quedar
/// invisible mientras `TtyUi::panel` espera: el frame de compensación pinta
/// cada línea del cuerpo en su fila, borra la pantalla anterior y `Cancel`
/// despierta al esperador con `Aborted` (así arranca la compensación).
#[test]
fn int_ui_screen_ownership_cancel_con_aviso_multilinea_lo_dibuja_y_aborta() {
    use tepochcalli::adapters::ui_ratatui::render_cancel_notice_with_dialog;

    let body = failure_body(
        "install: phase F6 failed",
        Some(Phase::F6),
        WizardError::UserAborted,
        Path::new("/tmp/failure.log"),
        &[],
    );
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Notice {
        title: "install failed (F6)".to_string(),
        body: body.clone(),
    });
    cancel.cancel();

    let mut terminal = Terminal::new(TestBackend::new(90, 12)).expect("backend en memoria");
    // Dibuja primero la pantalla de hitos: sus filas H5 no deben sobrevivir.
    terminal
        .draw(|frame| {
            let spec = stage_spec();
            let progress = Progress::new(spec.steps);
            ui_ratatui::render_stages(frame, &spec, &progress, Duration::ZERO, 0);
        })
        .expect("draw de la pantalla de hitos");
    let before = buffer_text(terminal.backend().buffer());
    assert!(
        before.contains("Install") && before.contains("Exit"),
        "{before}"
    );
    terminal
        .draw(|frame| render_cancel_notice_with_dialog(frame, handle.snapshot().as_ref()))
        .expect("draw del aviso bajo cancelación");
    let text = buffer_text(terminal.backend().buffer());
    for line in body.lines() {
        assert!(
            text.lines().any(|row| row.trim() == line.trim()),
            "cada línea del cuerpo debe ocupar su fila, falta {line:?}:\n{text}"
        );
    }
    assert!(
        text.contains("Enter = continuar"),
        "sin leyenda de ack la espera sería invisible:\n{text}"
    );
    assert!(
        !text.contains("Install") && !text.contains("Exit"),
        "el aviso debe limpiar el frame anterior (Clear):\n{text}"
    );

    // Esc/SIGINT ya no dejan el panel esperando un Enter: Cancel lo resuelve.
    assert!(handle.handle(DialogKey::Cancel, &cancel));
    assert_eq!(handle.wait(), DialogOutcome::Aborted);
    assert!(cancel.is_cancelled());
}

#[test]
fn int_ui_screen_ownership_el_aviso_se_resuelve_con_enter_y_no_cancela() {
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    handle.request(Dialog::Notice {
        title: "Advertencia de re-index".to_string(),
        body: "cambio irreversible".to_string(),
    });

    assert!(
        handle.handle(DialogKey::Confirm, &cancel),
        "Enter acusa recibo del aviso"
    );
    let outcome = format!("{:?}", handle.wait());
    assert!(
        outcome.contains("Noticed"),
        "el ack del aviso debe ser tipado, no un aborto: {outcome}"
    );
    assert!(
        handle.snapshot().is_none(),
        "el aviso sale del frame tras el ack"
    );
    assert!(!cancel.is_cancelled(), "leer un aviso no cancela");
}

#[test]
fn int_ui_screen_ownership_el_panel_no_pierde_el_aviso_antes_de_la_siguiente_pregunta() {
    let handle = Arc::new(DialogHandle::default());
    let cancel = CancelToken::new();
    let progress = Progress::new(7);
    set_active_progress(Some(&progress));
    set_active_dialog(Some(&handle));
    let ui = TtyUi;

    let mut notice_frame = String::new();
    let mut next_request = None;
    std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            // Caso real: E_MODEL_INVALID → `input_secret` justo después.
            let first = handle
                .wait_for_request()
                .expect("el watcher ve el aviso del panel");
            let was_notice = matches!(first, Dialog::Notice { .. });
            // Se fuerza el frame que el watcher pintaría entre `panel` y la
            // siguiente pregunta.
            notice_frame = buffer_text(&dialog_frame(&handle, 0));
            // Siempre se responde lo que haya en el frame: así el test falla
            // por aserción, nunca por un `wait` colgado.
            handle.handle(DialogKey::Confirm, &cancel);
            if was_notice {
                let second = handle
                    .wait_for_request()
                    .expect("el watcher ve la pregunta siguiente");
                next_request = Some(second);
                handle.handle(DialogKey::Confirm, &cancel);
            } else {
                next_request = Some(first);
            }
            assert!(
                was_notice,
                "el aviso no debe ser sobrescrito antes de pintarse: {next_request:?}"
            );
        });
        ui.panel("E_MODEL_INVALID", "vuelve al menú");
        let picked = ui.select("Embedding provider", &["MiniLM"], 0);
        watcher.join().expect("watcher");
        assert_eq!(picked.expect("respuesta tipada"), 0);
    });
    assert!(
        notice_frame.contains("E_MODEL_INVALID") && notice_frame.contains("vuelve al menú"),
        "el texto del aviso estuvo visible antes del select:\n{notice_frame}"
    );
    assert!(
        matches!(next_request, Some(Dialog::Select { .. })),
        "la siguiente pregunta llega entera al watcher: {next_request:?}"
    );
    assert!(!cancel.is_cancelled(), "avisar y elegir no cancela");

    handle.clear();
    set_active_dialog(None);
    set_active_progress(None);
}
