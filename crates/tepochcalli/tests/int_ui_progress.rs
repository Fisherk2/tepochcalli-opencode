//! Contrato en línea del progreso cancelable: sin pantalla TUI, `run_cancellable`
//! ejecuta `work` y nunca dispara el token. Cubre el default del puerto (heredado
//! por `HeadlessUi`) y la costura concreta de `TtyUi`.

use std::cell::Cell;

use tepochcalli::adapters::{HeadlessUi, TtyUi};
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::Ui;

#[test]
fn headless_ui_runs_work_inline_without_touching_the_token() {
    let ui = HeadlessUi::default();
    let cancel = CancelToken::new();
    let ran = Cell::new(false);
    ui.run_cancellable("Descargando", &cancel, &mut || ran.set(true));
    assert!(ran.get(), "the default must run `work`");
    assert!(
        !cancel.is_cancelled(),
        "nobody can answer without a TTY: the token stays alive"
    );
}

#[test]
fn tty_ui_ejecuta_work_en_linea_sin_tocar_el_token() {
    let ui = TtyUi;
    let cancel = CancelToken::new();
    let ran = Cell::new(false);
    ui.run_cancellable("Descargando", &cancel, &mut || ran.set(true));
    assert!(ran.get(), "`work` corre en línea, sin pantalla");
    assert!(
        !cancel.is_cancelled(),
        "la UI en línea no dispara cancelación: el token sigue vivo"
    );
}
