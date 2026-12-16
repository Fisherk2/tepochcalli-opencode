//! I4/I5 (split de `install_phases.rs`, S3): puerta V-19 + venv (I4) y deps
//! en el venv + gate `test-embed` + `index-meta.json` + verificación (I5).
//! Orquestadas por `run_phases_stages`.

use tepochcalli::adapters::SysHostProbe;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::installed_extra::{extra_for_sync, record_sync};
use tepochcalli::application::{
    apply_trust_consent, compensate_phase7, home_view, mark_phase_done, offer_cpu_retry,
    read_completed_report, run_deps_sync, run_install_gate, run_phase4, run_phase7, run_venv_setup,
    should_offer_cpu_retry, take_gate_cause, uv_binary_name, v19_gate, verify_installation,
    write_install_config, InstallPlan, Phase6Deps, Phase6Report,
};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::{emit_log, HostProbe, Ui};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::install_phases::{
    finish_step, resume_skip, run_phase_step, stage_failed, RunFlags, StageCtx,
};

/// I4: puerta V-19 primero; luego bootstrap del `uv` pineado como
/// sub-paso (uv reubicado a I4) y creación del venv.
pub(crate) fn run_i4(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware_http: &CancelAwareHttp,
    aware: &CancelAwareProc,
) -> Result<(), u8> {
    // La lista de V‑19 sale del `uv.lock` ya publicado por I1, filtrada por
    // el device que I3 dejó persistido (el mismo extra del sync de I5).
    let device = read_completed_report(path.as_path()).and_then(|report| report.device);
    // ADR-027/028: vendor+CC de la sonda (snapshot memoizado del proceso)
    // eligen la rueda del mismo sync que V-19 anuncia. En I4 la lista es
    // preview: el vendor es por precedencia de sonda (la elección de fila
    // en memoria manda en el sync real de I5; ver ADR-028 §6).
    let facts = SysHostProbe.snapshot();
    let cc = facts.compute_capability();
    let vendor = facts.primary_vendor();
    let view = home_view(path.as_path());
    if let Err(err) = v19_gate(
        ui,
        flags.non_interactive,
        "install",
        "I4",
        path.as_path(),
        device.as_deref(),
        vendor,
        cc,
        &view,
    ) {
        return Err(stage_failed(ui, path, Stage::I4, flags, err));
    }
    let skip_i4 = flags.resume && resume_skip(stderr, path, Stage::I4, " (venv cached)");
    if !skip_i4 {
        // El bootstrap del `uv` es idempotente: con el binario ya en su sitio
        // (resume tras borrar el venv) solo se recrea el venv.
        let uv = path
            .as_path()
            .join(".tepochcalli")
            .join("bin")
            .join(uv_binary_name());
        let uv_cached = uv.is_file();
        if uv_cached {
            emit_log("resume: I4 (uv cached, re-creating venv)");
            log_milestone("resume: I4 uv cached");
        } else {
            finish_step(
                run_phase_step(ui, path, Stage::I4, cancel, || {
                    run_phase4(aware_http, aware.inner, path.as_path()).map(|phase4| phase4.version)
                }),
                |version| {
                    emit_log(&format!("{version} ready"));
                    log_milestone(&format!("I4 {version} ready"));
                },
                |err| stage_failed(ui, path, Stage::I4, flags, err),
            )?;
        }
        finish_step(
            run_phase_step(ui, path, Stage::I4, cancel, || {
                run_venv_setup(aware, path.as_path()).map(|_| ())
            }),
            |_| mark_phase_done(path.as_path(), Stage::I4),
            |err| stage_failed(ui, path, Stage::I4, flags, err),
        )?;
    }
    Ok(())
}

/// I5: deps en el venv; al final: gate `test-embed` + `index-meta.json`
/// (con `revision`) + verificación estructural (gate/sidecar/verificación de I5).
/// Devuelve el reporte que I5 dejó (`Some`) para el anuncio final; con
/// `--resume` reenvía el de I3 tal cual sin re-ejecutar nada.
pub(crate) fn run_i5(
    ctx: &StageCtx<'_>,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
    http: &tepochcalli::adapters::UreqHttpClient,
    carried: Option<Phase6Report>,
) -> Result<Option<Phase6Report>, u8> {
    let skip_i5 = ctx.flags.resume && resume_skip(stderr, ctx.path, Stage::I5, "");
    if skip_i5 {
        return Ok(carried);
    }
    // ADR-026: el extra de torch del sync sale del device ya persistido en
    // I3 (reporte arrastrado) o, en resume, del TOML vivo vía el lector
    // compartido — nunca de una relectura ad hoc.
    let device = carried
        .as_ref()
        .and_then(|report| report.device.clone())
        .or_else(|| read_completed_report(ctx.path.as_path()).and_then(|report| report.device));
    // ADR-028: el vendor elegido en la fila (reporte en memoria) manda en
    // el sync real; sin él (resume), la precedencia de sonda NVIDIA>AMD.
    let facts = SysHostProbe.snapshot();
    let cc = facts.compute_capability();
    let vendor = carried
        .as_ref()
        .and_then(|report| report.vendor)
        .or_else(|| facts.primary_vendor());
    let extra = extra_for_sync(device.as_deref(), vendor, cc);
    finish_step(
        run_phase_step(ctx.ui, ctx.path, Stage::I5, cancel, || {
            run_deps_sync(aware, ctx.path.as_path(), device.as_deref(), vendor, cc).map(|_| ())
        }),
        |_| record_sync(ctx.path.as_path(), extra),
        |err| stage_failed(ctx.ui, ctx.path, Stage::I5, ctx.flags, err),
    )?;
    // El gate exige el venv de I4 (única reinterpretación legal del
    // orden): con `--skip-model` se omite con aviso en V-17.
    let base = match carried.or_else(|| read_completed_report(ctx.path.as_path())) {
        Some(base) => base,
        None => {
            return Err(stage_failed(
                ctx.ui,
                ctx.path,
                Stage::I5,
                ctx.flags,
                WizardError::Internal,
            ));
        }
    };
    let picked = gate_and_verify(ctx, stderr, cancel, aware, http, base)?;
    emit_log(
        "mcp: tepochcalli-rag registered · Configuration verified \
         (opencode.json, venv, runtime config)",
    );
    let _ = stderr;
    log_milestone("I5 deps + gate + index-meta · verified");
    Ok(Some(picked))
}

/// Gate `test-embed` + trust consent + `phase7` + verificación estructural de
/// I5. Devuelve el reporte ya gated para el anuncio final (mismo orden de
/// hitos: gate → trust → phase7 → verify → marcador).
fn gate_and_verify(
    ctx: &StageCtx<'_>,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
    http: &tepochcalli::adapters::UreqHttpClient,
    base: Phase6Report,
) -> Result<Phase6Report, u8> {
    let (path, flags, ui) = (ctx.path, ctx.flags, ctx.ui);
    // El gate exige el venv de I4 (única reinterpretación legal del
    // orden): con `--skip-model` se omite con aviso en V-17.
    let picked = if base.provider == "local" && base.model.is_some() {
        let gate_deps = Phase6Deps {
            ui,
            host: &SysHostProbe,
            proc: aware,
            http,
            cancel: cancel.clone(),
            non_interactive: flags.non_interactive,
        };
        let model = base.model.clone().unwrap_or_default();
        // V‑20: el gate es OPT-IN (default Saltar). Saltar no es fallo: sigue
        // el reporte `base` sin evidencia (dims `None` → phase7 `dims: null`,
        // verify corre igual). Esc ⇒ `UserAborted` tipado ⇒ rollback V‑18
        // del lifecycle, nunca skip.
        let view = home_view(path.as_path());
        match tepochcalli::application::v20_gate(ui, flags.non_interactive, "I5", &view, &model) {
            Ok(true) => {
                let outcome = run_install_gate(
                    &gate_deps,
                    path.as_path(),
                    &model,
                    base.revision.as_deref(),
                    base.device.as_deref().unwrap_or("cpu"),
                    None,
                );
                // ADR-027 §6: con device CUDA el fallo del gate pregunta si
                // reintentar en CPU (nunca silencioso). Aceptar persiste
                // `device = "cpu"` con el escritor de I3 (provider/modelo
                // intactos) y re-corre SOLO el gate — la rueda ya instalada
                // corre `device=cpu` sin re-sync. Declinar/Esc o un segundo
                // fallo conservan la semántica fatal (V-18, exit 45).
                let outcome = match outcome {
                    Err(err)
                        if !flags.non_interactive
                            && should_offer_cpu_retry(base.device.as_deref()) =>
                    {
                        let cause = take_gate_cause()
                            .map_or_else(|| err.to_string(), |cause| cause.context());
                        match offer_cpu_retry(ui, &cause) {
                            Ok(true) => match write_install_config(
                                path.as_path(),
                                &InstallPlan::Local {
                                    model: model.clone(),
                                    revision: base.revision.clone(),
                                    device: "cpu".to_string(),
                                    vendor: None,
                                },
                            ) {
                                Err(write_err) => Err(write_err),
                                Ok(()) => run_install_gate(
                                    &gate_deps,
                                    path.as_path(),
                                    &model,
                                    base.revision.as_deref(),
                                    "cpu",
                                    None,
                                ),
                            },
                            _ => Err(err),
                        }
                    }
                    other => other,
                };
                match outcome {
                    Ok(gated) => {
                        if let Err(err) = apply_trust_consent(path.as_path()) {
                            return Err(stage_failed(ui, path, Stage::I5, flags, err));
                        }
                        emit_log(&format!(
                            "embedder: {} {} · gate ok",
                            gated.provider,
                            gated.model.as_deref().unwrap_or("(none)")
                        ));
                        gated
                    }
                    Err(err) => {
                        return Err(stage_failed(ui, path, Stage::I5, flags, err));
                    }
                }
            }
            Ok(false) => {
                emit_log("embedder: gate omitted (V-20 skipped by user); model unverified");
                base
            }
            Err(err) => return Err(stage_failed(ui, path, Stage::I5, flags, err)),
        }
    } else {
        if base.provider == "none" {
            emit_log(
                "embedder: gate omitted (--skip-model or configure-later); RAG degraded until configured",
            );
            let _ = stderr;
        }
        base
    };
    finish_step(
        run_phase_step(ui, path, Stage::I5, cancel, || {
            run_phase7(path.as_path(), &picked)
        }),
        |_| {},
        |err| {
            compensate_phase7(path.as_path());
            stage_failed(ui, path, Stage::I5, flags, err)
        },
    )?;
    if let Err(err) = verify_installation(path.as_path()) {
        return Err(stage_failed(ui, path, Stage::I5, flags, err));
    }
    mark_phase_done(path.as_path(), Stage::I5);
    Ok(picked)
}
