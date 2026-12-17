//! Update por etapas U1–U5 (ADR-024 §4.1, ADR-023 §4.1): backup de los 2
//! configs, refresh gestionado, copia de las 3 entradas gestionadas, puerta
//! V-19 + venv y dependencias.
//!
//! U1 copia `.tepochcalli/tepochcalli.toml` + `opencode.json` a
//! `.tepochcalli-backup-<UTC>/` (exactamente esos 2 ficheros, modo 600: el
//! TOML lleva la `api_key`). U2 fusiona `opencode.json` con la costura de I1
//! (`merge_mcp_config`, solo `mcp.servers.tepochcalli-rag`) y migra el TOML
//! real de forma acotada (ADR-031: rename de clave muerta + bloque
//! `[extraction]` comentado; valores y `api_key` intactos); U3 lo excluye
//! (`UPDATE_EXCLUDES`) para no pisarlo con el payload, y el `.example`
//! viaja en U3.
//! U3 publica por staging + `rename` solo `.tepochcalli/` y `.opencode/` (el
//! `opencode.json` ya quedó fusionado en U2) y añade las 2 líneas P5 al
//! `.gitignore` solo si faltan. U4 abre la puerta V-19 y repara el venv;
//! U5 sincroniza deps si el `uv.lock` cambió y verifica la instalación.
//! `MODEL_DIR` y `AGENTS.md` son intocables. Ante fallo o cancelación, el
//! rollback restaura los 2 configs byte-a-byte desde el backup y purga el
//! staging (los backups viejos nunca se purgan: dos Updates ⇒ dos
//! directorios).
//!
//! Cada etapa es un sub-hito nombrado en la barra activa.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::domain::{CancelToken, Stage, WizardError};
use crate::ports::{
    emit_log, run_stage, CommandRunner, HostProbe, HttpClient, PayloadSource, Progress,
    ProgressSpec, Ui,
};

use super::installed_extra::{
    derived_from_venv, effective_extra, extra_for_sync, params_for_extra, read_marker, record_sync,
};
use super::installer::{GITIGNORE, OPENCODE_DIR, RUNTIME_DIR};
use super::phase8::{merge_mcp_config, verify_installation, OPENCODE_JSON};
use super::staging::{self, PublishMode, PublishReport};
use super::update_backup::{backup_configs, rollback_update};

/// El alcance gestionado del Update (ADR-024 §4.1): lo único que el Update
/// puede tocar. `opencode.json` lo fusiona U2 (merge por clave); U3 solo
/// publica los dos directorios. Ni `AGENTS.md` ni `MODEL_DIR` aparecen aquí.
pub const UPDATE_SCOPES: [&str; 3] = [OPENCODE_DIR, RUNTIME_DIR, OPENCODE_JSON];

/// Lo que U3 publica por staging + `rename` (subconjunto de
/// [`UPDATE_SCOPES`]: el `opencode.json` ya quedó fusionado en U2 y nunca se
/// pisa con los bytes del payload en crudo).
const PUBLISH_SCOPES: [&str; 2] = [OPENCODE_DIR, RUNTIME_DIR];

/// Artefactos regenerables que U3 nunca publica: el venv, el índice, los
/// modelos (`MODEL_DIR` intocable, D-015) y el TOML real del usuario.
pub const UPDATE_EXCLUDES: [&str; 5] = [
    ".tepochcalli/venv",
    ".tepochcalli/db",
    ".tepochcalli/models",
    ".tepochcalli/bin",
    ".tepochcalli/tepochcalli.toml",
];

/// Prefijo del backup U1 en la raíz del vault (la única ruta de código que
/// puede nombrar `tepochcalli-backup`, ADR-024 §4.3).
pub const UPDATE_BACKUP_PREFIX: &str = ".tepochcalli-backup-";

/// El `uv.lock` del payload frente al del vault decide si U5 sincroniza.
const UV_LOCK_REL: &str = ".tepochcalli/uv.lock";

/// Captura pre-publicación de U3 para el delta de V‑19/U5 (beta.22, Fix 1):
/// el lock vivo y el extra efectivo ANTES de que el staging pise el runtime.
struct PrePublish {
    old_lock_text: Option<String>,
    old_extra: Option<&'static str>,
}

/// Lo que U4 decide y U5 cobra (beta.22): el delta manda sobre el byte-diff.
struct U4Outcome {
    target: &'static str,
    force_sync: bool,
    delta_empty: bool,
    venv_ok: bool,
}

/// Líneas P5 que U3 añade al `.gitignore` del vault solo si faltan.
const GITIGNORE_MANAGED: [&str; 2] = [".tepochcalli-staging*/", ".tepochcalli-backup-*/"];

/// Lo que el Update necesita del exterior: runners con cancelación (el CLI
/// los envuelve) y si puede preguntar (puerta V-19).
pub struct UpdateDeps<'a> {
    /// `uv` / venv (`run_venv_setup`, `run_deps_sync`, `run_phase4`).
    pub proc: &'a dyn CommandRunner,
    /// Bootstrap del `uv` cuando falta (solo U4-reparación).
    pub http: &'a dyn HttpClient,
    /// Sonda del host: su CC elige la rueda cu126/cu130 del sync (ADR-027).
    pub host: &'a dyn HostProbe,
    /// V-19 sin TTY se acepta implícito con aviso, nunca con pregunta.
    pub non_interactive: bool,
}

/// Lo que el Update estableció (base del panel V-17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReport {
    /// Ficheros publicados por staging + `rename`; `0` en un re-run sin cambios.
    pub written: usize,
    /// Directorio del backup U1 (`None` cuando no había configs que guardar).
    pub backup: Option<PathBuf>,
}

/// H7: U1→U5 con rollback a configs en cualquier fallo o cancelación.
pub fn run_update(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
) -> Result<UpdateReport, WizardError> {
    run_update_with_cancel(payload, ui, vault, deps, &CancelToken::new())
}

/// Igual que [`run_update`], con el token del composition root (SIGINT): el
/// staging y la publicación lo sondean por entrada.
pub fn run_update_with_cancel(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
    cancel: &CancelToken,
) -> Result<UpdateReport, WizardError> {
    // Sin panel previo: la Screen de operación de `run_stages` es la
    // primera pantalla (el panel anterior lo borraba su clear al entrar).
    let cancel = cancel.clone();
    let mut outcome: Option<Result<UpdateReport, WizardError>> = None;
    // Un sub-hito por paso real: U1, U2, staging, validación, un publish por
    // entrada, U4, U5 y Done.
    let spec = ProgressSpec {
        title: "Updating (H7)".to_string(),
        steps: 2 + 2 + PUBLISH_SCOPES.len() + 2 + 1,
        eta: None,
        stage: Some("U"),
        header: Some(super::installed::operation_header(
            vault,
            "🟢 Update 🟢",
            "The following files/directories will be replaced and updated:",
            &UPDATE_SCOPES,
        )),
        banner: "Updating",
    };
    let (ui_ref, vault_ref, deps_ref) = (ui, vault, deps);
    ui.run_stages(&spec, &cancel, &mut |progress| {
        ui.run_cancellable("Updating (H7)", &cancel, &mut || {
            outcome = Some(update_once(
                payload, ui_ref, vault_ref, &cancel, deps_ref, progress,
            ));
        });
    });
    let report = match outcome {
        Some(result) => result?,
        None => return Err(WizardError::Internal),
    };
    // F8: sin panel «Update complete» interno — el cierre visible es la
    // línea stdout del subcomando (con la ruta del backup) y V-17 en el menú.
    Ok(report)
}

/// U1 y, si todo lo demás falla o se cancela, rollback a los 2 configs. El
/// staging que quede lo purga el propio rollback.
fn update_once(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
    deps: &UpdateDeps,
    progress: &Progress,
) -> Result<UpdateReport, WizardError> {
    let backup = run_stage(progress, Stage::U1.ui_label(), || backup_configs(vault))?;
    match update_guarded(payload, ui, vault, cancel, deps, progress) {
        Ok(written) => Ok(UpdateReport {
            written,
            backup: backup.map(|saved| saved.dir),
        }),
        Err(err) => {
            rollback_update(vault, backup.as_ref());
            if err == WizardError::UserAborted {
                // Destino V-19 (No/Esc) y cancelación: la pantalla V-18
                // con lo restaurado se pinta tras compensar, antes de
                // propagar (corrector 2026-12-10, ítem 8).
                let restored: Vec<String> = if backup.is_some() {
                    vec![
                        ".tepochcalli/tepochcalli.toml".to_string(),
                        "opencode.json".to_string(),
                    ]
                } else {
                    Vec::new()
                };
                let installed = super::installed::installed_version(vault);
                let absolute = std::path::absolute(vault)
                    .unwrap_or_else(|_| vault.to_path_buf())
                    .to_string_lossy()
                    .into_owned();
                let text = crate::ports::rollback_screen(
                    super::installed::wizard_version(),
                    installed.as_deref(),
                    &super::installed::embedder_header(vault),
                    &absolute,
                    &restored,
                )
                .render();
                crate::ports::clear_screen();
                ui.screen_panel(&text);
            }
            Err(err)
        }
    }
}

fn update_guarded(
    payload: &dyn PayloadSource,
    ui: &dyn Ui,
    vault: &Path,
    cancel: &CancelToken,
    deps: &UpdateDeps,
    progress: &Progress,
) -> Result<usize, WizardError> {
    run_stage(progress, Stage::U2.ui_label(), || {
        refresh_managed_config(ui, vault)
    })?;
    let (written, pre) = run_u3(payload, vault, cancel, progress)?;
    let outcome = run_u4(ui, vault, deps, progress, &pre)?;
    run_u5(vault, deps, progress, &outcome)?;
    run_stage(progress, "Done", || Ok(()))?;
    Ok(written)
}

/// Extra del sync de U4/U5 y flip a anunciar: sin device local (API/none) se
/// conserva el efectivo sin sonda; con device local solo se re-sondea si el
/// marker falta o no casa con el `torch` del venv (Update ordinario reutiliza
/// el marker). `flip = (efectivo, deseado)` cuando ambos difieren.
fn resolve_extra(
    vault: &Path,
    deps: &UpdateDeps,
) -> (&'static str, Option<(&'static str, &'static str)>) {
    let device = super::read_completed_report(vault)
        .filter(|report| report.provider == crate::domain::Provider::Local.as_str())
        .and_then(|report| report.device);
    let Some(device) = device else {
        return (effective_extra(vault).unwrap_or("cpu"), None);
    };
    let marker = read_marker(vault);
    let derived = derived_from_venv(vault);
    if let (Some(marker), Some(derived)) = (marker, derived) {
        if marker == derived {
            return (marker, None);
        }
    }
    let facts = deps.host.snapshot();
    let desired = extra_for_sync(
        Some(&device),
        facts.primary_vendor(),
        facts.compute_capability(),
    );
    let effective = derived.or(marker);
    let flip = effective
        .filter(|eff| *eff != desired)
        .map(|eff| (eff, desired));
    (desired, flip)
}

/// Sub-hito con marcas INFO de inicio/fin y `elapsed_ms` en el trail (D-018).
fn timed_stage<T>(
    progress: &Progress,
    stage: &str,
    label: &str,
    work: impl FnOnce() -> Result<T, WizardError>,
) -> Result<T, WizardError> {
    emit_log(&format!("{stage} start"));
    let started = Instant::now();
    let outcome = run_stage(progress, label, work);
    let status = if outcome.is_ok() { "done" } else { "failed" };
    emit_log(&format!(
        "{stage} {status} elapsed_ms={}",
        started.elapsed().as_millis()
    ));
    outcome
}

/// U2 (ADR-024 + ADR-031): merge de `opencode.json` con la costura de I1
/// (solo `mcp.servers.tepochcalli-rag`; el resto del fichero del usuario se
/// preserva byte-a-valor) y migración acotada del TOML real
/// (`config_migration::migrate_live_config`: rename `api_key_env` →
/// `env_name_api_key` y bloque `[extraction]` comentado si falta; valores
/// y `api_key` intactos, escritura 0600 atómica solo si cambió). U1 ya
/// respaldó ambos configs: un error de escritura aquí cae al rollback a
/// bytes U1, y un TOML irreconocible se deja intacto con aviso (Update
/// continúa).
fn refresh_managed_config(ui: &dyn Ui, vault: &Path) -> Result<(), WizardError> {
    merge_mcp_config(vault, Some(ui))?;
    super::config_migration::migrate_live_config(vault).map(|_| ())
}

/// U3: staging + validación + publicación por `rename` de las 2 entradas,
/// más las líneas P5 del `.gitignore`. Devuelve lo publicado y la captura
/// pre-publicación del lock/extra vivos (U4/U5 deciden con el delta).
fn run_u3(
    payload: &dyn PayloadSource,
    vault: &Path,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(usize, PrePublish), WizardError> {
    let staging = staging::open(vault)?;
    let outcome = stage_publish_and_tidy(payload, vault, &staging, cancel, progress);
    let _ = staging::close(&staging);
    outcome
}

fn stage_publish_and_tidy(
    payload: &dyn PayloadSource,
    vault: &Path,
    staging: &Path,
    cancel: &CancelToken,
    progress: &Progress,
) -> Result<(usize, PrePublish), WizardError> {
    run_stage(progress, "Staging payload", || {
        payload.stage_scopes(staging, &UPDATE_SCOPES, &UPDATE_EXCLUDES, Some(cancel))
    })?;
    run_stage(progress, "Validating staging", || {
        staging::validate(staging)
    })?;
    // Lock vivo y extra efectivo, ANTES de publicar: tras el `rename` el
    // lock del vault ya es el nuevo y el delta de V‑19/U5 lo necesita.
    let pre = PrePublish {
        old_lock_text: std::fs::read_to_string(vault.join(UV_LOCK_REL)).ok(),
        old_extra: effective_extra(vault),
    };
    let mut published = PublishReport::default();
    for (scope, is_dir) in staged_scopes(staging) {
        let label = format!("Publishing {scope}{}", if is_dir { "/" } else { "" });
        let report = run_stage(progress, &label, || {
            staging::publish_scope(staging, vault, scope, PublishMode::Replace, Some(cancel))
        })?;
        published.written.extend(report.written);
        published.skipped.extend(report.skipped);
    }
    run_stage(progress, "Tidying .gitignore", || ensure_gitignore(vault))?;
    Ok((published.written.len(), pre))
}

/// U3 solo publica las 2 entradas de directorio/fichero; el `opencode.json`
/// ya quedó fusionado en U2 y nunca se pisa con el payload en crudo.
fn staged_scopes(staging: &Path) -> Vec<(&'static str, bool)> {
    PUBLISH_SCOPES
        .iter()
        .copied()
        .filter_map(|scope| {
            // `symlink_metadata` no sigue enlaces: `validate` ya rechazó los
            // symlinks y un staged ausente es simplemente un scope vacío.
            let meta = staging.join(scope).symlink_metadata().ok()?;
            (!meta.file_type().is_symlink()).then(|| (scope, meta.is_dir()))
        })
        .collect()
}

/// Excepción única P5: las 2 líneas de staging/backup en el `.gitignore` del
/// vault, solo si faltan (los vaults viejos no acumulan basura en git).
pub(crate) fn ensure_gitignore(vault: &Path) -> Result<(), WizardError> {
    let path = vault.join(GITIGNORE);
    let body = match std::fs::read_to_string(&path) {
        Ok(body) => body,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err(WizardError::PermissionDenied),
    };
    let mut missing: Vec<&str> = GITIGNORE_MANAGED
        .iter()
        .copied()
        .filter(|line| !body.lines().any(|owned| owned.trim() == *line))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut out = body;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    missing.sort();
    for line in missing {
        out.push_str(line);
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|_| WizardError::PermissionDenied)
}

/// U4: puerta V-19 y reparación del venv. Con `--non-interactive` la puerta
/// se acepta implícita con aviso (P3); con «No» o Esc ⇒ 41. Un venv sano se
/// deja intacto (la puerta ya cubre el consentimiento de re-instalar). El
/// no-op total (beta.22, Fix 1) exige TODO: delta vacío (lo decide la puerta
/// con la bandera de aquí), `old_extra` explícito == destino, el `torch` del
/// venv en el destino, I4+I5 hechos, `verify_installation` verde en FS puro
/// (sin subprocess ni import-check) y ningún venv recreado en esta corrida
/// (con I4 hecho no hay recreación). Ante cualquier duda, sync conservador.
fn run_u4(
    ui: &dyn Ui,
    vault: &Path,
    deps: &UpdateDeps,
    progress: &Progress,
    pre: &PrePublish,
) -> Result<U4Outcome, WizardError> {
    timed_stage(progress, "U4", Stage::U4.ui_label(), || {
        // El delta de V‑19 sale del `uv.lock` ya publicado por U3 frente a la
        // captura pre-publicación, filtrado por el extra del sync de U5.
        let (target, flip) = resolve_extra(vault, deps);
        if let Some((effective, desired)) = flip {
            emit_log(&format!(
                "U4 dependency extra change: {effective} -> {desired}: venv reinstalled"
            ));
        }
        let params = params_for_extra(target).ok_or(WizardError::Internal)?;
        let view = super::home_view(vault);
        let i4_done = super::is_phase_done(vault, Stage::I4);
        let venv_recreated = !i4_done;
        let cheap_ok = pre.old_extra == Some(target)
            && derived_from_venv(vault) == Some(target)
            && i4_done
            && super::is_phase_done(vault, Stage::I5);
        let venv_ok = cheap_ok && verify_installation(vault).is_ok();
        let delta = super::installer_venv::v19_gate(
            ui,
            deps.non_interactive,
            "update",
            "U4",
            vault,
            params.0,
            params.1,
            params.2,
            flip,
            &view,
            pre.old_lock_text.as_deref(),
            pre.old_extra,
            venv_ok && !venv_recreated,
        )?;
        let force_sync = flip.is_some();
        let delta_empty = delta.as_ref().is_some_and(Vec::is_empty);
        if delta_empty && venv_ok && !venv_recreated {
            emit_log("U4 dependencies unchanged: sync skipped");
        }
        if i4_done {
            // F7: aviso informativo como línea de log, sin pantalla titulada.
            emit_log("The venv is already present (U4): nothing to repair.");
            return Ok(U4Outcome {
                target,
                force_sync,
                delta_empty,
                venv_ok,
            });
        }
        if !super::installer_venv::uv_binary_path(vault).is_file() {
            super::installer_venv::run_phase4(deps.http, deps.proc, vault)?;
        }
        super::installer_venv::run_venv_setup(deps.proc, vault)?;
        Ok(U4Outcome {
            target,
            force_sync,
            delta_empty,
            venv_ok: false,
        })
    })
}

/// U5: sincroniza deps cuando hay delta, flip, I5 sin hacer o el venv no
/// verifica (beta.22: sustituye al byte-diff del lock), y verifica la
/// instalación. El gate `test-embed` no se repite: ni el modelo ni los
/// valores del TOML cambian en un Update (U2 solo renombra la clave muerta
/// y anexa el bloque comentado, ADR-031), así que su veredicto sigue valiendo.
fn run_u5(
    vault: &Path,
    deps: &UpdateDeps,
    progress: &Progress,
    outcome: &U4Outcome,
) -> Result<(), WizardError> {
    timed_stage(progress, "U5", Stage::U5.ui_label(), || {
        if outcome.delta_empty
            && !outcome.force_sync
            && super::is_phase_done(vault, Stage::I5)
            && outcome.venv_ok
        {
            return Ok(());
        }
        // ADR-026/027/028: U5 reutiliza el extra ya resuelto en U4 en vez de
        // re-derivarlo del TOML/sonda (misma variante que anunció V-19).
        let (device, vendor, cc) = params_for_extra(outcome.target).ok_or(WizardError::Internal)?;
        super::installer_venv::run_deps_sync(deps.proc, vault, device, vendor, cc)?;
        verify_installation(vault)?;
        record_sync(vault, outcome.target);
        Ok(())
    })
}
