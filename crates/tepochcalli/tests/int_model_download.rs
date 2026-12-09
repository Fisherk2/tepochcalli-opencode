//! S2: descarga de modelos por CLI de HuggingFace (ADR-023 §4.4).
//!
//! Tier `int_`: FS real (`tempfile`) y fakes del puerto (`RecordingProc`);
//! ningún test spawnea el binario. La cancelación a mitad (purga del parcial
//! + kill del grupo) vive en `int_download_cancel.rs`.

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
    tempfile::tempdir().expect("tempdir para fixtures de S2")
}

/// El comando ejecutado es el exacto de ADR-023 §4.4, con cwd en
/// `state_dir()` (ADR-017) y el `uvx` YA resuelto por el caller.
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
    assert_eq!(got, dest, "devuelve el snapshot `<slug>@<sha>`");

    let calls = proc.calls();
    assert_eq!(calls.len(), 1, "una sola llamada al hijo");
    let call = &calls[0];
    assert_eq!(call.program, "uvx", "el `uvx` del host, nunca el del venv");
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
    assert_eq!(call.args, expected, "comando exacto de ADR-023 §4.4");
    assert_eq!(call.cwd, state_dir(), "cwd = state_dir() (ADR-017)");
    assert!(
        call.env.iter().all(|(key, _)| key != "HF_TOKEN"),
        "sin token no hay secreto en el env: {:?}",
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
    // El argv del módulo y el del hijo coinciden (una sola fuente).
    assert_eq!(
        download_argv(MODEL, SHA, &dest).expect("argv válido"),
        expected,
        "download_argv es la fuente del argv"
    );
}

/// El token viaja SOLO en el env del hijo, nunca en argv ni en programa.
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
    .expect("descarga fake con token");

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

/// El SHA del HEAD sale de `hf models info <id> --format json` (no existen
/// `hf repo info` ni `hf rev-parse` en v1.33.0, verificado en source).
#[test]
fn download_sha_del_head_sale_de_models_info() {
    let body = format!("{{\"id\":\"{MODEL}\",\"sha\":\"{SHA}\",\"siblings\":[]}}");
    let proc = RecordingProc::scripted([cmd_ok(&body)]);

    let sha = resolve_head_sha(&proc, MODEL, None, None).expect("sha del head");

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

/// Sin SHA de 40 hex (o hijo con status no-cero) no hay revisión: fallo de
/// fase con detalle, nunca un SHA inventado.
#[test]
fn download_sha_ausente_es_fallo_de_fase() {
    for body in ["not json at all", "{\"id\":\"m\"}", "{\"sha\":\"abc123\"}"] {
        let proc = RecordingProc::scripted([cmd_ok(body)]);
        assert_eq!(
            resolve_head_sha(&proc, MODEL, None, None),
            Err(WizardError::PhaseFailed),
            "sin SHA de 40 hex no hay revisión: {body}"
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
    let detail = tepochcalli::domain::error::take_phase_detail().expect("detalle del hijo fallido");
    assert!(
        detail.tail.contains("not found"),
        "el panel recibe la causa real: {detail:?}"
    );
}

/// El total de la barra es la suma de `size` del dry-run JSON.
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
    // El dry-run es la descarga + `--dry-run --format json` (parseable) antes
    // del `--` que protege el id posicional.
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

/// Sin red (`DryRunError` ⇒ status no-cero) no hay total: estado sin `%`.
#[test]
fn download_dry_run_sin_red_sin_porcentaje() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([Ok(CommandOutput {
        status: 1,
        stdout: String::new(),
        stderr: "DryRunError: offline".to_string(),
    })]);

    let total =
        dry_run_total_bytes(&proc, MODEL, SHA, &dest, None, None).expect("sin red no es error");

    assert_eq!(total, None, "sin red no hay % (R-offline-1)");
}

/// Un `size` nulo ⇒ sin total: el porcentaje es real o no existe.
#[test]
fn download_dry_run_sin_total_inventado() {
    let models = tmp();
    let dest = snapshot_dir(models.path(), MODEL, SHA);
    let proc = RecordingProc::scripted([cmd_ok(
        "[{\"file\":\"a\",\"size\":1024},{\"file\":\"b\",\"size\":null}]",
    )]);

    let total = dry_run_total_bytes(&proc, MODEL, SHA, &dest, None, None).expect("dry-run fake");

    assert_eq!(total, None, "un tamaño desconocido invalida el total");
}

/// `resolve_uvx`: el `uvx` del host sale de los dirs del `PATH` (nunca del
/// venv, que en I2 todavía no existe).
#[test]
fn download_resolve_uvx_en_path() {
    let dir = tmp();
    let fake = dir
        .path()
        .join(if cfg!(windows) { "uvx.exe" } else { "uvx" });
    std::fs::write(&fake, b"fake-uvx").expect("uvx fixture");
    let dirs = vec![PathBuf::from("/no-existe"), dir.path().to_path_buf()];

    assert_eq!(resolve_uvx(&dirs), Some(fake), "el uvx del host");
    assert_eq!(
        resolve_uvx(&[PathBuf::from("/no-existe")]),
        None,
        "sin uvx no hay descarga (lo diagnostica S3)"
    );
}

/// P0-1: un snapshot parcial (solo `config.json`, SIGKILL) no está
/// materializado; hace falta `config.json` + un peso con bytes.
#[test]
fn snapshot_requires_config_and_a_non_empty_weight() {
    let base = tmp();
    let snap = base.path().join("m@sha");
    std::fs::create_dir_all(&snap).expect("snapshot fixture");
    assert!(!snapshot_is_materialized(&snap), "vacío no materializa");
    std::fs::write(snap.join("config.json"), b"{}").expect("config");
    assert!(
        !snapshot_is_materialized(&snap),
        "solo config.json no materializa (descarga muerta)"
    );
    std::fs::create_dir_all(snap.join(".cache")).expect("cache");
    std::fs::write(snap.join(".cache").join("partial.incomplete"), b"x").expect("cache marker");
    assert!(
        !snapshot_is_materialized(&snap),
        "el bookkeeping `.cache/` no es un peso"
    );
    std::fs::write(snap.join("model.safetensors"), b"").expect("peso vacío");
    assert!(
        !snapshot_is_materialized(&snap),
        "un peso de 0 bytes no materializa"
    );
    std::fs::write(snap.join("model.safetensors"), b"x").expect("peso");
    assert!(
        snapshot_is_materialized(&snap),
        "config + peso ⇒ materializado"
    );
}

/// Los snapshots de HF enlazan a `../../blobs/`: el tamaño se mide sobre el
/// destino del enlace, no sobre el enlace.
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
    std::fs::write(&blob, b"").expect("blob vacío");
    std::os::unix::fs::symlink(&blob, snap.join("model.safetensors")).expect("symlink");
    assert!(
        !snapshot_is_materialized(&snap),
        "el destino de 0 bytes no materializa"
    );
    std::fs::write(&blob, b"x").expect("blob con bytes");
    assert!(
        snapshot_is_materialized(&snap),
        "el tamaño es el del destino del enlace"
    );
}

/// `BAAI/bge-m3` → UN nivel (`BAAI__bge-m3`), misma fórmula del flow.
#[test]
fn download_slug_no_anida() {
    assert_eq!(model_slug(MODEL), "BAAI__bge-m3");
    assert_eq!(
        snapshot_dir(Path::new("/m"), MODEL, SHA),
        Path::new("/m").join(format!("BAAI__bge-m3@{SHA}"))
    );
}

/// Un hijo con status no-cero es `PhaseFailed` con su stderr en el portador
/// (mapeo de hijo muerto/stderr no parseable a códigos tipados).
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
    let detail = tepochcalli::domain::error::take_phase_detail().expect("detalle del hijo");
    assert!(detail.tail.contains("network unreachable"), "{detail:?}");
}

/// La puerta del chokepoint rechaza id/revisión hostiles ANTES de spawnear,
/// aunque V-11 no pase por `validate_model_flags`.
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
        let err = run_download(&proc, &spec, &cancel).expect_err("id/revisión hostil");
        assert!(
            matches!(err, WizardError::ModelInvalid | WizardError::Internal),
            "error tipado para ({model_id}, {revision}): {err:?}"
        );
    }
    assert!(
        proc.calls().is_empty(),
        "nada se spawnea con un id/revisión hostil: {:?}",
        proc.calls()
    );
}

/// `run_cancellable` propaga el timeout sin inventar veredicto: el guion
/// devuelve el error tipado del adaptador real.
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
/// como UN flag con los 6 globs concatenados por comas LITERALES. Click
/// `multiple=True` en `hf download` no hace split, así que el CLI puede
/// tratar el payload como un solo glob y bajar `*.onnx` con red real — riesgo
/// declarado, aún sin orden de arreglo. Este test fija el argv ACTUAL del
/// hijo (un solo `--exclude`, payload exacto, ningún glob como flag propio);
/// si se decide partir `download_argv` en N flags, hay que cambiar aquí el
/// assert junto con el src.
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
        "un solo flag --exclude en el argv: {args:?}"
    );
    let payload = &args[flags[0] + 1];
    assert_eq!(
        payload.as_str(),
        EXCLUDE_GLOBS,
        "payload de comas exacto del contrato"
    );
    assert!(
        payload.contains(','),
        "los globs viajan concatenados, sin split: {payload}"
    );
    for glob in EXCLUDE_GLOBS.split(',') {
        assert!(
            !args.iter().any(|arg| arg == glob),
            "el glob {glob} NO viaja como flag propio (sin N flags): {args:?}"
        );
    }
}
