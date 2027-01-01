//! V-11/V-10 in-process: suggestion text, snapshot rows, typed-id re-prompt,
//! weight line and persisted `cuda*` annotation. No TTY nor child.

mod common;

use common::{FakeHttp, TapUi};
use tepochcalli::adapters::ui_wizard::{api_screen, hf_id_screen, mode_screen, plan_input};
use tepochcalli::application::embedder_menu::take_preselected;
use tepochcalli::application::{EmbedderPresence, HomeView};
use tepochcalli::domain::{installed_state, menu_spec, EmbedderChoice};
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
        ..Default::default()
    }
}

#[test]
fn v11_suggestion_is_text_and_v12_names_where_the_key_is_saved() {
    let v = view(None, EmbedderPresence::None);
    let hf = hf_id_screen(&v, &[".tepochcalli/tepochcalli.toml"]).render();
    assert!(
        hf.contains("https://huggingface.co/models?other=embeddings")
            && hf.contains("https://huggingface.co/models?other=text-embeddings-inference")
            && hf.contains("https://huggingface.co/models?other=text-embeddings\n")
            && hf.contains("https://huggingface.co/models?other=embedding"),
        "the guide's 4 tag URLs:\n{hf}"
    );
    assert!(
        hf.contains(".tepochcalli/tepochcalli.toml"),
        "the list of files to touch goes first:\n{hf}"
    );
    assert!(
        hf.contains("ibm-granite/granite-embedding-311m-multilingual-r2"),
        "the suggestion goes in the text: {hf}"
    );
    assert!(
        !hf.contains("-> ibm-granite"),
        "no model remains preselected: {hf}"
    );
    let api = api_screen(&v, &[".tepochcalli/tepochcalli.toml"]).render();
    assert!(api.contains(".tepochcalli/tepochcalli.toml"), "{api}");
    assert!(api.contains("600"), "{api}");
    assert!(api.contains("gitignored"), "{api}");
    // beta.18 (D-UI1): no field labels nor false "▶️ Type…" lines;
    // the three prompts carry label+example and appear when captured.
    for forbidden in [
        "▶️ Type",
        "Provider base URL",
        "Enter your OpenAI API model ID",
        "API Key:",
    ] {
        assert!(
            !api.contains(forbidden),
            "V-12 with no duplicated `{forbidden}`:\n{api}"
        );
    }
}

/// V-11: a non-plausible id repaints the screen with the error and re-asks;
/// the valid one follows the flow (accept) without touching real network (fake http).
#[test]
fn v11_id_invalido_repinta_con_error_y_repide() {
    let v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    let ui = TapUi::new(
        vec![0],
        vec!["../bad id".to_string(), "BAAI/bge-m3".to_string()],
    );
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("after the re-prompt the valid id closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("Invalid HuggingFace model ID"),
        "the repaint with the error stayed in the capture:\n{captured}"
    );
}

/// S3b: V-11 in the interactive wizard lists the installed snapshot;
/// picking it preselects model+sha verbatim with no typed input and no
/// HTTP probe call (empty fake HTTP would fail the typed path).
#[test]
fn v11_snapshot_pick_preselects_the_sha_without_typing_or_http() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"org/old\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");
    let sha = "2222222222222222222222222222222222222222";
    let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");

    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    // Selects: V-11 snapshot row, then Accept.
    let ui = TapUi::new(vec![0, 0], vec![]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("snapshot pick closes V-11");
    assert!(accepted);
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("the pick travels in the mailbox");
    assert_eq!(preset.model, "BAAI/bge-m3");
    assert_eq!(preset.revision.as_deref(), Some(sha), "sha reused verbatim");
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("BAAI/bge-m3 @ 2222222 (Weights 10 B)"),
        "the V-11 row is offered:\n{captured}"
    );
    assert!(
        !captured.contains("INPUT"),
        "no typed ID asked:\n{captured}"
    );
}

/// B5: the weight line follows the active revision when two revisions of
/// the same model are installed.
#[test]
fn v10_weight_line_follows_the_active_revision() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    let sha_old = "1111111111111111111111111111111111111111";
    let sha_new = "2222222222222222222222222222222222222222";
    for (sha, bytes) in [(sha_old, 10usize), (sha_new, 20usize)] {
        let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
        std::fs::create_dir_all(&snap).expect("snapshot fixture");
        std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(snap.join("model.safetensors"), vec![7u8; bytes]).expect("weights fixture");
    }
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\n\
             revision = \"{sha_new}\"\ndevice = \"cpu\"\n"
        ),
    )
    .expect("toml fixture");
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    let rendered = mode_screen(&v, &facts(), false).render();
    assert!(
        rendered.contains("- Weights 20 B"),
        "active revision's weight shown:\n{rendered}"
    );
    assert!(
        !rendered.contains("- Weights 10 B"),
        "older revision's weight is not shown:\n{rendered}"
    );
    assert!(
        rendered.contains("BAAI/bge-m3 @ 2222222 (Weights 20 B) (active)"),
        "the active row is marked:\n{rendered}"
    );
}

/// gap11: V-11 "Cancel" row returns to the menu (`plan_input` false) with
/// no typed input and no preset written; "Type a new HuggingFace ID" after
/// the snapshot list falls through to the typed prompt.
#[test]
fn v11_cancel_and_type_new_rows_after_a_snapshot_list() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"org/old\"\ndevice = \"cpu\"\n",
    )
    .expect("config fixture");
    let sha = "2222222222222222222222222222222222222222";
    let snap = rt.join("models").join(format!("BAAI__bge-m3@{sha}"));
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");
    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();

    // Cancel row index 2 = 1 snapshot + "Type a new HuggingFace ID" + "Cancel".
    let ui = TapUi::new(vec![2], vec![]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("cancel returns to the menu");
    assert!(!accepted, "Cancel returns false without writing a preset");
    assert!(take_preselected().is_none(), "cancel writes no preset");
    let captured = ui.captured().join("\n");
    assert!(
        !captured.contains("INPUT"),
        "cancel asks no typed ID:\n{captured}"
    );

    // Type-new row index 1, then Accept.
    let ui = TapUi::new(vec![1, 0], vec!["BAAI/bge-m3".to_string()]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let accepted = plan_input(
        &ui,
        &v,
        Some((EmbedderChoice::LocalCpu, None)),
        &[".tepochcalli/models/"],
        &http,
    )
    .expect("typed path closes");
    assert!(accepted);
    let captured = ui.captured().join("\n");
    assert!(
        captured.contains("BAAI/bge-m3 @ 2222222 (Weights 10 B)"),
        "snapshot rows are offered first:\n{captured}"
    );
    assert!(
        captured.contains("Type a new HuggingFace ID"),
        "typed row is offered:\n{captured}"
    );
    let preset = take_preselected()
        .and_then(|mailbox| mailbox.preset)
        .expect("typed id travels in the mailbox");
    assert_eq!(preset.model, "BAAI/bge-m3");
    assert_eq!(preset.revision, None, "typed path does not pin in V-11");
}

/// S3c: the V-10 menu screen annotates a persisted `cuda*` device as
/// unavailable when no NVIDIA GPU was probed, shows the preferred
/// "Weights", and rendering never rewrites the persisted config.
#[test]
fn v10_screen_annotates_persisted_cuda_unavailable_without_rewriting_config() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    let toml = "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\n\
                revision = \"2222222222222222222222222222222222222222\"\ndevice = \"cuda:0\"\n";
    std::fs::write(rt.join("tepochcalli.toml"), toml).expect("config fixture");
    let snap = rt
        .join("models")
        .join("BAAI__bge-m3@2222222222222222222222222222222222222222");
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config fixture");
    std::fs::write(snap.join("model.safetensors"), vec![7u8; 10]).expect("weights fixture");

    let mut v = view(Some("0.1.0-beta.6"), EmbedderPresence::LocalModel);
    v.vault = vault.path().to_string_lossy().into_owned();
    let rendered = mode_screen(&v, &facts(), false).render();
    assert!(
        rendered.contains("unavailable: no NVIDIA GPU detected"),
        "persisted cuda annotated unavailable:\n{rendered}"
    );
    assert!(
        rendered.contains("Weights"),
        "honest weight label:\n{rendered}"
    );
    assert_eq!(
        std::fs::read_to_string(rt.join("tepochcalli.toml")).expect("config intact"),
        toml,
        "display annotation never rewrites the persisted config"
    );
}
