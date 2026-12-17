//! C6: guarda de `custom_code`/`auto_map` (ADR-020 §4.4) — denegar por omisión.
//!
//! Sin hijo y sin red: `tempfile` real, los fakes compartidos de `common`
//! (`TapUi`, `RecordingProc`) y el CLI del flow simulado en el script. Cubre
//! las dos ramas de consentimiento, la no-herencia bajo `--non-interactive`,
//! el flag `--trust-remote-code` y el parser estricto del probe.

mod common;

use std::path::{Path, PathBuf};

use common::hf::{hf_meta, http_serving};
use common::{
    gate_ok, host_16gb, recording_probe_custom, FakeHost, FakeHttp, RecordingProc, TapUi, UiEvent,
};
use tepochcalli::application::embedder_menu::{run_phase6, Phase6Deps};
use tepochcalli::application::flow_contract::{parse_probe, PROBE_SUBCOMMAND};
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{CommandRunner, Ui};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir de la guarda de código personalizado")
}

fn create_venv_python(vault: &Path) {
    let python = vault
        .join(".tepochcalli")
        .join("venv")
        .join(if cfg!(windows) {
            "Scripts/python.exe"
        } else {
            "bin/python"
        });
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(python, b"fake-python").expect("intérprete fixture");
}

fn config_path(vault: &Path) -> PathBuf {
    vault.join(".tepochcalli").join("tepochcalli.toml")
}

/// Id que el test teclea en V-11 y su SHA-40: el catálogo ya no existe, así
/// que la elección local es siempre un id + la revisión que sirve la API.
const MODEL: &str = "org/test-embed";
const SHA: &str = "1111111111111111111111111111111111111111";

fn typed_id() -> (String, String) {
    (MODEL.to_string(), SHA.to_string())
}

/// Snapshot que el gate dice haber materializado (misma fórmula que el flow).
fn materialize(vault: &Path, model: &str, sha: &str) {
    let dir = vault
        .join(".tepochcalli")
        .join("models")
        .join(format!("{}@{sha}", model.replace('/', "__")));
    std::fs::create_dir_all(&dir).expect("snapshot dir fixture");
    std::fs::write(dir.join("config.json"), b"{}").expect("snapshot file fixture");
    std::fs::write(dir.join("model.safetensors"), b"w").expect("weights fixture");
}

fn deps<'a>(
    ui: &'a dyn Ui,
    host: &'a FakeHost,
    proc: &'a dyn CommandRunner,
    http: &'a FakeHttp,
    non_interactive: bool,
) -> Phase6Deps<'a> {
    Phase6Deps {
        ui,
        host,
        proc,
        http,
        cancel: CancelToken::new(),
        non_interactive,
    }
}

fn meta_http() -> FakeHttp {
    http_serving(MODEL, &hf_meta(SHA))
}

/// Paneles emitidos con el formato `título :: cuerpo` del test.
fn panel_text(ui: &TapUi) -> Vec<String> {
    ui.panels()
        .into_iter()
        .map(|(title, body)| format!("{title} :: {body}"))
        .collect()
}

/// `--non-interactive` + `custom_code` ⇒ `ModelInvalid` (43), sin gate, sin
/// model writes y con la re-entrada en el panel (ADR-020 §4.4).
#[test]
fn non_interactive_custom_code_is_model_invalid_with_no_writes_and_names_reentry() {
    let _ = tepochcalli::application::take_gate_cause();
    let vault = tmp();
    create_venv_python(vault.path());
    let models = vault.path().join(".tepochcalli").join("models");
    std::fs::create_dir_all(&models).expect("models fixture");
    std::fs::write(models.join("sentinel"), b"keep").expect("sentinel fixture");

    let (model, sha) = typed_id();
    let ui = TapUi::new(vec![0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]).with_probe(
        recording_probe_custom(&model, &sha, &["configuration_embed.py"]),
    );

    let err = run_phase6(&deps(&ui, &host, &proc, &http, true), vault.path())
        .expect_err("sin TTY no hay consentimiento: rechazo tipado");

    assert_eq!(err, WizardError::ModelInvalid);
    assert!(
        (43..=45).contains(&err.exit_code()),
        "banda sin código nuevo"
    );
    assert!(proc.calls().is_empty(), "no se spawnea embed-check");
    assert_eq!(
        std::fs::read(models.join("sentinel")).expect("sentinel intacto"),
        b"keep",
        "cero escrituras bajo models/"
    );
    assert_eq!(
        std::fs::read_dir(&models).expect("models legible").count(),
        1,
        "ni un snapshot nuevo"
    );
    assert!(
        panel_text(&ui)
            .iter()
            .any(|panel| panel.contains("uvx tepochcalli config embedder")),
        "el panel nombra la re-entrada: {:?}",
        panel_text(&ui)
    );
    let probe = proc.probe_calls();
    assert_eq!(probe.len(), 1, "un solo probe de metadatos");
    assert!(probe[0].args.iter().any(|arg| arg == PROBE_SUBCOMMAND));
    assert!(
        probe[0].args.iter().any(|arg| arg == "--revision"),
        "el probe exige SHA pineado"
    );
}

/// Una concesión grabada en una corrida anterior NO autoriza una descarga
/// nueva en modo headless (ADR-020 §4.4: sin herencia silenciosa).
#[test]
fn non_interactive_does_not_inherit_recorded_trust_remote_code() {
    let _ = tepochcalli::application::take_gate_cause();
    let vault = tmp();
    create_venv_python(vault.path());
    let dir = config_path(vault.path());
    std::fs::create_dir_all(dir.parent().expect("config dir")).expect("config fixture");
    std::fs::write(
        &dir,
        "[embedding]\nprovider = \"local\"\nmodel = \"acme/embed\"\ntrust_remote_code = true\n",
    )
    .expect("config con concesión previa");

    let (model, sha) = typed_id();
    let ui = TapUi::new(vec![0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)])
        .with_probe(recording_probe_custom(&model, &sha, &["modeling_embed.py"]));

    let err = run_phase6(&deps(&ui, &host, &proc, &http, true), vault.path())
        .expect_err("la constancia no autoriza una descarga nueva");
    assert_eq!(err, WizardError::ModelInvalid);
    assert!(proc.calls().is_empty(), "sigue sin embed-check");
}

/// Denegar (fila 0, la preseleccionada) no escribe config ni completa F6.
#[test]
fn interactive_denial_writes_nothing_and_never_spawns_the_gate() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    let ui = TapUi::new(vec![0, 0, 0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]).with_probe(
        recording_probe_custom(&model, &sha, &["configuration_embed.py"]),
    );

    let err = run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path())
        .expect_err("denegar por omisión cancela sin completar la fase");
    assert_eq!(err, WizardError::UserAborted);
    assert!(proc.calls().is_empty(), "sin gate tras denegar");
    assert!(!config_path(vault.path()).exists(), "sin config");
    let select = ui
        .events()
        .into_iter()
        .find_map(|event| match event {
            UiEvent::Select {
                prompt,
                options,
                default,
            } if prompt.contains("third-party code") => Some((options, default)),
            _ => None,
        })
        .expect("se preguntó por el código de terceros");
    assert_eq!(select.1, 0, "denegar es la opción por defecto");
    assert!(select.0[0].contains("No"), "la primera fila es No");
}

/// Un «Sí» explícito pasa `--trust-remote-code` al gate y deja constancia en
/// `[embedding]`, con la advertencia completa en el panel.
#[test]
fn interactive_consent_forwards_flag_and_records_constancia() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), &model, &sha);
    let files = ["configuration_embed.py", "modeling_embed.py"];
    let ui = TapUi::new(vec![0, 0, 1], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)])
        .with_probe(recording_probe_custom(&model, &sha, &files));

    let report = run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path())
        .expect("con consentimiento");
    assert_eq!(report.provider, "local");

    let calls = proc.calls();
    let gate = calls
        .iter()
        .find(|call| call.args.iter().any(|arg| arg == "embed-check"))
        .expect("el gate corre tras el Sí");
    assert!(
        gate.args.iter().any(|arg| arg == "--trust-remote-code"),
        "el flag solo se pasa con consentimiento: {:?}",
        gate.args
    );
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(
        body.contains("trust_remote_code = true"),
        "constancia en [embedding]: {body}"
    );
    let text = panel_text(&ui).join("\n");
    for file in files {
        assert!(
            text.contains(file),
            "falta el fichero .py en la advertencia: {text}"
        );
    }
    for phrase in ["00-resources/", ".tepochcalli/db/", "API key", &model, &sha] {
        assert!(
            text.contains(phrase),
            "falta {phrase} en la advertencia: {text}"
        );
    }
}

/// Un repo sin código personalizado sigue el camino de siempre: ni prompt
/// extra ni constancia (el script de la UI solo trae menú + dispositivo).
#[test]
fn probe_without_custom_code_proceeds_without_prompt_or_constancia() {
    let (model, sha) = typed_id();
    let vault = tmp();
    create_venv_python(vault.path());
    materialize(vault.path(), &model, &sha);
    let ui = TapUi::new(vec![0, 0], vec![MODEL.to_string()]);
    let host = host_16gb();
    let http = meta_http();
    let proc = RecordingProc::scripted([gate_ok(&model, 384, 650_000_000)]);
    let report =
        run_phase6(&deps(&ui, &host, &proc, &http, false), vault.path()).expect("gate normal");
    assert_eq!(report.provider, "local");
    assert_eq!(proc.probe_calls().len(), 1, "el probe corre igual");
    assert!(!ui.events().into_iter().any(|event| matches!(
        event,
        UiEvent::Select { ref prompt, .. } if prompt.contains("third-party code")
    )));
    let body = std::fs::read_to_string(config_path(vault.path())).expect("config escrita");
    assert!(!body.contains("trust_remote_code"), "sin concesión: {body}");
}

/// Parser estricto del contrato C6: sin defaults inventados; `ok:false` es un
/// rechazo tipado con causa, y un JSON roto falla la fase.
#[test]
fn parse_probe_is_strict_and_preserves_the_probe_cause() {
    let _ = tepochcalli::application::take_gate_cause();
    let good = format!(
        "{{\"ok\":true,\"custom_code\":false,\"py_files\":[\"a.py\",\"b.py\"],\"repo\":\"acme/e\",\"revision\":\"{}\"}}",
        "1".repeat(40)
    );
    let parsed = parse_probe(&good).expect("probe bien formado");
    assert!(!parsed.custom_code);
    assert_eq!(parsed.py_files, ["a.py", "b.py"]);
    assert_eq!(parsed.repo, "acme/e");

    for malformed in [
        "not json at all",
        "{\"ok\":true,\"custom_code\":true}",
        "{\"ok\":true,\"custom_code\":\"yes\",\"py_files\":[],\"repo\":\"r\",\"revision\":\"s\"}",
        "{\"ok\":true,\"custom_code\":false,\"py_files\":[1],\"repo\":\"r\",\"revision\":\"s\"}",
        "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"\",\"revision\":\"s\"}",
    ] {
        assert!(
            parse_probe(malformed).is_err(),
            "sin defaults inventados: {malformed}"
        );
    }
    let err = parse_probe("{\"ok\":false,\"error\":\"E_CUSTOM\",\"detail\":\"auto_map\"}")
        .expect_err("probe fallido");
    assert_eq!(err, WizardError::ModelInvalid);
    let cause = tepochcalli::application::take_gate_cause().expect("causa del probe");
    assert!(cause.context().contains("E_CUSTOM"));
    assert!(cause.context().contains("auto_map"));
    assert_eq!(
        parse_probe("garabato").expect_err("ilegible"),
        WizardError::PhaseFailed
    );
}

/// El viejo relato de la caché HF reanudable no puede volver al código:
/// huggingface_hub 1.33.0 limpia los blobs interrumpidos en `finally`.
#[test]
fn embedder_gate_has_no_false_resume_wording() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("application")
            .join("embedder_gate.rs"),
    )
    .expect("fuente legible");
    for phrase in [
        "reanudable",
        "para reanudar",
        "reanude el blob",
        "para que la próxima corrida reanude",
    ] {
        assert!(
            !src.contains(phrase),
            "afirmación falsa sobre `.cache/`: {phrase}"
        );
    }
    assert!(
        src.contains("finally"),
        "documenta la limpieza real de hf_hub"
    );
}
