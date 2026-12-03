//! F3..F8 with `--resume` skips (marker + artifacts, never a re-download):
//! the sequential phase runner shared by every `install` invocation.
//!
//! Umbral 501-700 justificado (CODE_STYLE): 11 sondeos de cancelación, los
//! dos adaptadores de puerto que comparten el token y el test Tier 1 de F5.

use std::io::IsTerminal;
use std::path::Path;
use std::time::Duration;

use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, LocalPayload, ReleasePayload, StdCommandRunner,
    SysHostProbe, UreqHttpClient,
};
use tepochcalli::application::{
    compensate_phase3, compensate_phase7,
    embedder_menu::{preselect_embedder, take_preselected},
    is_phase_done, mark_phase_done, read_completed_report, run_phase3, run_phase4, run_phase5,
    run_phase7, run_phase8, Phase6Deps, Phase7Report,
};
use tepochcalli::domain::{CancelToken, Phase, Provider, VaultPath, WizardError};
use tepochcalli::ports::{
    advance_active_stage, set_active_progress, CommandOutput, CommandRunner, HttpClient,
    ProgressSpec, Ui,
};

use super::install::{offline_map, run_f6_or_degraded};
use super::report::{report_failure, report_usage_failure};

/// Marker-and-artifact skip for one phase: prints the resume note and
/// returns `true` when the caller may skip. Callers guard with `resume`
/// (`resume && resume_skip(...)`) so the note only prints on a real resume.
fn resume_skip(
    stderr: &mut dyn std::io::Write,
    path: &VaultPath,
    phase: Phase,
    note: &str,
) -> bool {
    let done = is_phase_done(path.as_path(), phase);
    if done {
        let _ = writeln!(
            stderr,
            "resume: {} already done, skipping{note}",
            phase.name()
        );
    }
    done
}

/// The `--payload*` triple (local tree, or URL override + sha).
pub(crate) struct PayloadArgs {
    pub dir: Option<String>,
    pub url: Option<String>,
    pub sha: Option<String>,
}

/// The three booleans that change how every phase runs.
#[derive(Clone, Copy)]
pub(crate) struct RunFlags {
    pub resume: bool,
    pub offline: bool,
    pub non_interactive: bool,
}

/// The one failure exit of F3..F8: same panel, phase and vault path; the
/// caller only decides the mapping (some phases are not offline-mapped).
fn phase_failed(ui: &dyn Ui, path: &VaultPath, phase: Phase, err: WizardError) -> u8 {
    report_failure(
        ui,
        Some(phase),
        &format!("install: phase {} failed", phase.name()),
        err,
        Some(path.as_path()),
    )
}

/// Cancelación compartida: aborto tipado en el hito alcanzado, con panel,
/// para que `run_phases_and_rollback` deshaga lo aplicado hasta ahí.
fn cancelled(ui: &dyn Ui, path: &VaultPath, phase: Phase, cancel: &CancelToken) -> Option<u8> {
    cancel
        .is_cancelled()
        .then(|| phase_failed(ui, path, phase, WizardError::UserAborted))
}

/// El `refresh` de F7 vive en `application::phase7`, que no recibe token:
/// este adaptador hace que su `run_with_timeout` honre el token compartido
/// sin cambiar la firma pública de esa fase (ni la del puerto).
struct CancelAwareProc<'a> {
    inner: &'a StdCommandRunner,
    cancel: &'a CancelToken,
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
        self.inner
            .run_cancellable(program, args, cwd, env, timeout, self.cancel)
    }
}

/// Lo mismo para el puerto HTTP: `run_phase4` pide `&dyn HttpClient` y llama
/// a `download`; aquí se enruta a `download_cancellable` sin tocar
/// `application::installer` ni la firma del puerto.
struct CancelAwareHttp<'a> {
    inner: &'a dyn HttpClient,
    cancel: &'a CancelToken,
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

/// F3..F8 with `--resume` skips (marker + artifacts, never a re-download).
/// Una sola barra de siete hitos envuelve todas las fases; `run_cancellable`
/// sigue siendo la costura de cada fase y recibe el token compartido.
pub(crate) fn run_phases(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    // El token viene del composition root: lo comparten la barra, el SIGINT
    // (T3) y los gates. Cancelar desde la pantalla detiene la descarga.
    let spec = install_progress_spec(format!("Instalando en {}", path.as_path().display()));
    let mut result = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        set_active_progress(Some(progress));
        // T2: la elección de embedder es la PRIMERA interacción, todavía bajo
        // la barra única (T1). Con F6 ya resuelta por `--resume` no se pregunta
        // ni se consume una fila de la cola de `HeadlessUi::for_install`.
        let f6_cached = flags.resume && is_phase_done(path.as_path(), Phase::F6);
        let _ = take_preselected();
        if !f6_cached {
            if let Err(err) = preselect_embedder(ui, &SysHostProbe) {
                result = Some(phase_failed(ui, path, Phase::F6, err));
                set_active_progress(None);
                return;
            }
        }
        result = Some(run_phases_stages(
            path,
            payload,
            flags,
            ui,
            &mut *stdout,
            &mut *stderr,
            cancel,
        ));
        set_active_progress(None);
    });
    result.unwrap_or(WizardError::Internal.exit_code())
}

/// Cuerpo de F3..F8 con el contador de la barra exterior.
fn run_phases_stages(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    // L4-2: el gate de mirror http sin TLS aplica SOLO al override `--payload-url`
    // (la ruta por defecto lee el payload embebido y no toca transporte).
    let override_url = payload.url.as_deref();
    let mirror = override_url.filter(|url| mirror_http_non_loopback(url));
    let mirror_http = mirror.is_some();
    if let Some(base) = mirror {
        if flags.non_interactive {
            let _ = writeln!(
                stderr,
                "install: mirror http no-loopback ({base}) exige transporte sin TLS; \
                 en --non-interactive no hay confirmación posible"
            );
            return report_usage_failure(
                ui,
                "install",
                Some(Phase::F3),
                "mirror http sin consentimiento",
                "un transporte TLS o aceptar el mirror en interactivo",
                "re-ejecuta sin --non-interactive o usa --payload/--payload-url https",
                WizardError::UserAborted,
                Some(path.as_path()),
            );
        }
        // Sin respuesta clara (Esc/Ctrl-C): abortar — nunca confiar.
        let choice = ui
            .select(
                "Mirror http (sin TLS) detectado",
                &[
                    "Abortar (recomendado)",
                    "Confiar en este mirror para esta instalación",
                ],
                0,
            )
            .unwrap_or_default();
        if choice != 1 {
            let _ = writeln!(stderr, "install: el mirror http non-loopback se rechazó");
            return report_failure(
                ui,
                Some(Phase::F3),
                "install: mirror http rechazado por el usuario",
                WizardError::UserAborted,
                Some(path.as_path()),
            );
        }
        let _ = writeln!(
            stderr,
            "payload: mirror http autorizado por el usuario: {base}"
        );
    }
    // The HTTP client lives before F3 now: the online payload source (T19)
    // needs it, the local one ignores it. L4-2: https_only salvo mirror
    // http autorizado (el guard del client deja pasar loopback siempre).
    let http = UreqHttpClient::with_https_only(!mirror_http);
    // F4 recibe `&dyn HttpClient`: el adaptador comparte el token sin cambiar
    // la firma pública de `run_phase4`.
    let aware_http = CancelAwareHttp {
        inner: &http,
        cancel,
    };
    // F3: merge the payload without overwrite (placeholders + intent).
    // Source priority: `--payload` (local tree) → `--payload-url` + sha
    // (override, SHA-gated) → the tree embedded in the wheel (default, no red).
    // L3-5: bajo `--resume` con F3 resuelta por artefacto no se re-fusiona.
    let skip_f3 = flags.resume && resume_skip(stderr, path, Phase::F3, "");
    // Fuera de la pantalla alternativa: se nombra ANTES de F3, así el camino
    // de fallo (payload embebido corrupto, override caído) también lo muestra.
    let announced = if skip_f3 {
        None
    } else {
        match (&payload.dir, &payload.url) {
            (None, Some(url)) => Some(format!("asset {url} (override)")),
            (None, None) => embedded_payload_dir()
                .ok()
                .map(|dir| format!("directorio embebido: {}", dir.display())),
            _ => None,
        }
    };
    if let Some(what) = &announced {
        let _ = writeln!(stderr, "payload: {what}");
    }
    let mut f3: Result<(Option<ReleasePayload>, Vec<std::path::PathBuf>), WizardError> =
        Err(WizardError::Internal);
    if !skip_f3 {
        ui.run_cancellable(
            &format!("Instalando F3 (payload) en {}", path.as_path().display()),
            cancel,
            &mut || {
                // Todos los brazos son locales salvo el override con URL: el
                // token de cancelación solo aplica a esa descarga.
                let outcome = match (&payload.dir, &payload.url, &payload.sha) {
                    (_, Some(url), Some(sha)) => {
                        let release = ReleasePayload::new(url, sha).with_cancel(cancel);
                        run_phase3(&release, path.as_path())
                            .map(|report| (Some(release), report.skipped))
                    }
                    (Some(dir), None, None) => {
                        run_phase3(&LocalPayload::new(Path::new(dir)), path.as_path())
                            .map(|report| (None, report.skipped))
                    }
                    (None, None, None) => embedded_payload_dir().and_then(|dir| {
                        run_phase3(&LocalPayload::new(&dir), path.as_path())
                            .map(|report| (None, report.skipped))
                    }),
                    // Unreachable: `run_install` rejects half/conflicting overrides.
                    _ => Err(WizardError::Internal),
                };
                f3 = outcome.inspect(|_| mark_phase_done(path.as_path(), Phase::F3));
            },
        );
        if let Some(code) = cancelled(ui, path, Phase::F3, cancel) {
            return code;
        }
    }
    let (_, skipped) = if skip_f3 {
        (None, Vec::new())
    } else {
        match f3 {
            Ok(pair) => pair,
            Err(err) => {
                // L3-2: wiring del compensador antes del panel — un F3 que
                // falló a mitad deja el vault como al entrar, sin intent.
                compensate_phase3(path.as_path());
                return phase_failed(ui, path, Phase::F3, err);
            }
        }
    };
    advance_active_stage(); // hito 1/7: F3 payload
    if let Some(code) = cancelled(ui, path, Phase::F3, cancel) {
        return code;
    }
    // V-5 contracción: en pipe una sola línea (count + muestra), en tty el detalle.
    if !skipped.is_empty() {
        if std::io::stderr().is_terminal() {
            for already in &skipped {
                let _ = writeln!(
                    stderr,
                    "warning: ya estaba (sin cambios): {}",
                    already.display()
                );
            }
        } else {
            let head = skipped
                .iter()
                .take(5)
                .map(|p| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(
                stderr,
                "warning: {} ficheros ya estaban (sin cambios): {}…",
                skipped.len(),
                head
            );
        }
    }
    // F4: pinned `uv` into `.tepochcalli/bin/` (+ version proof).
    // Compensates itself on failure.
    let proc = StdCommandRunner;
    // F5 y F7 pasan por `run_with_timeout`: el adaptador lo convierte en
    // `run_cancellable` para que `uv sync` y el `refresh` mueran al cancelar.
    let aware = CancelAwareProc {
        inner: &proc,
        cancel,
    };
    let skip_f4 = flags.resume && resume_skip(stderr, path, Phase::F4, " (uv cached)");
    if !skip_f4 {
        let mut f4: Result<String, WizardError> = Err(WizardError::Internal);
        ui.run_cancellable(
            &format!("Instalando F4 (uv) en {}", path.as_path().display()),
            cancel,
            &mut || {
                f4 = run_phase4(&aware_http, &proc, path.as_path()).map(|phase4| phase4.version);
            },
        );
        if let Some(code) = cancelled(ui, path, Phase::F4, cancel) {
            return code;
        }
        match f4 {
            Ok(version) => {
                mark_phase_done(path.as_path(), Phase::F4);
                let _ = writeln!(stderr, "{version} ready");
            }
            Err(err) => {
                return phase_failed(ui, path, Phase::F4, offline_map(flags.offline, err));
            }
        }
    }
    advance_active_stage(); // hito 2/7: F4 uv
    if let Some(code) = cancelled(ui, path, Phase::F4, cancel) {
        return code;
    }
    // F5: venv + frozen sync + R6 import check. `bin/` stays when F5 fails
    // (each phase compensates only what it wrote).
    let skip_f5 = flags.resume && resume_skip(stderr, path, Phase::F5, " (venv cached)");
    if !skip_f5 {
        let mut f5: Result<(), WizardError> = Err(WizardError::Internal);
        ui.run_cancellable(
            &format!("Instalando F5 (venv) en {}", path.as_path().display()),
            cancel,
            &mut || {
                f5 = run_phase5(&aware, path.as_path()).map(|_| ());
            },
        );
        if let Some(code) = cancelled(ui, path, Phase::F5, cancel) {
            return code;
        }
        match f5 {
            Ok(()) => mark_phase_done(path.as_path(), Phase::F5),
            Err(err) => {
                return phase_failed(ui, path, Phase::F5, offline_map(flags.offline, err));
            }
        }
    }
    advance_active_stage(); // hito 3/7: F5 venv
    if let Some(code) = cancelled(ui, path, Phase::F5, cancel) {
        return code;
    }
    // F6: embedder menu + test-embed gate + atomic config. `--skip-model`
    // preselects path 5 (configure later, degraded, no index).
    let deps = Phase6Deps {
        ui,
        host: &SysHostProbe,
        proc: &proc,
        http: &http,
        // Mismo token que la barra exterior: su watcher cancela la descarga.
        cancel: cancel.clone(),
        // El flag del CLI decide si el guard de `custom_code` puede preguntar.
        non_interactive: flags.non_interactive,
    };
    // Descarta un aviso de gate de una corrida anterior en esta hebra (swap).
    let _ = tepochcalli::application::take_gate_stage();
    let cached = if flags.resume && is_phase_done(path.as_path(), Phase::F6) {
        read_completed_report(path.as_path())
    } else {
        None
    };
    if cached.is_some() {
        let _ = writeln!(stderr, "resume: F6 already done, skipping");
    }
    let mut degraded_cause = None;
    let picked = match cached {
        Some(report) => report,
        None => {
            match run_f6_or_degraded(&deps, path, flags.offline, ui, stderr, &mut degraded_cause) {
                Ok(picked) => picked,
                Err(code) => return code,
            }
        }
    };
    advance_active_stage(); // hito 4/7: F6 selección + config
    if let Some(code) = cancelled(ui, path, Phase::F6, cancel) {
        return code;
    }
    // El punto de UI de `embedder_gate` marca el gate de descarga; aquí se
    // consume el aviso. Sin descarga (resume / ruta 5) el hueco se cierra
    // igual: 100 % significa trabajo terminado, no "gate ejecutado".
    let _ = tepochcalli::application::take_gate_stage();
    advance_active_stage(); // hito 5/7: gate de descarga
    if let Some(code) = cancelled(ui, path, Phase::F6, cancel) {
        return code;
    }
    if let Some(cause) = degraded_cause {
        // F6 degradado: panel + log con la causa real, SIN cambiar el exit 0.
        let context = format!("install: phase F6 failed ({})", cause.context());
        let _ = report_failure(
            ui,
            Some(Phase::F6),
            &context,
            cause.error,
            Some(path.as_path()),
        );
    }
    let _ = writeln!(
        stderr,
        "embedder: provider={} {}",
        picked.provider,
        picked.model.as_deref().unwrap_or("(none)")
    );
    // F7: initial index via the flow CLI. Path 5 short-circuits inside
    // `run_phase7` (no spawn, no index).
    let skip_f7 = flags.resume && resume_skip(stderr, path, Phase::F7, "");
    if !skip_f7 {
        let mut f7: Result<Phase7Report, WizardError> = Err(WizardError::Internal);
        ui.run_cancellable(
            &format!("Instalando F7 (índice) en {}", path.as_path().display()),
            cancel,
            &mut || {
                // El refresh del flow recibe el MISMO token que la barra.
                f7 = run_phase7(&aware, path.as_path(), &picked);
            },
        );
        if let Some(code) = cancelled(ui, path, Phase::F7, cancel) {
            return code;
        }
        match f7 {
            Ok(indexed) => {
                mark_phase_done(path.as_path(), Phase::F7);
                let _ = writeln!(
                    stderr,
                    "index: scanned={} indexed={} ({} ms)",
                    indexed.scanned, indexed.indexed, indexed.elapsed_ms
                );
            }
            Err(err) => {
                // L3-2: wiring del compensador antes del panel — el sidecar
                // y su temp fuera; el índice queda sin metadatos huérfanos.
                compensate_phase7(path.as_path());
                return phase_failed(ui, path, Phase::F7, offline_map(flags.offline, err));
            }
        }
    }
    advance_active_stage(); // hito 6/7: F7 índice
    if let Some(code) = cancelled(ui, path, Phase::F7, cancel) {
        return code;
    }
    // F8: merge `mcp.servers` (+ `.bak`) and verify `rag_status` end to end.
    if flags.resume && resume_skip(stderr, path, Phase::F8, "") {
        // MCP registration already merged on a previous run.
    } else {
        match run_phase8(&proc, path.as_path(), Some(ui)) {
            Ok(f8) => {
                mark_phase_done(path.as_path(), Phase::F8);
                let _ = writeln!(
                    stderr,
                    "mcp: tepochcalli-rag {} (rag_status={})",
                    if f8.changed {
                        "registered"
                    } else {
                        "up to date"
                    },
                    f8.health.as_str()
                );
            }
            Err(err) => {
                return phase_failed(ui, path, Phase::F8, err);
            }
        }
    }
    advance_active_stage(); // hito 7/7: F8 MCP
    if let Some(code) = cancelled(ui, path, Phase::F8, cancel) {
        return code;
    }
    let _ = writeln!(stdout, "{}", path.as_path().display());
    // Checklist degraded (4c-6): una salida 5 deja el RAG sin índice —
    // las órdenes exactas de re-entrada van en stdout (no se pierden entre
    // el ruido de stderr del install).
    if picked.provider == Provider::None.as_str() {
        let _ = writeln!(
            stdout,
            "\n== RAG degradado: sin embedder (ruta 5) ==\n\
             El índice no se construyó. Re-entrada:\n  \
             1) tepochcalli config embedder --confirm\n  \
             2) tepochcalli reindex --confirm\n"
        );
    }
    0
}

/// Spec de la barra del install: los siete hitos (F3, F4, F5, F6, gate de
/// descarga, F7, F8) sin ETA declarada — el install no conoce una estimación.
fn install_progress_spec(title: String) -> ProgressSpec {
    ProgressSpec {
        title,
        steps: 7,
        eta: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_declara_siete_hitos_sin_eta_inventada() {
        let spec = install_progress_spec("Instalando".to_string());
        assert_eq!(spec.steps, 7);
        assert!(spec.eta.is_none(), "sin estimación declarada, ETA —");
    }

    use std::collections::VecDeque;

    use tepochcalli::adapters::HeadlessUi;
    use tepochcalli::ports::MenuView;

    /// Ui de test: cancela en F5 y no ejecuta su trabajo (no hay `uv` real).
    struct CancelOnF5Ui(HeadlessUi);

    impl Ui for CancelOnF5Ui {
        fn select(
            &self,
            prompt: &str,
            options: &[&str],
            default_index: usize,
        ) -> Result<usize, WizardError> {
            self.0.select(prompt, options, default_index)
        }
        fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
            self.0.input(prompt, default)
        }
        fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
            self.0.input_secret(prompt)
        }
        fn panel(&self, title: &str, body: &str) {
            self.0.panel(title, body);
        }
        fn menu(
            &self,
            view: &MenuView<'_>,
        ) -> Result<tepochcalli::domain::MenuAction, WizardError> {
            self.0.menu(view)
        }
        fn run_cancellable(&self, title: &str, cancel: &CancelToken, work: &mut dyn FnMut()) {
            if title.contains("F5 (venv)") {
                cancel.cancel();
                return;
            }
            work();
        }
    }

    #[test]
    fn f5_cancelado_con_el_token_compartido_devuelve_user_aborted() {
        let vault_dir = tempfile::tempdir().expect("tempdir del vault");
        let raw = vault_dir.path().to_str().expect("ruta utf-8");
        let vault = VaultPath::new(raw).expect("vault path");
        let root = vault.as_path();
        // Resume con F3/F4/F6 resueltas por artefacto; F5 queda pendiente.
        std::fs::create_dir_all(root.join(".tepochcalli")).expect("runtime dir fixture");
        std::fs::write(root.join(".tepochcalli/.install-intent"), "done\n").expect("F3 fixture");
        std::fs::create_dir_all(root.join(".tepochcalli/bin")).expect("F4 dir fixture");
        std::fs::write(root.join(".tepochcalli/bin/uv"), b"fake").expect("F4 fixture");
        std::fs::create_dir_all(root.join(".tepochcalli")).expect("runtime dir fixture");
        std::fs::write(
            root.join(".tepochcalli/tepochcalli.toml"),
            "[embedding]\nprovider = \"none\"\n",
        )
        .expect("F6 fixture");

        let cancel = CancelToken::new();
        let ui = CancelOnF5Ui(HeadlessUi::new(VecDeque::new(), VecDeque::new()));
        let payload = PayloadArgs {
            dir: Some(raw.to_string()),
            url: None,
            sha: None,
        };
        let code = run_phases(
            &vault,
            &payload,
            RunFlags {
                resume: true,
                offline: true,
                non_interactive: true,
            },
            &ui,
            &mut Vec::new(),
            &mut Vec::new(),
            &cancel,
        );
        assert_eq!(code, WizardError::UserAborted.exit_code());
        assert!(cancel.is_cancelled(), "el token disparado es el compartido");
    }
}
