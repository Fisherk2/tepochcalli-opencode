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
#[path = "../src/cli/install_phases.rs"]
mod install_phases;
#[path = "../src/cli/report.rs"]
mod report;
#[path = "../src/cli/usage.rs"]
mod usage;

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use tepochcalli::adapters::SysHostProbe;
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
    cancel_at_f7: bool,
}

impl CountingUi {
    fn normal() -> Self {
        Self {
            panels: RefCell::new(Vec::new()),
            abort_on_select: false,
            cancel_at_f7: false,
        }
    }

    fn aborting() -> Self {
        Self {
            abort_on_select: true,
            ..Self::normal()
        }
    }

    /// Esc en F7: dispara el token compartido sin ejecutar el `refresh`.
    fn cancelling_at_f7() -> Self {
        Self {
            cancel_at_f7: true,
            ..Self::normal()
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
        if self.cancel_at_f7 && title.contains("F7 (índice)") {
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

    let mut gate_cause = None;
    let code =
        install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut gate_cause)
            .expect_err("el plazo vencido no degrada a salida 5");

    assert_eq!(code, WizardError::Timeout.exit_code(), "timeout tipado");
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
        cause.contains("hf_xet: connection reset"),
        "el stderr vivo del doble llega al frame: {cause}"
    );
    assert!(
        cause.contains("gate timeout tras 900 s"),
        "la causa tipada no se aplana: {cause}"
    );
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "la causa real nunca se sustituye por PhaseFailed: {cause}"
    );
}

#[test]
fn int_failure_frame_contract_cancelacion_emite_un_solo_frame_de_aborto() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let ui = CountingUi::aborting();
    let vault = VaultPath::new(dir.path().to_str().expect("utf8 tmp")).expect("vault path");
    let deps = Phase6Deps {
        ui: &ui,
        host: &SysHostProbe,
        proc: &TimeoutGate,
        http: &HfMeta,
        cancel: CancelToken::new(),
        non_interactive: false,
    };

    let mut gate_cause = None;
    let code =
        install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut gate_cause)
            .expect_err("Esc en la elección del embedder aborta la instalación");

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
        frames[0].1.contains("estado: cancelado por el usuario"),
        "el frame dice lo que ocurrió: {:?}",
        frames[0]
    );
}

/// Demo B sin red: Esc en F7 (doble de UI) → panel de compensación →
/// rollback medido → detección de reversión. El `refresh` NO se ejecuta.
#[test]
fn int_failure_frame_contract_esc_en_f7_muestra_frame_y_revierte() {
    let dir = tempfile::tempdir().expect("vault fixture");
    let root = dir.path();
    // La huella se toma ANTES del primer write, como el composition root.
    let snapshot = InstallSnapshot::capture(root).expect("snapshot del vault fixture");
    let runtime = root.join(".tepochcalli");
    fake_venv(root);
    std::fs::create_dir_all(runtime.join("bin")).expect("bin fixture");
    std::fs::write(runtime.join("bin/uv"), b"fake-uv").expect("uv fixture");
    std::fs::create_dir_all(&runtime).expect("config fixture");
    // `provider = local` mantiene F7 pendiente (con `none` el resume la da por
    // hecha y el test mediría F8, no la cancelación del índice).
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"local\"\nmodel = \"paraphrase-multilingual-MiniLM-L12-v2\"\n",
    )
    .expect("config fixture");
    std::fs::write(runtime.join(".install-intent"), "done\n").expect("F3 fixture");
    std::fs::write(
        root.join(tepochcalli::INSTALL_STATE_PATH),
        "F1\nF2\nF3\nF4\nF5\nF6\n",
    )
    .expect("marcadores de fase");
    // Un fichero del runtime que la compensación debe borrar.
    std::fs::create_dir_all(runtime.join("models")).expect("models fixture");
    std::fs::write(runtime.join("models/snapshot.bin"), b"x").expect("snapshot fixture");
    // Suficiente volumen para que el cierre paralelo sea MEDIBLE (>0 ms)
    // sin acercarse a los 101k entradas de la calibración del dueño.
    for index in 0..2_000 {
        std::fs::write(runtime.join("models").join(format!("f{index}.bin")), b"x")
            .expect("fichero sintético");
    }

    let ui = CountingUi::cancelling_at_f7();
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
            model: None,
            revision: None,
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
        panel.1.contains("estado: cancelado por el usuario"),
        "el panel dice lo que ocurrió: {panel:?}"
    );
    assert!(
        !cause.contains("install phase failed (compensated)"),
        "la cancelación no se disfraza de fallo de fase: {cause}"
    );

    // (b) Rollback medido: sin restos del instalador, con versión desinstalada
    // ⇒ la rama «instalación revertida tras cancelar — inspecciona <vault>»
    // es la única honesta (la misma guarda que `announce_rollback` comprueba).
    let report = rollback_install(root, &snapshot);
    assert!(report.elapsed_ms > 0, "el rollback mide su duración");
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
    assert!(!runtime.exists(), "el runtime se deshizo por completo");
    assert!(
        installed_version(root).is_none(),
        "sin versión instalada ⇒ detección «revertida»"
    );
    eprintln!(
        "T6 demo B: panel={:?} rollback_elapsed_ms={} code={code}",
        frames[0].0, report.elapsed_ms
    );
}

/// Doble del gate que rechaza con `ok:false`: el caller degrada a salida 5
/// (compensación + `provider = "none"`), nunca propaga el código del gate.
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

/// T18 (D69/2) en la capa donde el doble de HTTP sí sirve el SHA-40: un gate
/// `ok:false` en F6 degrada a salida 5 (compensación + `provider = "none"`) y
/// deja la causa real capturada para el panel/log del caller.
#[test]
fn int_failure_frame_contract_gate_rechazado_degrada_a_salida_5() {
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
    let mut cause = None;
    let picked =
        install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut cause)
            .expect("un gate rechazado degrada: exit 0 con provider none");

    assert_eq!(picked.provider, "none", "salida 5 exacta");
    let body = std::fs::read_to_string(dir.path().join(".tepochcalli").join("tepochcalli.toml"))
        .expect("degraded config");
    assert!(body.contains("provider = \"none\""), "got:\n{body}");
    assert!(
        cause.is_some(),
        "la causa real del gate se captura para el panel/log"
    );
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
fn int_failure_frame_contract_gate_con_doble_termina_en_provider_local_sin_incomplete() {
    let dir = tempfile::tempdir().expect("vault fixture");
    fake_venv(dir.path());
    let snapshot = dir
        .path()
        .join(".tepochcalli/models")
        .join(format!("{MODEL}@{SHA}"));
    std::fs::create_dir_all(&snapshot).expect("snapshot del doble");
    std::fs::write(snapshot.join("config.json"), b"{}").expect("config del snapshot");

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
    let picked = install::run_f6_or_degraded(&deps, &vault, false, &ui, &mut Vec::new(), &mut None)
        .expect("gate ok ⇒ instalación con embedder local");

    assert_eq!(picked.provider, "local");
    assert_eq!(picked.model.as_deref(), Some(MODEL));
    let models = dir.path().join(".tepochcalli/models");
    let incomplete: Vec<_> = std::fs::read_dir(&models)
        .expect("models legible")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".incomplete"))
        .collect();
    assert!(
        incomplete.is_empty(),
        "sin restos incompletos: {incomplete:?}"
    );
    eprintln!(
        "T6 demo A: embedder: provider={} {} (sin *.incomplete)",
        picked.provider,
        picked.model.as_deref().unwrap_or("(none)")
    );
}
