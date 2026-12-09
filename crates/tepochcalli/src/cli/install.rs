//! `install` flag parsing (T6) + preámbulo (gates, vault dir selection) +
//! hand-off a `run_phases` (I1–I5): gates, offline error mapping,
//! `--model`/`--revision` usage validation.
//!
//! El ciclo de vida posterior (primer write, compensación V-18, reporte del
//! rollback) vive en `install_lifecycle.rs`.

use std::path::Path;

use tepochcalli::adapters::std_proc::SigintGuard;
use tepochcalli::adapters::{
    embedded_payload_dir, mirror_http_non_loopback, path_dirs, HeadlessUi, SysHostProbe, TtyUi,
    UreqHttpClient,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    check_prereqs_on, embedder_menu::has_preselected, embedder_menu::preselect_choice,
    embedder_presence, embedder_rows, guard_offline_before_touch, is_phase_done,
    litellm_config_present, payload_endpoint, payload_local_ready, resolve_vault_dir,
    EmbedderPresence,
};
use tepochcalli::domain::{CancelToken, EmbedderChoice, Stage, VaultPath, WizardError};
use tepochcalli::ports::{HostProbe, Ui};

use super::flags::{parse_flags, tty_ok, FlagSpec};
use super::install_lifecycle::{capture_and_ensure, run_phases_and_rollback};
use super::install_phases::{PayloadArgs, RunFlags};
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
        "--device",
    ],
    boolean: &["--non-interactive", "--skip-model", "--resume", "--offline"],
};

/// Composition root · alcance PROMPT = preparación (flags, gates y destino).
/// V-05 es la confirmación de `cli/home.rs`, ANTES de despachar; la selección
/// de embedder (V-14/V-11) sí vive en `run_stages`, pero antes de I1. El guard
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
pub(crate) struct PreparedInstall {
    pub(crate) vault: VaultPath,
    pub(crate) payload: PayloadArgs,
    pub(crate) flags: RunFlags,
    pub(crate) ui: Box<dyn Ui>,
    pub(crate) snapshot: tepochcalli::application::InstallSnapshot,
}

/// Flag parsing, gates y destino (`--non-interactive`/`--skip-model`/`--vault`/
/// `--payload` eligen las respuestas de [`HeadlessUi`] frente a [`TtyUi`]).
/// Todo ocurre ANTES del primer hito de etapa; el sondeo del token de prompt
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
    let device = flags.value("--device").map(str::to_string);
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
        device.as_deref(),
        skip_model,
        stderr,
    )?;
    // T6 rule: no TTY means no prompts — fail fast instead of hanging.
    if !tty_ok(stderr, non_interactive, "install") {
        return Err(WizardError::UserAborted.exit_code());
    }
    let ui = match install_ui(non_interactive, skip_model) {
        Ok(ui) => ui,
        Err(err) => {
            return Err(report_failure(
                &TtyUi,
                None,
                "install: embedder row table (V-10) is missing ConfigureLater",
                err,
                None,
            ));
        }
    };
    // Log incremental desde el arranque: el panel de fallo reutiliza esta
    // misma ruta, así el fichero lleva los hitos y no solo el diagnóstico.
    let log = tepochcalli::application::failure::begin_run_log();
    log_milestone(&format!("install start — log {}", log.display()));
    prereqs_gate(&*ui, stderr)?;
    log_milestone("preamble: prerequisites ok");
    // Destino: `--vault` gana; si no, el cwd del proceso.
    let raw = resolve_vault_for_install(&*ui, vault.as_deref())?;
    // One line naming the absolute target before the first write (destino).
    let target =
        std::path::absolute(Path::new(&raw)).unwrap_or_else(|_| Path::new(&raw).to_path_buf());
    let _ = writeln!(stderr, "install: target: {}", target.display());
    log_milestone(&format!("preamble: target {}", target.display()));
    let payload_dir = payload.dir.as_deref();
    let url_override = payload.url.as_deref();
    // Un solo dueño de los flags que cambian el camino offline: el guard los
    // recibe como struct, no como tres bools posicionales intercambiables.
    let run_flags = RunFlags {
        resume,
        offline,
        non_interactive,
        skip_model,
        model,
        revision,
        device,
    };
    offline_guard(&*ui, &raw, &run_flags, payload_dir)?;
    network_preflight(&*ui, offline, payload_dir, url_override)?;
    // V-14 → V-11/V-12: en interactivo se pregunta aquí, en el alcance prompt
    // y ANTES del primer write. El menú (`home`) ya dejó la respuesta en el
    // buzón, así que allí no se pregunta dos veces. `--model`/headless siguen
    // sin prompts y `--skip-model` elige «Configurar después» directamente.
    if !non_interactive && !has_preselected() && run_flags.model.is_none() {
        let i3_cached = resume && is_phase_done(Path::new(&raw), Stage::I3);
        if !i3_cached {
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
    // S7: la clave viva del vault se anota para el escritor del log (el
    // archivo y el trail la redactan aunque viaje en el stderr del hijo).
    let noted = tepochcalli::application::failure::secrets_from_vault(std::path::Path::new(&raw));
    tepochcalli::adapters::logging::note_secrets(
        &noted.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    Ok(PreparedInstall {
        vault: vault_path,
        payload,
        flags: run_flags,
        ui,
        snapshot,
    })
}

/// El `Ui` del instalador: [`HeadlessUi`] con las filas reales del menú V-10 en
/// `--non-interactive`, [`TtyUi`] en interactivo. Sin la fila «Configurar
/// después» no hay respuesta válida para `--skip-model`: error tipado, nunca un
/// `0` que caería en LocalCpu (una descarga de ~470 MB sin avisar).
fn install_ui(non_interactive: bool, skip_model: bool) -> Result<Box<dyn Ui>, WizardError> {
    if non_interactive {
        // Las filas de V-10 dependen de la GPU: la misma lista que ve el menú
        // se resuelve aquí (el snapshot del probe está memoizado por corrida),
        // así `--skip-model` apunta a la fila «Configurar después» de verdad y
        // reordenar el menú rompe esta búsqueda en vez de remapear el flag.
        let rows = embedder_rows(&SysHostProbe.snapshot());
        let skip_row = rows
            .iter()
            .position(|(choice, _)| *choice == EmbedderChoice::ConfigureLater)
            .ok_or(WizardError::Internal)?;
        let default_row = 0; // V-10[0] == LocalCpu (sin preselección, ADR-020)
        Ok(Box::new(HeadlessUi::for_install(
            skip_row,
            default_row,
            skip_model,
        )))
    } else {
        Ok(Box::new(TtyUi))
    }
}

/// Prerrequisitos (RAM/disco/plataforma) — missing tools only warn.
/// `Err(code)` is the panel already emitted, on both failures.
fn prereqs_gate(ui: &dyn Ui, stderr: &mut dyn std::io::Write) -> Result<(), u8> {
    // L4-5 (S-4): las path_dirs reales llegan del adapter — main es el caller
    // del composition-edge; la sonda GPU comparte la misma fuente de `PATH`.
    let disk_cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(_) => {
            return Err(report_failure(
                ui,
                None,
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
                    None,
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

/// Destino: `--vault` wins; otherwise the process cwd. `Err(code)` is the
/// panel already emitted. A cwd that cannot be read is a typed filesystem
/// failure, never "falta --vault"; only a genuine abort is a usage failure.
fn resolve_vault_for_install(ui: &dyn Ui, vault: Option<&str>) -> Result<String, u8> {
    match resolve_vault_dir(ui, vault) {
        Ok(raw) => Ok(raw),
        Err(WizardError::UserAborted) => Err(report_usage_failure(
            ui,
            "install",
            None,
            "vault selection failed",
            "--vault <directory>",
            "tepochcalli install --vault <directory> --non-interactive",
            WizardError::UserAborted,
            None,
        )),
        Err(err) => Err(report_failure(
            ui,
            None,
            "install: vault selection failed",
            err,
            None,
        )),
    }
}

/// T14: offline pre-check BEFORE the vault is touched (exit 21, no writes).
/// D7.3 (L3-5): los brazos válidos son — payload local + cache (o litellm
/// config, que no necesita modelo local), o un resume cuyo payload ya está
/// local (I1 resuelta por artefacto: nada se re-descarga).
fn offline_guard(
    ui: &dyn Ui,
    raw: &str,
    flags: &RunFlags,
    payload_dir: Option<&str>,
) -> Result<(), u8> {
    if !flags.offline {
        return Ok(());
    }
    let vault = Path::new(raw);
    let local_model_cached = embedder_presence(vault) == EmbedderPresence::LocalModel;
    let cache_ready = flags.skip_model || local_model_cached || litellm_config_present(vault);
    let resume_payload_local = flags.resume && is_phase_done(vault, Stage::I1);
    // El payload embebido en la rueda es local: `--offline` funciona sin
    // `--payload` siempre que esté completo (validado por `embedded_payload_dir`).
    let payload_ready = payload_local_ready(payload_dir) || embedded_payload_dir().is_ok();
    guard_offline_before_touch(true, payload_ready, cache_ready, resume_payload_local).map_err(
        |err| {
            report_failure(
                ui,
                None,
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
                        None,
                        &format!("install: preflight: no asset exists for this version: {url}"),
                        WizardError::NetDownload,
                        None,
                    ));
                }
                Err(err) => {
                    return Err(report_failure(
                        ui,
                        None,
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

/// `--model`/`--revision`/`--device` usage validation (install + `config
/// embedder`, exit 2, no network touched). La forma se comprueba en el borde
/// con las mismas reglas del wizard (`is_plausible_hf_id`, `is_sha40_revision`,
/// `is_valid_device`): un valor inválido es uso, nunca un error de modelo del
/// gate. S7: `--device` exige `--model` y choca con `--skip-model`.
pub(crate) fn validate_model_flags(
    command: &str,
    model: Option<&str>,
    revision: Option<&str>,
    device: Option<&str>,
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
    if model.is_none() && device.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --device needs --model (a device without a model names nothing)"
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
    if skip_model && device.is_some() {
        let _ = writeln!(
            stderr,
            "{command}: --device conflicts with --skip-model (degraded install has no device)"
        );
        return Err(2);
    }
    if let Some(device) = device {
        if !tepochcalli::domain::is_valid_device(device) {
            let _ = writeln!(
                stderr,
                "{command}: --device must be cpu, cuda or cuda:N, got: {device:?}"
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
