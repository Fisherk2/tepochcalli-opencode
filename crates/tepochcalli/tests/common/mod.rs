//! Fakes de los 5 ports + fixtures compartidos de runtime: scripted,
//! in-memory, std-only (más `sha2`/`tempfile`, ya deps del crate — sin
//! dependencias nuevas).

// `common` es módulo compartido: cada target usa un subconjunto de los fakes,
// así que lo no usado en ese target no es código muerto. Un único allow aquí
// cubre el módulo y sus submódulos (helpers).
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

/// Respuesta metadata-only del probe del flow: los scripts antiguos solo
/// modelaban `embed-check`/`refresh`, así que el fake responde el probe sin
/// consumirlos (ni spawnea nada). Un test que quiera otra respuesta usa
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

/// Probe con código personalizado: los ficheros `.py` que el guard debe
/// listar en la advertencia, con el mismo SHA de 40 hex del fixture neutral.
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
        // Los fixtures existentes modelan payloads, no alcanzabilidad; los tests de T13 usan DeadNetwork.
        Ok(())
    }
}

/// Red caída: `probe` falla tipado y no sirve nada (R-offline-1).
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
/// Con contador de snapshots (L5-1): el menú debe capturar los facts UNA
/// vez por corrida, no re-probar por fila.
pub struct FakeHost {
    ram_total_gb: Option<f64>,
    ram_available_gb: Option<f64>,
    disk_free_gb: Option<f64>,
    gpus: Vec<GpuInfo>,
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
            snapshots: RefCell::new(0),
        }
    }

    /// Snapshots servidos: 1 por corrida del menú (pin L5-1). `allow` porque
    /// targets sin este pin no lo tocan (common es módulo compartido).
    #[allow(dead_code)]
    pub fn snapshot_count(&self) -> usize {
        *self.snapshots.borrow()
    }
}

/// Host sin GPU para los `UpdateDeps` de test (U4/U5 inertes por artefacto):
/// `FakeHost` no es `Sync` (lleva `RefCell`), así que no puede vivir en un
/// `static`; el leak por llamada es el coste aceptado en tests.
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

    fn snapshot(&self) -> tepochcalli::ports::HostFacts {
        *self.snapshots.borrow_mut() += 1;
        tepochcalli::ports::HostFacts {
            ram_total_gb: self.ram_total_gb,
            ram_available_gb: self.ram_available_gb,
            gpus: self.gpus.clone(),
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

    // El fake no reimplementa la semántica de staging: delega en el adaptador
    // real (los tests de H7 ejercitan el camino de producción).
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

/// `Ui` fake de cancelación (H7/H8): delega en [`HeadlessUi`] y, en
/// `run_cancellable`, dispara el token ANTES del trabajo — el caso determinista
/// «el usuario canceló al abrir la pantalla».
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
        // Misma cola que `input`: el script no especifica eco.
        self.script
            .borrow_mut()
            .inputs
            .pop_front()
            .ok_or(WizardError::UserAborted)
    }

    fn panel(&self, _title: &str, _body: &str) {}

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        // Misma cola que `select`: el guion elige por índice de botón.
        let index = self
            .script
            .borrow_mut()
            .selects
            .pop_front()
            .ok_or(WizardError::UserAborted)?;
        choose(view.spec, index)
    }
}

// --- RecordingProc: CommandRunner fake que REGISTRA argv/env (T12/T16) ---

/// Una invocación hija registrada: programa, argv, cwd y env (copias propias).
#[derive(Debug, Clone)]
pub struct Call {
    /// Programa lanzado (intérprete del venv o binario).
    pub program: String,
    /// Argumentos, en orden.
    pub args: Vec<String>,
    /// Directorio de ejecución.
    pub cwd: PathBuf,
    /// Variables de entorno explícitas de la llamada.
    pub env: Vec<(String, String)>,
}

/// `CommandRunner` fake que REGISTRA cada llamada antes de repertir el
/// guion: única forma de afirmar «no se lanzó el gate» / «la clave llegó
/// solo al env de un hijo» (FakeProc no guarda argv/env). Guion agotado
/// (o llamada inesperada) es `Internal` — bug del test.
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

    /// Calls registradas hasta ahora (copias propias), sin el probe.
    pub fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    /// Llamadas al probe de metadatos (argv completo, sin huesos).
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

// --- TapUi: Ui fake que graba todo y responde por guion (T11(g)) ---

/// Evento de UI grabado, en orden de llamada (la respuesta viene del script,
/// nunca del evento).
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// `select`: prompt, opciones y fila preseleccionada.
    Select {
        /// Prompt mostrado.
        prompt: String,
        /// Opciones mostradas, en orden.
        options: Vec<String>,
        /// Fila preseleccionada.
        default: usize,
    },
    /// `input`: prompt (canal con eco) y el relleno por omisión ofrecido
    /// (`None` = sin default — pin ADR-020 de los prompts de id libre).
    Input {
        /// Prompt mostrado.
        prompt: String,
        /// Valor por omisión ofrecido al usuario, si lo hay.
        default: Option<String>,
    },
    /// `input_secret`: prompt (canal SIN eco).
    Secret {
        /// Prompt mostrado.
        prompt: String,
    },
    /// `panel`: título y cuerpo.
    Panel {
        /// Título del panel.
        title: String,
        /// Cuerpo del panel.
        body: String,
    },
}

/// `Ui` fake that records every prompt/panel (never the answers) and
/// answers from its script; exhausted script is `UserAborted` (same
/// invariant as `ScriptedUi`). `captured()` expone los formatos de captura
/// EXACTOS que aserta `int_embedder_menu`; `events()` da la secuencia
/// ordenada para los tests de orden de pasos y de paneles.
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

    /// Eventos grabados, en orden.
    pub fn events(&self) -> Vec<UiEvent> {
        self.events.borrow().clone()
    }

    /// Captura de texto con los formatos exactos del menú:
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

    /// `(título, cuerpo)` de los paneles emitidos, en orden de llamada.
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
        // Delegación: graba un `Select` con los labels del menú y valida el
        // índice contra los botones habilitados.
        let labels: Vec<&str> = view.spec.buttons.iter().map(|b| b.action.label()).collect();
        let index = self.select("menu", &labels, 0)?;
        choose(view.spec, index)
    }
}

/// `MenuView` de los tests de puerto: versiones fijas y embedder sin
/// configurar (los valores reales los arma `home_view` en producción).
pub fn menu_view(spec: &MenuSpec) -> MenuView<'_> {
    MenuView {
        spec,
        wizard: "0.2.0",
        installed: Some("0.1.0"),
        embedder: "not configured",
        vault: "/vault",
    }
}

// --- Fixtures de vault instalado y del gate (T16/T17) ---

/// Host estándar de swap/menú/atomicidad: 16 GiB RAM (total y disponible),
/// 100 GiB libres y sin GPU.
pub fn host_16gb() -> FakeHost {
    FakeHost::new(Some(16.0), Some(16.0), Some(100.0), Vec::new())
}

/// Núcleo de vault ya instalado (T16/T17): dirs del runtime, config local,
/// sidecar de índice, índice vivo e intérprete del venv. El resto del
/// fixture (caches HF, ficheros de usuario) queda en cada test.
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

/// Salida OK del gate test-embed (contrato T12). El `rss` es `Option`:
/// el parse de producción admite su ausencia y el fixture puede omitirlo
/// (`None`); un `u64` directo sigue valiendo para los fixtures con medida.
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

/// Salida OK de un hijo fake (`status` 0, stderr vacío).
pub fn cmd_ok(stdout: &str) -> Result<CommandOutput, WizardError> {
    Ok(CommandOutput {
        status: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

/// Directorios de backup de Update (`<prefix><UTC>`) en la raíz del vault,
/// ordenados. Los backups nunca se purgan (ADR-024 §4.3).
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

/// `Ui` que captura la `ProgressSpec` y el contador de `done()` de cada
/// `run_stages`, delegando el resto en `TapUi` (paneles/eventos). Lo que
/// asertan los tests es la DECLARACIÓN de hitos del producto, no el render.
pub struct ProgressTapUi {
    inner: TapUi,
    specs: RefCell<Vec<ProgressSpec>>,
    done: RefCell<Vec<usize>>,
}

impl ProgressTapUi {
    /// Sin guion: los flujos que solo declaran hitos nunca piden respuestas.
    pub fn new() -> Self {
        Self::default()
    }

    /// Con guion (beta.18): captura specs Y responde prompts como `TapUi`.
    pub fn with_script(selects: Vec<usize>, inputs: Vec<String>) -> Self {
        Self {
            inner: TapUi::new(selects, inputs),
            specs: RefCell::new(Vec::new()),
            done: RefCell::new(Vec::new()),
        }
    }

    /// Captura de texto delegada en el `TapUi` interno.
    pub fn captured(&self) -> Vec<String> {
        self.inner.captured()
    }

    /// Specs de cada `run_stages`, en orden de llamada.
    pub fn specs(&self) -> Vec<ProgressSpec> {
        self.specs.borrow().clone()
    }

    /// Contador de `done()` tras cada `run_stages`, en orden de llamada.
    pub fn done(&self) -> Vec<usize> {
        self.done.borrow().clone()
    }

    /// Paneles emitidos, en orden (delegado en `TapUi`).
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

/// `LiveOutput` que captura las líneas de log de la operación (F7: scans y
/// avisos viajan por `emit_log`, no por paneles). Se instala con
/// [`LogSink::install`] en el hilo del test y se retira con
/// [`LogSink::uninstall`]. Opcionalmente cancela un token al ver una
/// línea (punto determinista de cancelación a mitad de corrida).
pub struct LogSink {
    lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    cancel_on: Option<(String, CancelToken)>,
}

impl LogSink {
    /// Sink que solo captura, instalado como salida viva de este hilo.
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

    /// Sink que además dispara `token` al capturar una línea que contiene
    /// `needle` (sustituye al antiguo trigger por panel R1).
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

    /// Retira la salida viva instalada por este sink.
    pub fn uninstall() {
        set_live_output(None);
    }

    /// Líneas capturadas, unidas por `\n`.
    pub fn text(&self) -> String {
        self.lines.lock().expect("líneas del sink").join("\n")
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
            .expect("líneas del sink")
            .push(line.to_string());
    }

    fn progress(&self, _line: &str) {}

    fn stage(&self, _label: Option<&str>) {}

    fn milestone(&self, _label: &str, _elapsed: std::time::Duration) {}
}
