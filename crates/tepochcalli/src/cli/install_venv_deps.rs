//! I4/I5 (split of `install_phases.rs`, S3): gate V-19 + venv (I4) and deps
//! in the venv + gate `test-embed` + `index-meta.json` + verification (I5).
//! Orchestrated by `run_phases_stages`.

use tepochcalli::adapters::SysHostProbe;
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::installed_extra::{
    extra_for_sync, record_sync, run_device_probe, DEVICE_REMEDY,
};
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

/// I4: V-19 door first; then bootstrap the pinned `uv` as a
/// sub-step (uv relocated to I4) and create the venv.
pub(crate) fn run_i4(
    path: &VaultPath,
    flags: &RunFlags,
    ui: &dyn Ui,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware_http: &CancelAwareHttp,
    aware: &CancelAwareProc,
) -> Result<(), u8> {
    // The V‑19 list comes from the `uv.lock` already published by I1,
    // filtered by the device that I3 left persisted (the same extra from
    // I5's sync).
    let device = read_completed_report(path.as_path()).and_then(|report| report.device);
    // ADR-027/028: probe vendor+CC (memoized process snapshot) choose the
    // same sync wheel as V-19 advertises. In I4 the list is preview: the
    // vendor is by probe precedence (the choice of row in memory governs
    // the current sync of I5; see ADR-028 §6).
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
        None,
        &view,
        None,
        None,
        false,
    ) {
        return Err(stage_failed(ui, path, Stage::I4, flags, err));
    }
    let skip_i4 = flags.resume && resume_skip(stderr, path, Stage::I4, " (venv cached)");
    if !skip_i4 {
        // The `uv` bootstrap is idempotent: with the binary already in place
        // (it resumes after deleting the venv) only the venv is recreated.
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

/// I5: deps in venv; at the end: gate `test-embed` + `index-meta.json` (with
/// `revision`) + structural check (gate/sidecar/I5 check). Returns the report
/// that I5 left (`Some`) for the final announcement; with `--resume` resume I3 as
/// is without re-executing anything.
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
    // ADR-026: the sync torch extra comes out of the device already
    // persisted in I3 (report dragged) or, in short, from the live TOML
    // via the shared reader — never from an ad hoc reread.
    let device = carried
        .as_ref()
        .and_then(|report| report.device.clone())
        .or_else(|| read_completed_report(ctx.path.as_path()).and_then(|report| report.device));
    // ADR-028: the vendor chosen in the queue (in-memory report) commands
    // the current sync; without it (resume), the NVIDIA>AMD probe
    // precedence.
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
    // The gate requires the venv of I4 (only legal reinterpretation
    // of the order): with `--skip-model` it is omitted with notice
    // in V-17.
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

/// Gate `test-embed` + trust consent + `phase7` + I5 structural verification.
/// Returns the report already gated for the final announcement (same order of
/// milestones: gate → trust → phase7 → verify → marker).
fn gate_and_verify(
    ctx: &StageCtx<'_>,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
    aware: &CancelAwareProc,
    http: &tepochcalli::adapters::UreqHttpClient,
    base: Phase6Report,
) -> Result<Phase6Report, u8> {
    let (path, flags, ui) = (ctx.path, ctx.flags, ctx.ui);
    // The gate requires the venv of I4 (only legal reinterpretation
    // of the order): with `--skip-model` it is omitted with notice
    // in V-17.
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
        // V‑20: the gate is OPT-IN (default Skip). Skipping is not a failure:
        // it follows the `base` report without evidence (dims `None` → phase7
        // `dims: null`, verify runs the same). Esc ⇒ `UserAborted` typed ⇒
        // rollback V‑18 of the lifecycle, never skip.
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
                // ADR-027 §6: with CUDA device the gate failure asks
                // whether to retry on the CPU (never silent). OK persist
                // `device = "cpu"` with the I3 writer (provider/model
                // intact) and re-run ONLY the gate — the already installed
                // wheel runs `device=cpu` without re-sync. Decline/Esc or a
                // second failure retains fatal semantics (V-18, exit 45).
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
                // TD-92: skipping the model gate must not skip the device
                // proof. A cheap torch probe (no model load) runs on any
                // persisted `cuda*` device; failure is typed before success
                // — interactively it offers the same CPU retry as a gate
                // failure, otherwise it fails the stage with the remedy.
                if base.provider == "local" && should_offer_cpu_retry(base.device.as_deref()) {
                    let device = base.device.clone().unwrap_or_default();
                    match run_device_probe(aware, path.as_path(), &device) {
                        Ok(()) => base,
                        Err(err) => {
                            tepochcalli::domain::error::stash_phase_detail(
                                "I5 device check failed".to_string(),
                                &format!(
                                    "device `{device}` is not usable with the installed torch \
                                     build (no CUDA, index out of range, or unsupported arch); \
                                     {DEVICE_REMEDY}"
                                ),
                            );
                            if flags.non_interactive {
                                return Err(stage_failed(ui, path, Stage::I5, flags, err));
                            }
                            let cause = format!(
                                "device `{device}` is not usable with the installed torch build"
                            );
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
                                    Err(write_err) => {
                                        return Err(stage_failed(
                                            ui,
                                            path,
                                            Stage::I5,
                                            flags,
                                            write_err,
                                        ));
                                    }
                                    Ok(()) => {
                                        let _ = tepochcalli::domain::error::take_phase_detail();
                                        let mut retried = base;
                                        retried.device = Some("cpu".to_string());
                                        retried
                                    }
                                },
                                _ => return Err(stage_failed(ui, path, Stage::I5, flags, err)),
                            }
                        }
                    }
                } else {
                    base
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::Path;

    use tepochcalli::adapters::{HeadlessUi, UreqHttpClient};
    use tepochcalli::application::installed_extra::{read_marker, record_sync};
    use tepochcalli::ports::{CommandOutput, CommandRunner, GpuVendor};

    struct FakeRunner {
        script: RefCell<VecDeque<Result<CommandOutput, WizardError>>>,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl FakeRunner {
        fn ok() -> Self {
            // sync + import-check + TD-92 device probe (skipped gate, cuda).
            Self::with_statuses([0, 0, 0])
        }

        fn with_statuses(statuses: [i32; 3]) -> Self {
            Self {
                script: RefCell::new(
                    statuses
                        .into_iter()
                        .map(|status| {
                            Ok(CommandOutput {
                                status,
                                stdout: String::new(),
                                stderr: String::new(),
                            })
                        })
                        .collect(),
                ),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn failing() -> Self {
            Self {
                script: RefCell::new(VecDeque::from([Ok(CommandOutput {
                    status: 1,
                    stdout: String::new(),
                    stderr: String::new(),
                })])),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for FakeRunner {
        fn run(
            &self,
            _program: &str,
            args: &[&str],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|arg| (*arg).to_string()).collect());
            self.script
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err(WizardError::Internal))
        }
    }

    fn vault_with_i5_artifacts() -> (tempfile::TempDir, VaultPath) {
        let dir = tempfile::tempdir().expect("vault fixture");
        let root = dir.path();
        let runtime = root.join(".tepochcalli");
        std::fs::create_dir_all(runtime.join("bin")).expect("bin");
        std::fs::write(runtime.join("bin/uv"), b"uv").expect("uv fixture");
        let python = runtime.join("venv/bin/python");
        std::fs::create_dir_all(python.parent().expect("venv bin")).expect("venv bin");
        std::fs::write(&python, b"python").expect("python fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755))
                .expect("chmod python");
        }
        std::fs::create_dir_all(runtime.join("venv/lib/python3.12/site-packages/tepochcalli_mcp"))
            .expect("mcp pkg");
        std::fs::write(
            runtime.join("tepochcalli.toml"),
            "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\n",
        )
        .expect("toml");
        tepochcalli::application::merge_mcp_config(root, None).expect("opencode merge");
        let raw = root.to_str().expect("utf8").to_string();
        (dir, VaultPath::new(&raw).expect("vault path"))
    }

    fn local_report() -> Phase6Report {
        Phase6Report {
            provider: "local".to_string(),
            model: Some("BAAI/bge-m3".to_string()),
            revision: Some("a".repeat(40)),
            device: Some("cuda".to_string()),
            vendor: Some(GpuVendor::Amd),
            dims: None,
            rss_peak_bytes: None,
            api_base: None,
            last_probe: None,
        }
    }

    fn run_i5_fixture(
        runner: &FakeRunner,
    ) -> (
        tempfile::TempDir,
        VaultPath,
        Result<Option<Phase6Report>, u8>,
    ) {
        let (dir, vault) = vault_with_i5_artifacts();
        let ui = HeadlessUi::new(VecDeque::new(), VecDeque::new());
        let cancel = CancelToken::default();
        let aware = CancelAwareProc {
            inner: runner,
            cancel: &cancel,
            vault: vault.as_path(),
        };
        let flags = RunFlags {
            resume: false,
            offline: false,
            non_interactive: true,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        };
        let ctx = StageCtx {
            path: &vault,
            flags: &flags,
            ui: &ui,
        };
        let http = UreqHttpClient::new();
        let out = run_i5(
            &ctx,
            &mut Vec::new(),
            &cancel,
            &aware,
            &http,
            Some(local_report()),
        );
        (dir, vault, out)
    }

    /// G9: successful I5 records the installed extra's marker (`rocm714` by
    /// in-memory AMD vendor) after the sync.
    #[test]
    fn i5_success_records_the_installed_extra_marker() {
        let runner = FakeRunner::ok();
        let (dir, vault, out) = run_i5_fixture(&runner);
        assert!(out.is_ok(), "I5 must finish: {out:?}");
        assert_eq!(read_marker(vault.as_path()), Some("rocm714"));
        let calls = runner.calls.borrow();
        assert!(
            calls[0]
                .windows(2)
                .any(|pair| pair == ["--extra", "rocm714"]),
            "the sync uses the report's extra: {calls:?}"
        );
        assert_eq!(
            calls.len(),
            3,
            "sync + import-check + device probe: {calls:?}"
        );
        assert_eq!(calls[2][0], "-P", "probe argv: {:?}", calls[2]);
        assert_eq!(calls[2][1], "-c", "probe argv: {:?}", calls[2]);
        assert_eq!(calls[2][3], "cuda", "device as argv: {:?}", calls[2]);
        drop(dir);
    }

    /// TD-92: `--non-interactive` (gate omitted) with a `cuda` device whose
    /// probe fails (CPU torch / no CUDA / bad index / unsupported arch) ⇒
    /// typed stage failure, never a green I5.
    #[test]
    fn i5_skipped_gate_with_unusable_cuda_device_fails() {
        let _ = tepochcalli::domain::error::take_phase_detail();
        let runner = FakeRunner::with_statuses([0, 0, 1]);
        let (dir, _vault, out) = run_i5_fixture(&runner);
        assert_eq!(
            out.expect_err("probe failure must fail I5"),
            WizardError::PhaseFailed.exit_code()
        );
        drop(dir);
    }

    /// G9: a failed sync writes no new marker nor overwrites the previous one.
    #[test]
    fn i5_sync_failure_leaves_the_marker_untouched() {
        let runner = FakeRunner::failing();
        let (dir, vault, out) = run_i5_fixture(&runner);
        assert_eq!(
            out.expect_err("sync status 1 must fail"),
            WizardError::PhaseFailed.exit_code()
        );
        assert_eq!(read_marker(vault.as_path()), None, "no new marker");
        drop(dir);

        let runner = FakeRunner::failing();
        let (dir, vault) = vault_with_i5_artifacts();
        record_sync(vault.as_path(), "cpu");
        let ui = HeadlessUi::new(VecDeque::new(), VecDeque::new());
        let cancel = CancelToken::default();
        let aware = CancelAwareProc {
            inner: &runner,
            cancel: &cancel,
            vault: vault.as_path(),
        };
        let flags = RunFlags {
            resume: false,
            offline: false,
            non_interactive: true,
            skip_model: false,
            model: None,
            revision: None,
            device: None,
        };
        let ctx = StageCtx {
            path: &vault,
            flags: &flags,
            ui: &ui,
        };
        let http = UreqHttpClient::new();
        let out = run_i5(
            &ctx,
            &mut Vec::new(),
            &cancel,
            &aware,
            &http,
            Some(local_report()),
        );
        assert!(out.is_err());
        assert_eq!(
            read_marker(vault.as_path()),
            Some("cpu"),
            "the previous marker survives the failure"
        );
        drop(dir);
    }
}
