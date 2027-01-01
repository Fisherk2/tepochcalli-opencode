//! Fakes for the 5 ports + shared runtime fixtures: scripted,
//! in-memory, std-only (plus `sha2`/`tempfile`, already crate deps — no
//! dependencias nuevas).

// `common` is a shared module: each target uses a subset of the fakes,
// so what is unused in that target is not dead code. A single allow here
// covers the module and its submodules (helpers).
#![allow(dead_code)]

pub mod helpers;
pub mod hf;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tepochcalli::adapters::HeadlessUi;
use tepochcalli::application::flow_contract::PROBE_SUBCOMMAND;
use tepochcalli::domain::{choose, CancelToken, MenuAction, MenuSpec};
use tepochcalli::ports::{
    set_active_progress, set_live_output, CommandOutput, CommandRunner, GpuInfo, HostProbe,
    HttpClient, LiveOutput, MenuView, MergeReport, PayloadSource, Progress, ProgressSpec, Ui,
};
use tepochcalli::WizardError;

/// Metadata-only response of the flow probe: old scripts only
/// modelled `embed-check`/`refresh`, so the fake answers the probe without
/// consuming them (it spawns nothing). A test wanting another answer uses
/// `with_probe`.
#[must_use]
pub fn probe_ok() -> CommandOutput {
    CommandOutput {
        status: 0,
        stdout:
            "{\"ok\":true,\"custom_code\":false,\"py_files\":[],\"repo\":\"acme/embed\",\"revision\":\"1111111111111111111111111111111111111111\"}"
                .to_string(),
        stderr: String::new(),
    }
}

/// Probe with a custom code: the `.py` files the guard must
/// list in the warning, with the same 40-hex SHA as the neutral fixture.
pub fn recording_probe_custom(
    model: &str,
    sha: &str,
    files: &[&str],
) -> Result<CommandOutput, WizardError> {
    let entries = files
        .iter()
        .map(|file| format!("\"{file}\""))
        .collect::<Vec<_>>()
        .join(",");
    Ok(CommandOutput {
        status: 0,
        stdout: format!(
            "{{\"ok\":true,\"custom_code\":true,\"py_files\":[{entries}],\
             \"repo\":\"{model}\",\"revision\":\"{sha}\"}}"
        ),
        stderr: String::new(),
    })
}

fn is_probe(args: &[&str]) -> bool {
    args.contains(&PROBE_SUBCOMMAND)
}

/// `CommandRunner` fake: replays a script of outputs/errors in order.
/// Exhausted script (or unexpected call count) is `Internal` — a test bug.
pub struct FakeProc {
    script: RefCell<VecDeque<Result<CommandOutput, WizardError>>>,
    probe: RefCell<Option<Result<CommandOutput, WizardError>>>,
}

impl FakeProc {
    /// Build from any ordered script of results.
    pub fn scripted(script: impl IntoIterator<Item = Result<CommandOutput, WizardError>>) -> Self {
        Self {
            script: RefCell::new(script.into_iter().collect()),
            probe: RefCell::new(None),
        }
    }

    /// Override the metadata probe response (one call).
    #[must_use]
    pub fn with_probe(self, out: Result<CommandOutput, WizardError>) -> Self {
        *self.probe.borrow_mut() = Some(out);
        self
    }
}

impl CommandRunner for FakeProc {
    fn run(
        &self,
        _program: &str,
        args: &[&str],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        if is_probe(args) {
            return self
                .probe
                .borrow_mut()
                .take()
                .unwrap_or_else(|| Ok(probe_ok()));
        }
        self.script
            .borrow_mut()
            .pop_front()
            .unwrap_or(Err(WizardError::Internal))
    }
}

/// `HttpClient` fake: in-memory `url -> bytes` map; unknown urls are
/// `NetDownload`, and a SHA-256 mismatch on `download` is `PayloadCorrupt`.
pub struct FakeHttp {
    files: HashMap<String, Vec<u8>>,
}

impl FakeHttp {
    /// Serve exactly these urls.
    pub fn new(files: HashMap<String, Vec<u8>>) -> Self {
        Self { files }
    }
}

impl HttpClient for FakeHttp {
    fn get(&self, url: &str) -> Result<Vec<u8>, WizardError> {
        self.files.get(url).cloned().ok_or(WizardError::NetDownload)
    }

    fn download(&self, url: &str, dest: &Path, expected_sha256: &str) -> Result<(), WizardError> {
        let bytes = self.get(url)?;
        let actual: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != expected_sha256 {
            return Err(WizardError::PayloadCorrupt);
        }
        std::fs::write(dest, &bytes).map_err(|_| WizardError::DiskFull)?;
        Ok(())
    }

    fn probe(&self, url: &str) -> Result<(), WizardError> {
        let _ = url;
        // Existing fixtures model payloads, not reachability; T13 tests use DeadNetwork.
        Ok(())
    }
}

/// Network down: `probe` fails in a typed way and serves nothing (R-offline-1).
pub struct DeadNetwork;

impl HttpClient for DeadNetwork {
    fn get(&self, _url: &str) -> Result<Vec<u8>, WizardError> {
        Err(WizardError::NetDownload)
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

/// `HostProbe` fake: fully configurable fixtures, `None` = probe failed.
/// With a snapshot counter (L5-1): the menu must capture the facts ONCE
/// per run, not re-probe per row.
pub struct FakeHost {
    ram_total_gb: Option<f64>,
    ram_available_gb: Option<f64>,
    disk_free_gb: Option<f64>,
    gpus: Vec<GpuInfo>,
    gpu_tool_present: bool,
    snapshots: RefCell<usize>,
}

impl FakeHost {
    /// Build with explicit fixture values (empty vec = probe failed, D8.2).
    pub fn new(
        ram_total_gb: Option<f64>,
        ram_available_gb: Option<f64>,
        disk_free_gb: Option<f64>,
        gpus: Vec<GpuInfo>,
    ) -> Self {
        Self {
            ram_total_gb,
            ram_available_gb,
            disk_free_gb,
            gpus,
            gpu_tool_present: false,
            snapshots: RefCell::new(0),
        }
    }

    /// Express a present `nvidia-smi`/`rocm-smi` that produced no GPU: an
    /// empty `gpus` answers `GpuProbeOutcome::Failed` instead of `ToolAbsent`.
    #[must_use]
    pub fn with_gpu_probe_failed(mut self) -> Self {
        self.gpu_tool_present = true;
        self
    }

    /// Snapshots served: 1 per menu run (pin L5-1). `allow` because
    /// targets without this pin do not touch it (common is a shared module).
    #[allow(dead_code)]
    pub fn snapshot_count(&self) -> usize {
        *self.snapshots.borrow()
    }
}

/// Host with no GPU for the `UpdateDeps` test (U4/U5 inert by artifact):
/// `FakeHost` is not `Sync` (it holds a `RefCell`), so it cannot live in a
/// `static`; the leak per call is the accepted cost in tests.
pub fn no_gpu_host() -> &'static FakeHost {
    Box::leak(Box::new(FakeHost::new(None, None, None, Vec::new())))
}

impl HostProbe for FakeHost {
    fn ram_total_gb(&self) -> Option<f64> {
        self.ram_total_gb
    }

    fn ram_available_gb(&self) -> Option<f64> {
        self.ram_available_gb
    }

    fn disk_free_gb(&self, _path: &Path) -> Option<f64> {
        self.disk_free_gb
    }

    fn gpus(&self) -> Vec<GpuInfo> {
        self.gpus.clone()
    }

    fn gpu_probe_outcome(&self, gpus: &[GpuInfo]) -> tepochcalli::ports::GpuProbeOutcome {
        tepochcalli::ports::GpuProbeOutcome::from_probe(self.gpu_tool_present, gpus)
    }

    fn snapshot(&self) -> tepochcalli::ports::HostFacts {
        *self.snapshots.borrow_mut() += 1;
        let gpus = self.gpus.clone();
        let gpu_probe_outcome = self.gpu_probe_outcome(&gpus);
        tepochcalli::ports::HostFacts {
            ram_total_gb: self.ram_total_gb,
            ram_available_gb: self.ram_available_gb,
            gpus,
            gpu_probe_outcome,
        }
    }
}

/// `PayloadSource` fake: copies a fixture dir tree into `dest`.
pub struct FakePayload {
    src: PathBuf,
}

impl FakePayload {
    /// Serve copies of the fixture tree under `src`.
    pub fn new(src: &Path) -> Self {
        Self {
            src: src.to_path_buf(),
        }
    }
}

impl PayloadSource for FakePayload {
    fn materialize_report(&self, dest: &Path) -> Result<MergeReport, WizardError> {
        let mut written = Vec::new();
        let entries = std::fs::read_dir(&self.src).map_err(|_| WizardError::PayloadCorrupt)?;
        for entry in entries {
            let entry = entry.map_err(|_| WizardError::PayloadCorrupt)?;
            let name = entry.file_name();
            let target = dest.join(&name);
            std::fs::copy(entry.path(), &target).map_err(|_| WizardError::DiskFull)?;
            written.push(target);
        }
        Ok(MergeReport {
            written,
            skipped: Vec::new(),
        })
    }

    // The fake does not reimplement staging semantics: it delegates to the real
    // adapter (H7 tests exercise the production path).
    fn stage_scopes(
        &self,
        dest: &Path,
        scopes: &[&str],
        excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        tepochcalli::adapters::payload::stage_tree(&self.src, dest, scopes, excludes, cancel)
    }
}

/// Cancellation fake `Ui` (H7/H8): delegates to [`HeadlessUi`] and, in
/// `run_cancellable`, fires the token BEFORE the work — the deterministic case
/// "the user cancelled when opening the screen".
#[derive(Default)]
pub struct CancellingUi {
    inner: HeadlessUi,
}

impl Ui for CancellingUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        self.inner.panel(title, body);
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
    }

    fn run_cancellable(&self, _title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
        cancel.cancel();
        work();
    }
}

/// Canned answers for `ScriptedUi`, consumed in call order.
#[derive(Default)]
pub struct FakeUiScript {
    /// Answers for successive `select` calls (chosen option index).
    pub selects: VecDeque<usize>,
    /// Answers for successive `input` calls.
    pub inputs: VecDeque<String>,
}

/// `Ui` fake: returns canned answers; exhausted script is `UserAborted`.
pub struct ScriptedUi {
    script: RefCell<FakeUiScript>,
}

impl ScriptedUi {
    /// Answer from this script, in call order.
    pub fn new(script: FakeUiScript) -> Self {
        Self {
            script: RefCell::new(script),
        }
    }
}

impl Ui for ScriptedUi {
    fn select(
        &self,
        _prompt: &str,
        _options: &[&str],
        _default_index: usize,
    ) -> Result<usize, WizardError> {
        self.script
            .borrow_mut()
            .selects
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input(&self, _prompt: &str, _default: Option<&str>) -> Result<String, WizardError> {
        self.script
            .borrow_mut()
            .inputs
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input_secret(&self, _prompt: &str) -> Result<String, WizardError> {
        // Same queue as `input`: the script does not specify echo.
        self.script
            .borrow_mut()
            .inputs
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn panel(&self, _title: &str, _body: &str) {}

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        // Same queue as `select`: the script picks by button index.
        let index = self
            .script
            .borrow_mut()
            .selects
            .pop_front()
            .ok_or(WizardError::UserAborted)?;
        choose(view.spec, index)
    }
}

// --- RecordingProc: CommandRunner fake that RECORDS argv/env (T12/T16) ---

/// A recorded child invocation: program, argv, cwd and env (own copies).
#[derive(Debug, Clone)]
pub struct Call {
    /// Launched program (venv interpreter or binary).
    pub program: String,
    /// Arguments, in order.
    pub args: Vec<String>,
    /// Execution directory.
    pub cwd: PathBuf,
    /// Explicit environment variables of the call.
    pub env: Vec<(String, String)>,
}

/// `CommandRunner` fake that RECORDS each call before replaying the
/// script: the only way to assert "the gate was not launched" / "the key reached
/// only a child's env" (FakeProc does not store argv/env). Script exhausted
/// (or unexpected call) is `Internal` — a test bug.
pub struct RecordingProc {
    script: RefCell<VecDeque<Result<CommandOutput, WizardError>>>,
    calls: RefCell<Vec<Call>>,
    probe: RefCell<Option<Result<CommandOutput, WizardError>>>,
    probe_calls: RefCell<Vec<Call>>,
}

impl RecordingProc {
    /// Build from any ordered script of results.
    pub fn scripted(script: impl IntoIterator<Item = Result<CommandOutput, WizardError>>) -> Self {
        Self {
            script: RefCell::new(script.into_iter().collect()),
            calls: RefCell::new(Vec::new()),
            probe: RefCell::new(None),
            probe_calls: RefCell::new(Vec::new()),
        }
    }

    /// Override the metadata probe response (one call); the call is then
    /// recorded in `probe_calls` instead of `calls`.
    #[must_use]
    pub fn with_probe(self, out: Result<CommandOutput, WizardError>) -> Self {
        *self.probe.borrow_mut() = Some(out);
        self
    }

    /// Calls recorded so far (own copies), without the probe.
    pub fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    /// Metadata probe calls (full argv, no bones).
    pub fn probe_calls(&self) -> Vec<Call> {
        self.probe_calls.borrow().clone()
    }
}

impl CommandRunner for RecordingProc {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError> {
        let call = Call {
            program: program.to_string(),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            cwd: cwd.to_path_buf(),
            env: env
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        };
        if is_probe(args) {
            self.probe_calls.borrow_mut().push(call);
            return self
                .probe
                .borrow_mut()
                .take()
                .unwrap_or_else(|| Ok(probe_ok()));
        }
        self.calls.borrow_mut().push(call);
        self.script
            .borrow_mut()
            .pop_front()
            .unwrap_or(Err(WizardError::Internal))
    }
}

// --- TapUi: fake Ui that records everything and answers by script (T11(g)) ---

/// Recorded UI event, in call order (the answer comes from the script,
/// never from the event).
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// `select`: prompt, options and preselected row.
    Select {
        /// Prompt mostrado.
        prompt: String,
        /// Options shown, in order.
        options: Vec<String>,
        /// Fila preseleccionada.
        default: usize,
    },
    /// `input`: prompt (echo channel) and the default fill offered
    /// (`None` = no default — ADR-020 pin of the free-id prompts).
    Input {
        /// Prompt mostrado.
        prompt: String,
        /// Default value offered to the user, if any.
        default: Option<String>,
    },
    /// `input_secret`: prompt (channel with NO echo).
    Secret {
        /// Prompt mostrado.
        prompt: String,
    },
    /// `panel`: title and body.
    Panel {
        /// Panel title.
        title: String,
        /// Panel body.
        body: String,
    },
}

/// `Ui` fake that records every prompt/panel (never the answers) and
/// answers from its script; exhausted script is `UserAborted` (same
/// invariant as `ScriptedUi`). `captured()` exposes the exact capture formats
/// asserted by `int_embedder_menu`; `events()` gives the sequence
/// ordered for the step-order and panel tests.
pub struct TapUi {
    selects: RefCell<VecDeque<usize>>,
    inputs: RefCell<VecDeque<String>>,
    events: RefCell<Vec<UiEvent>>,
}

impl TapUi {
    /// Answers from this script, in call order.
    pub fn new(selects: Vec<usize>, inputs: Vec<String>) -> Self {
        Self {
            selects: RefCell::new(selects.into()),
            inputs: RefCell::new(inputs.into()),
            events: RefCell::new(Vec::new()),
        }
    }

    /// Recorded events, in order.
    pub fn events(&self) -> Vec<UiEvent> {
        self.events.borrow().clone()
    }

    /// Text capture with the menu's exact formats:
    /// `SELECT default={d} {prompt} :: {opts}` · `INPUT {p}` ·
    /// `SECRET INPUT {p}` · `PANEL {t} :: {b}`.
    pub fn captured(&self) -> Vec<String> {
        self.events
            .borrow()
            .iter()
            .map(|event| match event {
                UiEvent::Select {
                    prompt,
                    options,
                    default,
                } => format!(
                    "SELECT default={default} {prompt} :: {}",
                    options.join(" | ")
                ),
                UiEvent::Input { prompt, .. } => format!("INPUT {prompt}"),
                UiEvent::Secret { prompt } => format!("SECRET INPUT {prompt}"),
                UiEvent::Panel { title, body } => format!("PANEL {title} :: {body}"),
            })
            .collect()
    }

    /// `(title, body)` of the emitted panels, in call order.
    pub fn panels(&self) -> Vec<(String, String)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                UiEvent::Panel { title, body } => Some((title.clone(), body.clone())),
                _ => None,
            })
            .collect()
    }
}

impl Ui for TapUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.events.borrow_mut().push(UiEvent::Select {
            prompt: prompt.to_string(),
            options: options.iter().map(|o| (*o).to_string()).collect(),
            default: default_index,
        });
        self.selects
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.events.borrow_mut().push(UiEvent::Input {
            prompt: prompt.to_string(),
            default: default.map(str::to_string),
        });
        self.inputs
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.events.borrow_mut().push(UiEvent::Secret {
            prompt: prompt.to_string(),
        });
        self.inputs
            .borrow_mut()
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn panel(&self, title: &str, body: &str) {
        self.events.borrow_mut().push(UiEvent::Panel {
            title: title.to_string(),
            body: body.to_string(),
        });
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        // Delegation: records a `Select` with the menu labels and validates the
        // index against the enabled buttons.
        let labels: Vec<&str> = view.spec.buttons.iter().map(|b| b.action.label()).collect();
        let index = self.select("menu", &labels, 0)?;
        choose(view.spec, index)
    }
}

/// `MenuView` of the port tests: fixed versions and embedder without
/// configuring (the real values are built by `home_view` in production).
pub fn menu_view(spec: &MenuSpec) -> MenuView<'_> {
    MenuView {
        spec,
        wizard: "0.2.0",
        installed: Some("0.1.0"),
        embedder: "not configured",
        vault: "/vault",
    }
}

// --- Fixtures of an installed vault and of the gate (T16/T17) ---

/// Standard host for swap/menu/atomicity: 16 GiB RAM (total and available),
/// 100 GiB free and no GPU.
pub fn host_16gb() -> FakeHost {
    FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new())
}

/// Core of an already-installed vault (T16/T17): runtime dirs, local config,
/// index sidecar, live index and venv interpreter. The rest of the
/// fixture (HF caches, user files) stays in each test.
pub fn seed_runtime(vault: &Path, config_model: &str, meta_model: &str) {
    let rt = vault.join(".tepochcalli");
    for dir in ["db", "models", "bin", "venv/bin"] {
        std::fs::create_dir_all(rt.join(dir)).expect("runtime dir fixture");
    }
    std::fs::write(
        rt.join("tepochcalli.toml"),
        format!("[embedding]\nprovider = \"local\"\nmodel = \"{config_model}\"\n"),
    )
    .expect("config fixture");
    std::fs::write(
        rt.join("db").join("index-meta.json"),
        format!("{{\"model\":\"{meta_model}\",\"dims\":384}}\n"),
    )
    .expect("index-meta fixture");
    std::fs::write(rt.join("db").join("chunks.lance"), b"live-index-bytes")
        .expect("live index fixture");
    std::fs::write(rt.join("venv").join("bin").join("python"), b"fake-python")
        .expect("venv python fixture");
}

/// OK output of the test-embed gate (T12 contract). `rss` is `Option`:
/// production parsing admits its absence and the fixture may omit it
/// (`None`); a direct `u64` still works for fixtures with a measurement.
pub fn gate_ok(
    model: &str,
    dims: u32,
    rss: impl Into<Option<u64>>,
) -> Result<CommandOutput, WizardError> {
    let mut stdout = format!("{{\"ok\":true,\"model\":\"{model}\",\"dims\":{dims}");
    if let Some(rss) = rss.into() {
        stdout.push_str(&format!(",\"rss_peak_bytes\":{rss}"));
    }
    stdout.push('}');
    Ok(CommandOutput {
        status: 0,
        stdout,
        stderr: String::new(),
    })
}

/// OK output of a fake child (`status` 0, empty stderr).
pub fn cmd_ok(stdout: &str) -> Result<CommandOutput, WizardError> {
    Ok(CommandOutput {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

/// Update backup directories (`<prefix><UTC>`) at the vault root,
/// sorted. Backups are never purged (ADR-024 §4.3).
pub fn backup_dirs(vault: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(vault)
        .expect("vault readable")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path.file_name().is_some_and(|name| {
                    name.to_string_lossy()
                        .starts_with(tepochcalli::application::UPDATE_BACKUP_PREFIX)
                })
        })
        .collect();
    out.sort();
    out
}

/// `Ui` that captures the `ProgressSpec` and the `done()` counter of each
/// `run_stages`, delegating the rest to `TapUi` (panels/events). What the
/// tests assert is the product's milestone DECLARATION, not the render.
pub struct ProgressTapUi {
    inner: TapUi,
    specs: RefCell<Vec<ProgressSpec>>,
    done: RefCell<Vec<usize>>,
}

impl ProgressTapUi {
    /// No script: flows that only declare milestones never ask for answers.
    pub fn new() -> Self {
        Self::default()
    }

    /// With script (beta.18): captures specs AND answers prompts like `TapUi`.
    pub fn with_script(selects: Vec<usize>, inputs: Vec<String>) -> Self {
        Self {
            inner: TapUi::new(selects, inputs),
            specs: RefCell::new(Vec::new()),
            done: RefCell::new(Vec::new()),
        }
    }

    /// Text capture delegated to the internal `TapUi`.
    pub fn captured(&self) -> Vec<String> {
        self.inner.captured()
    }

    /// Specs of each `run_stages`, in call order.
    pub fn specs(&self) -> Vec<ProgressSpec> {
        self.specs.borrow().clone()
    }

    /// `done()` counter after each `run_stages`, in call order.
    pub fn done(&self) -> Vec<usize> {
        self.done.borrow().clone()
    }

    /// Emitted panels, in order (delegated to `TapUi`).
    pub fn panels(&self) -> Vec<(String, String)> {
        self.inner.panels()
    }
}

impl Default for ProgressTapUi {
    fn default() -> Self {
        Self {
            inner: TapUi::new(vec![], vec![]),
            specs: RefCell::new(Vec::new()),
            done: RefCell::new(Vec::new()),
        }
    }
}

impl Ui for ProgressTapUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        self.inner.panel(title, body);
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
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
        self.specs.borrow_mut().push(spec.clone());
        self.done.borrow_mut().push(progress.done());
    }
}

/// `LiveOutput` capturing the operation's log lines (F7: scans and
/// warnings travel via `emit_log`, not via panels). Installed with
/// [`LogSink::install`] on the test thread and removed with
/// [`LogSink::uninstall`]. Optionally cancels a token upon seeing a
/// line (deterministic cancellation point mid-run).
pub struct LogSink {
    lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    cancel_on: Option<(String, CancelToken)>,
}

impl LogSink {
    /// Sink that only captures, installed as live output of this thread.
    pub fn install() -> std::sync::Arc<Self> {
        let sink = std::sync::Arc::new(Self {
            lines: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            cancel_on: None,
        });
        set_live_output(Some(
            std::sync::Arc::clone(&sink) as std::sync::Arc<dyn LiveOutput>
        ));
        sink
    }

    /// Sink that also fires `token` when capturing a line containing
    /// `needle` (replaces the old panel trigger R1).
    pub fn install_cancelling(needle: &str, token: CancelToken) -> std::sync::Arc<Self> {
        let sink = std::sync::Arc::new(Self {
            lines: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            cancel_on: Some((needle.to_string(), token)),
        });
        set_live_output(Some(
            std::sync::Arc::clone(&sink) as std::sync::Arc<dyn LiveOutput>
        ));
        sink
    }

    /// Removes the live output installed by this sink.
    pub fn uninstall() {
        set_live_output(None);
    }

    /// Captured lines, joined by `\n`.
    pub fn text(&self) -> String {
        self.lines.lock().expect("lines of the sink").join("\n")
    }
}

impl LiveOutput for LogSink {
    fn log(&self, line: &str) {
        if let Some((needle, token)) = &self.cancel_on {
            if line.contains(needle.as_str()) {
                token.cancel();
            }
        }
        self.lines
            .lock()
            .expect("lines of the sink")
            .push(line.to_string());
    }

    fn progress(&self, _line: &str) {}

    fn stage(&self, _label: Option<&str>) {}

    fn milestone(&self, _label: &str, _elapsed: std::time::Duration) {}
}
