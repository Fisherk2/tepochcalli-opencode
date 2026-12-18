//! H5 decision without a terminal (T9): `choose_action` over a real temp
//! vault and a `ScriptedUi` — one test per scenario of the spec matrix, the
//! typed abort on a disabled button, and H10 (`Exit` touches nothing).
//!
//! In-process by design (`int_`): no TTY, no child process. The button order
//! is read from the spec, never hardcoded here.

// `common` is a shared module: this target does not touch the phase fakes.
mod common;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use common::{FakeUiScript, ScriptedUi};
use tepochcalli::adapters::ui_wizard::summary_screen;
use tepochcalli::adapters::HeadlessUi;
use tepochcalli::application::{
    choose_action, embedder_label, home_view, wizard_version, EmbedderPresence, RUNTIME_DIR,
};
use tepochcalli::domain::{MenuAction, WizardError};
use tepochcalli::ports::Ui;

/// Vault fixture: `None` = no `.tepochcalli/pyproject.toml` (NotInstalled).
fn vault(version: Option<&str>) -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    if let Some(version) = version {
        let runtime = dir.path().join(RUNTIME_DIR);
        std::fs::create_dir_all(&runtime).expect("runtime dir");
        std::fs::write(
            runtime.join("pyproject.toml"),
            format!("[project]\nname = \"tepochcalli-flow\"\nversion = \"{version}\"\n"),
        )
        .expect("pyproject fixture");
    }
    dir
}

/// Asks the menu for `action`, scripting its real index from the spec.
fn ask(vault: &Path, action: MenuAction) -> Result<MenuAction, WizardError> {
    let spec = home_view(vault).spec;
    let index = spec
        .buttons
        .iter()
        .position(|button| button.action == action)
        .expect("H5 always has the five buttons");
    let ui = ScriptedUi::new(FakeUiScript {
        selects: VecDeque::from([index]),
        inputs: VecDeque::new(),
    });
    choose_action(&ui, vault)
}

/// `(relative path, file bytes)` for the whole tree, sorted; directories keep
/// `None` so a created empty dir is also a difference.
fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .expect("walked path lives under the root")
                .to_path_buf();
            if path.is_dir() {
                out.push((rel, None));
                walk(root, &path, out);
            } else {
                out.push((rel, std::fs::read(&path).ok()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn not_installed_offers_only_install() {
    let dir = vault(None);
    assert_eq!(
        ask(dir.path(), MenuAction::Install),
        Ok(MenuAction::Install)
    );
    for blocked in [
        MenuAction::Update,
        MenuAction::ChangeEmbedder,
        MenuAction::Desinstall,
    ] {
        assert_eq!(
            ask(dir.path(), blocked),
            Err(WizardError::UserAborted),
            "{blocked:?} is disabled with no installation"
        );
    }
}

#[test]
fn up_to_date_blocks_install_and_update() {
    let dir = vault(Some(wizard_version()));
    assert_eq!(
        ask(dir.path(), MenuAction::ChangeEmbedder),
        Ok(MenuAction::ChangeEmbedder)
    );
    assert_eq!(
        ask(dir.path(), MenuAction::Desinstall),
        Ok(MenuAction::Desinstall)
    );
    assert_eq!(
        ask(dir.path(), MenuAction::Update),
        Err(WizardError::UserAborted)
    );
    assert_eq!(
        ask(dir.path(), MenuAction::Install),
        Err(WizardError::UserAborted)
    );
}

#[test]
fn outdated_offers_update_and_blocks_install() {
    let dir = vault(Some("0.0.1"));
    assert_eq!(ask(dir.path(), MenuAction::Update), Ok(MenuAction::Update));
    assert_eq!(
        ask(dir.path(), MenuAction::Install),
        Err(WizardError::UserAborted)
    );
}

#[test]
fn ahead_allows_only_exit() {
    let dir = vault(Some("99.0.0"));
    for blocked in [
        MenuAction::Install,
        MenuAction::Update,
        MenuAction::ChangeEmbedder,
        MenuAction::Desinstall,
    ] {
        assert_eq!(
            ask(dir.path(), blocked),
            Err(WizardError::UserAborted),
            "{blocked:?} must stay disabled when the installed version is ahead"
        );
    }
    assert_eq!(ask(dir.path(), MenuAction::Exit), Ok(MenuAction::Exit));
}

#[test]
fn exit_touches_nothing_on_disk() {
    for dir in [vault(Some("0.0.1")), vault(None)] {
        let before = snapshot(dir.path());
        assert_eq!(ask(dir.path(), MenuAction::Exit), Ok(MenuAction::Exit));
        assert_eq!(before, snapshot(dir.path()), "H10: Exit writes nothing");
    }
}

#[test]
fn home_view_carries_the_real_versions_and_the_embedder_state() {
    let dir = vault(Some("0.1.0"));
    std::fs::create_dir_all(dir.path().join(RUNTIME_DIR).join("models").join("hub"))
        .expect("models fixture");

    let view = home_view(dir.path());
    assert_eq!(view.installed.as_deref(), Some("0.1.0"));
    assert_eq!(view.wizard, wizard_version());
    assert_eq!(view.embedder, EmbedderPresence::LocalModel);
    assert_eq!(
        view.vault,
        dir.path().to_string_lossy(),
        "the menu must carry the resolved vault, not an inferred notice"
    );
    assert!(
        view.spec
            .buttons
            .iter()
            .any(|b| b.action == MenuAction::Update),
        "the spec is the H5 matrix"
    );
}

#[test]
fn embedder_label_follows_the_real_vault_state() {
    // Pure mapping first: the three H5 words, no I/O.
    assert_eq!(
        embedder_label(EmbedderPresence::ExternalApi),
        "external (API key)"
    );
    assert_eq!(
        embedder_label(EmbedderPresence::LocalModel),
        "local (.tepochcalli/models/)"
    );
    assert_eq!(embedder_label(EmbedderPresence::None), "not configured");

    // Then the real detection: litellm config / models/ with content / neither.
    let external = vault(Some("0.1.0"));
    let config = external.path().join(RUNTIME_DIR).join("tepochcalli.toml");
    std::fs::create_dir_all(config.parent().expect("config parent")).expect("config dir");
    std::fs::write(
        &config,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\n",
    )
    .expect("config fixture");

    let local = vault(None);
    std::fs::create_dir_all(local.path().join(RUNTIME_DIR).join("models").join("hub"))
        .expect("models fixture");
    std::fs::write(
        local.path().join(RUNTIME_DIR).join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
    )
    .expect("local config fixture");

    let bare = vault(None);

    assert_eq!(
        home_view(external.path()).menu_view().embedder,
        "openai/text-embedding-3-small (api)"
    );
    assert_eq!(
        home_view(local.path()).menu_view().embedder,
        "BAAI/bge-m3 (cpu)"
    );
    assert_eq!(
        home_view(bare.path()).menu_view().embedder,
        "not configured"
    );
}

#[test]
fn an_exhausted_script_is_a_typed_abort_never_a_hang() {
    // `--non-interactive` without a script: the menu answer queue is empty.
    let dir = vault(None);
    let ui = HeadlessUi::new(VecDeque::new(), VecDeque::new());
    assert_eq!(
        choose_action(&ui, dir.path()),
        Err(WizardError::UserAborted)
    );
    // The trait object form is the one `cli/home.rs` uses.
    let boxed: Box<dyn Ui> = Box::new(HeadlessUi::new(VecDeque::new(), VecDeque::new()));
    assert_eq!(
        choose_action(&*boxed, dir.path()),
        Err(WizardError::UserAborted)
    );
}

/// Beta.13 (B): the Summary is built with the view recomputed AFTER operating
/// (`cli/home.rs` remakes `home_view` in the Summary step): after a successful
/// Change the header names the new model, never the `not configured`
/// prior to C3 nor the previous model.
#[test]
fn summary_header_after_change_shows_the_new_model() {
    let dir = vault(Some("0.1.0"));
    let runtime = dir.path().join(RUNTIME_DIR);
    std::fs::create_dir_all(&runtime).expect("runtime dir");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("config degradada fixture");
    assert_eq!(
        home_view(dir.path()).embedder_detail,
        "not configured",
        "before C3 there is no model to show"
    );

    // C3 writes the new local config.
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\n\
         model = \"ibm-granite/granite-embedding-311m-multilingual-r2\"\n\
         revision = \"44399559930365213510b1ee2eb15ded83374f0e\"\ndevice = \"cpu\"\n",
    )
    .expect("config post-C3 fixture");

    let fresh = home_view(dir.path());
    let rendered = summary_screen(
        MenuAction::ChangeEmbedder,
        &fresh,
        true,
        false,
        true,
        ".tepochcalli/models",
    )
    .render();
    assert!(
        rendered.contains("embedder: ibm-granite/granite-embedding-311m-multilingual-r2 (cpu)"),
        "the Summary shows the just-configured model:\n{rendered}"
    );
    assert!(
        !rendered.contains("embedder: not configured"),
        "never the stale header prior to C3:\n{rendered}"
    );
}
