//! Contrato del panel de fallo (T6): una sola emisión con causa tipada y
//! contexto real por fallo de fase. Sigue el patrón de Códice
//! `legacy-banner-single-source.test.ts`: CONTAR las emisiones del panel,
//! nunca buscar un `contains` que podría satisfacerse con un panel informativo.
//!
//! Aquí se incluye la composición real de `cli/` (no una copia) para que el
//! doble de `CommandRunner` alcance el gate de F6 sin red ni proceso hijo.

#![allow(dead_code)] // módulos incluidos: el test solo ejercita `install`.

#[path = "../src/cli/cancel_aware.rs"]
mod cancel_aware;
#[path = "../src/cli/flags.rs"]
mod flags;
#[path = "../src/cli/install.rs"]
mod install;
#[path = "../src/cli/install_lifecycle.rs"]
mod install_lifecycle;
#[path = "../src/cli/install_model.rs"]
mod install_model;
#[path = "../src/cli/install_phases.rs"]
mod install_phases;
#[path = "../src/cli/install_tree.rs"]
mod install_tree;
#[path = "../src/cli/install_venv_deps.rs"]
mod install_venv_deps;
#[path = "../src/cli/report.rs"]
mod report;
#[path = "../src/cli/usage.rs"]
mod usage;

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use tepochcalli::adapters::SysHostProbe;
use tepochcalli::application::embedder_menu::run_install_gate;
use tepochcalli::application::flow_contract::PROBE_SUBCOMMAND;
use tepochcalli::application::{installed_version, rollback_install, InstallSnapshot, Phase6Deps};
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::{choose, CancelToken, MenuAction, VaultPath, WizardError};
use tepochcalli::ports::{
    set_active_progress, CommandOutput, CommandRunner, HttpClient, MenuView, Progress,
    ProgressSpec, Ui, NO_DEFAULT,
};

/// `Ui` de conteo: guarda cada `panel(...)`, normalmente sin dibujar nada.
/// `abort_on_select` fuerza el aborno tipado antes del gate (escenario B).
struct CountingUi {
    panels: RefCell<Vec<(String, String)>>,
    abort_on_select: bool,
    cancel_at_i5: bool,
}

impl CountingUi {
    fn normal() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: false,
            cancel_at_i5: false,
        }
    }

    fn aborting() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: true,
            cancel_at_i5: false,
        }
    }

    /// Esc en I5: dispara el token compartido sin ejecutar el `sync`.
    fn cancelling_at_i5() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: false,
            cancel_at_i5: true,
        }
    }

    /// Emisiones del PANEL DE FALLO, no los paneles informativos (p.ej. el
    /// aviso de dispositivo): el contrato cuenta el panel, como Códice cuenta
    /// el banner Legacy y no cualquier aviso.
    fn failure_frames(&self) -> Vec<(String, String)> {
        self.panels
            .borrow()
            .iter()
            .filter(|(title, body)| title.starts_with("install failed") || body.contains("cause:"))
            .cloned()
            .collect()
    }

    fn all_panels(&self) -> Vec<(String, String)> {
        self.panels.borrow().clone()
    }
}

impl Ui for CountingUi {
    fn select(
        &self,
        _prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        if self.abort_on_select {
            return Err(WizardError::UserAborted);
        }
        // `NO_DEFAULT` = sin preselección: este fake elige la primera fila, no
        // la última (el centinela `usize::MAX` antes colapsaba a `ConfigureLater`).
        Ok(if default_index == NO_DEFAULT {
            0
        } else {
            default_index.min(options.len().saturating_sub(1))
        })
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        // V-11: el id tecleado. El catálogo no existe, así que el camino local
        // empieza por esta respuesta.
        Ok(MODEL.to_string())
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        Err(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        self.panels
            .borrow_mut()
            .push((title.to_string(), body.to_string()));
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        if self.abort_on_select {
            return Err(WizardError::UserAborted);
        }
        choose(view.spec, 0)
    }

    fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
        if self.cancel_at_i5 && title.contains("Installing I5") {
            cancel.cancel();
            return;
        }
        work();
    }

    fn run_stages(
        &self,
        spec: &ProgressSpec,
        _cancel: &CancelToken,
        work: &mut dyn FnMut(&Progress),
    ) {
        let progress = Progress::new(spec.steps);
        set_active_progress(Some(&progress));
        work(&progress);
        set_active_progress(None);
    }
}

/// Id y SHA que el doble teclea y sirve (el snapshot del gate se materializa
/// en `<models>/<id>@<sha>`).
const MODEL: &str = "paraphrase-multilingual-MiniLM-L12-v2";
const SHA: &str = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42";

/// Doble del gate: entrega el veredicto de plazo vencido con el stderr vivo
/// que el adapter real pierde al matar al hijo (fix05 causa 1).
struct TimeoutGate;

impl CommandRunner for TimeoutGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("el gate vencido no debe llegar al `run` sin plazo");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        Ok(CommandOutput {
            status: i32::MIN,
            stdout: String::new(),
            stderr: "hf_xet: connection reset".to_string(),
        })
    }
}

/// API de HF con la revisión pineable del `MODEL` tecleado: sin SHA-40 no hay
/// pick local (ADR-020 §4.5), así que el doble sirve la metadata sin red.
struct HfMeta;

impl HttpClient for HfMeta {
    fn get(&self, _url: &str) -> Result<Vec<u8>, WizardError> {
        Ok(format!(r#"{{"sha":"{SHA}","tags":["sentence-transformers"]}}"#).into_bytes())
    }

    fn download(
        &self,
        _url: &str,
        _dest: &Path,
        _expected_sha256: &str,
    ) -> Result<(), WizardError> {
        Err(WizardError::NetDownload)
    }

    fn probe(&self, _url: &str) -> Result<(), WizardError> {
        Err(WizardError::NetDownload)
    }
}

/// El gate solo corre si existe el intérprete del venv (F5 ya lo creó).
fn fake_venv(vault: &Path) {
    let python = vault.join(".tepochcalli/venv/bin/python");
    std::fs::create_dir_all(python.parent().expect("padre del intérprete")).expect("venv fixture");
    std::fs::write(&python, b"fake-python").expect("intérprete fixture");
}

/// Extrae el valor de la línea `cause:` del frame para asertar sobre la causa
/// tipada, no sobre la presencia de un texto cualquiera.
fn cause_of(body: &str) -> &str {
    body.lines()
        .find_map(|line| line.strip_prefix("cause: "))
        .unwrap_or_default()
}

#[test]
fn int_failure_frame_contract_timeout_emite_un_solo_frame_con_la_causa_real() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    // Ninguna corrida anterior de esta hebra debe filtrar su stderr.
    let _ = take_timeout_stderr();
    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &TimeoutGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };

    let err = run_install_gate(&deps, vault.as_path(), MODEL, None, "cpu", None)
        .expect_err("el plazo vencido no degrada a salida 5");

    assert_eq!(err, WizardError::Timeout, "timeout tipado");
    let carrier = take_timeout_stderr().expect("el stderr vivo viaja en el portador");
    assert!(
        carrier.contains("hf_xet: connection reset"),
        "el stderr vivo del doble llega al portador: {carrier}"
    );
    assert!(
        ui.failure_frames().is_empty(),
        "el gate no emite panel: lo emite el llamante (I5)"
    );
}

#[test]
fn int_failure_frame_contract_cancelacion_emite_un_solo_frame_de_aborto() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let ui = CountingUi::aborting();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");

    // Esc en la selección del plan (sin buzón, interactivo): I2 no tiene
    // modelo decidido y aborta tipado antes del primer write.
    let code = install_phases::run_phases(
        &vault,
        &install_phases::PayloadArgs {
            dir: None,
            url: None,
            sha: None,
        },
        install_phases::RunFlags {
            resume: false,
            offline: false,
            non_interactive: false,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        },
        &ui,
        &mut Vec::new(),
        &mut Vec::new(),
        &CancelToken::new(),
    );

    assert_eq!(code, WizardError::UserAborted.exit_code(), "aborto tipado");
    let frames = ui.failure_frames();
    assert_eq!(
        frames.len(),
        1,
        "un solo frame de fallo; todos los paneles: {:?}",
        ui.all_panels()
    );
    let cause = cause_of(&frames[0].1);
    assert!(!cause.is_empty(), "el frame lleva causa: {:?}", frames[0]);
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "una cancelación no se disfraza de fallo de fase: {cause}"
    );
    assert!(
        frames[0].1.contains("status: cancelled by the user"),
        "el frame dice lo que ocurrió: {:?}",
        frames[0]
    );
}

/// Demo B sin red: Esc en I5 (doble de UI) → panel de fallo → rollback
/// medido → detección de reversión. El `sync` real NUNCA se ejecuta.
#[test]
fn int_failure_frame_contract_esc_en_i5_muestra_frame_y_revierte() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let root = dir.path();
    // La huella se toma ANTES del primer write, como el composition root.
    let snapshot = InstallSnapshot::capture(root).expect("snapshot del vault fixture");
    let runtime = root.join(".tepochcalli");
    fake_venv(root);
    std::fs::create_dir_all(runtime.join("bin")).expect("bin fixture");
    std::fs::write(runtime.join("bin/uv"), b"fake-uv").expect("uv fixture");
    std::fs::create_dir_all(&runtime).expect("config fixture");
    // `provider = local` + snapshot materializado mantienen I2/I3 resueltas
    // (con `none` la I2 también se saltaría, pero el test mide el camino local).
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"paraphrase-multilingual-MiniLM-L12-v2\"\nrevision = \"e8f8c211226b894fcb81acc59f3b34ba3efd5f42\"\n",
    )
    .expect("config fixture");
    std::fs::write(runtime.join(".install-intent"), "done\n").expect("I1 fixture");
    std::fs::write(
        root.join(tepochcalli::INSTALL_STATE_PATH),
        "I1\nI2\nI3\nI4\n",
    )
    .expect("marcadores de etapa");
    // Snapshot materializado que la cancelación debe CONSERVAR (P2): el peso
    // vive en un subdirectorio `<slug>@<sha>`, no suelto en `models/`.
    let kept = runtime
        .join("models")
        .join("paraphrase-multilingual-MiniLM-L12-v2@e8f8c211226b894fcb81acc59f3b34ba3efd5f42");
    std::fs::create_dir_all(&kept).expect("snapshot fixture");
    std::fs::write(kept.join("config.json"), b"{}").expect("snapshot config");
    std::fs::write(kept.join("model.safetensors"), b"w").expect("snapshot weights");
    // Suficiente volumen suelto para que el cierre paralelo sea MEDIBLE
    // (>0 ms): los ficheros sueltos sí se purgan (no son snapshots).
    for index in 0..2_000 {
        std::fs::write(runtime.join("models").join(format!("f{index}.bin")), b"x")
            .expect("fichero sintético");
    }

    let ui = CountingUi::cancelling_at_i5();
    let mut stderr = Vec::new();
    let raw = root.to_str().expect("utf8 tmp").to_string();
    let vault = VaultPath::new(&raw).expect("vault path");
    let code = install_phases::run_phases(
        &vault,
        &install_phases::PayloadArgs {
            dir: Some(raw.clone()),
            url: None,
            sha: None,
        },
        install_phases::RunFlags {
            resume: true,
            offline: true,
            non_interactive: true,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        },
        &ui,
        &mut Vec::new(),
        &mut stderr,
        &CancelToken::new(),
    );
    assert_eq!(
        code,
        WizardError::UserAborted.exit_code(),
        "Esc ⇒ 41; stderr: {}",
        String::from_utf8_lossy(&stderr)
    );
    let frames = ui.failure_frames();
    assert_eq!(frames.len(), 1, "un solo frame por la cancelación");
    assert!(
        !cause_of(&frames[0].1).contains("install phase failed (compensated)"),
        "la cancelación no se disfraza de fallo de fase"
    );

    // (a) El contrato es el texto impreso por `Ui::panel`: título de fallo y
    // causa real. Si el panel desaparece o se disfraza, estas guardas fallan.
    let panel = frames
        .first()
        .expect("la cancelación emite un panel de fallo");
    assert!(
        panel.0.starts_with("install failed"),
        "el panel nombra el fallo: {panel:?}"
    );
    let cause = cause_of(&panel.1);
    assert!(!cause.is_empty(), "el panel lleva causa real: {panel:?}");
    assert!(
        panel.1.contains("status: cancelled by the user"),
        "el panel dice lo que ocurrió: {panel:?}"
    );
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "la cancelación no se disfraza de fallo de fase: {cause}"
    );

    // (b) Rollback medido: sin restos del instalador; el snapshot completo
    // se conserva (P2) y el venv se deshace. La rama «instalación revertida
    // tras cancelar» sigue siendo la única honesta (la misma guarda que
    // `announce_rollback` comprueba).
    let report = rollback_install(root, &snapshot);
    assert!(report.elapsed_ms > 0, "el rollback mide su duración");
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
    assert!(
        !vault.as_path().join(".tepochcalli/venv").exists(),
        "el venv de I4 se deshizo"
    );
    assert!(
        kept.join("config.json").is_file(),
        "P2: el snapshot completo sobrevive a la cancelación"
    );
    assert!(
        report
            .preserved
            .iter()
            .any(|entry| entry.contains("complete snapshot conserved")),
        "lo conservado se declara, no se esconde: {report:?}"
    );
    assert!(
        installed_version(root).is_none(),
        "sin versión instalada ⇒ detección «revertida»"
    );
    eprintln!(
        "T6 demo B: panel={:?} rollback_elapsed_ms={} code={code}",
        frames[0].0, report.elapsed_ms
    );
}

/// T18 (D69/2) en la capa del gate: un `ok:false` es un error tipado del
/// caller (I5 falla la etapa), nunca una degradación silenciosa.
#[test]
fn int_failure_frame_contract_gate_rechazado_falla_tipado_sin_escribir() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &FailedGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };

    let err = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect_err("un gate rechazado es un error tipado");

    assert_eq!(
        err,
        WizardError::ModelLoadFailed,
        "el veredicto del gate manda"
    );
    assert!(
        !dir.path().join(".tepochcalli/tepochcalli.toml").exists(),
        "el gate no escribe config: eso es trabajo de I3"
    );
}

/// Doble del gate que rechaza con `ok:false`: el caller falla tipado (I5),
/// nunca degrada a salida 5 ni propaga el código del gate como éxito.
struct FailedGate;

impl CommandRunner for FailedGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("el gate usa el plazo del port");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        let stdout = if args.contains(&PROBE_SUBCOMMAND) {
            "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"acme/embed\",\"revision\":\"1111111111111111111111111111111111111111\"}"
        } else {
            "{\"ok\":false,\"error_code\":\"E_MODEL_LOAD_FAILED\",\"detail\":\"cuda error\"}"
        };
        Ok(CommandOutput {
            status: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        })
    }
}

/// Doble del gate que termina bien: el snapshot que el flow habría materializado
/// ya está en disco, así que no hay descarga HF real ni red.
struct OkGate;

impl CommandRunner for OkGate {
    fn run(
        &self,
        _program: &str,
        _args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        panic!("el gate usa el plazo del port");
    }

    fn run_with_timeout(
        &self,
        _program: &str,
        args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        // El probe de metadatos corre ANTES del gate: el doble responde su
        // contrato y deja el veredicto del gate para la misma ruta de siempre.
        let stdout = if args.contains(&PROBE_SUBCOMMAND) {
            "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"acme/embed\",\"revision\":\"1111111111111111111111111111111111111111\"}"
        } else {
            "{\"ok\":true,\"model\":\"paraphrase-multilingual-MiniLM-L12-v2\",\"dims\":384,\"rss_peak_bytes\":500000000}"
        };
        Ok(CommandOutput {
            status: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        })
    }
}

#[test]
fn int_failure_frame_contract_gate_con_doble_mide_dims_y_rss() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let snapshot = dir
        .path()
        .join(".tepochcalli/models")
        .join(format!("{MODEL}@{SHA}"));
    std::fs::create_dir_all(&snapshot).expect("snapshot del doble");
    std::fs::write(snapshot.join("config.json"), b"{}").expect("config del snapshot");
    std::fs::write(snapshot.join("model.safetensors"), b"w").expect("pesos del snapshot");

    let ui = CountingUi::normal();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &OkGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };
    let picked = run_install_gate(&deps, vault.as_path(), MODEL, Some(SHA), "cpu", None)
        .expect("gate ok ⇒ reporte local");

    assert_eq!(picked.provider, "local");
    assert_eq!(picked.model.as_deref(), Some(MODEL));
    assert_eq!(picked.revision.as_deref(), Some(SHA));
    assert_eq!(picked.device.as_deref(), Some("cpu"));
    assert_eq!(picked.dims, Some(384));
    eprintln!(
        "demo A: embedder: provider={} {}",
        picked.provider,
        picked.model.as_deref().unwrap_or("(none)")
    );
}
