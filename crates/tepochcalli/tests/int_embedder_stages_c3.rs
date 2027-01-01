//! S5: Change Embedder C3 preservation and cross-provider key-dropping
//! (ADR-023 §4.5, S3c). Tier `int_`: real FS (`tempfile`), port fakes and
//! not a single binary spawn; the materialized HEAD ⇒ zero subprocess calls.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use common::{cmd_ok, host_16gb, FakeHost, FakeHttp, RecordingProc, TapUi};
use tepochcalli::application::embedder_menu::{preselect_external_model, preselect_model};
use tepochcalli::application::{run_embedder_change, ChangeDeps, ChangeOptions};
use tepochcalli::domain::CancelToken;
use tepochcalli::ports::Ui;

const OLD_MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const NEW_MODEL: &str = "BAAI/bge-m3";
const OLD_SHA: &str = "1111111111111111111111111111111111111111";
const NEW_SHA: &str = "2222222222222222222222222222222222222222";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for S5 fixtures")
}

/// Vault with a local TOML and `<slug>@<sha>` snapshots with weights (the weight comes from the metadata).
fn vault_with(model: &str, snapshots: &[(&str, &str, usize)]) -> tempfile::TempDir {
    let vault = tmp();
    let rt = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(rt.join("models")).expect("models fixture");
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"local\"\nmodel = \"{model}\"\ndevice = \"cpu\"\n"),
    )
    .expect("config fixture");
    for (id, sha, bytes) in snapshots {
        let dir = rt
            .join("models")
            .join(format!("{}@{sha}", id.replace('/', "__")));
        std::fs::create_dir_all(&dir).expect("snapshot fixture");
        std::fs::write(dir.join("config.json"), b"{}").expect("config fixture");
        std::fs::write(dir.join("model.safetensors"), vec![7u8; *bytes]).expect("weights fixture");
    }
    vault
}

fn old_vault() -> tempfile::TempDir {
    vault_with(OLD_MODEL, &[(OLD_MODEL, OLD_SHA, 2_500_000)])
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a RecordingProc,
    http: &'a FakeHttp,
) -> ChangeDeps<'a> {
    ChangeDeps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        uvx: PathBuf::from("uvx"),
        non_interactive: true,
    }
}

fn confirmed() -> ChangeOptions {
    ChangeOptions { confirm: true }
}

/// C3 only rewrites `[embedding]`: a hand-made `[chunking]` (values and
/// comment included) survives the embedder change verbatim.
#[test]
fn c3_preserves_a_handwritten_chunking_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[chunking]\nmax_chunk_size = 1024  # owner's note\noverlap = 128\n");
    std::fs::write(&toml, &before).expect("toml with a hand-made chunking");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[chunking]\nmax_chunk_size = 1024  # owner's note\noverlap = 128\n"),
        "the hand-made chunking survives verbatim, got:\n{body}"
    );
    assert!(
        !body.contains("1536"),
        "no default overwriting the hand-made one, got:\n{body}"
    );
}

/// ADR-031: C3 does not undo U2's migration either — a hand-made `[extraction]`
/// (values and comment) survives the embedder change verbatim.
#[test]
fn c3_preserves_a_handwritten_extraction_section_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    let mut before = std::fs::read_to_string(&toml).expect("toml fixture");
    before.push_str("\n[extraction]\nmax_file_bytes = 2097152  # owner's note\n");
    std::fs::write(&toml, &before).expect("toml with a hand-made extraction");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        body.contains(NEW_MODEL),
        "C3 apunta al modelo nuevo, got:\n{body}"
    );
    assert!(
        body.contains("[extraction]\nmax_file_bytes = 2097152  # owner's note\n"),
        "the hand-made extraction survives verbatim, got:\n{body}"
    );
}

/// S3c (ADR-020/023 Amendment 2026-12-29): C3 preserves unknown
/// `[embedding]` keys verbatim (`precision`, existing `trust_remote_code`,
/// an invented future key); only managed keys change.
#[test]
fn c3_preserves_unknown_embedding_keys_verbatim() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"{OLD_MODEL}\"\nrevision = \"{OLD_SHA}\"\n\
             precision = \"fp16\"\ntrust_remote_code = true\ncustom_future_key = \"keep-me\"\ndevice = \"cpu\"\n"
        ),
    )
    .expect("toml with unknown embedding keys");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("cambio");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for kept in [
        "precision = \"fp16\"\n",
        "trust_remote_code = true\n",
        "custom_future_key = \"keep-me\"\n",
    ] {
        assert!(
            body.contains(kept),
            "unknown key survives verbatim:\n{body}"
        );
        assert_eq!(
            body.matches(kept.trim_end()).count(),
            1,
            "no duplicate:\n{body}"
        );
    }
    assert!(body.contains(NEW_MODEL), "managed model updated:\n{body}");
    assert!(
        body.contains(&format!("revision = \"{NEW_SHA}\"")),
        "managed revision updated:\n{body}"
    );
    assert!(
        !body.contains(OLD_SHA),
        "old managed revision gone:\n{body}"
    );
}

/// `true` when `body` carries an active `key = …` line (prefix-safe:
/// `api_key` must not match `env_name_api_key`).
fn has_key_line(body: &str, key: &str) -> bool {
    body.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// B1/S3c: an API -> API Change must drop the old provider's managed keys
/// (`env_name_api_key`, `api_version`, `trust_remote_code`, plus `api_base`
/// and `last_probe_*`) while a truly unknown key (`precision`) survives
/// verbatim.
#[test]
fn c3_cross_provider_api_to_api_drops_api_keys_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/old-embed\"\n\
         api_key = \"sk-old-secret\"\napi_base = \"https://example.invalid/v1\"\n\
         api_version = \"2024-01-01\"\nlast_probe_dims = 384\nlast_probe_latency_ms = 42\n\
         last_probe_cause = \"timeout\"\n\
         env_name_api_key = \"OLD_ENV_NAME\"\ntrust_remote_code = true\nprecision = \"fp16\"\n",
    )
    .expect("api -> api toml fixture");

    preselect_external_model(
        "openai/new-embed",
        None,
        "sk-new-secret",
        None,
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in [
        "api_base",
        "api_version",
        "last_probe_dims",
        "last_probe_latency_ms",
        "last_probe_cause",
        "env_name_api_key",
        "trust_remote_code",
    ] {
        assert!(
            !has_key_line(&body, dropped),
            "stale API key `{dropped}` must not survive an API -> API change:\n{body}"
        );
    }
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "the new managed key is written:\n{body}"
    );
    assert!(
        !body.contains("sk-old-secret"),
        "old secret is gone:\n{body}"
    );
    assert!(
        !body.contains("OLD_ENV_NAME"),
        "old env reference is gone:\n{body}"
    );
    assert!(
        !body.contains("2024-01-01"),
        "old api_version is gone:\n{body}"
    );
    assert!(
        has_key_line(&body, "precision"),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "precision verbatim:\n{body}"
    );
    assert!(
        body.contains("model = \"openai/new-embed\""),
        "managed model written:\n{body}"
    );
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "managed API key written:\n{body}"
    );
}

/// EV-04: a C3 rewrite drops a stale `last_probe_cause` while keeping the
/// fresh `last_probe_dims`/`last_probe_latency_ms` written by the builder.
#[test]
fn c3_drops_stale_probe_cause_and_keeps_fresh_probe_evidence() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/old-embed\"\n\
         api_key = \"sk-old-secret\"\nlast_probe_dims = 111\nlast_probe_latency_ms = 7\n\
         last_probe_cause = \"timeout\"\n",
    )
    .expect("probe cause fixture");

    preselect_external_model(
        "openai/new-embed",
        None,
        "sk-new-secret",
        Some(tepochcalli::application::LastProbe {
            dims: 768,
            latency_ms: 55,
        }),
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    assert!(
        !has_key_line(&body, "last_probe_cause"),
        "stale last_probe_cause must be dropped:\n{body}"
    );
    assert!(
        body.contains("last_probe_dims = 768\n") && body.contains("last_probe_latency_ms = 55\n"),
        "fresh probe evidence survives:\n{body}"
    );
    assert!(
        !body.contains("last_probe_dims = 111") && !body.contains("last_probe_latency_ms = 7"),
        "stale probe evidence is gone:\n{body}"
    );
}

/// S3c follow-up (code review): preservation covers UNKNOWN keys only.
/// An API -> local Change must NOT carry the old provider's known keys
/// (`api_key`, `api_base`, `api_version`, `last_probe_*`,
/// `env_name_api_key`) into the new local config, while a truly unknown
/// key (`precision`) still survives verbatim.
#[test]
fn c3_cross_provider_api_to_local_drops_api_keys_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\n\
         api_key = \"sk-old-secret\"\napi_base = \"https://example.invalid/v1\"\n\
         api_version = \"2024-01-01\"\nlast_probe_dims = 384\nlast_probe_latency_ms = 42\n\
         last_probe_cause = \"timeout\"\n\
         env_name_api_key = \"OLD_ENV_NAME\"\nprecision = \"fp16\"\n",
    )
    .expect("api toml fixture");

    preselect_model(vault.path(), NEW_MODEL, Some(NEW_SHA), None, &host_16gb());
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("api -> local change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in [
        "api_key",
        "api_base",
        "api_version",
        "last_probe_dims",
        "last_probe_latency_ms",
        "last_probe_cause",
        "env_name_api_key",
    ] {
        assert!(
            !has_key_line(&body, dropped),
            "old API key `{dropped}` must not survive into the local config:\n{body}"
        );
    }
    assert!(
        !body.contains("sk-old-secret"),
        "old secret is gone:\n{body}"
    );
    assert!(
        !body.contains("OLD_ENV_NAME"),
        "old env reference is gone:\n{body}"
    );
    assert!(
        has_key_line(&body, "precision"),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "precision verbatim:\n{body}"
    );
    assert!(
        body.contains(NEW_MODEL),
        "managed local model written:\n{body}"
    );
    assert!(
        body.contains(&format!("revision = \"{NEW_SHA}\"")),
        "managed revision:\n{body}"
    );
}

/// S3c follow-up (code review): a local -> API Change must NOT keep the
/// local-only `device`/`revision` keys, while unknown keys survive.
#[test]
fn c3_cross_provider_local_to_api_drops_device_revision_keeps_unknown() {
    let vault = old_vault();
    let toml = vault.path().join(".tepochcalli/tepochcalli.toml");
    std::fs::write(
        &toml,
        format!(
            "[embedding]\nprovider = \"local\"\nmodel = \"{OLD_MODEL}\"\nrevision = \"{OLD_SHA}\"\n\
             device = \"cpu\"\nprecision = \"fp16\"\ncustom_future_key = \"keep-me\"\n"
        ),
    )
    .expect("local toml fixture");

    preselect_external_model(
        "openai/text-embedding-3-small",
        None,
        "sk-new-secret",
        None,
        &host_16gb(),
    );
    let ui = TapUi::new(vec![], vec![]);
    let http = FakeHttp::new(HashMap::new());
    let proc = RecordingProc::scripted([]);
    let host = host_16gb();
    let deps = deps(&ui, &host, &proc, &http);
    run_embedder_change(&deps, vault.path(), &confirmed()).expect("local -> api change");

    let body = std::fs::read_to_string(&toml).expect("config written in C3");
    for dropped in ["device", "revision"] {
        assert!(
            !has_key_line(&body, dropped),
            "local-only `{dropped}` must not survive into the API config:\n{body}"
        );
    }
    assert!(
        !body.contains(OLD_SHA),
        "old local revision is gone:\n{body}"
    );
    assert!(
        body.contains("precision = \"fp16\""),
        "unknown precision survives:\n{body}"
    );
    assert!(
        body.contains("custom_future_key = \"keep-me\""),
        "unknown key survives:\n{body}"
    );
    assert!(
        body.contains("api_key = \"sk-new-secret\""),
        "managed API key written:\n{body}"
    );
    assert!(
        body.contains("provider = \"litellm\""),
        "managed provider written:\n{body}"
    );
}
