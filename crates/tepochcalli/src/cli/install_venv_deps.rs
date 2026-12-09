//! I4/I5 (split de `install_phases.rs`, S3): puerta V-19 + venv (I4) y deps
//! en el venv + gate `test-embed` + `index-meta.json` + verificación (I5).
//! Orquestadas por `run_phases_stages`.

use tepochcalli::adapters::SysHostProbe;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{
    apply_trust_consent, compensate_phase7, confirm_dependencies, mark_phase_done,
    read_completed_report, run_deps_sync, run_install_gate, run_phase4, run_phase7, run_venv_setup,
    uv_binary_name, verify_installation, Phase6Deps, Phase6Report,
};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::Ui;

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::install_phases::{resume_skip, run_phase_step, stage_failed, RunFlags, Step};

/// V-19 del Install: mismo panel y pregunta que U4 (fuente única
/// [`confirm_dependencies`]); aquí el «No» se nombra en stderr. Con
/// `--non-interactive` se acepta implícito con WARN (P3); con «No» o Esc ⇒ 41
/// y V-18 honesto (el rollback de siempre, sin promesa de restore).
fn confirm_i4_dependencies(
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    non_interactive: bool,
) -> Result<(), WizardError> {
    if non_interactive {
        let _ = writeln!(
            stderr,
            "warning: install: dependency gate (V-19) accepted implicitly (--non-interactive)"
        );
        log_milestone("I4 V-19 accepted implicitly (--non-interactive)");
        return Ok(());
    }
    // shortcut: el listado exacto por paquete saldría del `uv.lock` del
    // payload; sin parser TOML en el wizard, el cuerpo declara el mecanismo
    // (sync congelado dentro del venv, nada en el host).
    if confirm_dependencies(ui)? {
        log_milestone("I4 V-19 accepted");
        Ok(())
    } else {
        let _ = writeln!(stderr, "install: the dependency gate (V-19) was rejected");
        Err(WizardError::UserAborted)
    }
}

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
    if let Err(err) = confirm_i4_dependencies(ui, &mut *stderr, flags.non_interactive) {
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
            let _ = writeln!(stderr, "resume: I4 (uv cached, re-creating venv)");
            log_milestone("resume: I4 uv cached");
        } else {
            match run_phase_step(ui, path, Stage::I4, cancel, || {
                run_phase4(aware_http, aware.inner, path.as_path()).map(|phase4| phase4.version)
            }) {
                Step::Done(version) => {
                    let _ = writeln!(stderr, "{version} ready");
                    log_milestone(&format!("I4 {version} ready"));
                }
                Step::Cancelled(code) => return Err(code),
                Step::Failed(err) => return Err(stage_failed(ui, path, Stage::I4, flags, err)),
            }
        }
        match run_phase_step(ui, path, Stage::I4, cancel, || {
            run_venv_setup(aware, path.as_path()).map(|_| ())
        }) {
            Step::Done(()) => mark_phase_done(path.as_path(), Stage::I4),
            Step::Cancelled(code) => return Err(code),
            Step::Failed(err) => return Err(stage_failed(ui, path, Stage::I4, flags, err)),
        }
    }
    Ok(())
}

/// I5: deps en el venv; al final: gate `test-embed` + `index-meta.json`
/// (con `revision`) + verificación estructural (gate/sidecar/verificación de I5).
/// Devuelve el reporte que I5 dejó (`Some`) para el anuncio final; con
/// `--resume` reenvía el de I3 tal cual sin re-ejecutar nada.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_i5(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
    http: &tepochcalli::adapters::UreqHttpClient,
    carried: Option<Phase6Report>,
) -> Result<Option<Phase6Report>, u8> {
    let skip_i5 = flags.resume && resume_skip(stderr, path, Stage::I5, "");
    if skip_i5 {
        return Ok(carried);
    }
    match run_phase_step(ui, path, Stage::I5, cancel, || {
        run_deps_sync(aware, path.as_path()).map(|_| ())
    }) {
        Step::Done(()) => {}
        Step::Cancelled(code) => return Err(code),
        Step::Failed(err) => return Err(stage_failed(ui, path, Stage::I5, flags, err)),
    }
    // El gate exige el venv de I4 (única reinterpretación legal del
    // orden): con `--skip-model` se omite con aviso en V-17.
    let base = match carried.or_else(|| read_completed_report(path.as_path())) {
        Some(base) => base,
        None => {
            return Err(stage_failed(
                ui,
                path,
                Stage::I5,
                flags,
                WizardError::Internal,
            ));
        }
    };
    let picked = gate_and_verify(path, flags, ui, stderr, cancel, aware, http, base)?;
    let _ = writeln!(
        stderr,
        "mcp: tepochcalli-rag registered · Configuration verified \
         (opencode.json, venv, runtime config)"
    );
    log_milestone("I5 deps + gate + index-meta · verified");
    Ok(Some(picked))
}

/// Gate `test-embed` + trust consent + `phase7` + verificación estructural de
/// I5. Devuelve el reporte ya gated para el anuncio final (mismo orden de
/// hitos: gate → trust → phase7 → verify → marcador).
#[allow(clippy::too_many_arguments)]
fn gate_and_verify(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
    http: &tepochcalli::adapters::UreqHttpClient,
    base: Phase6Report,
) -> Result<Phase6Report, u8> {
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
        match run_install_gate(
            &gate_deps,
            path.as_path(),
            &model,
            base.revision.as_deref(),
            base.device.as_deref().unwrap_or("cpu"),
            None,
        ) {
            Ok(gated) => {
                if let Err(err) = apply_trust_consent(path.as_path()) {
                    return Err(stage_failed(ui, path, Stage::I5, flags, err));
                }
                let _ = writeln!(
                    stderr,
                    "embedder: {} {} · gate ok",
                    gated.provider,
                    gated.model.as_deref().unwrap_or("(none)")
                );
                gated
            }
            Err(err) => {
                return Err(stage_failed(ui, path, Stage::I5, flags, err));
            }
        }
    } else {
        if base.provider == "none" {
            let _ = writeln!(
                stderr,
                "embedder: gate omitted (--skip-model or configure-later); RAG degraded until configured"
            );
        }
        base
    };
    match run_phase_step(ui, path, Stage::I5, cancel, || {
        run_phase7(path.as_path(), &picked)
    }) {
        Step::Done(_) => {}
        Step::Cancelled(code) => return Err(code),
        Step::Failed(err) => {
            compensate_phase7(path.as_path());
            return Err(stage_failed(ui, path, Stage::I5, flags, err));
        }
    }
    if let Err(err) = verify_installation(path.as_path()) {
        return Err(stage_failed(ui, path, Stage::I5, flags, err));
    }
    mark_phase_done(path.as_path(), Stage::I5);
    Ok(picked)
}
