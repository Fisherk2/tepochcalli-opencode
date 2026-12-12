//! Adaptadores `CancelAware*` de I4-I5 y sus sub-hitos (nombre + tiempo real):
//! corte del tramo 701-1000 que la cabecera de `install_phases` ya anticipaba.
//!
//! `CancelAwareProc` convierte el `run_with_timeout` del venv/I5 en
//! `run_cancellable` y nombra sus sub-hitos en la barra; el gate de I5 añade
//! una pequeña máquina de estados alimentada por señales REALES del hijo.
//!
//! Umbral 501-700 justificado: adaptadores + máquina de estados del gate
//! en un solo tema, con sus tests; partirlo es la deuda anotada de S4.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tepochcalli::application::RUNTIME_DIR;
use tepochcalli::domain::{CancelToken, WizardError};
use tepochcalli::ports::{
    current_live_output, emit_milestone, set_live_output, CommandOutput, CommandRunner, HttpClient,
    LiveOutput,
};

/// El sidecar de I5 vive en `application::phase7`, que no recibe token:
/// este adaptador hace que su `run_with_timeout` honre el token compartido
/// sin cambiar la firma pública de esa fase (ni la del puerto). Además nombra
/// los sub-hitos del venv/I5 (nombre + tiempo real) en la barra activa.
pub(crate) struct CancelAwareProc<'a> {
    pub(crate) inner: &'a dyn CommandRunner,
    pub(crate) cancel: &'a CancelToken,
    pub(crate) vault: &'a Path,
}

impl CommandRunner for CancelAwareProc<'_> {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        self.inner.run(program, args, cwd, env)
    }

    fn run_with_timeout(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        let spawn = || {
            self.inner
                .run_cancellable(program, args, cwd, env, timeout, self.cancel)
        };
        match step_for(args) {
            Milestone::Plain => spawn(),
            Milestone::Label(label) => staged(label, spawn),
            Milestone::Gate => {
                // El probe de metadatos y el gate cancelable llegan aquí por el
                // default del puerto (`run_cancellable` → `run_with_timeout`).
                self.run_gate(spawn)
            }
        }
    }
}

/// Sub-hitos del venv/I5: el MISMO nombre en la barra, en el log y en el cierre.
const CREATING_PYTHON: &str = "Creating Python environment";
const INSTALLING_PACKAGES: &str = "Installing packages";
const CHECKING_IMPORTS: &str = "Checking imports";
const IMPORTING_STACK: &str = "Importing ML stack";
const DOWNLOADING_MODEL: &str = "Downloading model";
const LOADING_MODEL: &str = "Loading model";
const WRITING_MODEL_FILES: &str = "Writing model files";
const INDEXING_VAULT: &str = "Indexing vault";

/// Cómo se instrumenta un spawn del venv.
enum Milestone {
    /// Un `✔ label` al terminar bien el comando.
    Label(&'static str),
    /// Gate `embed-check`: import → descarga → carga → escritura.
    Gate,
    /// Sin sub-hito propio (`uv --version`, probe de metadatos, …).
    Plain,
}

/// Sub-hito por argv: I4 (`uv python`/`venv`) e I5 (`sync` + import check,
/// gate y sidecar). Cualquier otro spawn queda en `Plain` (sin etiqueta falsa).
fn step_for(args: &[&str]) -> Milestone {
    match args.first().copied() {
        // `uv python install` baja el CPython; `uv venv` es su cierre (mismo
        // hito, sin duplicar el ✔: sólo se etiqueta el primero).
        Some("python") => Milestone::Label(CREATING_PYTHON),
        Some("sync") => Milestone::Label(INSTALLING_PACKAGES),
        Some("-c") => Milestone::Label(CHECKING_IMPORTS),
        _ if args.contains(&"embed-check") => Milestone::Gate,
        _ if args.contains(&"refresh") => Milestone::Label(INDEXING_VAULT),
        _ => Milestone::Plain,
    }
}

/// Cierra un sub-hito simple con su tiempo real; sin salida viva va como texto.
fn staged<F>(label: &'static str, run: F) -> Result<CommandOutput, WizardError>
where
    F: FnOnce() -> Result<CommandOutput, WizardError>,
{
    let Some(live) = current_live_output() else {
        let started = Instant::now();
        let out = run();
        if out.is_ok() {
            emit_milestone(label, started.elapsed());
        }
        return out;
    };
    live.stage(Some(label));
    let started = Instant::now();
    let out = run();
    if out.is_ok() {
        live.milestone(label, started.elapsed());
    } else {
        live.stage(None);
    }
    out
}

/// Silencio de tqdm que cierra la descarga (después solo queda cargar y guardar).
const GATE_QUIET: Duration = Duration::from_secs(3);
const GATE_TICK: Duration = Duration::from_millis(250);
/// Sin señal del hijo durante este plazo, el monitor deja un heartbeat en
/// el log (S2): un import frío en fuseblk no debe parecer un cuelgue mudo.
const GATE_HEARTBEAT: Duration = Duration::from_secs(60);

/// Estado del gate: hito en curso y última señal de progreso.
struct GateState {
    label: Option<&'static str>,
    since: Instant,
    progress_at: Instant,
    heartbeat_at: Instant,
}

/// ¿Toca heartbeat? Sub-hito activo sin cambio desde `since` y sin
/// heartbeat desde `heartbeat_at`, ambos hace más de [`GATE_HEARTBEAT`].
fn heartbeat_due(
    label: Option<&'static str>,
    since: Instant,
    heartbeat_at: Instant,
    now: Instant,
) -> bool {
    label.is_some()
        && now.duration_since(since) > GATE_HEARTBEAT
        && now.duration_since(heartbeat_at) > GATE_HEARTBEAT
}

/// Sub-hitos del gate derivados de señales REALES del hijo: la primera línea
/// tqdm cierra el import, tres segundos sin tqdm cierran la descarga y el
/// staging no vacío (`.model-staging-*`, `model_store.ensure_local_model`)
/// marca la escritura del snapshot. Sin señal no se inventa un hito.
struct GateStages {
    inner: Arc<dyn LiveOutput>,
    models: PathBuf,
    state: Mutex<GateState>,
    stop: AtomicBool,
    monitor: Mutex<Option<JoinHandle<()>>>,
}

impl GateStages {
    fn new(inner: Arc<dyn LiveOutput>, models: PathBuf) -> Self {
        let now = Instant::now();
        inner.stage(Some(IMPORTING_STACK));
        inner.log(&format!("gate substep started: {IMPORTING_STACK}"));
        Self {
            inner,
            models,
            state: Mutex::new(GateState {
                label: Some(IMPORTING_STACK),
                since: now,
                progress_at: now,
                heartbeat_at: now,
            }),
            stop: AtomicBool::new(false),
            monitor: Mutex::new(None),
        }
    }

    fn start(inner: Arc<dyn LiveOutput>, vault: &Path) -> Arc<Self> {
        // `models/` es el mismo `HF_HOME` que pasa `flow_cli` al hijo.
        let this = Arc::new(Self::new(inner, vault.join(RUNTIME_DIR).join("models")));
        let weak = Arc::downgrade(&this);
        let handle = std::thread::spawn(move || loop {
            std::thread::sleep(GATE_TICK);
            let Some(this) = weak.upgrade() else { break };
            if this.stop.load(Ordering::Acquire) {
                break;
            }
            this.tick();
        });
        if let Ok(mut slot) = this.monitor.lock() {
            *slot = Some(handle);
        }
        this
    }

    /// Transiciones por tiempo/estado del staging (corre en el monitor).
    fn tick(&self) {
        let writing = staging_has_files(&self.models);
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let quiet = state.progress_at.elapsed() >= GATE_QUIET;
        match state.label {
            Some(DOWNLOADING_MODEL) if writing => {
                advance(&*self.inner, &mut state, WRITING_MODEL_FILES);
            }
            Some(DOWNLOADING_MODEL) if quiet => advance(&*self.inner, &mut state, LOADING_MODEL),
            Some(LOADING_MODEL) if writing => {
                advance(&*self.inner, &mut state, WRITING_MODEL_FILES);
            }
            Some(WRITING_MODEL_FILES) if !writing => finish(&*self.inner, &mut state),
            _ => {
                if heartbeat_due(state.label, state.since, state.heartbeat_at, Instant::now()) {
                    state.heartbeat_at = Instant::now();
                    if let Some(label) = state.label {
                        self.inner.log(&format!(
                            "gate substep still running: {label} ({}s elapsed in substep)",
                            state.since.elapsed().as_secs()
                        ));
                    }
                }
            }
        }
    }

    /// Cierre del gate con éxito: emite el ✔ del hito en curso y para el monitor.
    fn complete(&self) {
        self.stop_monitor();
        if let Ok(mut state) = self.state.lock() {
            finish(&*self.inner, &mut state);
        }
    }

    /// Camino de error (timeout/cancel/fallo): deja en el log cuánto tiempo
    /// llevaba el sub-hito activo antes de morir, en vez de callar (S2).
    fn log_abandoned(&self) {
        self.stop_monitor();
        if let Ok(state) = self.state.lock() {
            if let Some(label) = state.label {
                self.inner.log(&format!(
                    "gate substep ended without completing: {label} ({}s elapsed in substep)",
                    state.since.elapsed().as_secs()
                ));
            }
        }
    }

    fn stop_monitor(&self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(mut slot) = self.monitor.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for GateStages {
    fn drop(&mut self) {
        // Fallo o cancelación: el hito a medias NO se da por completado.
        self.stop_monitor();
        self.inner.stage(None);
    }
}

impl LiveOutput for GateStages {
    fn log(&self, line: &str) {
        self.inner.log(line);
    }

    /// S2: la línea completa del hijo cruza el gate sin truncar (archivo).
    fn log_full(&self, full: &str) {
        self.inner.log_full(full);
    }

    fn progress(&self, line: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.progress_at = Instant::now();
            if state.label == Some(IMPORTING_STACK) {
                advance(&*self.inner, &mut state, DOWNLOADING_MODEL);
            }
        }
        self.inner.progress(line);
    }

    fn stage(&self, label: Option<&str>) {
        self.inner.stage(label);
    }

    fn milestone(&self, label: &str, elapsed: Duration) {
        self.inner.milestone(label, elapsed);
    }

    fn set_suspended(&self, suspended: bool) {
        self.inner.set_suspended(suspended);
    }

    fn suspended_print(&self, text: &str) {
        self.inner.suspended_print(text);
    }
}

/// Cierra el hito en curso y arranca el siguiente.
fn advance(live: &dyn LiveOutput, state: &mut GateState, label: &'static str) {
    finish(live, state);
    state.label = Some(label);
    state.since = Instant::now();
    state.heartbeat_at = state.since;
    live.stage(Some(label));
    live.log(&format!("gate substep started: {label}"));
}

/// Cierra el hito en curso con su tiempo real; sin hito, no-op.
fn finish(live: &dyn LiveOutput, state: &mut GateState) {
    if let Some(label) = state.label.take() {
        live.milestone(label, state.since.elapsed());
    }
}

/// `true` si `model_store` ya está escribiendo el snapshot: un staging
/// `.model-staging-*` con ficheros (vacío durante la descarga, que va a `.cache`).
fn staging_has_files(models: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(models) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with(".model-staging-")
            && std::fs::read_dir(entry.path()).is_ok_and(|mut dir| dir.next().is_some())
    })
}

impl CancelAwareProc<'_> {
    /// Corre el gate bajo la máquina de sub-hitos y restaura la salida viva.
    fn run_gate(
        &self,
        spawn: impl FnOnce() -> Result<CommandOutput, WizardError>,
    ) -> Result<CommandOutput, WizardError> {
        let Some(outer) = current_live_output() else {
            let started = Instant::now();
            tepochcalli::adapters::logging::trail_event(&format!(
                "gate substep started: {IMPORTING_STACK}"
            ));
            let out = spawn();
            if out.is_ok() {
                emit_milestone(IMPORTING_STACK, started.elapsed());
            } else {
                tepochcalli::adapters::logging::trail_event(&format!(
                    "gate substep ended without completing: {IMPORTING_STACK} ({}s elapsed in substep)",
                    started.elapsed().as_secs()
                ));
            }
            return out;
        };
        let stages = GateStages::start(Arc::clone(&outer), self.vault);
        set_live_output(Some(Arc::clone(&stages) as Arc<dyn LiveOutput>));
        let out = spawn();
        set_live_output(Some(outer));
        if out.is_ok() {
            stages.complete();
        } else {
            stages.log_abandoned();
        }
        out
    }
}

/// Lo mismo para el puerto HTTP: `run_phase4` pide `&dyn HttpClient` y llama
/// a `download`; aquí se enruta a `download_cancellable` sin tocar
/// `application::installer` ni la firma del puerto.
pub(crate) struct CancelAwareHttp<'a> {
    pub(crate) inner: &'a dyn HttpClient,
    pub(crate) cancel: &'a CancelToken,
}

impl HttpClient for CancelAwareHttp<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, WizardError> {
        self.inner.get(url)
    }

    fn download(&self, url: &str, dest: &Path, expected_sha256: &str) -> Result<(), WizardError> {
        self.inner
            .download_cancellable(url, dest, expected_sha256, self.cancel)
    }

    fn probe(&self, url: &str) -> Result<(), WizardError> {
        self.inner.probe(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use tepochcalli::ports::milestone_line;

    /// Runner silencioso: los sub-hitos no dependen de un hijo real.
    struct SilentRunner;

    impl CommandRunner for SilentRunner {
        fn run(
            &self,
            _program: &str,
            _args: &[&str],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            Ok(CommandOutput {
                status: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    /// Salida viva de test: guarda sub-hitos y líneas en vivo.
    #[derive(Default)]
    struct Collector {
        milestones: Mutex<Vec<String>>,
        progress: Mutex<Vec<String>>,
        logs: Mutex<Vec<String>>,
    }

    impl LiveOutput for Collector {
        fn log(&self, line: &str) {
            self.logs.lock().expect("líneas").push(line.to_string());
        }
        fn progress(&self, line: &str) {
            self.progress
                .lock()
                .expect("progreso vivos")
                .push(line.to_string());
        }
        fn stage(&self, _label: Option<&str>) {}
        fn milestone(&self, label: &str, elapsed: Duration) {
            self.milestones
                .lock()
                .expect("sub-hitos")
                .push(milestone_line(label, elapsed));
        }
    }

    fn collector() -> Arc<Collector> {
        Arc::new(Collector::default())
    }

    fn stage_of(stages: &GateStages) -> Option<&'static str> {
        stages.state.lock().expect("estado del gate").label
    }

    #[test]
    fn f5_f6_y_f7_mapean_sus_sub_hitos_por_argv() {
        assert!(matches!(
            step_for(&["python", "install", "3.12"]),
            Milestone::Label(CREATING_PYTHON)
        ));
        assert!(matches!(step_for(&["venv", "--clear"]), Milestone::Plain));
        assert!(matches!(
            step_for(&["sync", "--frozen"]),
            Milestone::Label(INSTALLING_PACKAGES)
        ));
        assert!(matches!(
            step_for(&["-c", "import torch"]),
            Milestone::Label(CHECKING_IMPORTS)
        ));
        assert!(matches!(
            step_for(&["-m", "tepochcalli_flow", "embed-check", "--model", "m"]),
            Milestone::Gate
        ));
        assert!(matches!(
            step_for(&["-m", "tepochcalli_flow", "refresh"]),
            Milestone::Label(INDEXING_VAULT)
        ));
        assert!(matches!(
            step_for(&["-m", "tepochcalli_flow", "probe-custom-code"]),
            Milestone::Plain
        ));
    }

    #[test]
    fn un_spawn_conocido_emite_su_sub_hito_una_sola_vez_y_con_tiempo() {
        let sink = collector();
        set_live_output(Some(Arc::clone(&sink) as Arc<dyn LiveOutput>));
        let cancel = CancelToken::new();
        let runner = SilentRunner;
        let aware = CancelAwareProc {
            inner: &runner,
            cancel: &cancel,
            vault: Path::new("/vault"),
        };
        let out = aware.run_with_timeout(
            "uv",
            &["python", "install", "3.12"],
            Path::new("/vault"),
            &[],
            Duration::from_secs(5),
        );
        set_live_output(None);
        assert!(out.is_ok());
        let milestones = sink.milestones.lock().expect("sub-hitos");
        assert_eq!(milestones.len(), 1, "un ✔ por comando: {milestones:?}");
        assert!(
            milestones[0].starts_with("✔ Creating Python environment ("),
            "nombre y tiempo reales: {milestones:?}"
        );
    }

    #[test]
    fn el_gate_avanza_import_descarga_carga_escritura_con_senales_reales() {
        let models = tempfile::tempdir().expect("tempdir de modelos");
        let sink = collector();
        let stages = GateStages::new(
            Arc::clone(&sink) as Arc<dyn LiveOutput>,
            models.path().to_path_buf(),
        );
        assert_eq!(stage_of(&stages), Some(IMPORTING_STACK));

        stages.progress("model.safetensors:  10%|█ | 1/10 [00:01<00:09]");
        assert_eq!(
            stage_of(&stages),
            Some(DOWNLOADING_MODEL),
            "la primera línea tqdm cierra el import"
        );

        stages.state.lock().expect("estado").progress_at = Instant::now() - Duration::from_secs(4);
        stages.tick();
        assert_eq!(stage_of(&stages), Some(LOADING_MODEL), "sin tqdm ⇒ carga");

        let staging = models.path().join(".model-staging-test");
        std::fs::create_dir_all(&staging).expect("staging");
        std::fs::write(staging.join("model.safetensors"), b"x").expect("snapshot");
        stages.tick();
        assert_eq!(
            stage_of(&stages),
            Some(WRITING_MODEL_FILES),
            "el staging con ficheros es la escritura"
        );

        std::fs::remove_dir_all(&staging).expect("rename simulado");
        stages.tick();
        assert_eq!(stage_of(&stages), None, "publicado: la escritura cierra");

        let milestones = sink.milestones.lock().expect("sub-hitos");
        let labels: Vec<&str> = milestones
            .iter()
            .map(|line| line.split(" (").next().unwrap_or_default())
            .collect();
        assert_eq!(
            labels,
            [
                "✔ Importing ML stack",
                "✔ Downloading model",
                "✔ Loading model",
                "✔ Writing model files"
            ],
            "cada sub-hito una vez y en orden"
        );
    }

    /// S2: cada sub-hito deja su línea de arranque en el log (no solo el ✔).
    #[test]
    fn el_gate_deja_linea_de_arranque_por_sub_hito() {
        let models = tempfile::tempdir().expect("tempdir de modelos");
        let sink = collector();
        let stages = GateStages::new(
            Arc::clone(&sink) as Arc<dyn LiveOutput>,
            models.path().to_path_buf(),
        );
        stages.progress("model.safetensors:  10%|█ | 1/10 [00:01<00:09]");
        let logs = sink.logs.lock().expect("líneas");
        assert!(
            logs.contains(&format!("gate substep started: {IMPORTING_STACK}")),
            "{logs:?}"
        );
        assert!(
            logs.contains(&format!("gate substep started: {DOWNLOADING_MODEL}")),
            "{logs:?}"
        );
    }

    /// S2: el heartbeat solo vence tras >60 s en el mismo sub-hito.
    #[test]
    fn el_heartbeat_vence_tras_60s_sin_cambio_de_sub_hito() {
        let now = Instant::now();
        let minute_ago = now - Duration::from_secs(61);
        assert!(heartbeat_due(
            Some(IMPORTING_STACK),
            minute_ago,
            minute_ago,
            now
        ));
        assert!(!heartbeat_due(
            Some(IMPORTING_STACK),
            now - Duration::from_secs(30),
            minute_ago,
            now
        ));
        assert!(!heartbeat_due(
            Some(IMPORTING_STACK),
            minute_ago,
            now - Duration::from_secs(5),
            now
        ));
        assert!(!heartbeat_due(None, minute_ago, minute_ago, now));
    }

    /// S2: al morir el gate, el log dice en qué sub-hito y desde cuándo.
    #[test]
    fn el_gate_abandonado_deja_el_tiempo_en_el_sub_hito() {
        let models = tempfile::tempdir().expect("tempdir de modelos");
        let sink = collector();
        let stages = GateStages::new(
            Arc::clone(&sink) as Arc<dyn LiveOutput>,
            models.path().to_path_buf(),
        );
        stages.state.lock().expect("estado").since = Instant::now() - Duration::from_secs(125);
        stages.log_abandoned();
        let logs = sink.logs.lock().expect("líneas");
        let last = logs.last().expect("línea de abandono");
        assert!(last.contains(IMPORTING_STACK), "{last}");
        assert!(last.contains("125s elapsed"), "{last}");
    }
}
