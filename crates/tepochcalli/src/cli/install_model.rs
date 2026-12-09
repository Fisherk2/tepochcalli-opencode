//! I2/I3 (split de `install_phases.rs`, S3): descarga del snapshot con el CLI
//! de HF (S2) + escritura de `tepochcalli.toml`. Orquestadas por
//! `run_phases_stages`; el pin resuelto en I2 viaja a I3 con el plan.

use std::path::Path;

use tepochcalli::adapters::path_dirs;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::model_download::{
    dry_run_total_bytes, models_base_dir, resolve_head_sha, resolve_uvx, run_download,
    snapshot_dir, snapshot_is_materialized, snapshot_prefix, DownloadSpec,
};
use tepochcalli::application::{
    mark_phase_done, take_install_plan, write_install_config, InstallPlan, Phase6Report,
};
use tepochcalli::domain::{
    error::stash_phase_detail, is_sha40_revision, CancelToken, Stage, VaultPath, WizardError,
};
use tepochcalli::ports::Ui;

use super::cancel_aware::CancelAwareProc;
use super::install_phases::{resume_skip, stage_failed, RunFlags};

/// Trabajo de descarga ya resuelto para I2: el pin que viaja a I3.
struct ModelWork {
    revision: String,
}

/// I2 con el plan del buzón: resuelve el pin y descarga el snapshot con el
/// CLI de HF (S2), o lo reutiliza si ya está materializado. `Ok(None)` =
/// etapa sin descarga (ruta 5 o API externa).
#[allow(clippy::too_many_arguments)]
fn resolve_and_download(
    proc: &dyn tepochcalli::ports::CommandRunner,
    vault: &VaultPath,
    plan: &InstallPlan,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    offline: bool,
) -> Result<Option<ModelWork>, WizardError> {
    let (model, preset_revision) = match plan {
        InstallPlan::Later | InstallPlan::External { .. } => return Ok(None),
        InstallPlan::Local {
            model, revision, ..
        } => (model.clone(), revision.clone()),
    };
    let models_base = models_base_dir(vault.as_path());
    // El pin explícito gana; sin él, el SHA del HEAD vía el CLI (S2).
    // shortcut: los repos `gated` necesitan token: `hf download` hereda el
    // `HF_TOKEN` del entorno del usuario, pero la resolución del pin aquí no
    // pregunta (re-entrar con `--revision` si la API no responde).
    let revision = match preset_revision {
        Some(sha) => sha,
        None => match resolve_head_sha(proc, &model, None, Some(cancel)) {
            Ok(sha) => sha,
            Err(err) => {
                // Sin red y con el snapshot ya materializado, el pin sale
                // del nombre del directorio (mismo `<slug>@<sha>` del flow).
                if offline {
                    if let Some(sha) = reuse_materialized_revision(&models_base, &model) {
                        sha
                    } else {
                        return Err(err);
                    }
                } else {
                    return Err(err);
                }
            }
        },
    };
    let dest = snapshot_dir(&models_base, &model, &revision);
    if snapshot_is_materialized(&dest) {
        let _ = writeln!(
            stderr,
            "model: {} already downloaded, reusing {}",
            model,
            dest.display()
        );
        log_milestone(&format!("I2 model {model} already downloaded"));
        return Ok(Some(ModelWork { revision }));
    }
    // El total sale del dry-run; sin red la barra muestra estado sin `%`
    // (nunca un porcentaje inventado, R-offline-1).
    match dry_run_total_bytes(proc, &model, &revision, &dest, None, Some(cancel)) {
        Ok(Some(total)) => {
            let _ = writeln!(stderr, "model: downloading {model} ({total} bytes)");
        }
        Ok(None) => {
            let _ = writeln!(stderr, "model: downloading {model} (size unknown)");
        }
        Err(err) => return Err(err),
    }
    let uvx = resolve_uvx(&path_dirs()).ok_or_else(|| {
        stash_phase_detail(
            "uvx not found".to_string(),
            "the `uvx` host prerequisite is missing from PATH (channel `uvx tepochcalli`)",
        );
        WizardError::PhaseFailed
    })?;
    run_download(
        proc,
        &DownloadSpec {
            uvx: &uvx,
            models_base: &models_base,
            model_id: &model,
            revision: &revision,
            token: None,
        },
        cancel,
    )?;
    let _ = writeln!(
        stderr,
        "model: downloaded {} @ {}",
        model,
        &revision[..8.min(revision.len())]
    );
    log_milestone(&format!("I2 model {model} downloaded"));
    Ok(Some(ModelWork { revision }))
}

/// Reutilización offline: el snapshot materializado del mismo slug ya fija
/// el pin (`<slug>@<sha>`, la MISMA fórmula del flow, D59).
fn reuse_materialized_revision(models_base: &Path, model: &str) -> Option<String> {
    let prefix = snapshot_prefix(model);
    let mut best: Option<String> = None;
    let entries = std::fs::read_dir(models_base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(sha) = name.strip_prefix(&prefix) else {
            continue;
        };
        if !is_sha40_revision(sha) {
            continue;
        }
        if !snapshot_is_materialized(&entry.path()) {
            continue;
        }
        // Determinista ante varios snapshots: el mayor (orden lexicográfico).
        if best.as_deref().is_none_or(|current| sha > current) {
            best = Some(sha.to_string());
        }
    }
    best
}

/// Reporte de I3 para I5: lo que la config ya dice (resume) o lo que el plan
/// decidió (corrida fresca).
fn carried_report(plan: &InstallPlan) -> Phase6Report {
    match plan {
        InstallPlan::Local {
            model,
            revision,
            device,
        } => Phase6Report::pending_local(model.clone(), revision.clone(), Some(device.clone())),
        InstallPlan::External { model, .. } => Phase6Report {
            provider: "litellm".to_string(),
            model: Some(model.clone()),
            revision: None,
            device: None,
            dims: None,
            rss_peak_bytes: None,
        },
        InstallPlan::Later => Phase6Report::configure_later(),
    }
}

/// I2: descarga del modelo con el CLI de HF (S2) u omisión (`--skip-model`
/// / «configurar después» / API externa: sin pesos locales). Devuelve el plan
/// con el pin resuelto (`None` = etapa saltada por `--resume`).
pub(crate) fn run_i2(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
) -> Result<Option<InstallPlan>, u8> {
    let skip_i2 = flags.resume && resume_skip(stderr, path, Stage::I2, "");
    let mut plan: Option<InstallPlan> = None;
    if !skip_i2 {
        let mut selected = if flags.skip_model {
            Some(InstallPlan::Later)
        } else {
            take_install_plan()
        };
        let Some(ref inner) = selected else {
            // Sin buzón no hay modelo decidido: uso, nunca degradado
            // silencioso (equivale al `input` headless que fallaba antes).
            return Err(stage_failed(
                ui,
                path,
                Stage::I2,
                flags,
                WizardError::UserAborted,
            ));
        };
        match resolve_and_download(aware, path, inner, stderr, cancel, flags.offline) {
            Ok(work) => {
                // El pin resuelto (HEAD) viaja a I3 con el plan.
                if let (Some(work), Some(InstallPlan::Local { revision, .. })) =
                    (work, selected.as_mut())
                {
                    *revision = Some(work.revision);
                }
                plan = selected;
                mark_phase_done(path.as_path(), Stage::I2);
            }
            Err(WizardError::UserAborted) => {
                return Err(stage_failed(
                    ui,
                    path,
                    Stage::I2,
                    flags,
                    WizardError::UserAborted,
                ));
            }
            Err(err) => {
                return Err(stage_failed(ui, path, Stage::I2, flags, err));
            }
        }
    }
    Ok(plan)
}

/// I3: escribe SOLO `tepochcalli.toml` (modelo + `device`). Devuelve el
/// reporte que I5 consumirá (`None` = etapa saltada por `--resume`).
pub(crate) fn run_i3(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    plan: Option<InstallPlan>,
) -> Result<Option<Phase6Report>, u8> {
    let skip_i3 = flags.resume && resume_skip(stderr, path, Stage::I3, "");
    let mut carried: Option<Phase6Report> = None;
    if !skip_i3 {
        let selected = match plan {
            Some(selected) => selected,
            // I2 saltada (resume con snapshot) y buzón vacío: el plan sale
            // del preámbulo re-preguntado; sin él no hay config que escribir.
            None => match take_install_plan() {
                Some(selected) => selected,
                None => {
                    return Err(stage_failed(
                        ui,
                        path,
                        Stage::I3,
                        flags,
                        WizardError::UserAborted,
                    ));
                }
            },
        };
        // Con `--skip-model` la rama del embedder se omite: config `none`.
        let selected = if flags.skip_model {
            InstallPlan::Later
        } else {
            selected
        };
        if let Err(err) = write_install_config(path.as_path(), &selected) {
            return Err(stage_failed(ui, path, Stage::I3, flags, err));
        }
        mark_phase_done(path.as_path(), Stage::I3);
        carried = Some(carried_report(&selected));
    }
    Ok(carried)
}
