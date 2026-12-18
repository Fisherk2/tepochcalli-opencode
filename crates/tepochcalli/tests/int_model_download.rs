//! S2: model downloads via the HuggingFace CLI (ADR-023 §4.4).
//!
//! Tier `int_`: real FS (`tempfile`) and port fakes (`RecordingProc`);
//! no test spawns the binary. Mid-download cancellation (partial purge
//! + group kill) lives in `int_download_cancel.rs`.

mod common;

use std::path::{Path, PathBuf};

use common::{cmd_ok, RecordingProc};
use tepochcalli::application::failure::state_dir;
use tepochcalli::application::model_download::{
    download_argv, dry_run_total_bytes, model_slug, resolve_head_sha, resolve_uvx, run_download,
    snapshot_dir, snapshot_is_materialized, DownloadSpec, EXCLUDE_GLOBS, HF_PIN,
};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::CommandOutput;

const MODEL: &str = "BAAI/bge-m3";
const SHA: &str = "abcdef1234567890abcdef1234567890abcdef12";

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for S2 fixtures")
}

/// The executed command is exactly ADR-023 §4.4's, with cwd in
/// `state_dir()` (ADR-017) and the `uvx` ALREADY resolved by the caller.
#[test]
fn download_argv_exactodel_adr_con_cwd_en_state_dir() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let uvx = Path::new("uvx");
    let cancel = CancelToken::new();

    let got = run_download(
        &proc,
        &DownloadSpec {
            uvx,
            models_base: models.path(),
            model_id: MODEL,
            revision: SHA,
            token: None,
        },
        &cancel,
    )
    .expect("descarga fake");
    assert_eq!(got, dest, "returns the `<slug>@<sha>` snapshot");

    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "a single call to the child");
    let call = &calls[0];
    assert_eq!(call.program, "uvx", "the host's `uvx`, never the venv's");
    let expected = [
        "--from".to_string(),
        HF_PIN.to_string(),
        "hf".to_string(),
        "download".to_string(),
        "--revision".to_string(),
        SHA.to_string(),
        "--exclude".to_string(),
        EXCLUDE_GLOBS.to_string(),
        "--local-dir".to_string(),
        dest.to_string_lossy().into_owned(),
        "--".to_string(),
        MODEL.to_string(),
    ];
    assert_eq!(call.args, expected, "exact command of ADR-023 §4.4");
    assert_eq!(call.cwd, state_dir(), "cwd = state_dir() (ADR-017)");
    assert!(
        call.env.iter().all(|(key, _)| key != "HF_TOKEN"),
        "with no token there is no secret in the env: {:?}",
        call.env
    );
    let hf_home = call
        .env
        .iter()
        .find_map(|(key, value)| (key == "HF_HOME").then_some(value.as_str()));
    let models_home = models.path().to_string_lossy().into_owned();
    assert_eq!(
        hf_home,
        Some(models_home.as_str()),
        "HF_HOME = MODEL_DIR (ADR-023 §4.4)"
    );
    // The module argv and the child's coincide (a single source).
    assert_eq!(
        download_argv(MODEL, SHA, &dest).expect("valid argv"),
        expected,
        "download_argv is the argv source"
    );
}

/// The token travels ONLY in the child's env, never in argv nor program.
#[test]
fn download_token_solo_en_env_del_hijo() {
    let models = tmp();
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let cancel = CancelToken::new();

    run_download(
        &proc,
        &DownloadSpec {
            uvx: Path::new("uvx"),
            models_base: models.path(),
            model_id: MODEL,
            revision: SHA,
            token: Some("hf-secret"),
        },
        &cancel,
    )
    .expect("fake download with token");

    let calls = proc.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    let token = call
        .env
        .iter()
        .find_map(|(key, value)| (key == "HF_TOKEN").then_some(value.as_str()));
    assert_eq!(token, Some("hf-secret"));
    assert!(!call.program.contains("hf-secret"));
    assert!(!call.args.iter().any(|arg| arg.contains("hf-secret")));
}

/// The HEAD SHA comes from `hf models info <id> --format json` (there are no
/// `hf repo info` nor `hf rev-parse` in v1.33.0, verified in source).
#[test]
fn download_sha_del_head_sale_de_models_info() {
    let body = format!("{{\"id\":\"{MODEL}\",\"sha\":\"{SHA}\",\"siblings\":[]}}");
    let proc = RecordingProc::scripted([cmd_ok(&body)]);

    let sha = resolve_head_sha(&proc, MODEL, None, None).expect("head sha");

    assert_eq!(sha, SHA);
    let calls = proc.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "uvx");
    assert_eq!(
        calls[0].args,
        ["--from", HF_PIN, "hf", "models", "info", "--format", "json", "--", MODEL,]
            .map(str::to_string)
    );
    assert_eq!(calls[0].cwd, state_dir());
}

/// With no 40-hex SHA (or a child with non-zero status) there is no revision: stage
/// failure with detail, never an invented SHA.
#[test]
fn download_sha_ausente_es_fallo_de_fase() {
    for body in ["not json at all", "{\"id\":\"m\"}", "{\"sha\":\"abc123\"}"] {
        let proc = RecordingProc::scripted([cmd_ok(body)]);
        assert_eq!(
            resolve_head_sha(&proc, MODEL, None, None),
            Err(WizardError::PhaseFailed),
            "with no 40-hex SHA there is no revision: {body}"
        );
        let _ = tepochcalli::domain::error::take_phase_detail();
    }
    let proc = RecordingProc::scripted([Ok(CommandOutput {
        status: 1,
        stdout: String::new(),
        stderr: "Error: Model 'no/existe' not found.".to_string(),
    })]);
    assert_eq!(
        resolve_head_sha(&proc, MODEL, None, None),
        Err(WizardError::PhaseFailed)
    );
    let detail = tepochcalli::domain::error::take_phase_detail().expect("failed child's detail");
    assert!(
        detail.tail.contains("not found"),
        "the panel receives the real cause: {detail:?}"
    );
}

/// The bar total is the sum of the dry-run JSON's `size`.
#[test]
fn download_dry_run_suma_sizes() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([cmd_ok(
        "[{\"file\":\"config.json\",\"size\":1024},{\"file\":\"model.safetensors\",\"size\":2048}]",
    )]);

    let total = dry_run_total_bytes(&proc, MODEL, SHA, &dest, None, None).expect("dry-run fake");

    assert_eq!(total, Some(3072));
    let calls = proc.calls();
    assert_eq!(calls.len(), 1);
    // The dry-run is the download + `--dry-run --format json` (parseable) before
    // the `--` protecting the positional id.
    let expected = [
        "--from".to_string(),
        HF_PIN.to_string(),
        "hf".to_string(),
        "download".to_string(),
        "--revision".to_string(),
        SHA.to_string(),
        "--exclude".to_string(),
        EXCLUDE_GLOBS.to_string(),
        "--local-dir".to_string(),
        dest.to_string_lossy().into_owned(),
        "--dry-run".to_string(),
        "--format".to_string(),
        "json".to_string(),
        "--".to_string(),
        MODEL.to_string(),
    ];
    assert_eq!(calls[0].args, expected);
}

/// With no network (`DryRunError` ⇒ non-zero status) there is no total: state with no `%`.
#[test]
fn download_dry_run_sin_red_sin_porcentaje() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([Ok(CommandOutput {
        status: 1,
        stdout: String::new(),
        stderr: "DryRunError: offline".to_string(),
    })]);

    let total = dry_run_total_bytes(&proc, MODEL, SHA, &dest, None, None)
        .expect("no network is not an error");

    assert_eq!(total, None, "with no network there is no % (R-offline-1)");
}

/// A null `size` ⇒ no total: the percentage is real or it does not exist.
#[test]
fn download_dry_run_sin_total_inventado() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([cmd_ok(
        "[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":null}]",
    )]);

    let total = dry_run_total_bytes(&proc, MODEL, SHA, &dest, None, None).expect("dry-run fake");

    assert_eq!(total, None, "an unknown size invalidates the total");
}

/// `resolve_uvx`: the host's `uvx` comes from the `PATH` dirs (never from the
/// venv, which in I2 does not exist yet).
#[test]
fn download_resolve_uvx_en_path() {
    let dir = tmp();
    let fake = dir
        .path()
        .join(if cfg!(windows) { "uvx.exe" } else { "uvx" });
    std::fs::write(&fake, b"fake-uvx").expect("uvx fixture");
    let dirs = vec![PathBuf::from("/no-existe"), dir.path().to_path_buf()];

    assert_eq!(resolve_uvx(&dirs), Some(fake), "the host's uvx");
    assert_eq!(
        resolve_uvx(&[PathBuf::from("/no-existe")]),
        None,
        "with no uvx there is no download (S3 diagnoses it)"
    );
}

/// P0-1: a partial snapshot (only `config.json`, SIGKILL) is not
/// materialized; `config.json` + a weight with bytes are needed.
#[test]
fn snapshot_requires_config_and_a_non_empty_weight() {
    let base = tmp();
    let snap = base.path().join("m@sha");
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    assert!(
        !snapshot_is_materialized(&snap),
        "empty does not materialize"
    );
    std::fs::write(snap.join("config.json"), b"{}").expect("config");
    assert!(
        !snapshot_is_materialized(&snap),
        "only config.json does not materialize (dead download)"
    );
    std::fs::create_dir_all(snap.join(".cache")).expect("cache");
    std::fs::write(snap.join(".cache").join("partial.incomplete"), b"x").expect("cache marker");
    assert!(
        !snapshot_is_materialized(&snap),
        "the `.cache/` bookkeeping is not a weight"
    );
    std::fs::write(snap.join("model.safetensors"), b"").expect("empty weight");
    assert!(
        !snapshot_is_materialized(&snap),
        "a 0-byte weight does not materialize"
    );
    std::fs::write(snap.join("model.safetensors"), b"x").expect("peso");
    assert!(
        snapshot_is_materialized(&snap),
        "config + peso ⇒ materializado"
    );
}

/// HF snapshots link to `../../blobs/`: size is measured over the
/// link's target, not over the link.
#[cfg(unix)]
#[test]
fn snapshot_symlink_weight_uses_the_target_size() {
    let base = tmp();
    let snap = base.path().join("m@sha");
    let blobs = base.path().join("blobs");
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    std::fs::create_dir_all(&blobs).expect("blobs fixture");
    std::fs::write(snap.join("config.json"), b"{}").expect("config");
    let blob = blobs.join("weight");
    std::fs::write(&blob, b"").expect("empty blob");
    std::os::unix::fs::symlink(&blob, snap.join("model.safetensors")).expect("symlink");
    assert!(
        !snapshot_is_materialized(&snap),
        "the 0-byte target does not materialize"
    );
    std::fs::write(&blob, b"x").expect("blob with bytes");
    assert!(
        snapshot_is_materialized(&snap),
        "size is that of the link's target"
    );
}

/// `BAAI/bge-m3` → ONE level (`BAAI__bge-m3`), same formula as the flow.
#[test]
fn download_slug_no_anida() {
    assert_eq!(model_slug(MODEL), "BAAI__bge-m3");
    assert_eq!(
        snapshot_dir(Path::new("/m"), MODEL, SHA),
        Path::new("/m").join(format!("BAAI__bge-m3@{SHA}"))
    );
}

/// A child with non-zero status is `PhaseFailed` with its stderr in the carrier
/// (dead-child/unparseable-stderr mapping to typed codes).
#[test]
fn download_hijo_muerto_es_fallo_de_fase() {
    let models = tmp();
    let proc = RecordingProc::scripted([Ok(CommandOutput {
        status: 3,
        stdout: String::new(),
        stderr: "uvx: network unreachable".to_string(),
    })]);
    let cancel = CancelToken::new();

    let spec = DownloadSpec {
        uvx: Path::new("uvx"),
        models_base: models.path(),
        model_id: MODEL,
        revision: SHA,
        token: None,
    };
    assert_eq!(
        run_download(&proc, &spec, &cancel),
        Err(WizardError::PhaseFailed)
    );
    let detail = tepochcalli::domain::error::take_phase_detail().expect("child's detail");
    assert!(detail.tail.contains("network unreachable"), "{detail:?}");
}

/// The chokepoint gate rejects hostile id/revision BEFORE spawning,
/// even if V-11 does not go through `validate_model_flags`.
#[test]
fn download_rejects_a_hostile_id_or_revision_before_spawn() {
    let models = tmp();
    let proc = RecordingProc::scripted([]);
    let cancel = CancelToken::new();
    for (model_id, revision) in [("--local-dir=/tmp", SHA), (MODEL, "../x")] {
        let spec = DownloadSpec {
            uvx: Path::new("uvx"),
            models_base: models.path(),
            model_id,
            revision,
            token: None,
        };
        let err = run_download(&proc, &spec, &cancel).expect_err("hostile id/revision");
        assert!(
            matches!(err, WizardError::ModelInvalid | WizardError::Internal),
            "typed error for ({model_id}, {revision}): {err:?}"
        );
    }
    assert!(
        proc.calls().is_empty(),
        "nothing is spawned with a hostile id/revision: {:?}",
        proc.calls()
    );
}

/// `run_cancellable` propagates the timeout without inventing a verdict: the script
/// returns the real adapter's typed error.
#[test]
fn download_timeout_se_propaga() {
    let models = tmp();
    let proc = RecordingProc::scripted([Err(WizardError::Timeout)]);
    let cancel = CancelToken::new();

    let spec = DownloadSpec {
        uvx: Path::new("uvx"),
        models_base: models.path(),
        model_id: MODEL,
        revision: SHA,
        token: None,
    };
    assert_eq!(
        run_download(&proc, &spec, &cancel),
        Err(WizardError::Timeout)
    );
}

/// shortcut (S2, `docs/BACKLOG.md` §8 2026-12-08): `--exclude` viaja al hijo
/// as ONE flag with the 6 globs concatenated by LITERAL commas. Click's
/// `multiple=True` in `hf download` does not split, so the CLI may
/// treat the payload as a single glob and download `*.onnx` with real network — declared
/// risk, still with no fix order. This test pins the child's CURRENT argv
/// (a single `--exclude`, exact payload, no glob as its own flag);
/// if it is decided to split `download_argv` into N flags, the assert here must change
/// along with the src.
#[test]
fn download_exclude_viaja_como_un_flag_con_comas_sin_split() {
    let models = tmp();
    let proc = RecordingProc::scripted([cmd_ok("")]);
    let cancel = CancelToken::new();

    run_download(
        &proc,
        &DownloadSpec {
            uvx: Path::new("uvx"),
            models_base: models.path(),
            model_id: MODEL,
            revision: SHA,
            token: None,
        },
        &cancel,
    )
    .expect("descarga fake");

    let calls = proc.calls();
    let args = &calls[0].args;
    let flags: Vec<usize> = args
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.as_str() == "--exclude")
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        flags.len(),
        1,
        "a single --exclude flag in the argv: {args:?}"
    );
    let payload = &args[flags[0] + 1];
    assert_eq!(
        payload.as_str(),
        EXCLUDE_GLOBS,
        "exact comma payload of the contract"
    );
    assert!(
        payload.contains(','),
        "the globs travel concatenated, no split: {payload}"
    );
    for glob in EXCLUDE_GLOBS.split(',') {
        assert!(
            !args.iter().any(|arg| arg == glob),
            "the {glob} glob does NOT travel as its own flag (no N flags): {args:?}"
        );
    }
}
