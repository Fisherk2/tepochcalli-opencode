//! V-05…V-17 en proceso: las pantallas comparten el bloque común y el grafo
//! no salta etapas. Sin TTY ni hijo: solo los constructores puros de `adapters`.

use tepochcalli::adapters::ui_screen::{
    CONTACT_FOOTER, KEYS_MENU, KEYS_OPERATION, REPO_FOOTER, SEPARATOR,
};
use tepochcalli::adapters::ui_wizard::{
    api_screen, change_embedder_screen, execution_screen, graph, hf_id_screen, mode_screen,
    progress_screen, rollback_screen, summary_screen, v05_screen, v19_screen, v20_screen,
    EmbedderSub, VStep,
};
use tepochcalli::application::{EmbedderPresence, HomeView};
use tepochcalli::domain::{installed_state, menu_spec, MenuAction};
use tepochcalli::ports::HostFacts;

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
        gpu: None,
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
        "el texto del bloque de hardware es el de la instantánea del dueño"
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
            "{} debe llevar el bloque idéntico:\n{body}",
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
        (hf_id_screen(&installed), KEYS_MENU),
        (api_screen(&installed), KEYS_MENU),
        (change_embedder_screen(&installed, &facts()), KEYS_MENU),
        (execution_screen(&installed, &facts()), KEYS_MENU),
        (
            progress_screen(&installed, "🟢 Update 🟢", &[]),
            KEYS_OPERATION,
        ),
        (
            summary_screen(MenuAction::Install, &installed, true),
            KEYS_MENU,
        ),
    ];
    assert!(
        v05_screen(MenuAction::Install, &installed, None)
            .render()
            .starts_with("Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6 · embedder:"),
        "la versión instalada sale solo de `.tepochcalli/pyproject.toml`"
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
                "falta `{expected}` en la pantalla {}: \n{rendered}",
                screen.title
            );
        }
        // Corrector 2026-12-10: con marco no hay separador; el pie falta
        // solo en la pantalla de operación (progress_screen).
        assert!(
            !rendered.contains(SEPARATOR),
            "vista con marco, sin separador: {}",
            screen.title
        );
        if screen.title == "🟢 Update 🟢" {
            assert!(
                !rendered.contains(REPO_FOOTER),
                "operaciones sin pie: {rendered}"
            );
        } else {
            assert!(
                rendered.contains(REPO_FOOTER) && rendered.contains(CONTACT_FOOTER),
                "pie presente en {}: \n{rendered}",
                screen.title
            );
        }
    }
}

#[test]
fn v11_suggestion_is_text_and_v12_names_where_the_key_is_saved() {
    let v = view(None, EmbedderPresence::None);
    let hf = hf_id_screen(&v).render();
    assert!(
        hf.contains("ibm-granite/granite-embedding-311m-multilingual-r2"),
        "la sugerencia va en el texto: {hf}"
    );
    assert!(
        !hf.contains("-> ibm-granite"),
        "ningún modelo queda preseleccionado: {hf}"
    );
    let api = api_screen(&v).render();
    assert!(api.contains("API Key"), "{api}");
    assert!(api.contains(".tepochcalli/tepochcalli.toml"), "{api}");
    assert!(api.contains("600"), "{api}");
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
        assert_eq!(got, expected, "el grafo del dueño no se salta etapas");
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
    assert!(
        !rendered.contains("ETA"),
        "sin ETA antes de V-05: {rendered}"
    );
    assert!(
        !rendered.contains("%"),
        "sin barra antes de V-05: {rendered}"
    );
    // La fila «Configurar después» sigue en el menú real (guía visual no exhaustiva).
    let rows = tepochcalli::application::embedder_rows(&facts());
    assert!(
        rows.iter().any(|(choice, label)| *choice
            == tepochcalli::domain::EmbedderChoice::ConfigureLater
            && label.contains("Configure later")),
        "la fila de RAG degraded se conserva"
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
        assert!(rendered.contains("rollback"), "aviso de V-18 en {title}");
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
    // Corrector 2026-12-10: V-18 sin línea de teclas y sin pie (guía).
    assert!(
        !rendered.contains(KEYS_OPERATION) && !rendered.contains(REPO_FOOTER),
        "V-18 sin teclas ni pie:\n{rendered}"
    );
}

/// F9: V-19 y V-20 son pantallas completas con bloque común (versión,
/// separador, teclas, pie), no paneles crudos dentro de la barra.
#[test]
fn v19_y_v20_llevan_el_bloque_comun_completo() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let packages = vec![("torch".to_string(), "2.14.1+cpu".to_string())];
    let v19 = v19_screen(&v, Some(&packages), "cpu").render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 📦 Dependencias 📦 ⎦",
        "Dependencias que serán descargadas: (1)",
        " - torch 2.14.1+cpu\n",
        "`uv sync --frozen --no-dev --extra cpu`",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v19.contains(expected), "V-19 sin `{expected}`:\n{v19}");
    }

    let v20 = v20_screen(&v, "BAAI/bge-m3", 30).render();
    for expected in [
        "Tepochcalli 0.1.0-beta.7 · Installed version 0.1.0-beta.6",
        KEYS_MENU,
        "📂 /tmp/tepochcalli-vault",
        "⎡ 🧪 Test Model Embedder 🧪 ⎦",
        "El modelo BAAI/bge-m3 sera revisado",
        "hasta 30 minutos",
        REPO_FOOTER,
        CONTACT_FOOTER,
    ] {
        assert!(v20.contains(expected), "V-20 sin `{expected}`:\n{v20}");
    }
}
