//! I4-I5 `CancelAware*` adapters and their sub-milestones (name + real time):
//! cut of the 701-1000 section that the `install_phases` header already
//! anticipated.
//!
//! `CancelAwareProc` converts venv/I5's `run_with_timeout` to
//! `run_cancellable` and names its sub-milestones in the bar; the I5 gate
//! adds a small state machine powered by REAL signals from the child.
//!
//! 501-700 threshold justified: adapters + gate state machine in a
//! single topic, with its tests; splitting it is the recorded debt of
//! S4.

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

/// The I5 sidecar lives in `application::phase7`, which does not receive a
/// token: this adapter causes its `run_with_timeout` to honor the shared
/// token without changing the public signature of that phase (nor that of the
/// port). It also names the venv/I5 sub-milestones (name + real time) in the
/// active bar.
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
                // The metadata probe and the cancelable gate arrive here
                // because of the port default (`run_cancellable` →
                // `run_with_timeout`).
                self.run_gate(spawn)
            }
        }
    }
}

/// Venv/I5 sub-milestones: the SAME name in the bar, in the log and in the
/// closure.
const CREATING_PYTHON: &str = "Creating Python environment";
const INSTALLING_PACKAGES: &str = "Installing packages";
const CHECKING_IMPORTS: &str = "Checking imports";
const IMPORTING_STACK: &str = "Importing ML stack";
const DOWNLOADING_MODEL: &str = "Downloading model";
const LOADING_MODEL: &str = "Loading model";
const WRITING_MODEL_FILES: &str = "Writing model files";
const INDEXING_VAULT: &str = "Indexing vault";

/// How to implement a venv spawn.
enum Milestone {
    /// A `✔ label` upon successful completion of
    /// the command.
    Label(&'static str),
    /// Gate `embed-check`: import → download → load → write.
    Gate,
    /// Without its own sub-milestone (`uv --version`, metadata
    /// probe, ...).
    Plain,
}

/// Sub-milestone by argv: I4 (`uv python`/`venv`) and I5 (`sync` + import
/// check, gate and sidecar). Any other spawn remains in `Plain` (no false tag).
fn step_for(args: &[&str]) -> Milestone {
    // `-P` before `-m`/`-c` keeps the vault cwd out of `sys.path`; milestone
    // on the interpreter flag that follows it.
    let args = match args.first().copied() {
        Some("-P") => args.get(1..).unwrap_or_default(),
        _ => args,
    };
    match args.first().copied() {
        // `uv python install` lowers CPython; `uv venv` is its closure (same
        // milestone, without duplicating the ✔: only the first one is
        // tagged).
        Some("python") => Milestone::Label(CREATING_PYTHON),
        Some("sync") => Milestone::Label(INSTALLING_PACKAGES),
        Some("-c") => Milestone::Label(CHECKING_IMPORTS),
        _ if args.contains(&"embed-check") => Milestone::Gate,
        _ if args.contains(&"refresh") => Milestone::Label(INDEXING_VAULT),
        _ => Milestone::Plain,
    }
}

/// Closes a simple sub-milestone with its current time; without live output it
/// goes as text.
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

/// Silence from tqdm that closes the download (then all that remains is to load
/// and save).
const GATE_QUIET: Duration = Duration::from_secs(3);
const GATE_TICK: Duration = Duration::from_millis(250);
/// With no signal from the child during this period, the monitor leaves a
/// heartbeat in the log (S2): a cold import in fuseblk should not look
/// like a silent hang.
const GATE_HEARTBEAT: Duration = Duration::from_secs(60);

/// Gate status: milestone in progress and last sign of
/// progress.
struct GateState {
    label: Option<&'static str>,
    since: Instant,
    progress_at: Instant,
    heartbeat_at: Instant,
}

/// Does it play heartbeat? Active sub-milestone without change since
/// `since` and without heartbeat since `heartbeat_at`, both ago more
/// than [`GATE_HEARTBEAT`].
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

/// Sub-milestones of the gate derived from REAL signals from the child: the
/// first line tqdm closes the import, three seconds without tqdm closes the
/// download and the non-empty staging (`.model-staging-*`,
/// `model_store.ensure_local_model`) marks the writing of the snapshot.
/// Without a sign, a milestone cannot be invented.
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
        // `models/` is the same `HF_HOME` that passes `flow_cli` to
        // the child.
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

    /// Transitions by time/staging status (runs on the monitor).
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

    /// Successful gate closing: issues the ✔ of the milestone in progress and
    /// stops the monitor.
    fn complete(&self) {
        self.stop_monitor();
        if let Ok(mut state) = self.state.lock() {
            finish(&*self.inner, &mut state);
        }
    }

    /// Error path (timeout/cancel/failure): leaves in the log how long the
    /// sub-milestone was active before dying, instead of being silent (S2).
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
        // Failure or Cancellation: The halfway milestone is NOT
        // considered completed.
        self.stop_monitor();
        self.inner.stage(None);
    }
}

impl LiveOutput for GateStages {
    fn log(&self, line: &str) {
        self.inner.log(line);
    }

    /// S2: the entire child line crosses the gate without truncating
    /// (file).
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

/// Closes the current milestone and starts the
/// next one.
fn advance(live: &dyn LiveOutput, state: &mut GateState, label: &'static str) {
    finish(live, state);
    state.label = Some(label);
    state.since = Instant::now();
    state.heartbeat_at = state.since;
    live.stage(Some(label));
    live.log(&format!("gate substep started: {label}"));
}

/// Closes the current milestone with its real time; no
/// milestone, no-op.
fn finish(live: &dyn LiveOutput, state: &mut GateState) {
    if let Some(label) = state.label.take() {
        live.milestone(label, state.since.elapsed());
    }
}

/// `true` if `model_store` is already writing the snapshot: a staging
/// `.model-staging-*` with files (empty during download, which goes to `.cache`).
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
    /// Runs the gate under the sub-milestone machine and restores the live
    /// output.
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

/// Same for the HTTP port: `run_phase4` asks for `&dyn HttpClient` and calls
/// `download`; here it is routed to `download_cancellable` without touching
/// `application::installer` or the port signing.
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

    /// Silent runner: sub-milestones do not depend on a real child.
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

    /// Test live output: stores sub-milestones and live lines.
    #[derive(Default)]
    struct Collector {
        milestones: Mutex<Vec<String>>,
        progress: Mutex<Vec<String>>,
        logs: Mutex<Vec<String>>,
    }

    impl LiveOutput for Collector {
        fn log(&self, line: &str) {
            self.logs.lock().expect("lines").push(line.to_string());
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
        stages.state.lock().expect("gate state").label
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
        // `-P` prefix keeps the same milestones.
        assert!(matches!(
            step_for(&["-P", "-c", "import torch"]),
            Milestone::Label(CHECKING_IMPORTS)
        ));
        assert!(matches!(
            step_for(&[
                "-P",
                "-m",
                "tepochcalli_flow",
                "embed-check",
                "--model",
                "m"
            ]),
            Milestone::Gate
        ));
        assert!(matches!(
            step_for(&["-P", "-m", "tepochcalli_flow", "refresh"]),
            Milestone::Label(INDEXING_VAULT)
        ));
        assert!(matches!(
            step_for(&["-P", "-m", "tepochcalli_flow", "probe-custom-code"]),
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
        assert_eq!(milestones.len(), 1, "one ✔ per command: {milestones:?}");
        assert!(
            milestones[0].starts_with("✔ Creating Python environment ("),
            "real name and time: {milestones:?}"
        );
    }

    #[test]
    fn el_gate_avanza_import_descarga_carga_escritura_con_senales_reales() {
        let models = tempfile::tempdir().expect("models tempdir");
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
            "the first tqdm line closes the import"
        );

        stages.state.lock().expect("estado").progress_at = Instant::now() - Duration::from_secs(4);
        stages.tick();
        assert_eq!(stage_of(&stages), Some(LOADING_MODEL), "no tqdm ⇒ loading");

        let staging = models.path().join(".model-staging-test");
        std::fs::create_dir_all(&staging).expect("staging");
        std::fs::write(staging.join("model.safetensors"), b"x").expect("snapshot");
        stages.tick();
        assert_eq!(
            stage_of(&stages),
            Some(WRITING_MODEL_FILES),
            "the staging with files is the write"
        );

        std::fs::remove_dir_all(&staging).expect("rename simulado");
        stages.tick();
        assert_eq!(stage_of(&stages), None, "published: the write closes");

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
            "each sub-milestone once and in order"
        );
    }

    /// S2: each sub-milestone leaves its startup line in the log (not only the ✔).
    #[test]
    fn el_gate_deja_linea_de_arranque_por_sub_hito() {
        let models = tempfile::tempdir().expect("models tempdir");
        let sink = collector();
        let stages = GateStages::new(
            Arc::clone(&sink) as Arc<dyn LiveOutput>,
            models.path().to_path_buf(),
        );
        stages.progress("model.safetensors:  10%|█ | 1/10 [00:01<00:09]");
        let logs = sink.logs.lock().expect("lines");
        assert!(
            logs.contains(&format!("gate substep started: {IMPORTING_STACK}")),
            "{logs:?}"
        );
        assert!(
            logs.contains(&format!("gate substep started: {DOWNLOADING_MODEL}")),
            "{logs:?}"
        );
    }

    /// S2: the heartbeat only expires after >60 s on the same sub-milestone.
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

    /// S2: upon the gate dying, the log says on which sub-milestone and since when.
    #[test]
    fn el_gate_abandonado_deja_el_tiempo_en_el_sub_hito() {
        let models = tempfile::tempdir().expect("models tempdir");
        let sink = collector();
        let stages = GateStages::new(
            Arc::clone(&sink) as Arc<dyn LiveOutput>,
            models.path().to_path_buf(),
        );
        stages.state.lock().expect("estado").since = Instant::now() - Duration::from_secs(125);
        stages.log_abandoned();
        let logs = sink.logs.lock().expect("lines");
        let last = logs.last().expect("abandonment line");
        assert!(last.contains(IMPORTING_STACK), "{last}");
        assert!(last.contains("125s elapsed"), "{last}");
    }
}
