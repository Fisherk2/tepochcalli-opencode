//! `install` flag parsing (T6) + F1→F2 execution (T7): gates, vault dir
//! selection, offline pre-check and the hand-off to `run_phases` — plus the
//! offline error mapping and the F6 degraded fallback.
//!
//! Umbral 501-700 justificado (CODE_STYLE): aquí vive el composition root,
//! con el registro de SIGINT (D-009) y el punto único de rollback.

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, path_dirs, HeadlessUi, SysHostProbe, TtyUi,
    UreqHttpClient,
};
use tepochcalli::application::{
    check_prereqs_on, compensate_phase6, embedder_presence, ensure_vault_dir,
    guard_offline_before_touch, installed_version, is_phase_done, litellm_config_present,
    mark_phase_done, payload_endpoint, payload_local_ready, resolve_vault_dir, rollback_install,
    run_phase6, take_gate_cause, EmbedderPresence, GateCause, InstallSnapshot, Phase6Deps,
    Phase6Report,
};
use tepochcalli::domain::error::take_timeout_stderr;
use tepochcalli::domain::{CancelToken, EmbedderChoice, Phase, VaultPath, WizardError};
use tepochcalli::ports::Ui;
use tepochcalli::EMBEDDER_PATHS;

use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install_phases::{run_phases, PayloadArgs, RunFlags};
use super::report::{report_failure, report_usage_failure};

const INSTALL_SPEC: FlagSpec = FlagSpec {
    prefix: "install",
    help_command: "install",
    takes_value: &["--vault", "--payload", "--payload-url", "--payload-sha256"],
    boolean: &["--non-interactive", "--skip-model", "--resume", "--offline"],
};

/// Registro de SIGINT (D-009): en modo raw ratatui desactiva ISIG, así que
/// Ctrl+C no llega como señal; el guard traduce la señal al token compartido
/// por UI, gates y watcher. Solo una corrida que iba bien pasa a 41: una
/// señal tardía no reetiqueta un fallo de fase ya decidido (I-3).
pub(crate) fn run_install(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> u8 {
    let cancel = CancelToken::new();
    let sigint = SigintGuard::new(&cancel);
    let code = run_install_inner(args, stdout, stderr, &cancel);
    // El Drop del guard detiene y junta el hilo ANTES de devolver el código.
    drop(sigint);
    if code == 0 && cancel.is_cancelled() {
        WizardError::UserAborted.exit_code()
    } else {
        code
    }
}

/// `install` flag parsing (T6) + F1→F2 execution (T7) + F3 merge (T8) +
/// F4 `uv` bootstrap, F5 venv/`sync` (T9), F6 embedder menu (T11) and F7
/// initial index (T12):
/// `--non-interactive`, `--skip-model`, `--vault <ruta>` and
/// `--payload <ruta>` select the [`HeadlessUi`] answers (never stdin) vs.
/// [`TtyUi`]; then F1 gates prereqs, F2 ensures the vault dir, F3 merges
/// the payload (embedded in the wheel by default, or a local tree / URL
/// override), F4 installs the pinned `uv`, F5 syncs the venv, F6 picks
/// the embedder (menu + gate + atomic config) and F7 indexes the vault
/// (path 5 skips it: degraded install, no index).
fn run_install_inner(
    args: Vec<&str>,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    let flags = match parse_flags(&args, &INSTALL_SPEC, stdout, stderr) {
        Ok(Some(flags)) => flags,
        Ok(None) => return 0,
        Err(code) => return code,
    };
    let non_interactive = flags.is_set("--non-interactive");
    let skip_model = flags.is_set("--skip-model");
    let resume = flags.is_set("--resume");
    let offline = flags.is_set("--offline");
    let vault = flags.value("--vault").map(str::to_string);
    let payload = PayloadArgs {
        dir: flags.value("--payload").map(str::to_string),
        url: flags.value("--payload-url").map(str::to_string),
        sha: flags.value("--payload-sha256").map(str::to_string),
    };
    // Payload source validation (usage errors, exit 2 — no network touched).
    if let Err(code) = validate_payload_flags(
        "install",
        payload.dir.as_deref(),
        payload.url.as_deref(),
        payload.sha.as_deref(),
        stderr,
    ) {
        return code;
    }
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "install") {
        return WizardError::UserAborted.exit_code();
    }
    let ui = install_ui(non_interactive, skip_model);
    if let Err(code) = prereqs_gate(&*ui, stderr) {
        return code;
    }
    // F2: vault directory (`--vault` wins; otherwise the process cwd).
    let raw = match resolve_vault_for_install(&*ui, vault.as_deref()) {
        Ok(raw) => raw,
        Err(code) => return code,
    };
    // One line naming the absolute target before the first write (F2 probe).
    let target =
        std::path::absolute(Path::new(&raw)).unwrap_or_else(|_| Path::new(&raw).to_path_buf());
    let _ = writeln!(stderr, "install: destino: {}", target.display());
    let payload_dir = payload.dir.as_deref();
    let url_override = payload.url.as_deref();
    if let Err(code) = offline_guard(&*ui, &raw, offline, resume, skip_model, payload_dir) {
        return code;
    }
    if let Err(code) = network_preflight(&*ui, offline, payload_dir, url_override) {
        return code;
    }
    // R-offline-3 (T15): huella read-only del vault ANTES del primer write.
    let (vault_path, snapshot) = match capture_and_ensure(&*ui, &raw, stderr) {
        Ok(pair) => pair,
        Err(code) => return code,
    };
    mark_phase_done(vault_path.as_path(), Phase::F1);
    mark_phase_done(vault_path.as_path(), Phase::F2);
    run_phases_and_rollback(
        &vault_path,
        &payload,
        RunFlags {
            resume,
            offline,
            non_interactive,
        },
        &*ui,
        stdout,
        stderr,
        &snapshot,
        cancel,
    )
}

/// El `Ui` del instalador: [`HeadlessUi`] con las filas reales del menú (D7.1)
/// en `--non-interactive`, [`TtyUi`] en interactivo.
fn install_ui(non_interactive: bool, skip_model: bool) -> Box<dyn Ui> {
    if non_interactive {
        // Índices reales de EMBEDDER_PATHS (D7.1, L3-4): el acoplamiento del
        // constructor hardcodeado muere — reordenar el menú se rompe aquí.
        let skip_row = {
            let last = EMBEDDER_PATHS.len() - 1;
            match EMBEDDER_PATHS[last] {
                EmbedderChoice::ConfigureLater => last,
                _ => 0, // no atingible: D7.1 fija la fila 4 al final
            }
        };
        let default_row = 0; // EMBEDDER_PATHS[0] == PresetDefault (D7.1)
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
            "--vault <directorio>",
            "tepochcalli install --vault <directorio> --non-interactive",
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
                        &format!("install: preflight: no existe el asset para esta versión: {url}"),
                        WizardError::NetDownload,
                        None,
                    ));
                }
                Err(err) => {
                    return Err(report_failure(
                        ui,
                        Some(Phase::F2),
                        &format!("install: sin red (preflight): {url}"),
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
) -> Result<(VaultPath, InstallSnapshot), u8> {
    let snapshot = InstallSnapshot::capture(Path::new(raw));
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

/// F3..F8 + el punto único de rollback: cualquier salida no-cero deshace lo
/// aplicado. El token se añade sin cambiar la forma de los flags existentes.
#[allow(clippy::too_many_arguments)]
fn run_phases_and_rollback(
    vault_path: &VaultPath,
    payload: &PayloadArgs,
    flags: RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    snapshot: &InstallSnapshot,
    cancel: &CancelToken,
) -> u8 {
    let code = run_phases(vault_path, payload, flags, ui, stdout, stderr, cancel);
    // El motivo se captura ANTES del rollback (I-3): un Ctrl+C durante los
    // 15 s de compensación no puede decir «revertida tras cancelar» cuando
    // la fase ya había fallado con otro código.
    let cancelled = cancel.is_cancelled() && code == WizardError::UserAborted.exit_code();
    if code != 0 {
        let report = rollback_install(vault_path.as_path(), snapshot);
        if !announce_rollback(
            stderr,
            vault_path.as_path(),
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
    let _ = writeln!(stderr, "install: rollback elapsed_ms={elapsed_ms}");
    if cancelled && installed_version(vault).is_none() {
        let target = std::path::absolute(vault).unwrap_or_else(|_| vault.to_path_buf());
        let _ = writeln!(
            stderr,
            "install: instalación revertida tras cancelar — inspecciona {}",
            target.display()
        );
    }
    if !compensated.is_empty() {
        let _ = writeln!(stderr, "install: deshecho: {}", compensated.join(", "));
    }
    if let Some(err) = error {
        let _ = writeln!(stderr, "install: error al deshacer: {err}");
    }
    if !preserved.is_empty() {
        let _ = writeln!(
            stderr,
            "install: se conservó {} (no era del instalador)",
            preserved.join(", ")
        );
    }
    if leftovers.is_empty() {
        let _ = writeln!(
            stderr,
            "install: rollback aplicado — el vault quedó como estaba (verificado)"
        );
        true
    } else {
        let _ = writeln!(
            stderr,
            "install: rollback INCOMPLETO — quedan restos: {}",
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
pub(crate) fn run_f6_or_degraded(
    deps: &Phase6Deps<'_>,
    path: &VaultPath,
    offline: bool,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cause: &mut Option<GateCause>,
) -> Result<Phase6Report, u8> {
    match run_phase6(deps, path.as_path()) {
        Ok(picked) => {
            mark_phase_done(path.as_path(), Phase::F6);
            Ok(picked)
        }
        Err(err) => {
            let err = offline_map(offline, err);
            // shortcut: Internal/UserAborted/OfflineNoCache/Timeout never
            // degrade — un timeout no es salida 5: no escribe provider=none.
            if err == WizardError::UserAborted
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
            !text.contains("revertida tras cancelar"),
            "sin motivo de cancelación no se afirma: {text}"
        );
        assert!(text.contains("rollback aplicado"), "{text}");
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
        assert!(text.contains("install: deshecho: F3"), "{text}");
        assert!(
            !text.contains("deshecho: error al deshacer"),
            "el error no es una fase deshecha: {text}"
        );
        assert!(
            text.contains("install: error al deshacer: permission denied"),
            "{text}"
        );
    }
}
