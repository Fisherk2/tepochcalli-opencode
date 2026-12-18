//! I1–I5 with `--resume` skips (marker + artifacts, never a re-download):
//! the sequential stage runner shared by every `install` invocation.
//!
//! Thin Orchestrator (S3): Shared stitching (`Step`, `run_phase_step`,
//! `milestone`) and embedder preamble live here; each stage lives in its
//! module (`install_tree` = I1, `install_model` = I2/I3, `install_venv_deps`
//! = I4/I5).

use tepochcalli::adapters::{StdCommandRunner, SysHostProbe, UreqHttpClient};
use tepochcalli::application::embedder_menu::{
    has_preselected, preselect_embedder, preselect_model,
};
use tepochcalli::application::failure::log_milestone;
use tepochcalli::application::{read_completed_report, InstallPlan, Phase6Report};
use tepochcalli::domain::{CancelToken, Stage, VaultPath, WizardError};
use tepochcalli::ports::{
    advance_active_stage, set_active_progress, set_active_stage_label, ProgressSpec, Ui,
};

use super::cancel_aware::{CancelAwareHttp, CancelAwareProc};
use super::install::offline_map;
use super::install_model::{run_i2, run_i3};
use super::install_tree::run_i1;
use super::install_venv_deps::{run_i4, run_i5};
use super::report::report_failure;

/// Marker-and-artifact skip for one stage: prints the resume note and
/// returns `true` when the caller may skip. Callers guard with `resume`
/// (`resume && resume_skip(...)`) so the note only prints on a real resume.
pub(crate) fn resume_skip(
    _stderr: &mut dyn std::io::Write,
    path: &VaultPath,
    stage: Stage,
    note: &str,
) -> bool {
    let done = tepochcalli::application::is_phase_done(path.as_path(), stage);
    if done {
        tepochcalli::ports::emit_log(&format!(
            "resume: {} already done, skipping{note}",
            stage.name()
        ));
        log_milestone(&format!("resume: {} already done", stage.name()));
    }
    done
}

/// The `--payload*` triple (local tree, or URL override + sha).
pub(crate) struct PayloadArgs {
    pub dir: Option<String>,
    pub url: Option<String>,
    pub sha: Option<String>,
}

/// The flags that change how every stage runs.
#[derive(Clone)]
pub(crate) struct RunFlags {
    pub(crate) resume: bool,
    pub(crate) offline: bool,
    pub(crate) non_interactive: bool,
    /// `--skip-model`: omit I2 and the I3 embedder branch (degraded install).
    pub(crate) skip_model: bool,
    /// `--model`: the local embedder already decided (without menu or ID
    /// prompt).
    pub(crate) model: Option<String>,
    /// `--revision`: SHA-40 setting the pin (optional with
    /// `--model`).
    pub(crate) revision: Option<String>,
    /// `--device`: `cpu`/`cuda`/`cuda:N` (S7, only with `--model`); without
    /// it the device exits the TOML alive.
    pub(crate) device: Option<String>,
}

/// The one failure exit of I1–I5: same panel, stage and vault path; the
/// caller only decides the mapping (some stages are not offline-mapped).
pub(crate) fn phase_failed(ui: &dyn Ui, path: &VaultPath, stage: Stage, err: WizardError) -> u8 {
    // The log is now open: the panel adds its diagnostic block and the
    // stage line leaves the reason and the accumulated time before it.
    log_milestone(&format!("stage {} failed", stage.name()));
    report_failure(
        ui,
        Some(stage),
        &format!("install: stage {} failed", stage.name()),
        err,
        Some(path.as_path()),
    )
}

/// `phase_failed` with offline mapping already applied: one way for I2/I4/I5
/// `Step::Failed` (`offline` ⇒ `NetDownload` is `OfflineNoCache`).
pub(crate) fn stage_failed(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    flags: &RunFlags,
    err: WizardError,
) -> u8 {
    phase_failed(ui, path, stage, offline_map(flags.offline, err))
}

/// Shared cancellation: typed abort at the milestone reached, with panel,
/// so that `run_phases_and_rollback` undoes what was applied up to that
/// point.
pub(crate) fn cancelled(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
) -> Option<u8> {
    cancel
        .is_cancelled()
        .then(|| phase_failed(ui, path, stage, WizardError::UserAborted))
}

/// Result of a stage run under the screen and the shared token. The queue
/// (compensate, mark the milestone, map offline) is left with the caller.
pub(crate) enum Step<T> {
    /// The job ended well.
    Done(T),
    /// The job failed with the stage typo.
    Failed(WizardError),
    /// The token fired: the panel has already been issued and this is the
    /// exit code.
    Cancelled(u8),
}

/// Runs the one-stage job under `ui.run_cancellable` and polls the shared
/// token as soon as the screen returns control. The title preserves the
/// contract of the UIs (`I4 (Creating virtual environment…)`).
pub(crate) fn run_phase_step<T>(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
    mut work: impl FnMut() -> Result<T, WizardError>,
) -> Step<T> {
    let mut outcome = None;
    let title = format!(
        "Installing {} ({}) into {}",
        stage.name(),
        stage.ui_label(),
        path.as_path().display()
    );
    ui.run_cancellable(&title, cancel, &mut || outcome = Some(work()));
    // Cancellation beats job error (same order as before).
    if let Some(code) = cancelled(ui, path, stage, cancel) {
        return Step::Cancelled(code);
    }
    match outcome {
        Some(Ok(value)) => Step::Done(value),
        Some(Err(err)) => Step::Failed(err),
        // A UI that does not execute the job without firing the token cannot
        // invent a result: typed internal failure, like the previous sentinel.
        None => Step::Failed(WizardError::Internal),
    }
}

/// Closes a `Step`: `Done` goes through `on_done`, cancellation and failure
/// already have their exit (exit code issued by the caller panel). Remove the
/// repeated `Cancelled`/`Failed` in all five stages.
pub(crate) fn finish_step<T>(
    step: Step<T>,
    on_done: impl FnOnce(&T),
    on_failed: impl FnOnce(WizardError) -> u8,
) -> Result<T, u8> {
    match step {
        Step::Done(value) => {
            on_done(&value);
            Ok(value)
        }
        Step::Cancelled(code) => Err(code),
        Step::Failed(err) => Err(on_failed(err)),
    }
}

/// Context shared by all stages: destination, flags and UI. It groups the
/// three arguments that travel together and leaves room for the work of
/// each stage in the signatures.
#[derive(Clone, Copy)]
pub(crate) struct StageCtx<'a> {
    pub(crate) path: &'a VaultPath,
    pub(crate) flags: &'a RunFlags,
    pub(crate) ui: &'a dyn Ui,
}

/// Closes a bar milestone and polls the token at the same point: the pattern
/// shared by all five stages.
pub(crate) fn milestone(
    ui: &dyn Ui,
    path: &VaultPath,
    stage: Stage,
    cancel: &CancelToken,
) -> Result<(), u8> {
    set_active_stage_label(None);
    advance_active_stage();
    log_milestone(&format!("milestone {} done", stage.name()));
    cancelled(ui, path, stage, cancel).map_or(Ok(()), Err)
}

/// Visible naming of the current stage (`I1 Copying workspace files…`): set
/// BEFORE the stage work and `milestone()` clears it on close, so that the
/// bar names the stage throughout the wait.
fn begin_stage(stage: Stage) {
    set_active_stage_label(Some(&format!("{} {}", stage.name(), stage.ui_label())));
}

/// Checklist degraded (4c-6): an output of 5 leaves the RAG without an index
/// — the exact re-entry commands go to stdout (they are not lost in the
/// noise of install stderr).
fn announce_degraded(stdout: &mut dyn std::io::Write, provider: &str) {
    if provider != "none" {
        return;
    }
    let _ = writeln!(
        stdout,
        "\n== RAG degraded: no embedder (route 5) ==\n\
         The index was not built. Re-enter:\n  \
         1) uvx tepochcalli config embedder --confirm\n  \
         2) run `index_refresh()` from the harness\n"
    );
}

/// V-5 contraction: in pipe a single line (count + sample), in tty the detail.
fn announce_skipped(_stderr: &mut dyn std::io::Write, skipped: &[std::path::PathBuf]) {
    use std::io::IsTerminal;

    if skipped.is_empty() {
        return;
    }
    if std::io::stderr().is_terminal() {
        for already in skipped {
            tepochcalli::ports::emit_log(&format!(
                "warning: already present (unchanged): {}",
                already.display()
            ));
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
        tepochcalli::ports::emit_log(&format!(
            "warning: {} files were already present (unchanged): {}…",
            skipped.len(),
            head
        ));
    }
}

/// I1–I5 with `--resume` skips (marker + artifacts, never a re-download). A
/// single bar of five milestones wraps around all the stages;
/// `run_cancellable` remains the seam of each stage and receives the shared
/// token.
pub(crate) fn run_phases(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> u8 {
    // The token comes from the composition root: it is shared by the bar,
    // the SIGINT and the gates. Cancel from the screen stops the download.
    let spec = install_progress_spec(
        format!("Installing into {}", path.as_path().display()),
        path.as_path(),
    );
    let mut result = None;
    ui.run_stages(&spec, cancel, &mut |progress| {
        set_active_progress(Some(progress));
        // V-14/V-11/V-12 have already been painted OUTSIDE the bar
        // (CLI/home or `prepare_install`) and their response is in the
        // mailbox: it is not touched. Here only the headless path remains,
        // without screen or V-05. With `--resume` and the embedder stages
        // already resolved, the response queue is not consumed (the plan
        // lives in the config).
        let stages_cached = flags.resume
            && tepochcalli::application::is_phase_done(path.as_path(), Stage::I2)
            && tepochcalli::application::is_phase_done(path.as_path(), Stage::I3);
        if !stages_cached && !has_preselected() {
            let selected: Result<(), WizardError> = match flags.model.as_deref() {
                Some(model) => {
                    // `--model` sets local row and ID: no menu or V-11. S7:
                    // `--device` beats live TOML.
                    preselect_model(
                        path.as_path(),
                        model,
                        flags.revision.as_deref(),
                        flags.device.as_deref(),
                        &SysHostProbe,
                    );
                    Ok(())
                }
                None => preselect_embedder(ui, &SysHostProbe),
            };
            if let Err(err) = selected {
                result = Some(phase_failed(ui, path, Stage::I2, err));
                set_active_progress(None);
                return;
            }
        }
        result = Some(
            match run_phases_stages(
                path,
                payload,
                &flags,
                ui,
                &mut *stdout,
                &mut *stderr,
                cancel,
            ) {
                Ok(()) => 0,
                Err(code) => code,
            },
        );
        set_active_progress(None);
    });
    result.unwrap_or(WizardError::Internal.exit_code())
}

/// I1–I5 body with outer bar counter.
fn run_phases_stages(
    path: &VaultPath,
    payload: &PayloadArgs,
    flags: &RunFlags,
    ui: &dyn Ui,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
    cancel: &CancelToken,
) -> Result<(), u8> {
    // I1: join trees + merge `mcp.servers`; returns whether the http
    // override was allowed (⇒ `https_only = false` in the following).
    begin_stage(Stage::I1);
    let (mirror_http, skipped) = run_i1(path, payload, flags, ui, stderr, cancel)?;
    // milestone 1/5: I1 payload + merge
    milestone(ui, path, Stage::I1, cancel)?;
    // V-5 contraction: in pipe a single line (count + sample), in tty the detail.
    announce_skipped(&mut *stderr, &skipped);
    log_milestone(&format!(
        "I1 workspace files: {} file(s) unchanged",
        skipped.len()
    ));
    // L4-2: https_only except authorized http mirror on I1 (the client
    // guard always allows loopback to pass). Pure construction, after
    // I1.
    let http = UreqHttpClient::with_https_only(!mirror_http);
    // I4/I5 receive `&dyn HttpClient`: adapter shares token without changing
    // public signature of `run_phase4`.
    let aware_http = CancelAwareHttp {
        inner: &http,
        cancel,
    };
    // I2: Download model with HF CLI (S2) or skip (`--skip-model` /
    // "configure later" / External API: no local weights).
    let proc = StdCommandRunner;
    // I4/I5 go through `run_with_timeout`: the adapter makes it
    // `run_cancellable` so that the gate and `sync` die on cancel.
    let aware = CancelAwareProc {
        inner: &proc,
        cancel,
        vault: path.as_path(),
    };
    begin_stage(Stage::I2);
    let plan: Option<InstallPlan> = run_i2(path, flags, ui, stderr, cancel, &aware)?;
    // milestone 2/5: I2 model
    milestone(ui, path, Stage::I2, cancel)?;
    // I3: writes ONLY `tepochcalli.toml` (model + `device`).
    begin_stage(Stage::I3);
    let carried: Option<Phase6Report> = run_i3(path, flags, ui, stderr, plan)?;
    // milestone 3/5: I3 config
    milestone(ui, path, Stage::I3, cancel)?;
    // I4: V-19 door first; then bootstrap the pinned `uv` as a
    // sub-step (uv relocated to I4) and create the venv.
    begin_stage(Stage::I4);
    run_i4(path, flags, ui, stderr, cancel, &aware_http, &aware)?;
    // milestone 4/5: I4 venv
    milestone(ui, path, Stage::I4, cancel)?;
    // I5: deps in venv; at the end: gate `test-embed` + `index-meta.json` (with
    // `revision`) + structural check (gate/sidecar/I5 check).
    let ctx = StageCtx { path, flags, ui };
    begin_stage(Stage::I5);
    let carried = run_i5(&ctx, stderr, cancel, &aware, &http, carried)?;
    // milestone 5/5: I5 deps + gate +
    // verification
    milestone(ui, path, Stage::I5, cancel)?;
    // The vault path and the downgrade warning always come out on the
    // success path (also with everything skipped by `--resume`).
    let provider: String = carried
        .as_ref()
        .map(|report| report.provider.clone())
        .or_else(|| read_completed_report(path.as_path()).map(|report| report.provider))
        .unwrap_or_else(|| "none".to_string());
    let _ = writeln!(stdout, "{}", path.as_path().display());
    announce_degraded(&mut *stdout, &provider);
    Ok(())
}

/// Install bar spec: the five milestones (I1–I5) with no declared ETA —
/// install does not know an estimate.
fn install_progress_spec(title: String, vault: &std::path::Path) -> ProgressSpec {
    let view = tepochcalli::application::home_view(vault);
    let header = tepochcalli::ports::operation_screen(
        &view.wizard,
        view.installed.as_deref(),
        &view.embedder_detail,
        &tepochcalli::adapters::ui_wizard::absolute_vault(vault),
        "🔵 Install 🔵",
        "The following files/directories will be installed in your vault:",
        &tepochcalli::UPDATE_SCOPES,
        &tepochcalli::ports::esc_rollback_warning(
            view.installed.as_deref().unwrap_or(&view.wizard),
        ),
    )
    .render();
    ProgressSpec {
        title,
        steps: Stage::install_all().len(),
        eta: None,
        stage: Some("I"),
        header: Some(header),
        banner: "Installing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_declara_cinco_hitos_sin_eta_inventada() {
        let spec = install_progress_spec("Instalando".to_string(), std::path::Path::new("/vault"));
        assert_eq!(spec.steps, Stage::install_all().len());
        assert_eq!(spec.steps, 5, "I1–I5 are the bar's five milestones");
        assert!(spec.eta.is_none(), "with no declared estimate, ETA —");
    }

    use std::collections::VecDeque;

    use tepochcalli::adapters::HeadlessUi;
    use tepochcalli::ports::MenuView;

    /// Test Ui: cancels in I4 and does not run its work (there is no real `uv`).
    struct CancelOnI4Ui(HeadlessUi);

    impl Ui for CancelOnI4Ui {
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
            if title.contains("I4 (Creating virtual environment…)") {
                cancel.cancel();
                return;
            }
            work();
        }
    }

    #[test]
    fn i4_cancelado_con_el_token_compartido_devuelve_user_aborted() {
        let vault_dir = tempfile::tempdir().expect("vault tempdir");
        let raw = vault_dir.path().to_str().expect("ruta utf-8");
        let vault = VaultPath::new(raw).expect("vault path");
        let root = vault.as_path();
        // Resume with I1/I2/I3 artifact-resolved; I4 stays pending.
        std::fs::create_dir_all(root.join(".tepochcalli")).expect("runtime dir fixture");
        std::fs::write(root.join(".tepochcalli/.install-intent"), "done\n").expect("I1 fixture");
        std::fs::create_dir_all(root.join(".tepochcalli/models/m@sha")).expect("I2 fixture");
        std::fs::write(root.join(".tepochcalli/models/m@sha/weights.bin"), b"x")
            .expect("I2 weights");
        std::fs::write(
            root.join(".tepochcalli/tepochcalli.toml"),
            "[embedding]\nprovider = \"none\"\n",
        )
        .expect("I3 fixture");

        let cancel = CancelToken::new();
        let ui = CancelOnI4Ui(HeadlessUi::new(VecDeque::new(), VecDeque::new()));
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
                skip_model: false,
                model: None,
                revision: None,
                device: None,
            },
            &ui,
            &mut Vec::new(),
            &mut Vec::new(),
            &cancel,
        );
        assert_eq!(code, WizardError::UserAborted.exit_code());
        assert!(cancel.is_cancelled(), "the fired token is the shared one");
    }
}
