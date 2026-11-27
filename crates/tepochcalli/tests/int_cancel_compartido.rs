//! T2 — cancelación compartida del install (F3/F4/F5/F7 + refresh).
//!
//! El orquestador `run_phases` vive en el binario (`src/cli/`, binary-private)
//! y devuelve `u8`, así que no es llamable desde un target de integración:
//! aquí se fijan las costuras observables (mismo token, siete hitos, frame de
//! compensación y refresh cancelable) y el comportamiento tipado se ejerce en
//! el test Tier 1 de `src/cli/install_phases.rs` y en el spinner puro de
//! `ui_ratatui`. Espejo de `int_architecture.rs`: guard textual, sin processes.

use std::path::{Path, PathBuf};

use common::helpers::buffer_text;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tepochcalli::adapters::ui_ratatui::{render_cancel_notice, CANCEL_NOTICE};
use tepochcalli::application::flow_contract::spawn_refresh_with_cancel;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandOutput, CommandRunner};

mod common;

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("sin inicio {start:?}"));
    let tail = &text[from..];
    let to = tail[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("sin fin {end:?}"));
    &tail[..start.len() + to + end.len()]
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

#[test]
fn int_cancel_compartido_las_cuatro_fases_comparten_el_token() {
    let install = src("src/cli/install.rs");
    let phases = src("src/cli/install_phases.rs");

    let composition = between(&install, "pub(crate) fn run_install(", "fn install_ui(");
    assert!(
        composition.contains("let cancel = CancelToken::new();"),
        "el composition root crea el token: {composition}"
    );
    assert!(
        composition.contains("&cancel"),
        "run_install pasa el token a run_phases_and_rollback"
    );
    let runner = between(
        &install,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    assert!(
        runner.contains("cancel: &CancelToken") && runner.contains("run_phases("),
        "el token cruza run_phases_and_rollback → run_phases"
    );

    let phases_body = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn run_phases_stages(",
    );
    assert!(
        phases_body.contains("cancel: &CancelToken"),
        "run_phases recibe el token de run_install"
    );
    assert_eq!(
        count(&install, "CancelToken::new()"),
        1,
        "un solo token, creado en el composition root"
    );
    let orchestration = between(
        &phases,
        "pub(crate) fn run_phases(",
        "fn install_progress_spec(",
    );
    assert_eq!(
        count(orchestration, "CancelToken::new()"),
        0,
        "la orquestación nunca crea un token propio (el test Tier 1 sí)"
    );
    let f3_f8 = between(
        &phases,
        "fn run_phases_stages(",
        "fn install_progress_spec(",
    );
    assert_eq!(
        count(f3_f8, "ui.run_cancellable("),
        4,
        "F3/F4/F5/F7 siguen pasando por la pantalla de cancelación"
    );
    let screens: Vec<&str> = f3_f8
        .match_indices("ui.run_cancellable(")
        .map(|(at, _)| &f3_f8[at..at + 160])
        .collect();
    assert!(
        screens.iter().all(|block| block
            .lines()
            .nth(2)
            .is_some_and(|line| line.trim() == "cancel,")),
        "las cuatro pantallas reciben EL MISMO token: {screens:?}"
    );
    assert_eq!(
        count(f3_f8, "advance_active_stage();"),
        7,
        "los siete hitos de la barra siguen intactos"
    );
    assert!(
        count(f3_f8, "cancelled(ui, path,") >= 7,
        "cada hito sondea la cancelación compartida"
    );
}

#[test]
fn int_cancel_compartido_el_refresh_recibe_el_token() {
    let contract = src("src/application/flow_contract.rs");
    let swap = src("src/application/swap.rs");
    let phases = src("src/cli/install_phases.rs");

    assert!(
        contract.contains("Some(cancel)") && contract.contains("REFRESH_TIMEOUT"),
        "el trunk del refresh reenvía el token a run_flow_cli"
    );
    assert!(
        swap.contains("run_refresh(deps.proc, vault, &deps.cancel)"),
        "el swap pasa su token al refresh"
    );
    let f7 = between(&phases, "// F7: initial index", "// F8: merge");
    assert!(
        f7.contains("cancel") && !f7.contains("CancelToken::new()"),
        "F7 usa el token compartido, nunca uno nuevo: {f7}"
    );
}

#[test]
fn int_cancel_compartido_el_watcher_dibuja_la_cancelacion_antes_de_join() {
    const NOTICE: &str = "Cancelación registrada — aplicando compensación, no cierres la terminal";
    let ui = src("src/adapters/ui_ratatui.rs");
    assert!(
        ui.contains(NOTICE),
        "mensaje exacto de compensación en el watcher"
    );

    let stages = between(&ui, "pub fn run_stages(", "struct ClearDialogOnDrop");
    let watcher = between(stages, "let watcher = {", "work(&progress);");
    assert!(
        watcher.contains("cancel.cancel()"),
        "el watcher dispara el token compartido"
    );
    assert_eq!(
        count(
            watcher,
            "cancel.cancel();\n                                 return;"
        ),
        0,
        "Esc no puede retirar el watcher: la pantalla se congela"
    );
    assert!(
        watcher.contains("render_cancel_notice"),
        "el watcher pinta el aviso mientras el hilo principal compensa"
    );
    let tail = between(stages, "work(&progress);", "struct ClearDialogOnDrop");
    let done_at = tail
        .find("done.store(true")
        .unwrap_or_else(|| panic!("todo exit limpia `done`"));
    let join_at = tail
        .find("watcher.join()")
        .unwrap_or_else(|| panic!("todo exit hace join del watcher"));
    assert!(done_at < join_at, "done se limpia antes del join");
    assert!(
        tail.contains("render_cancel_notice"),
        "el frame final tras la compensación también es el aviso"
    );
}

/// Runner que falla el test si alguien intenta spawn con el token disparado.
struct NeverSpawn;

impl CommandRunner for NeverSpawn {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("el refresh cancelado no debe llegar al spawn");
    }
}

#[test]
fn int_cancel_compartido_refresh_cancelado_no_llega_al_spawn() {
    let vault = tempfile::tempdir().expect("tempdir del fixture");
    let python = vault.path().join(".tepochcalli/venv/bin/python");
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(&python, b"fake-python").expect("intérprete fixture");
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        spawn_refresh_with_cancel(&NeverSpawn, vault.path(), &cancel),
        Err(WizardError::UserAborted),
        "el refresh honra el mismo token antes de tocar el hijo"
    );
}

#[test]
fn int_cancel_compartido_el_frame_de_compensacion_dice_la_verdad() {
    let mut terminal = Terminal::new(TestBackend::new(90, 3)).expect("backend en memoria");
    terminal.draw(render_cancel_notice).expect("draw del aviso");
    let text = buffer_text(terminal.backend().buffer());
    assert!(
        text.contains(CANCEL_NOTICE),
        "el frame visible es el aviso exacto:\n{text}"
    );
}
