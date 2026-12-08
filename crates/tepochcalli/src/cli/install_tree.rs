//! I1 (split de `install_phases.rs`, S3): unión de árboles del payload +
//! merge `mcp.servers` (con `MODEL_DIR` antes de I2). Orquestada por
//! `run_phases_stages`; la barra de cinco hitos sigue siendo suya.

use tepochcalli::adapters::ReleasePayload;
use tepochcalli::adapters::{embedded_payload_dir, mirror_http_non_loopback, LocalPayload};
use tepochcalli::application::{compensate_phase3, mark_phase_done, merge_mcp_config, run_phase3};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::Ui;

use super::install_phases::{
    phase_failed, resume_skip, run_phase_step, PayloadArgs, RunFlags, Step,
};
use super::report::{report_failure, report_usage_failure};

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
                Some(Stage::I1),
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
                Some(Stage::I1),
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
pub(crate) fn announce_skipped(stderr: &mut dyn std::io::Write, skipped: &[std::path::PathBuf]) {
    use std::io::IsTerminal;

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

/// I1: unión de árboles del payload (los extras del usuario sobreviven:
/// `models/`, `db/`, skills propias) + merge `mcp.servers` que define
/// `MODEL_DIR` antes de I2 (merge reubicado a I1).
/// Source priority: `--payload` (local tree) → `--payload-url` + sha
/// (override, SHA-gated) → the tree embedded in the wheel (default, no red).
/// Devuelve si el override http quedó autorizado (⇒ `https_only = false`) y
/// los ficheros ya presentes (el anuncio V-5 lo pinta el orquestador tras el
/// hito, como antes).
pub(crate) fn run_i1(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> Result<(bool, Vec<std::path::PathBuf>), u8> {
    // L4-2: el gate de consentimiento del mirror aplica SOLO al override
    // `--payload-url` y devuelve si quedó autorizado (⇒ `https_only = false`).
    let mirror_http = consent_mirror_http(
        ui,
        path,
        &mut *stderr,
        payload.url.as_deref(),
        flags.non_interactive,
    )?;
    let skip_i1 = flags.resume && resume_skip(stderr, path, Stage::I1, "");
    // Fuera de la pantalla alternativa: se nombra ANTES de I1, así el camino
    // de fallo (payload embebido corrupto, override caído) también lo muestra.
    let announced = if skip_i1 {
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
    let skipped = if skip_i1 {
        Vec::new()
    } else {
        match run_phase_step(ui, path, Stage::I1, cancel, || {
            // Todos los brazos son locales salvo el override con URL: el
            // token de cancelación solo aplica a esa descarga.
            let report = match (&payload.dir, &payload.url, &payload.sha) {
                (_, Some(url), Some(sha)) => {
                    let release = ReleasePayload::new(url, sha).with_cancel(cancel);
                    run_phase3(&release, path.as_path())
                }
                (Some(dir), None, None) => run_phase3(
                    &LocalPayload::new(std::path::Path::new(dir)),
                    path.as_path(),
                ),
                (None, None, None) => embedded_payload_dir()
                    .and_then(|dir| run_phase3(&LocalPayload::new(&dir), path.as_path())),
                // Unreachable: `run_install` rejects half/conflicting overrides.
                _ => Err(WizardError::Internal),
            };
            // El merge `mcp.servers` vive en I1 (reubicado a I1): define
            // `MODEL_DIR` antes de la primera escritura de modelo en I2.
            let merged = report.and_then(|report| {
                merge_mcp_config(path.as_path(), Some(ui)).map(|_| report.skipped)
            });
            // I1 marca dentro del trabajo, antes del sondeo (así era antes).
            merged.inspect(|_| mark_phase_done(path.as_path(), Stage::I1))
        }) {
            Step::Done(skipped) => skipped,
            Step::Cancelled(code) => return Err(code),
            Step::Failed(err) => {
                // L3-2: wiring del compensador antes del panel — una I1 que
                // falló a mitad deja el vault como al entrar, sin intent.
                compensate_phase3(path.as_path());
                return Err(phase_failed(ui, path, Stage::I1, err));
            }
        }
    };
    // V-5 contracción: el anuncio lo pinta el orquestador tras el hito.
    Ok((mirror_http, skipped))
}
