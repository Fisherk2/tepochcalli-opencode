//! V-01…V-05 on console: with no alternate screen, what the user sees is the
//! text panel `line_menu_plan` builds and the rows dialoguer's `Select` offers.
//! No child process, no full-screen screen.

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
    line_menu_plan(&view(&spec, installed, embedder)).expect("a row always remains enabled")
}

fn spec(state: InstalledState) -> MenuSpec {
    menu_spec(state)
}

#[test]
fn menu_header_carries_the_resolved_versions_and_embedder_never_a_placeholder() {
    // The caller resolves the facts (`home_view`); the panel only prints them.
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
        "the header must bring the three facts:\n{ready}"
    );
    assert!(
        !ready.contains("directory ready to install"),
        "with an installed version the ready-directory notice is not announced:\n{ready}"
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
        "with no installation it says `not installed` and the long embedder notice:\n{absent}"
    );
    assert!(
        !absent.contains("instalada: —"),
        "the script does not appear in the panel:\n{absent}"
    );
}

#[test]
fn menu_select_offers_only_enabled_rows_in_spec_order() {
    // Outdated: Update/Change Embedder/Desinstall/Exit yes; Install no.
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
        "the Select must not offer the disabled row; guide suffixes"
    );
    for (index, label) in panel.enabled.iter().zip(&panel.labels) {
        let button = &spec.buttons[*index];
        assert!(button.enabled, "only enabled rows are offered");
        assert!(
            label.starts_with(&format!(
                "{} {}",
                button.action.icon(),
                button.action.label()
            )),
            "label with no invalid suffix: {label}"
        );
    }
}

#[test]
fn menu_cursor_starts_on_the_guide_row_per_state() {
    // Correction 2026-12-10: initial cursor per the guide — Install with no
    // installation, Remove with an installation (old or new), Exit in future
    // (the only enabled one). No cursor persisted between runs.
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
            "the cursor in {state:?} must open over {cursor:?}"
        );
        assert_eq!(panel.labels.len(), panel.enabled.len(), "{state:?}");
    }
}

#[test]
fn menu_each_disabled_row_prints_its_reason_in_plain_text() {
    // NotInstalled: three blocked rows, each with its visible reason.
    let spec = spec(InstalledState::NotInstalled);
    let panel = plan(InstalledState::NotInstalled, None, "not configured");
    for button in spec.buttons.iter().filter(|button| !button.enabled) {
        let reason = button
            .reason
            .expect("a disabled row always carries a reason");
        let line = format!(
            "{} {}: {reason} [Blocked option]",
            button.action.icon(),
            button.action.label()
        );
        assert!(
            panel.body.contains(&line),
            "the panel must print `{line}` before asking:\n{}",
            panel.body
        );
    }
    assert_eq!(
        panel.body.matches("nothing installed yet").count(),
        3,
        "Update/Change Embedder/Desinstall each explain their block:\n{}",
        panel.body
    );
}

#[test]
fn menu_ahead_prints_the_exact_uvx_refresh_command_from_the_notice() {
    // V-05's block arrives in text: the reason and the refresh command.
    let panel = plan(InstalledState::Ahead, Some("9.9.9"), "not configured");
    assert!(
        panel
            .body
            .contains("installed version is newer than the wizard"),
        "every blocked row shares the reason:\n{}",
        panel.body
    );
    let spec = spec(InstalledState::Ahead);
    let v = view(&spec, Some("9.9.9"), "not configured");
    let rendered = menu_screen(&v, panel.body).render();
    assert!(
        rendered.contains("uvx --refresh tepochcalli"),
        "the notice must give the exact command:\n{rendered}"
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
        "the state notice reaches the panel:\n{rendered}"
    );
    assert_eq!(
        panel.labels,
        vec!["🔵 Install", "🟠 Exit"],
        "only Install and Exit are actionable"
    );
}

#[test]
fn menu_up_to_date_blocks_update_and_install_with_the_same_reason() {
    let panel = plan(InstalledState::UpToDate, Some(WIZARD), "not configured");
    assert_eq!(
        panel.body.matches("version up to date").count(),
        2,
        "Update and Install share the reason:\n{}",
        panel.body
    );
}

#[test]
fn menu_a_menu_with_nothing_enabled_has_no_plan() {
    // Typed abort behind an empty `Select`: neither panel nor question.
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
        "with no enabled rows nothing is drawn"
    );
}
