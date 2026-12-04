//! `install` flag parsing (T6) + F1→F2 execution (T7): gates, vault dir
//! selection, offline pre-check and the hand-off to `run_phases` — plus the
//! offline error mapping, `--model`/`--revision` usage validation and the F6
//! degraded fallback.
//!
//! Umbral 701-1000 con advertencia de refactorizar lo antes posible
//! (CODE_STYLE): aquí vive el composition root, con el registro de SIGINT
//! (D-009) y el punto único de rollback; corte natural pendiente: separar
//! `announce_rollback`/`capture_and_ensure` a un módulo de ciclo de vida.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, path_dirs, HeadlessUi, SysHostProbe, TtyUi,
    UreqHttpClient,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    check_prereqs_on, compensate_phase6, embedder_menu::has_preselected,
    embedder_menu::preselect_choice, embedder_presence, embedder_rows, ensure_vault_dir,
    guard_offline_before_touch, home_view, installed_version, is_phase_done,
    litellm_config_present, mark_phase_done, payload_endpoint, payload_local_ready,
    resolve_vault_dir, rollback_install, run_phase6, take_gate_cause, EmbedderPresence, GateCause,
    InstallSnapshot, Phase6Deps, Phase6Report,
};
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::{CancelToken, EmbedderChoice, Phase, VaultPath, WizardError};
use tepochcalli::ports::{HostProbe, Ui};

use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install_phases::{run_phases, PayloadArgs, RunFlags};
use super::report::{report_failure, report_usage_failure};

const INSTALL_SPEC: FlagSpec = FlagSpec {
    prefix: "install",
    help_command: "install",
    takes_value: &[
        "--vault",
        "--payload",
        "--payload-url",
        "--payload-sha256",
        "--model",
        "--revision",
    ],
    boolean: &["--non-interactive", "--skip-model", "--resume", "--offline"],
};

/// Composition root · alcance PROMPT = preparación (flags, gates y F2).
/// V-05 es la confirmación de `cli/home.rs`, ANTES de despachar; la selección
/// de embedder (V-10/V-11) sí vive en `run_stages`, pero antes de F3. El guard
/// traduce SIGINT a un token propio que NO se comparte con las fases: un
/// Ctrl+C aquí sale 41 de inmediato, sin entrar en compensación.
pub(crate) fn run_install(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let prompt = CancelToken::new();
    let mut prompt_guard = SigintGuard::new(&prompt);
    let prepared = prepare_install(args, stdout, stderr, &prompt, &mut prompt_guard);
    drop(prompt_guard);
    if prompt.is_cancelled() {
        return WizardError::UserAborted.exit_code();
    }
    match prepared {
        Ok(prepared) => run_phases_and_rollback(&prepared, stdout, stderr),
        Err(code) => code,
    }
}

/// Estado que la preparación entrega a las fases. El token de fase se crea
/// dentro de `run_phases_and_rollback`: ningún alcance ajeno lo observa.
struct PreparedInstall {
    vault: VaultPath,
    payload: PayloadArgs,
    flags: RunFlags,
    ui: Box<dyn Ui>,
    snapshot: InstallSnapshot,
}

/// Flag parsing, gates y F2 (`--non-interactive`/`--skip-model`/`--vault`/
/// `--payload` eligen las respuestas de [`HeadlessUi`] frente a [`TtyUi`]).
/// Todo ocurre ANTES del primer hito de fase; el sondeo del token de prompt
/// precede al primer write en `capture_and_ensure`.
fn prepare_install(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    prompt: &CancelToken,
    prompt_guard: &mut Option<SigintGuard>,
) -> Result<PreparedInstall, u8> {
    let flags = match parse_flags(&args, &INSTALL_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return Err(0),
        Err(code) => return Err(code),
    };
    let non_interactive = flags.is_set("--non-interactive");
    let skip_model = flags.is_set("--skip-model");
    let resume = flags.is_set("--resume");
    let offline = flags.is_set("--offline");
    let vault = flags.value("--vault").map(str::to_string);
    let model = flags.value("--model").map(str::to_string);
    let revision = flags.value("--revision").map(str::to_string);
    let payload = PayloadArgs {
        dir: flags.value("--payload").map(str::to_string),
        url: flags.value("--payload-url").map(str::to_string),
        sha: flags.value("--payload-sha256").map(str::to_string),
    };
    // Payload source validation (usage errors, exit 2 — no network touched).
    validate_payload_flags(
        "install",
        payload.dir.as_deref(),
        payload.url.as_deref(),
        payload.sha.as_deref(),
        stderr,
    )?;
    validate_model_flags(
        "install",
        model.as_deref(),
        revision.as_deref(),
        skip_model,
        stderr,
    )?;
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "install") {
        return Err(WizardError::UserAborted.exit_code());
    }
    let ui = install_ui(non_interactive, skip_model);
    // Log incremental desde el arranque: el panel de fallo reutiliza esta
    // misma ruta, así el fichero lleva los hitos y no solo el diagnóstico.
    let log = tepochcalli::application::failure::begin_run_log();
    log_milestone(&format!("install start — log {}", log.display()));
    prereqs_gate(&*ui, stderr)?;
    log_milestone("F1 prerequisites ok");
    // F2: vault directory (`--vault` wins; otherwise the process cwd).
    let raw = resolve_vault_for_install(&*ui, vault.as_deref())?;
    // One line naming the absolute target before the first write (F2 probe).
    let target =
        std::path::absolute(Path::new(&raw)).unwrap_or_else(|_| Path::new(&raw).to_path_buf());
    let _ = writeln!(stderr, "install: target: {}", target.display());
    log_milestone(&format!("F2 target {}", target.display()));
    let payload_dir = payload.dir.as_deref();
    let url_override = payload.url.as_deref();
    offline_guard(&*ui, &raw, offline, resume, skip_model, payload_dir)?;
    network_preflight(&*ui, offline, payload_dir, url_override)?;
    // V-14 → V-11/V-12: en interactivo se pregunta aquí, en el alcance prompt
    // y ANTES del primer write. El menú (`home`) ya dejó la respuesta en el
    // buzón, así que allí no se pregunta dos veces. `--model`/headless siguen
    // sin prompts y `--skip-model` elige «Configurar después» directamente.
    if !non_interactive && !has_preselected() && model.is_none() {
        let f6_cached = resume && is_phase_done(Path::new(&raw), Phase::F6);
        if !f6_cached {
            let planned = if skip_model {
                preselect_choice(EmbedderChoice::ConfigureLater, &SysHostProbe);
                Ok(true)
            } else {
                tepochcalli::adapters::ui_wizard::plan_embedder_interactively(&*ui, Path::new(&raw))
            };
            if !planned.unwrap_or(false) {
                return Err(WizardError::UserAborted.exit_code());
            }
        }
    }
    // R-offline-3 (T15): huella read-only del vault ANTES del primer write.
    let (vault_path, snapshot) = capture_and_ensure(&*ui, &raw, stderr, prompt, prompt_guard)?;
    // Los marcadores F1/F2 se escriben en el alcance FASE (ver
    // `run_phases_and_rollback`): una señal tardía aquí no puede dejarlos
    // huérfanos para un `--resume` posterior.
    Ok(PreparedInstall {
        vault: vault_path,
        payload,
        flags: RunFlags {
            resume,
            offline,
            non_interactive,
            model,
            revision,
        },
        ui,
        snapshot,
    })
}

/// El `Ui` del instalador: [`HeadlessUi`] con las filas reales del menú V-10 en
/// `--non-interactive`, [`TtyUi`] en interactivo.
fn install_ui(non_interactive: bool, skip_model: bool) -> Box<dyn Ui> {
    if non_interactive {
        // Las filas de V-10 dependen de la GPU: la misma lista que ve el menú
        // se resuelve aquí (el snapshot del probe está memoizado por corrida),
        // así `--skip-model` apunta a la fila «Configurar después» de verdad y
        // reordenar el menú rompe esta búsqueda en vez de remapear el flag.
        let rows = embedder_rows(&SysHostProbe.snapshot());
        let skip_row = match rows
            .iter()
            .position(|(choice, _)| *choice == EmbedderChoice::ConfigureLater)
        {
            Some(row) => row,
            None => {
                // V-10 exige la fila «Configurar después»; sin ella
                // `--skip-model` caería en una descarga de ~470 MB.
                debug_assert!(false, "V-10: embedder_rows debe conservar ConfigureLater");
                0
            }
        };
        let default_row = 0; // V-10[0] == LocalCpu (sin preselección, ADR-020)
        Box::new(HeadlessUi::for_install(skip_row, default_row, skip_model))
    } else {
        Box::new(TtyUi)
    }
}

/// F1: prerequisites (RAM/disk/platform gate) — missing tools only warn.
/// `Err(code)` is the panel already emitted, on both failures.
fn prereqs_gate(ui: &dyn Ui, stderr: &mut dyn std::io::Write) -> Result<(), u8> {
    // L4-5 (S-4): las path_dirs reales llegan del adapter — main es el caller
    // del composition-edge; la sonda GPU comparte la misma fuente de `PATH`.
    let disk_cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(_) => {
            return Err(report_failure(
                ui,
                Some(Phase::F1),
                "install: prerequisites failed",
                WizardError::PermissionDenied,
                None,
            ))
        }
    };
    let report =
        match check_prereqs_on(&SysHostProbe, std::env::consts::OS, &disk_cwd, &path_dirs()) {
            Ok(report) => report,
            Err(err) => {
                return Err(report_failure(
                    ui,
                    Some(Phase::F1),
                    "install: prerequisites failed",
                    err,
                    None,
                ));
            }
        };
    for (tool, found) in [
        ("obsidian", report.obsidian_found),
        ("opencode", report.opencode_found),
    ] {
        if !found {
            let _ = writeln!(
                stderr,
                "warning: `{tool}` not found in PATH (optional; continuing)"
            );
        }
    }
    Ok(())
}

/// F2: `--vault` wins; otherwise the process cwd. `Err(code)` is the panel
/// already emitted. A cwd that cannot be read is a typed filesystem failure,
/// never "falta --vault"; only a genuine abort is a usage failure.
fn resolve_vault_for_install(ui: &dyn Ui, vault: Option<&str>) -> Result<String, u8> {
    match resolve_vault_dir(ui, vault) {
        Ok(raw) => Ok(raw),
        Err(WizardError::UserAborted) => Err(report_usage_failure(
            ui,
            "install",
            Some(Phase::F2),
            "vault selection failed",
            "--vault <directory>",
            "tepochcalli install --vault <directory> --non-interactive",
            WizardError::UserAborted,
            None,
        )),
        Err(err) => Err(report_failure(
            ui,
            Some(Phase::F2),
            "install: vault selection failed",
            err,
            None,
        )),
    }
}

/// T14: offline pre-check BEFORE the vault is touched (exit 21, no writes).
/// D7.3 (L3-5): los brazos válidos son — payload local + cache (o litellm
/// config, que no necesita modelo local), o un resume cuyo payload ya está
/// local (F3 resuelta por artefacto: nada se re-descarga).
fn offline_guard(
    ui: &dyn Ui,
    raw: &str,
    offline: bool,
    resume: bool,
    skip_model: bool,
    payload_dir: Option<&str>,
) -> Result<(), u8> {
    if !offline {
        return Ok(());
    }
    let vault = Path::new(raw);
    let local_model_cached = embedder_presence(vault) == EmbedderPresence::LocalModel;
    let cache_ready = skip_model || local_model_cached || litellm_config_present(vault);
    let resume_payload_local = resume && is_phase_done(vault, Phase::F3);
    // El payload embebido en la rueda es local: `--offline` funciona sin
    // `--payload` siempre que esté completo (validado por `embedded_payload_dir`).
    let payload_ready = payload_local_ready(payload_dir) || embedded_payload_dir().is_ok();
    guard_offline_before_touch(true, payload_ready, cache_ready, resume_payload_local).map_err(
        |err| {
            report_failure(
                ui,
                Some(Phase::F2),
                "install: offline without local payload/cache",
                err,
                None,
            )
        },
    )
}

/// R-offline-1 (T13): sin red no se toca el vault — cero ficheros. Solo el
/// override `--payload-url` sondea: el payload por defecto viaja en la rueda.
fn network_preflight(
    ui: &dyn Ui,
    offline: bool,
    payload_dir: Option<&str>,
    url_override: Option<&str>,
) -> Result<(), u8> {
    if !offline {
        if let Some(url) = payload_endpoint(payload_dir, url_override) {
            // Con un mirror http sin TLS el sondeo espera al consentimiento de
            // `run_phases` (probar http antes de consentir saltaría el gate).
            if mirror_http_non_loopback(&url) {
                return Ok(());
            }
            // HEAD status-aware: un 404 se dice en ~ms en vez de agotar el GET.
            match UreqHttpClient::new().probe_asset(&url) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(report_failure(
                        ui,
                        Some(Phase::F2),
                        &format!("install: preflight: no asset exists for this version: {url}"),
                        WizardError::NetDownload,
                        None,
                    ));
                }
                Err(err) => {
                    return Err(report_failure(
                        ui,
                        Some(Phase::F2),
                        &format!("install: no network (preflight): {url}"),
                        err,
                        None,
                    ));
                }
            }
        }
    }
    Ok(())
}

/// R-offline-3 (T15): huella read-only del vault ANTES del primer write.
fn capture_and_ensure(
    ui: &dyn Ui,
    raw: &str,
    stderr: &mut dyn std::io::Write,
    prompt: &CancelToken,
    prompt_guard: &mut Option<SigintGuard>,
) -> Result<(VaultPath, InstallSnapshot), u8> {
    // Un config/fichero vivo ilegible aborta AQUÍ, antes del primer write:
    // sin snapshot no hay rollback fiable y el rollback no puede borrar lo
    // que el snapshot no pudo leer.
    let snapshot = match InstallSnapshot::capture(Path::new(raw)) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            return Err(report_failure(
                ui,
                Some(Phase::F2),
                "install: could not read the previous vault state",
                err,
                None,
            ))
        }
    };
    // Alcance prompt: un Ctrl+C apenas antes del primer write no toca nada.
    if prompt.is_cancelled() {
        return Err(WizardError::UserAborted.exit_code());
    }
    match ensure_vault_dir(Path::new(raw)) {
        Ok(path) => Ok((path, snapshot)),
        Err(err) => {
            // Orden: causa (panel tipado) → estado MEDIDO del rollback → exit.
            // El panel se emite SIEMPRE: sin causa, el 42 no explica nada.
            let code = report_failure(
                ui,
                Some(Phase::F2),
                "install: vault directory failed",
                err,
                None,
            );
            // V-18 aplica también aquí: retirar el guard antes de compensar
            // deja el manejador por omisión para una salida forzada.
            drop(prompt_guard.take());
            allow_forced_exit(stderr);
            cancel_notice(stderr);
            let report = rollback_install(Path::new(raw), &snapshot);
            if !announce_rollback(
                stderr,
                Path::new(raw),
                false,
                report.elapsed_ms,
                &report.compensated,
                &report.leftovers,
                &report.preserved,
                report.error.as_deref(),
            ) {
                return Err(WizardError::PhaseFailed.exit_code());
            }
            Err(code)
        }
    }
}

/// V-18: `signal-hook` mantiene su handler global aunque se dropee el guard,
/// así que un SIGINT sin acción registrada se DESCARTA. Registrar el shutdown
/// condicional devuelve al usuario la salida forzada (130, como SIGINT).
fn allow_forced_exit(stderr: &mut dyn std::io::Write) {
    let forced = Arc::new(AtomicBool::new(true));
    if signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        Arc::clone(&forced),
    )
    .is_err()
    {
        // Sin registro, un segundo SIGINT se descarta: el aviso no puede
        // prometer una salida que no existe.
        let _ = writeln!(
            stderr,
            "install: warning: could not register the forced V-18 exit"
        );
    }
}

/// V-18: aviso ANTES de la compensación. Disuade de interrumpir, pero no lo
/// impide: una salida forzada a mitad puede dejar restos y no se promete lo
/// contrario en ese camino.
fn cancel_notice(stderr: &mut dyn std::io::Write) {
    let _ = writeln!(
        stderr,
        "install: do not close the terminal during compensation (V-18)"
    );
}

/// Alcance FASE (F3..F8): el token se comparte con la UI, los gates y el
/// watcher de `kill_group`. El guard se retira ANTES de V-18: el aviso se
/// imprime primero y un segundo SIGINT permite la salida forzada (decisión
/// del dueño 2026-12-02), con el riesgo de restos que el aviso disuade.
fn run_phases_and_rollback(
    prepared: &PreparedInstall,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let cancel = CancelToken::new();
    let sigint = SigintGuard::new(&cancel);
    // F1/F2 se marcan ya bajo el guard: si llega una señal tardía, `run_phases`
    // devuelve 41 con el token disparado y la compensación retira los marcadores.
    mark_phase_done(prepared.vault.as_path(), Phase::F1);
    mark_phase_done(prepared.vault.as_path(), Phase::F2);
    let mut code = run_phases(
        &prepared.vault,
        &prepared.payload,
        prepared.flags.clone(),
        prepared.ui.as_ref(),
        stdout,
        stderr,
        &cancel,
    );
    // I-3: una señal tardía no reetiqueta un fallo de fase ya decidido.
    if code == 0 && cancel.is_cancelled() {
        code = WizardError::UserAborted.exit_code();
    }
    // V-18 (decisión del dueño 2026-12-02): el guard de fase se retira ANTES
    // de compensar; un segundo SIGINT llega al manejador por omisión y puede
    // terminar la aplicación. El aviso disuade, pero no impide la salida.
    drop(sigint);
    allow_forced_exit(stderr);

    // La evidencia de escritura decide si un 41 compensa (ADR-019: «vault
    // byte-idéntico» solo vale si no se escribió nada). Esc en V-10 sale 41
    // sin rollback; Esc en el confirm de F6, tras F3-F5, compensa.
    let wrote = prepared.snapshot.wrote_phases(prepared.vault.as_path());
    if cancel.should_compensate(code, wrote) {
        // El motivo se captura ANTES del rollback (I-3): un Ctrl+C durante la
        // compensación no puede decir «revertida tras cancelar» cuando la
        // fase ya había fallado con otro código.
        let cancelled = cancel.is_cancelled() && code == WizardError::UserAborted.exit_code();
        cancel_notice(stderr);
        let report = rollback_install(prepared.vault.as_path(), &prepared.snapshot);
        if !announce_rollback(
            stderr,
            prepared.vault.as_path(),
            cancelled,
            report.elapsed_ms,
            &report.compensated,
            &report.leftovers,
            &report.preserved,
            report.error.as_deref(),
        ) {
            // P0-1: no se afirma lo que no se midió; si quedan restos, se
            // devuelve el código de fase fallida, no el del fallo original.
            return WizardError::PhaseFailed.exit_code();
        }
    }
    code
}

/// Escribe el resultado MEDIDO del rollback (P0-1). Devuelve `true` cuando no
/// quedó ningún resto; `preserved` nunca cuenta como resto. `elapsed_ms` va
/// primero para que una compensación larga deje de parecer un cuelgue.
#[allow(clippy::too_many_arguments)]
fn announce_rollback(
    stderr: &mut dyn std::io::Write,
    vault: &Path,
    cancelled: bool,
    elapsed_ms: u128,
    compensated: &[String],
    leftovers: &[String],
    preserved: &[String],
    error: Option<&str>,
) -> bool {
    // V-18 entra limpia con el bloque común; la lista de restaurados es la
    // evidencia MEDIDA del rollback, no una promesa (P0-1).
    let screen = tepochcalli::adapters::ui_wizard::rollback_screen(&home_view(vault), compensated);
    let _ = writeln!(stderr, "{}", screen.render());
    let _ = writeln!(stderr, "install: rollback elapsed_ms={elapsed_ms}");
    if cancelled && installed_version(vault).is_none() {
        let target = std::path::absolute(vault).unwrap_or_else(|_| vault.to_path_buf());
        let _ = writeln!(
            stderr,
            "install: reverted after cancel — inspect {}",
            target.display()
        );
    }
    if !compensated.is_empty() {
        let _ = writeln!(stderr, "install: undone: {}", compensated.join(", "));
    }
    if let Some(err) = error {
        let _ = writeln!(stderr, "install: error while undoing: {err}");
    }
    if !preserved.is_empty() {
        let _ = writeln!(
            stderr,
            "install: kept {} (it was not from the installer)",
            preserved.join(", ")
        );
    }
    if leftovers.is_empty() {
        let _ = writeln!(
            stderr,
            "install: rollback applied — the vault is as it was (verified)"
        );
        true
    } else {
        let _ = writeln!(
            stderr,
            "install: rollback INCOMPLETE — leftovers remain: {}",
            leftovers.join(", ")
        );
        false
    }
}

/// Shared `--payload*` usage validation (`install` + `update`, exit 2, no
/// network touched). An EMPTY value is a typo, not an absent flag — filtering
/// it out used to turn `--payload-url "$URL"` with an empty `$URL` into a
/// silent release download.
pub(crate) fn validate_payload_flags(
    command: &str,
    payload: Option<&str>,
    url: Option<&str>,
    sha: Option<&str>,
    stderr: &mut dyn std::io::Write,
) -> Result<(), u8> {
    for (flag, value) in [
        ("--payload", payload),
        ("--payload-url", url),
        ("--payload-sha256", sha),
    ] {
        if value.is_some_and(|v| v.trim().is_empty()) {
            let _ = writeln!(
                stderr,
                "{command}: {flag} got an empty value (a shell variable that expanded to \
                 nothing?); pass a real value, or drop the flag"
            );
            return Err(2);
        }
    }
    if payload.is_some() && (url.is_some() || sha.is_some()) {
        let _ = writeln!(
            stderr,
            "{command}: --payload conflicts with --payload-url/--payload-sha256 \
             (local tree or release asset, not both)"
        );
        return Err(2);
    }
    if url.is_some() != sha.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --payload-url needs --payload-sha256 (and vice versa)"
        );
        return Err(2);
    }
    Ok(())
}

/// `--model`/`--revision` usage validation (install + `config embedder`, exit
/// 2, no network touched). La forma se comprueba en el borde con las mismas
/// reglas del wizard (`is_plausible_hf_id`, `is_sha40_revision`): un valor
/// inválido es uso, nunca un error de modelo del gate.
pub(crate) fn validate_model_flags(
    command: &str,
    model: Option<&str>,
    revision: Option<&str>,
    skip_model: bool,
    stderr: &mut dyn std::io::Write,
) -> Result<(), u8> {
    if model.is_none() && revision.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --revision needs --model (a pin without a model names nothing)"
        );
        return Err(2);
    }
    if let Some(model) = model {
        if !tepochcalli::application::text::is_plausible_hf_id(model) {
            let _ = writeln!(
                stderr,
                "{command}: --model is not a HuggingFace id (org/model, no URL or spaces): {model:?}"
            );
            return Err(2);
        }
        if skip_model {
            let _ = writeln!(
                stderr,
                "{command}: --model conflicts with --skip-model (local model or degraded install, not both)"
            );
            return Err(2);
        }
    }
    if let Some(revision) = revision {
        if !tepochcalli::domain::is_sha40_revision(revision) {
            let _ = writeln!(
                stderr,
                "{command}: --revision must be a 40-hex commit SHA, got: {revision:?}"
            );
            return Err(2);
        }
    }
    Ok(())
}

/// Offline mapping: a network failure under `--offline` is the typed offline
/// error (exit 21), never a generic download failure.
pub(crate) fn offline_map(offline: bool, err: WizardError) -> WizardError {
    if offline && err == WizardError::NetDownload {
        WizardError::OfflineNoCache
    } else {
        err
    }
}

/// F6 with T14(f) fallback: any failure but an explicit abort (or a missing
/// offline cache) compensates to salida 5 — a COMPLETE degraded install.
/// Un `--model` explícito tampoco degrada: pedir un modelo concreto y acabar
/// en `none` contradiría la petición; el fallo se propaga tipado sin escribir.
pub(crate) fn run_f6_or_degraded(
    deps: &Phase6Deps<'_>,
    path: &VaultPath,
    offline: bool,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cause: &mut Option<GateCause>,
) -> Result<Phase6Report, u8> {
    let explicit_model = tepochcalli::application::embedder_menu::preset_requested();
    match run_phase6(deps, path.as_path()) {
        Ok(picked) => {
            mark_phase_done(path.as_path(), Phase::F6);
            Ok(picked)
        }
        Err(err) => {
            let err = offline_map(offline, err);
            // shortcut: Internal/UserAborted/OfflineNoCache/Timeout never
            // degrade — un timeout no es salida 5: no escribe provider=none.
            if explicit_model
                || err == WizardError::UserAborted
                || err == WizardError::Internal
                || err == WizardError::OfflineNoCache
                || err == WizardError::Timeout
            {
                // El timeout antepone su stderr real al GateCause del gate;
                // el portador se consume, nunca se descarta.
                let context = if err == WizardError::Timeout {
                    let stderr = take_timeout_stderr().unwrap_or_default();
                    let gate = take_gate_cause().map_or_else(String::new, |c| c.context());
                    format!("{stderr} {gate}").trim().to_string()
                } else {
                    "install: phase F6 failed".to_string()
                };
                return Err(report_failure(
                    ui,
                    Some(Phase::F6),
                    &context,
                    err,
                    Some(path.as_path()),
                ));
            }
            match compensate_phase6(path.as_path()) {
                Ok(()) => {
                    mark_phase_done(path.as_path(), Phase::F6);
                    // La degradación sigue siendo exit 0: aquí solo se entrega
                    // la causa; el panel/log los pinta el consumidor.
                    *cause = Some(take_gate_cause().unwrap_or_else(|| err.into()));
                    let _ = writeln!(
                        stderr,
                        "embedder: F6 failed ({err}); continuing degraded (configure later)"
                    );
                    Ok(Phase6Report::configure_later())
                }
                Err(comp_err) => Err(report_failure(
                    ui,
                    Some(Phase::F6),
                    "install: phase F6 failed",
                    comp_err,
                    Some(path.as_path()),
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::announce_rollback;

    #[test]
    fn un_fallo_de_fase_no_se_afirma_revertido_tras_cancelar() {
        let vault = tempfile::tempdir().expect("tempdir del vault");
        let mut stderr = Vec::new();
        assert!(announce_rollback(
            &mut stderr,
            vault.path(),
            false,
            1,
            &[],
            &[],
            &[],
            None
        ));
        let text = String::from_utf8(stderr).expect("utf-8");
        assert!(
            !text.contains("reverted after cancel"),
            "sin motivo de cancelación no se afirma: {text}"
        );
        assert!(text.contains("rollback applied"), "{text}");
    }

    #[test]
    fn un_error_de_compensacion_tiene_su_propia_clave() {
        let vault = tempfile::tempdir().expect("tempdir del vault");
        let mut stderr = Vec::new();
        assert!(announce_rollback(
            &mut stderr,
            vault.path(),
            false,
            1,
            &["F3".to_string()],
            &[],
            &[],
            Some("permission denied")
        ));
        let text = String::from_utf8(stderr).expect("utf-8");
        assert!(text.contains("install: undone: F3"), "{text}");
        assert!(
            !text.contains("undone: error while undoing"),
            "el error no es una fase deshecha: {text}"
        );
        assert!(
            text.contains("install: error while undoing: permission denied"),
            "{text}"
        );
    }
}
