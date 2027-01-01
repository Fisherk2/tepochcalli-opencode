//! V-05…V-17 in-process: screens share the common block and the graph
//! skips no stages. No TTY nor child: pure `adapters` constructors plus
//! local fakes for the prompts.

use std::cell::RefCell;

use tepochcalli::adapters::ui_screen::{
    CONTACT_FOOTER, KEYS_MENU, KEYS_OPERATION, REPO_FOOTER, SEPARATOR,
};
use tepochcalli::adapters::ui_wizard::{
    api_screen, ask_submenu, change_embedder_screen, execution_screen, graph, hf_id_screen,
    mode_screen, progress_screen, rollback_screen, summary_screen, v05_screen, v19_screen,
    v20_screen, EmbedderSub, VStep,
};
use tepochcalli::application::{EmbedderPresence, HomeView};
use tepochcalli::domain::{installed_state, menu_spec, MenuAction, WizardError};
use tepochcalli::ports::{HostFacts, MenuView, Ui};

fn view(installed: Option<&str>, presence: EmbedderPresence) -> HomeView {
    HomeView {
        spec: menu_spec(installed_state(installed, "0.1.0-beta.7")),
        wizard: "0.1.0-beta.7".to_string(),
        installed: installed.map(str::to_string),
        embedder: presence,
        embedder_detail: "not configured".to_string(),
        vault: "/tmp/tepochcalli-vault".to_string(),
    }
}

fn facts() -> HostFacts {
    HostFacts {
        ram_total_gb: Some(16.0),
        ram_available_gb: Some(8.0),
        ..Default::default()
    }
}

#[test]
fn v07_v08_v14_share_the_hardware_block_byte_for_byte() {
    let facts = facts();
    let block = tepochcalli::adapters::ui_screen::hardware_block(&facts);
    assert_eq!(
        block,
        format!(
            "- RAM: 16.0 GiB (measured)\n- VRAM: no GPU detected\n- CPU: {} (host architecture)\n",
            std::env::consts::ARCH
        ),
        "the hardware block text is that of the owner's snapshot"
    );
    let installed = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    for screen in [
        mode_screen(&installed, &facts, false),
        mode_screen(&installed, &facts, true),
        change_embedder_screen(&installed, &facts),
        execution_screen(&installed, &facts),
    ] {
        let body = screen.render();
        assert!(
            body.contains(&block),
            "{} must carry the identical block:\n{body}",
            screen.title
        );
    }
}

#[test]
fn all_v_screens_carry_the_common_block() {
    let installed = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let none = view(None, EmbedderPresence::None);
    let screens = vec![
        (v05_screen(MenuAction::Install, &installed, None), KEYS_MENU),
        (mode_screen(&none, &facts(), true), KEYS_MENU),
        (mode_screen(&installed, &facts(), false), KEYS_MENU),
        (hf_id_screen(&installed, &[".tepochcalli/"]), KEYS_MENU),
        (api_screen(&installed, &[".tepochcalli/"]), KEYS_MENU),
        (change_embedder_screen(&installed, &facts()), KEYS_MENU),
        (execution_screen(&installed, &facts()), KEYS_MENU),
        (
            progress_screen(&installed, "🟢 Update 🟢", &[]),
            KEYS_OPERATION,
        ),
        (
            summary_screen(
                MenuAction::Install,
                &installed,
                true,
                false,
                true,
                ".tepochcalli/models",
            ),
            KEYS_MENU,
        ),
    ];
    assert!(
        v05_screen(MenuAction::Install, &installed, None)
            .render()
            .starts_with("Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6 · embedder:"),
        "the installed version comes only from `.tepochcalli/pyproject.toml`"
    );
    for (screen, keys) in screens {
        let rendered = screen.render();
        for expected in [
            "Tepochcalli 0.1.0-beta.7 · ",
            keys,
            "📂 /tmp/tepochcalli-vault",
        ] {
            assert!(
                rendered.contains(expected),
                "`{expected}` is missing in screen {}: \n{rendered}",
                screen.title
            );
        }
        // Correction 2026-12-10: with a frame there is no separator; the footer is missing
        // only in the operation screen (progress_screen).
        assert!(
            !rendered.contains(SEPARATOR),
            "framed view, no separator: {}",
            screen.title
        );
        if screen.title == "🟢 Update 🟢" {
            assert!(
                !rendered.contains(REPO_FOOTER),
                "operations with no footer: {rendered}"
            );
        } else {
            assert!(
                rendered.contains(REPO_FOOTER) && rendered.contains(CONTACT_FOOTER),
                "footer present in {}: \n{rendered}",
                screen.title
            );
        }
    }
}

#[test]
fn six_routes_do_not_skip_a_screen() {
    let cases = [
        (
            graph(MenuAction::Install, None),
            vec![
                VStep::InstallMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::InstallProgress,
                VStep::Summary,
            ],
        ),
        (
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::ChangeModel)),
            vec![
                VStep::ChangeMode,
                VStep::EmbedderInput,
                VStep::Confirm,
                VStep::Download,
                VStep::Summary,
            ],
        ),
        (
            graph(MenuAction::ChangeEmbedder, Some(EmbedderSub::DeleteModel)),
            vec![VStep::Confirm, VStep::DeleteModel, VStep::Summary],
        ),
        (
            graph(
                MenuAction::ChangeEmbedder,
                Some(EmbedderSub::ChangeExecution),
            ),
            vec![VStep::ChangeExecution, VStep::Summary],
        ),
        (
            graph(MenuAction::Update, None),
            vec![VStep::Confirm, VStep::UpdateProgress, VStep::Summary],
        ),
        (
            graph(MenuAction::Desinstall, None),
            vec![VStep::Confirm, VStep::RemoveProgress, VStep::Summary],
        ),
    ];
    for (got, expected) in cases {
        assert_eq!(got, expected, "the owner's graph skips no stages");
    }
}

#[test]
fn v14_keeps_configure_later_and_shows_hardware_without_a_bar() {
    let v = view(None, EmbedderPresence::None);
    let rendered = mode_screen(&v, &facts(), true).render();
    for expected in [
        "💻 Hardware available:",
        "- RAM: 16.0 GiB (measured)",
        "- VRAM: no GPU detected",
        "- CPU: ",
        "How do you want to run the embedder model?",
    ] {
        assert!(
            rendered.contains(expected),
            "falta `{expected}`:\n{rendered}"
        );
    }
    assert!(!rendered.contains("ETA"), "no ETA before V-05: {rendered}");
    assert!(!rendered.contains("%"), "no bar before V-05: {rendered}");
    // The "Configure later" row stays in the real menu (non-exhaustive visual guide).
    let rows = tepochcalli::application::embedder_rows(&facts());
    assert!(
        rows.iter().any(|(choice, label)| *choice
            == tepochcalli::domain::EmbedderChoice::ConfigureLater
            && label.contains("Configure later")),
        "the degraded RAG row is preserved"
    );
}

#[test]
fn v18_progress_screens_have_the_operation_help_and_no_enter() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    for title in [
        "🟢 Update 🟢",
        "🟣 Change Embedder 🟣",
        "🔴 Remove 🔴",
        "🔵 Install 🔵",
        "⚠️ Rollback ⚠️",
    ] {
        let rendered = progress_screen(&v, title, &[".tepochcalli/"]).render();
        assert!(rendered.contains(KEYS_OPERATION), "{title}: {rendered}");
        assert!(!rendered.contains("Enter = elegir"), "{title}: {rendered}");
        assert!(rendered.contains("rollback"), "V-18 notice in {title}");
    }
}

#[test]
fn v18_named_restored_files_and_keeps_the_common_block() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let rendered = rollback_screen(
        &v,
        &[".tepochcalli/venv".to_string(), "opencode.json".to_string()],
    )
    .render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        "📂 /tmp/tepochcalli-vault -> The following files/directories will be restored to their original version:",
        "⎡ ⚠️ Rollback ⚠️ ⎦",
        "- .tepochcalli/venv",
        "- opencode.json",
        "⚠️ In case of corruption, restore the vault from your backup",
    ] {
        assert!(
            rendered.contains(expected),
            "falta `{expected}`:\n{rendered}"
        );
    }
    // Correction 2026-12-10: V-18 with no key line and no footer (guide).
    assert!(
        !rendered.contains(KEYS_OPERATION) && !rendered.contains(REPO_FOOTER),
        "V-18 with no keys nor footer:\n{rendered}"
    );
}

/// F9: V-19 and V-20 are complete screens with the common block (version,
/// separator, keys, footer), not raw panels inside the bar.
#[test]
fn v19_y_v20_llevan_el_bloque_comun_completo() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let delta = vec!["torch 2.14.1+cpu -> 2.15.0+cpu".to_string()];
    let v19 = v19_screen(&v, Some(&delta), "cpu", None).render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 📦 Dependencies 📦 ⎦",
        "Dependencies that will be downloaded: (1)",
        " - torch 2.14.1+cpu -> 2.15.0+cpu\n",
        "`uv sync --frozen --no-dev --extra cpu`",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v19.contains(expected), "V-19 without `{expected}`:\n{v19}");
    }

    let v20 = v20_screen(&v, "BAAI/bge-m3", 30).render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 🧪 Test Model Embedder 🧪 ⎦",
        "The model BAAI/bge-m3 will be checked",
        "up to 30 minutes",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v20.contains(expected), "V-20 without `{expected}`:\n{v20}");
    }
}

/// Vault with a pinned snapshot + local TOML: the V-07 view reads from disk
/// the list and the active model's fields.
fn vault_con_modelo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("vault fixture");
    let runtime = dir.path().join(".tepochcalli");
    let snapshot = runtime
        .join("models")
        .join(format!("BAAI__bge-m3@{}", "a".repeat(40)));
    std::fs::create_dir_all(&snapshot).expect("snapshot fixture");
    std::fs::write(snapshot.join("model.safetensors"), vec![7u8; 2_500_000])
        .expect("weights fixture");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cpu\"\n",
    )
    .expect("toml fixture");
    dir
}

#[test]
fn v07_lista_y_campos_del_modelo_activo() {
    let dir = vault_con_modelo();
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = dir.path().to_string_lossy().into_owned();
    let rendered = change_embedder_screen(&v, &facts()).render();
    for expected in [
        // S3b row format with the preferred-format "Weights" (never the
        // raw directory name/sum the pre-S3 listing showed).
        "BAAI/bge-m3 @ aaaaaaa (Weights 2.38 MiB) (active)",
        "- Model: BAAI/bge-m3",
        "- Weights 2.38 MiB",
        "- HuggingFace ID: BAAI/bge-m3",
        "- Execution: CPU",
        "- RAM: 16.0 GiB (measured)",
        "- VRAM: no GPU detected",
    ] {
        assert!(
            rendered.contains(expected),
            "V-07 without `{expected}`:\n{rendered}"
        );
    }
    assert!(
        rendered.contains("Your embedder model is configured"),
        "intro V-07:\n{rendered}"
    );
}

/// Ui recording options and panels to pin what is presented to the Select.
#[derive(Default)]
struct RecordingUi {
    options: RefCell<Vec<String>>,
    panel_body: RefCell<String>,
}

impl Ui for RecordingUi {
    fn select(
        &self,
        _prompt: &str,
        options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        *self.options.borrow_mut() = options.iter().map(|option| option.to_string()).collect();
        Ok(0)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, _title: &str, body: &str) {
        self.panel_body.borrow_mut().push_str(body);
    }

    fn menu(&self, _view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        Err(WizardError::UserAborted)
    }
}

#[test]
fn v07_sin_modelo_local_no_presenta_opciones_bloqueadas() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::None);
    let ui = RecordingUi::default();
    let picked = ask_submenu(&ui, &v).expect("submenu with no model");
    assert_eq!(picked, Some(EmbedderSub::ChangeModel));
    assert_eq!(
        ui.options.borrow().as_slice(),
        ["Change Model - Local or API Key", "Cancel"],
        "only enabled ones to the Select"
    );
    let body = ui.panel_body.borrow().clone();
    assert!(
        body.contains("Change execution mode - CUDA or CPU [Blocked option]")
            && body.contains("Delete Local Model [Blocked option]"),
        "blocked ones visible in the body:\n{body}"
    );
}

/// V-17: human name of the action (never the Debug) and guide notes
/// (configure-later / missing venv) only when they apply.
#[test]
fn v17_nombre_humano_y_notas_de_la_guia() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let done = summary_screen(
        MenuAction::ChangeEmbedder,
        &v,
        true,
        true,
        false,
        "/vault/.tepochcalli/models",
    )
    .render();
    assert!(
        done.contains("completed the Change Embedder successfully"),
        "human name:\n{done}"
    );
    assert!(
        !done.contains("ChangeEmbedder successfully"),
        "never the enum Debug:\n{done}"
    );
    assert!(
        done.contains("The RAG will not work unless you add a model in /vault/.tepochcalli/models")
            && done.contains("tepochcalli.toml.example"),
        "configure-later note:\n{done}"
    );
    assert!(
        done.contains("No .venv found") && done.contains("uvx tepochcalli update"),
        "missing-venv note:\n{done}"
    );

    let clean = summary_screen(
        MenuAction::Install,
        &v,
        true,
        false,
        true,
        "/vault/.tepochcalli/models",
    )
    .render();
    assert!(
        !clean.contains("will not work unless") && !clean.contains("No .venv found"),
        "no notes when they do not apply:\n{clean}"
    );
}
