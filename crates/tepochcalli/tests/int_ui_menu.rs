//! V-01…V-05 en consola: sin alternate screen, lo que el usuario ve es el
//! panel de texto que construye `line_menu_plan` y las filas que ofrece el
//! `Select` de `dialoguer`. Sin proceso hijo, sin pantalla full-screen.

use tepochcalli::adapters::ui::{line_menu_plan, LineMenuPlan};
use tepochcalli::adapters::ui_screen::menu_screen;
use tepochcalli::domain::{menu_spec, InstalledState, MenuAction, MenuButton, MenuSpec};
use tepochcalli::ports::MenuView;

const WIZARD: &str = "0.1.0";
const VAULT: &str = "/tmp/tepochcalli-vault";

fn view<'a>(spec: &'a MenuSpec, installed: Option<&'a str>, embedder: &'a str) -> MenuView<'a> {
    MenuView {
        spec,
        wizard: WIZARD,
        installed,
        embedder,
        vault: VAULT,
    }
}

fn plan(state: InstalledState, installed: Option<&str>, embedder: &str) -> LineMenuPlan {
    let spec = menu_spec(state);
    line_menu_plan(&view(&spec, installed, embedder)).expect("siempre queda una fila habilitada")
}

fn spec(state: InstalledState) -> MenuSpec {
    menu_spec(state)
}

#[test]
fn menu_header_carries_the_resolved_versions_and_embedder_never_a_placeholder() {
    // El caller resuelve los hechos (`home_view`); el panel solo los imprime.
    let spec_up = spec(InstalledState::UpToDate);
    let v = view(&spec_up, Some(WIZARD), "BAAI/bge-m3 (cpu)");
    let ready = menu_screen(
        &v,
        plan(InstalledState::UpToDate, Some(WIZARD), "BAAI/bge-m3 (cpu)").body,
    )
    .render();
    assert!(
        ready.starts_with(&format!(
            "Tepochcalli {WIZARD} · Installed version {WIZARD} · embedder: BAAI/bge-m3 (cpu)"
        )),
        "el header debe traer los tres hechos:\n{ready}"
    );
    assert!(
        !ready.contains("directory ready to install"),
        "con versión instalada no se anuncia el aviso de directorio listo:\n{ready}"
    );

    let spec_none = spec(InstalledState::NotInstalled);
    let v = view(&spec_none, None, "not configured");
    let absent = menu_screen(
        &v,
        plan(InstalledState::NotInstalled, None, "not configured").body,
    )
    .render();
    assert!(
        absent.starts_with(
            "Tepochcalli 0.1.0 · not installed · embedder: \
             ⚠️ Not configured, select Change Embedder to set up a model for RAG embeddings"
        ),
        "sin instalación se dice `not installed` y el aviso largo de embedder:\n{absent}"
    );
    assert!(
        !absent.contains("instalada: —"),
        "el guion no aparece en el panel:\n{absent}"
    );
}

#[test]
fn menu_select_offers_only_enabled_rows_in_spec_order() {
    // Outdated: Update/Change Embedder/Desinstall/Exit sí; Install no.
    let spec = spec(InstalledState::Outdated);
    let panel = plan(InstalledState::Outdated, Some("0.0.9"), "not configured");
    assert_eq!(
        panel.labels,
        vec![
            "🟢 Update - 0.1.0",
            "🟣 Change Embedder - ⚠️ No embedder model",
            "🔴 Remove - 0.0.9",
            "🟠 Exit"
        ],
        "el Select no debe ofrecer la fila deshabilitada; sufijos de la guía"
    );
    for (index, label) in panel.enabled.iter().zip(&panel.labels) {
        let button = &spec.buttons[*index];
        assert!(button.enabled, "solo se ofrecen filas habilitadas");
        assert!(
            label.starts_with(&format!(
                "{} {}",
                button.action.icon(),
                button.action.label()
            )),
            "label sin sufijo inválido: {label}"
        );
    }
}

#[test]
fn menu_cursor_starts_on_the_guide_row_per_state() {
    // Corrector 2026-12-10: cursor inicial según la guía — Install sin
    // instalar, Remove con instalación (antigua o actual), Exit en futura
    // (la única habilitada). Sin cursor persistido entre ejecuciones.
    for (state, cursor) in [
        (InstalledState::NotInstalled, MenuAction::Install),
        (InstalledState::UpToDate, MenuAction::Desinstall),
        (InstalledState::Outdated, MenuAction::Desinstall),
        (InstalledState::Ahead, MenuAction::Exit),
    ] {
        let spec = spec(state);
        let panel = plan(state, Some("0.1.0"), "not configured");
        assert_eq!(
            spec.buttons[panel.enabled[panel.default]].action, cursor,
            "el cursor en {state:?} debe abrir sobre {cursor:?}"
        );
        assert_eq!(panel.labels.len(), panel.enabled.len(), "{state:?}");
    }
}

#[test]
fn menu_each_disabled_row_prints_its_reason_in_plain_text() {
    // NotInstalled: tres filas bloqueadas, cada una con su razón visible.
    let spec = spec(InstalledState::NotInstalled);
    let panel = plan(InstalledState::NotInstalled, None, "not configured");
    for button in spec.buttons.iter().filter(|button| !button.enabled) {
        let reason = button
            .reason
            .expect("una fila deshabilitada siempre lleva razón");
        let line = format!(
            "{} {}: {reason} [Blocked option]",
            button.action.icon(),
            button.action.label()
        );
        assert!(
            panel.body.contains(&line),
            "el panel debe imprimir `{line}` antes de preguntar:\n{}",
            panel.body
        );
    }
    assert_eq!(
        panel.body.matches("nothing installed yet").count(),
        3,
        "Update/Change Embedder/Desinstall explican cada uno su bloqueo:\n{}",
        panel.body
    );
}

#[test]
fn menu_ahead_prints_the_exact_uvx_refresh_command_from_the_notice() {
    // El bloqueo de V-05 llega en texto: la razón y el comando de refresco.
    let panel = plan(InstalledState::Ahead, Some("9.9.9"), "not configured");
    assert!(
        panel
            .body
            .contains("installed version is newer than the wizard"),
        "toda fila bloqueada comparte la razón:\n{}",
        panel.body
    );
    let spec = spec(InstalledState::Ahead);
    let v = view(&spec, Some("9.9.9"), "not configured");
    let rendered = menu_screen(&v, panel.body).render();
    assert!(
        rendered.contains("uvx --refresh tepochcalli"),
        "el aviso debe dar el comando exacto:\n{rendered}"
    );
}

#[test]
fn menu_not_installed_prints_the_ready_notice_and_offers_only_install_and_exit() {
    let panel = plan(InstalledState::NotInstalled, None, "not configured");
    let spec = spec(InstalledState::NotInstalled);
    let v = view(&spec, None, "not configured");
    let rendered = menu_screen(&v, panel.body).render();
    assert!(
        rendered.contains("✅ Directory ready to install"),
        "el aviso de estado llega al panel:\n{rendered}"
    );
    assert_eq!(
        panel.labels,
        vec!["🔵 Install", "🟠 Exit"],
        "solo Install y Exit son accionables"
    );
}

#[test]
fn menu_up_to_date_blocks_update_and_install_with_the_same_reason() {
    let panel = plan(InstalledState::UpToDate, Some(WIZARD), "not configured");
    assert_eq!(
        panel.body.matches("version up to date").count(),
        2,
        "Update e Install comparten razón:\n{}",
        panel.body
    );
}

#[test]
fn menu_a_menu_with_nothing_enabled_has_no_plan() {
    // Aborto tipado detrás de un `Select` vacío: ni panel ni pregunta.
    let spec = MenuSpec {
        buttons: vec![MenuButton {
            action: MenuAction::Exit,
            enabled: false,
            reason: Some("nothing enabled"),
        }],
        notice: None,
    };
    assert!(
        line_menu_plan(&view(&spec, Some(WIZARD), "not configured")).is_none(),
        "sin filas habilitadas no se dibuja nada"
    );
}
