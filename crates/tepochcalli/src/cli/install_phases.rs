//! F3..F8 with `--resume` skips (marker + artifacts, never a re-download):
//! the sequential phase runner shared by every `install` invocation.
//!
//! Umbral 501-700 justificado (CODE_STYLE): una sola costura de cancelación
//! (`cancelled`, invocada desde `run_phase_step` y `milestone`), el gate del
//! mirror y el test Tier 1 de F5. Los adaptadores `CancelAware*` y sus
//! sub-hitos viven en `super::cancel_aware` (el corte que esta cabecera ya
//! anticipaba).

use std::io::IsTerminal;
use std::path::Path;

use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, LocalPayload, ReleasePayload, StdCommandRunner,
    SysHostProbe, UreqHttpClient,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    compensate_phase3, compensate_phase7,
    embedder_menu::{has_preselected, preselect_embedder, preselect_model},
    is_phase_done, mark_phase_done, read_completed_report, run_phase3, run_phase4, run_phase5,
    run_phase7, run_phase8, Phase6Deps,
};
use tepochcalli::domain::{CancelToken, Phase, Provider, VaultPath, WizardError};
use tepochcalli::ports::{advance_active_stage, set_active_progress, ProgressSpec, Ui};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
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
        log_milestone(&format!("resume: {} already done", phase.name()));
    }
    done
}

/// The `--payload*` triple (local tree, or URL override + sha).
pub(crate) struct PayloadArgs {
    pub dir: Option<String>,
    pub url: Option<String>,
    pub sha: Option<String>,
}

/// The flags that change how every phase runs.
#[derive(Clone)]
pub(crate) struct RunFlags {
    pub resume: bool,
    pub offline: bool,
    pub non_interactive: bool,
    /// `--model`: el embedder local ya decidido (sin menú ni prompt de ID).
    pub model: Option<String>,
    /// `--revision`: SHA-40 que fija el pin (opcional con `--model`).
    pub revision: Option<String>,
}

/// The one failure exit of F3..F8: same panel, phase and vault path; the
/// caller only decides the mapping (some phases are not offline-mapped).
fn phase_failed(ui: &dyn Ui, path: &VaultPath, phase: Phase, err: WizardError) -> u8 {
    // El log ya está abierto: el panel añade su bloque de diagnóstico y la
    // línea de la fase deja el motivo y el tiempo acumulado antes de él.
    log_milestone(&format!("phase {} failed", phase.name()));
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

/// Resultado de una fase corrida bajo la pantalla y el token compartido. La
/// cola (compensar, marcar el hito, mapear offline) queda en el llamador: solo
/// F3 compensa ANTES del panel, así que el helper no reporta por su cuenta.
enum Step<T> {
    /// El trabajo terminó bien.
    Done(T),
    /// El trabajo falló con el error tipado de la fase.
    Failed(WizardError),
    /// El token disparó: el panel ya se emitió y este es el código de salida.
    Cancelled(u8),
}

/// Corre el trabajo de una fase bajo `ui.run_cancellable` y sondea el token
/// compartido en cuanto la pantalla devuelve el control. El título conserva el
/// contrato de las UIs (`F5 (venv)`, `F7 (índice)`): `F<n> (<etiqueta>)`.
fn run_phase_step<T>(
    ui: &dyn Ui,
    path: &VaultPath,
    phase: Phase,
    cancel: &CancelToken,
    label: &str,
    // `FnMut` porque el puerto `Ui::run_cancellable` recibe `&mut dyn FnMut()`:
    // las UIs reales llaman al trabajo una vez (o ninguna si cancelan).
    mut work: impl FnMut() -> Result<T, WizardError>,
) -> Step<T> {
    let mut outcome = None;
    let title = format!(
        "Installing {} ({label}) into {}",
        phase.name(),
        path.as_path().display()
    );
    ui.run_cancellable(&title, cancel, &mut || outcome = Some(work()));
    // La cancelación gana al error del trabajo (mismo orden que antes).
    if let Some(code) = cancelled(ui, path, phase, cancel) {
        return Step::Cancelled(code);
    }
    match outcome {
        Some(Ok(value)) => Step::Done(value),
        Some(Err(err)) => Step::Failed(err),
        // Una UI que no ejecuta el trabajo sin disparar el token no puede
        // inventar un resultado: fallo interno tipado, como el sentinel previo.
        None => Step::Failed(WizardError::Internal),
    }
}

/// Cierra un hito de la barra y sondea el token en el mismo punto: el patrón
/// que comparten las siete etapas (F6 incluida, que no pasa por
/// `run_phase_step` porque su trabajo no corre bajo `run_cancellable`).
fn milestone(ui: &dyn Ui, path: &VaultPath, phase: Phase, cancel: &CancelToken) -> Option<u8> {
    advance_active_stage();
    log_milestone(&format!("milestone {} done", phase.name()));
    cancelled(ui, path, phase, cancel)
}

/// L4-2: gate de consentimiento del mirror http sin TLS. `Ok(true)` = mirror
/// autorizado (el cliente va con `https_only = false`); `Err(code)` = salida ya
/// reportada (uso en `--non-interactive` o rechazo sin confianza).
fn consent_mirror_http(
    ui: &dyn Ui,
    path: &VaultPath,
    stderr: &mut dyn std::io::Write,
    url: Option<&str>,
    non_interactive: bool,
) -> Result<bool, u8> {
    let mirror = url.filter(|url| mirror_http_non_loopback(url));
    if let Some(base) = mirror {
        if non_interactive {
            let _ = writeln!(
                stderr,
                "install: non-loopback http mirror ({base}) requires a non-TLS transport; \
                 in --non-interactive there is no possible confirmation"
            );
            return Err(report_usage_failure(
                ui,
                "install",
                Some(Phase::F3),
                "http mirror without consent",
                "a TLS transport or accepting the mirror interactively",
                "re-run without --non-interactive or use --payload/--payload-url https",
                WizardError::UserAborted,
                Some(path.as_path()),
            ));
        }
        // Sin respuesta clara (Esc/Ctrl-C): abortar — nunca confiar.
        let choice = ui
            .select(
                "Http mirror (no TLS) detected",
                &[
                    "Abort (recommended)",
                    "Trust this mirror for this installation",
                ],
                0,
            )
            .unwrap_or_default();
        if choice != 1 {
            let _ = writeln!(stderr, "install: the non-loopback http mirror was rejected");
            return Err(report_failure(
                ui,
                Some(Phase::F3),
                "install: http mirror rejected by the user",
                WizardError::UserAborted,
                Some(path.as_path()),
            ));
        }
        let _ = writeln!(
            stderr,
            "payload: http mirror authorized by the user: {base}"
        );
    }
    Ok(mirror.is_some())
}

/// V-5 contracción: en pipe una sola línea (count + muestra), en tty el detalle.
fn announce_skipped(stderr: &mut dyn std::io::Write, skipped: &[std::path::PathBuf]) {
    if skipped.is_empty() {
        return;
    }
    if std::io::stderr().is_terminal() {
        for already in skipped {
            let _ = writeln!(
                stderr,
                "warning: already present (unchanged): {}",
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
            "warning: {} files were already present (unchanged): {}…",
            skipped.len(),
            head
        );
    }
}

/// Checklist degraded (4c-6): una salida 5 deja el RAG sin índice — las
/// órdenes exactas de re-entrada van en stdout (no se pierden entre el ruido
/// de stderr del install).
fn announce_degraded(stdout: &mut dyn std::io::Write, provider: &str) {
    if provider != Provider::None.as_str() {
        return;
    }
    let _ = writeln!(
        stdout,
        "\n== RAG degradado: sin embedder (ruta 5) ==\n\
         El índice no se construyó. Re-entrada:\n  \
         1) tepochcalli config embedder --confirm\n  \
         2) tepochcalli reindex --confirm\n"
    );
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
    let spec = install_progress_spec(format!("Installing into {}", path.as_path().display()));
    let mut result = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        set_active_progress(Some(progress));
        // V-14/V-11/V-12 ya se pintaron FUERA de la barra (CLI/home o
        // `prepare_install`) y su respuesta está en el buzón: no se toca.
        // Aquí solo queda el camino headless, sin pantalla ni V-05.
        let f6_cached = flags.resume && is_phase_done(path.as_path(), Phase::F6);
        if !f6_cached && !has_preselected() {
            let selected: Result<(), WizardError> = match flags.model.as_deref() {
                Some(model) => {
                    // `--model` fija la fila local y el ID: sin menú ni V-11.
                    preselect_model(
                        path.as_path(),
                        model,
                        flags.revision.as_deref(),
                        &SysHostProbe,
                    );
                    Ok(())
                }
                None => preselect_embedder(ui, &SysHostProbe),
            };
            if let Err(err) = selected {
                result = Some(phase_failed(ui, path, Phase::F6, err));
                set_active_progress(None);
                return;
            }
        }
        result = Some(run_phases_stages(
            path,
            payload,
            &flags,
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
    flags: &RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    // L4-2: el gate de consentimiento del mirror aplica SOLO al override
    // `--payload-url` y devuelve si quedó autorizado (⇒ `https_only = false`).
    let mirror_http = match consent_mirror_http(
        ui,
        path,
        &mut *stderr,
        payload.url.as_deref(),
        flags.non_interactive,
    ) {
        Ok(authorized) => authorized,
        Err(code) => return code,
    };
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
                .map(|dir| format!("embedded directory: {}", dir.display())),
            _ => None,
        }
    };
    if let Some(what) = &announced {
        let _ = writeln!(stderr, "payload: {what}");
    }
    let f3 = if skip_f3 {
        (None, Vec::new())
    } else {
        match run_phase_step(ui, path, Phase::F3, cancel, "payload", || {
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
            // F3 marca dentro del trabajo, antes del sondeo (así era antes).
            outcome.inspect(|_| mark_phase_done(path.as_path(), Phase::F3))
        }) {
            Step::Done(pair) => pair,
            Step::Cancelled(code) => return code,
            Step::Failed(err) => {
                // L3-2: wiring del compensador antes del panel — un F3 que
                // falló a mitad deja el vault como al entrar, sin intent.
                compensate_phase3(path.as_path());
                return phase_failed(ui, path, Phase::F3, err);
            }
        }
    };
    let (_, skipped) = f3;
    // hito 1/7: F3 payload
    if let Some(code) = milestone(ui, path, Phase::F3, cancel) {
        return code;
    }
    // V-5 contracción: en pipe una sola línea (count + muestra), en tty el detalle.
    announce_skipped(&mut *stderr, &skipped);
    log_milestone(&format!("F3 payload: {} file(s) unchanged", skipped.len()));
    // F4: pinned `uv` into `.tepochcalli/bin/` (+ version proof).
    // Compensates itself on failure.
    let proc = StdCommandRunner;
    // F5 y F7 pasan por `run_with_timeout`: el adaptador lo convierte en
    // `run_cancellable` para que `uv sync` y el `refresh` mueran al cancelar.
    // También nombra sus sub-hitos en la barra (F5, gate de F6 y F7).
    let aware = CancelAwareProc {
        inner: &proc,
        cancel,
        vault: path.as_path(),
    };
    let skip_f4 = flags.resume && resume_skip(stderr, path, Phase::F4, " (uv cached)");
    if !skip_f4 {
        match run_phase_step(ui, path, Phase::F4, cancel, "uv", || {
            run_phase4(&aware_http, &proc, path.as_path()).map(|phase4| phase4.version)
        }) {
            Step::Done(version) => {
                mark_phase_done(path.as_path(), Phase::F4);
                let _ = writeln!(stderr, "{version} ready");
                log_milestone(&format!("F4 {version} ready"));
            }
            Step::Cancelled(code) => return code,
            Step::Failed(err) => {
                return phase_failed(ui, path, Phase::F4, offline_map(flags.offline, err));
            }
        }
    }
    // hito 2/7: F4 uv
    if let Some(code) = milestone(ui, path, Phase::F4, cancel) {
        return code;
    }
    // F5: venv + frozen sync + R6 import check. `bin/` stays when F5 fails
    // (each phase compensates only what it wrote).
    let skip_f5 = flags.resume && resume_skip(stderr, path, Phase::F5, " (venv cached)");
    if !skip_f5 {
        match run_phase_step(ui, path, Phase::F5, cancel, "venv", || {
            run_phase5(&aware, path.as_path()).map(|_| ())
        }) {
            Step::Done(()) => mark_phase_done(path.as_path(), Phase::F5),
            Step::Cancelled(code) => return code,
            Step::Failed(err) => {
                return phase_failed(ui, path, Phase::F5, offline_map(flags.offline, err));
            }
        }
    }
    // hito 3/7: F5 venv
    if let Some(code) = milestone(ui, path, Phase::F5, cancel) {
        return code;
    }
    // F6: embedder menu + test-embed gate + atomic config. `--skip-model`
    // preselects path 5 (configure later, degraded, no index).
    let deps = Phase6Deps {
        ui,
        host: &SysHostProbe,
        // El gate pasa por el adaptador para nombrar sus sub-hitos
        // (import → descarga → carga → escritura) en la barra activa.
        proc: &aware,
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
    // hito 4/7: F6 selección + config
    if let Some(code) = milestone(ui, path, Phase::F6, cancel) {
        return code;
    }
    // El punto de UI de `embedder_gate` marca el gate de descarga; aquí se
    // consume el aviso. Sin descarga (resume / ruta 5) el hueco se cierra
    // igual: 100 % significa trabajo terminado, no "gate ejecutado".
    let _ = tepochcalli::application::take_gate_stage();
    // hito 5/7: gate de descarga (hito propio de F6: no pasa por
    // `run_phase_step` porque no hay trabajo bajo `run_cancellable`).
    if let Some(code) = milestone(ui, path, Phase::F6, cancel) {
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
    log_milestone(&format!(
        "F6 embedder: provider={} {}",
        picked.provider,
        picked.model.as_deref().unwrap_or("(none)")
    ));
    // F7: the index metadata only. The harness builds the index on demand
    // (`index_refresh`): F7 no longer spawns a Python that would import
    // cocoindex + torch and load the model with zero files to index.
    let skip_f7 = flags.resume && resume_skip(stderr, path, Phase::F7, "");
    if !skip_f7 {
        let started = std::time::Instant::now();
        match run_phase_step(ui, path, Phase::F7, cancel, "index", || {
            run_phase7(path.as_path(), &picked)
        }) {
            Step::Done(_deferred) => {
                mark_phase_done(path.as_path(), Phase::F7);
                let _ = writeln!(
                    stderr,
                    "Index step skipped — the harness builds the index on demand \
                     (index_refresh) ({} ms)",
                    started.elapsed().as_millis()
                );
                log_milestone(&format!(
                    "F7 index step skipped ({} ms)",
                    started.elapsed().as_millis()
                ));
            }
            Step::Cancelled(code) => return code,
            Step::Failed(err) => {
                // El tiempo del paso también se mide cuando falla.
                log_milestone(&format!(
                    "F7 failed after {} ms",
                    started.elapsed().as_millis()
                ));
                // L3-2: wiring del compensador antes del panel — el sidecar
                // y su temp fuera; el índice queda sin metadatos huérfanos.
                compensate_phase7(path.as_path());
                return phase_failed(ui, path, Phase::F7, offline_map(flags.offline, err));
            }
        }
    }
    // hito 6/7: F7 índice
    if let Some(code) = milestone(ui, path, Phase::F7, cancel) {
        return code;
    }
    // F8: merge `mcp.servers` and verify `rag_status` end to end (atomic
    // temp+rename; no backup copy, ADR-022).
    if flags.resume && resume_skip(stderr, path, Phase::F8, "") {
        // MCP registration already merged on a previous run.
    } else {
        match run_phase8(&proc, path.as_path(), Some(ui)) {
            Ok(f8) => {
                mark_phase_done(path.as_path(), Phase::F8);
                log_milestone(&format!(
                    "F8 mcp: tepochcalli-rag {}",
                    if f8.changed {
                        "registered"
                    } else {
                        "up to date"
                    }
                ));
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
    // hito 7/7: F8 MCP
    if let Some(code) = milestone(ui, path, Phase::F8, cancel) {
        return code;
    }
    let _ = writeln!(stdout, "{}", path.as_path().display());
    announce_degraded(&mut *stdout, &picked.provider);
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
                model: None,
                revision: None,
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
