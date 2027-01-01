//! C4 · cancellation scopes (R-offline-2): prompt ⇒ immediate 41 with no
//! compensation; a writing/downloading phase ⇒ shared token + `kill_group` +
//! compensation; V-18 warns and allows a forced exit with a second SIGINT.
//!
//! `int_` with no child process: composition is pinned over the source code and the
//! compensation decision is exercised over the real token. Real signals
//! (`kill -INT`) and the `ps` check live in the documented PTY demo.

// `common` is a shared module: this target does not touch most fakes.
mod common;

use common::{backup_dirs, CancellingUi, FakeHttp, FakePayload, FakeProc, LogSink, TapUi, UiEvent};
use tepochcalli::application::maintenance::run_uninstall_with_cancel;
use tepochcalli::application::{ensure_vault_dir, rollback_install, InstallSnapshot};
use tepochcalli::domain::{CancelToken, Stage, WizardError};
use tepochcalli::{is_phase_done, mark_phase_done};
use tepochcalli::{run_update, UpdateDeps};

/// Source of the composition root: exit seams are not callable from
/// an integration target (same pattern as `int_cancel_compartido.rs`).
#[cfg(unix)]
const INSTALL_SRC: &str = include_str!("../src/cli/install.rs");
#[cfg(unix)]
const LIFECYCLE_SRC: &str = include_str!("../src/cli/install_lifecycle.rs");
#[cfg(unix)]
const HOME_SRC: &str = include_str!("../src/cli/home.rs");
#[cfg(unix)]
const PHASES_SRC: &str = include_str!("../src/cli/install_phases.rs");

#[cfg(unix)]
fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text
        .find(start)
        .unwrap_or_else(|| panic!("no start {start:?}"));
    let tail = &text[from..];
    let to = tail[start.len()..]
        .find(end)
        .unwrap_or_else(|| panic!("no end {end:?}"));
    &tail[..start.len() + to + end.len()]
}

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the cancellation")
}

/// Payload that materializes part of the staging and cancels afterwards: the case
/// "cancelled half-way". Nothing is published because publishing goes after
/// validation (ADR-022).
struct CancelDuringStage {
    src: std::path::PathBuf,
}

impl tepochcalli::ports::PayloadSource for CancelDuringStage {
    fn materialize_report(
        &self,
        dest: &std::path::Path,
    ) -> Result<tepochcalli::ports::MergeReport, WizardError> {
        tepochcalli::ports::PayloadSource::materialize_report(&FakePayload::new(&self.src), dest)
    }

    fn stage_scopes(
        &self,
        dest: &std::path::Path,
        _scopes: &[&str],
        _excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        std::fs::create_dir_all(dest.join(".opencode")).map_err(|_| WizardError::DiskFull)?;
        std::fs::write(dest.join(".opencode/staged.md"), b"staged\n")
            .map_err(|_| WizardError::DiskFull)?;
        cancel.expect("run_update pasa token").cancel();
        Err(WizardError::UserAborted)
    }
}

/// Inert deps: cancellation fires before U4/U5, so the
/// runners are never used (an exhausted script would be a test bug).
fn inert_deps<'a>(proc: &'a FakeProc, http: &'a FakeHttp) -> UpdateDeps<'a> {
    UpdateDeps {
        proc,
        http,
        host: common::no_gpu_host(),
        non_interactive: true,
    }
}

#[test]
fn update_cancelado_antes_de_escribir_deja_el_vault_intacto() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());

    let err = run_update(
        &FakePayload::new(payload.path()),
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("a cancelled update must abort in a typed way");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "a cancelled update overwrites nothing"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "no write ⇒ no backup"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "cancelling discards the staging"
    );
}

#[test]
fn update_cancelado_tras_una_escritura_no_publica_nada() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    std::fs::write(vault.path().join("AGENTS.md"), "mío\n").expect("fixture vault");

    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let err = run_update(
        &CancelDuringStage {
            src: payload.path().to_path_buf(),
        },
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("an update cancelled half-way must abort in a typed way");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    assert_eq!(
        std::fs::read_to_string(vault.path().join("AGENTS.md")).expect("leer AGENTS.md"),
        "mío\n",
        "what was staged is never published: the destination stays as it was"
    );
    assert!(
        !vault.path().join("AGENTS.md.bak").exists(),
        "the staging creates no backups"
    );
    assert!(
        !vault.path().join(tepochcalli::STAGING_DIR).exists(),
        "the staging is deleted upon aborting"
    );
}

/// P1: `.gitignore` is ensured BEFORE copying the `api_key`; an Update
/// cancelled between U1 and U3 leaves the backup already ignored.
#[test]
fn update_cancelado_entre_u1_y_u3_ignora_el_backup_con_api_key() {
    let payload = tmp();
    let vault = tmp();
    std::fs::write(payload.path().join("AGENTS.md"), "nuevo\n").expect("fixture payload");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(&runtime).expect("runtime fixture");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"litellm\"\napi_key = \"sk-no-viaja\"\n",
    )
    .expect("config with a key");
    std::fs::write(vault.path().join(".gitignore"), "propio/\n").expect("own gitignore");

    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(Default::default());
    let err = run_update(
        &CancelDuringStage {
            src: payload.path().to_path_buf(),
        },
        &CancellingUi::default(),
        vault.path(),
        &inert_deps(&proc, &http),
    )
    .expect_err("an update cancelled half-way must abort in a typed way");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    let backups = backup_dirs(vault.path());
    assert_eq!(
        backups.len(),
        1,
        "U1 copied the TOML into the backup: {backups:?}"
    );
    assert!(
        backups[0].join("tepochcalli.toml").is_file(),
        "the backup exists even if the Update is cancelled"
    );
    let ignore = std::fs::read_to_string(vault.path().join(".gitignore")).expect("gitignore");
    for line in [".tepochcalli-staging*/", ".tepochcalli-backup-*/"] {
        assert!(
            ignore.lines().any(|owned| owned.trim() == line),
            "`{line}` is ensured before the backup, got:\n{ignore}"
        );
    }
    assert!(ignore.contains("propio/"), "the user's own stays preserved");
}

/// R: cancelling before moving preserves the scopes (R2–R4 intact) and leaves no
/// staging. No backup to name: remove backs up nothing.
#[test]
fn uninstall_cancelado_antes_de_mover_conserva_los_scopes_r() {
    assert_eq!(Stage::R2.ui_label(), "Removing harness files…");
    assert_eq!(Stage::R3.ui_label(), "Removing embedding models…");
    assert_eq!(Stage::R4.ui_label(), "Removing runtime files…");
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    std::fs::write(vault.path().join(".opencode/x.md"), "x\n").expect(".opencode file");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    std::fs::write(vault.path().join("nota.md"), "# mía\n").expect("user note");

    let err =
        run_uninstall_with_cancel(&CancellingUi::default(), vault.path(), &CancelToken::new())
            .expect_err("a cancelled remove must abort in a typed way");

    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for scope in [".opencode", ".tepochcalli", "opencode.json"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} must still be present"
        );
    }
    assert!(
        vault
            .path()
            .join(".tepochcalli/models/slug@abc123")
            .exists(),
        "R3 was not touched: MODEL_DIR intact"
    );
    assert_eq!(
        std::fs::read_to_string(vault.path().join("nota.md")).expect("read note"),
        "# mía\n"
    );
    let leftovers = std::fs::read_dir(vault.path())
        .expect("leer vault")
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name == tepochcalli::STAGING_DIR
                || name
                    .strip_prefix(tepochcalli::STAGING_DIR)
                    .is_some_and(|rest| rest.starts_with('-'))
        })
        .count();
    assert_eq!(leftovers, 0, "cancelling before moving leaves no staging");
}

/// R: cancelling with a pending staging leaves it intact (not deleted half-way):
/// the next run finishes it with "Finish removal" (R3–R4).
#[test]
fn remove_cancelado_con_staging_pendiente_lo_deja_intacto() {
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    // Partial state of a SIGINT in R3: R2 moved, `models/` in staging.
    let staging = vault.path().join(tepochcalli::STAGING_DIR);
    std::fs::create_dir(&staging).expect("staging pendiente");
    for scope in [".opencode", "opencode.json"] {
        std::fs::rename(vault.path().join(scope), staging.join(scope)).expect("mueve R2");
    }
    std::fs::rename(runtime.join("models"), staging.join("models")).expect("mueve R3");

    let cancel = CancelToken::new();
    cancel.cancel();
    let err = run_uninstall_with_cancel(&CancellingUi::default(), vault.path(), &cancel)
        .expect_err("a cancelled remove must abort in a typed way");
    assert!(matches!(err, WizardError::UserAborted), "got: {err:?}");
    for staged in [".opencode", "opencode.json", "models"] {
        assert!(
            staging.join(staged).exists(),
            "the pending staging is not touched: {staged}"
        );
    }
    assert!(
        runtime.exists(),
        "the rest of the runtime stays in the vault for resumption"
    );
}

/// Remove's V-18: no text promises a restore (there is no backup) and remove
/// lists what was deleted preserving the user's. The clean run
/// announces no resumption: it only appears after an interruption.
#[test]
fn remove_texts_never_promise_a_restore() {
    let vault = tmp();
    std::fs::create_dir_all(vault.path().join(".opencode")).expect("scope .opencode");
    let runtime = vault.path().join(".tepochcalli");
    std::fs::create_dir_all(runtime.join("models/slug@abc123")).expect("MODEL_DIR");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::write(vault.path().join("opencode.json"), "{}\n").expect("opencode.json");
    std::fs::create_dir_all(vault.path().join("00-resources")).expect("recursos");
    std::fs::write(vault.path().join("00-resources/nota.md"), "# mía\n").expect("user note");
    std::fs::write(vault.path().join("AGENTS.md"), "# AGENTS\n").expect("AGENTS");

    let ui = TapUi::new(vec![], vec![]);
    let sink = LogSink::install();
    let report = tepochcalli::run_uninstall(&ui, vault.path()).expect("remove succeeds");
    LogSink::uninstall();
    assert!(report.removed);

    // Correction 2026-12-10: with no previous/closing panels, the visible text
    // of the run is the log (R1 scan) plus whatever panels remain.
    let panels: String = ui
        .events()
        .iter()
        .filter_map(|event| match event {
            UiEvent::Panel { title, body } => Some(format!("{title}\n{body}")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!("{panels}\n{}", sink.text());
    assert!(
        !text.to_lowercase().contains("restor"),
        "V-18 promises no restore in any form, got:\n{text}"
    );
    for line in text.lines().filter(|line| line.contains("backup")) {
        assert!(
            line.contains("no backup"),
            "'backup' only appears to deny it exists, got: {line:?}"
        );
    }
    assert!(
        !text.contains("Finish removal"),
        "the clean run resumes nothing, got:\n{text}"
    );
    // The R1 scan goes via log (this fixture brings no pinned snapshot:
    // the listing comes out empty and what was deleted is verified on disk).
    assert!(
        text.contains("Installed model snapshots:"),
        "the R1 scan was announced via log, got:\n{text}"
    );
    for gone in [".opencode", "opencode.json"] {
        assert!(
            !vault.path().join(gone).exists(),
            "{gone} deleted from the vault"
        );
    }
    assert!(!runtime.exists(), "the runtime was deleted");
    assert!(
        vault.path().join("AGENTS.md").is_file()
            && vault.path().join("00-resources/nota.md").is_file(),
        "the user's stays intact"
    );
}

/// C4 · prompt scope: a `UserAborted` with NO fired token comes from
/// `dialoguer`; with the snapshot and no phase writes it exits 41 uncompensated.
/// The prompt guard is removed before the phase scope exists, and the
/// 41 inmediato precede a cualquier fase.
#[cfg(unix)]
#[test]
fn cancel_en_prompt_sale_41_sin_rollback() {
    let prompt = CancelToken::new();
    let abort = WizardError::UserAborted.exit_code();
    assert_eq!(abort, 41, "the contract pins exit 41");
    assert!(
        !prompt.should_compensate(abort, false),
        "a prompt 41 with no token nor writes: it does not compensate"
    );
    assert!(
        prompt.should_compensate(WizardError::PhaseFailed.exit_code(), false),
        "phase failures do compensate"
    );

    let root = between(
        INSTALL_SRC,
        "pub(crate) fn run_install(",
        "fn prepare_install(",
    );
    assert!(
        root.contains("SigintGuard::new(&prompt)"),
        "the prompt SIGINT is translated to its own token: {root}"
    );
    assert!(
        root.contains("drop(prompt_guard)"),
        "the prompt guard dies before the phases: {root}"
    );
    let early = root
        .find("return WizardError::UserAborted.exit_code()")
        .expect("the cancelled prompt exits 41 immediately");
    let phases = root
        .find("run_phases_and_rollback(")
        .expect("the phases live in another scope");
    assert!(early < phases, "the prompt's 41 precedes any phase: {root}");

    // V-05 is the "Do you wish …?" confirmation of the `VStep::Confirm` step, BEFORE
    // dispatching: an abort there is 41 and no phase runs.
    let consent = HOME_SRC
        .find("VStep::Confirm =>")
        .expect("V-05 exists as a graph step");
    let end = HOME_SRC
        .find("/// Dispatch of the order")
        .expect("end of the graph");
    let v05 = &HOME_SRC[consent..end];
    assert!(
        v05.contains("v05_screen(action, &view, download_line.as_deref())")
            && v05.contains("confirm_action(")
            && v05.contains("report_cancel("),
        "an abort in V-05 maps to 41 touching nothing: {v05}"
    );

    // V-14/V-11/V-12 are painted in the prompt scope, BEFORE the first write;
    // inside `run_stages` only the headless path remains (no screen).
    let planned = INSTALL_SRC
        .find("plan_embedder_interactively(")
        .expect("V-14/V-11 in prepare_install");
    let snapshot = INSTALL_SRC
        .find("capture_and_ensure(")
        .expect("first footprint of the vault");
    assert!(
        planned < snapshot,
        "the embedder selection precedes any write"
    );
    let guarded = PHASES_SRC
        .find("!has_preselected()")
        .expect("the bar does not re-ask the menu question");
    let f3 = PHASES_SRC
        .find("run_phases_stages(")
        .expect("the start of I1");
    assert!(
        guarded < f3,
        "the already-answered mailbox is not asked again under the bar"
    );
}

/// Regression (reviewer 2026-12-02): late Ctrl+C in a direct `install`, right
/// after the preamble, cannot leave markers — the preamble no longer marks
/// anything (markers live in I1–I5) and a later `--resume` takes nothing
/// for granted.
#[cfg(unix)]
#[test]
fn el_preambulo_no_marca_etapas() {
    let prepare = between(INSTALL_SRC, "fn prepare_install(", "fn install_ui(");
    assert!(
        !prepare.contains("mark_phase_done("),
        "the preamble marks no stages: {prepare}"
    );
    let phase = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    assert!(
        !phase.contains("mark_phase_done("),
        "the preamble does not mark: markers live in I1–I5: {phase}"
    );

    // With no markers nor artifacts there is no write evidence: 41 with no rollback.
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    ensure_vault_dir(&vault).expect("vault nuevo");
    assert!(
        !snapshot.wrote_phases(&vault),
        "the preamble leaves no stage writes"
    );
    let report = rollback_install(&vault, &snapshot);
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
}

/// C4 · V-18 (owner's decision 2026-12-02): the notice is printed BEFORE
/// compensating and compensation DOES admit a forced exit. There is no guard
/// sink: a second SIGINT reaches the process's default handler.
/// I-3 holds; no "no residue" is promised in the forced exit.
#[cfg(unix)]
#[test]
fn rollback_permite_salida_forzada_tras_el_aviso() {
    let phase = CancelToken::new();
    // SAFETY of the scope: this models the SIGINT that `SigintGuard` translated to the
    // phase token (the real signal fires in the PTY demo).
    phase.cancel();
    assert!(
        phase.should_compensate(WizardError::UserAborted.exit_code(), false),
        "a SIGINT in phase does compensate"
    );

    let runner = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    let dropped = runner
        .find("drop(sigint)")
        .expect("the phase guard is removed before compensating");
    let forced = runner
        .find("allow_forced_exit(stderr)")
        .expect("signal-hook discarding SIGINT with no action: the default must be restored");
    let notice = runner
        .find("cancel_notice(")
        .expect("the notice precedes the compensation");
    let rollback = runner
        .find("rollback_install(")
        .expect("the compensation starts after the notice");
    assert!(
        dropped < forced && forced < notice && notice < rollback,
        "V-18: no guard, default restored, notice and compensation: {runner}"
    );
    assert!(
        !runner.contains("SigintGuard::new(&sink)") && !runner.contains("sink"),
        "the second signal is NOT absorbed; it allows a forced exit: {runner}"
    );
    assert!(runner.contains("code == 0"), "I-3 stays in force: {runner}");

    let forced_fn = between(LIFECYCLE_SRC, "fn allow_forced_exit(", "\n}\n");
    assert!(
        forced_fn.contains("register_conditional_shutdown"),
        "the second signal ends the process, it is not absorbed: {forced_fn}"
    );
    assert!(
        !forced_fn.contains("let _ = signal_hook") && forced_fn.contains("is_err()"),
        "a registration failure cannot be silent: {forced_fn}"
    );
    let notice_fn = between(LIFECYCLE_SRC, "fn cancel_notice(", "\n}\n");
    assert!(
        notice_fn.contains("do not close the terminal during compensation (V-18)"),
        "the notice dissuades from interrupting, but does not prevent it: {notice_fn}"
    );
    let announce = between(LIFECYCLE_SRC, "fn announce_rollback(", "\n}\n");
    assert!(
        !announce.contains("do not close the terminal"),
        "the notice goes first, it is not reprinted afterwards: {announce}"
    );
}

/// C4 · COMPLETED compensation measures and publishes `elapsed_ms`, preserves
/// `verify()` and holds the measured 15 s ceiling (beta.5 median = 15.0 s; no
/// <5 s is assumed). The fired token does NOT cut the completed compensation:
/// the deletion module uses its own token. V-18's forced exit promises no
/// "no residue".
#[cfg(unix)]
#[test]
fn rollback_tiempo_paralelo_conserva_verify_y_registra_elapsed_ms() {
    use std::time::{Duration, Instant};

    const MESSAGE: &str = "reverted after cancel — inspect";

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot"); // vault inexistente
    ensure_vault_dir(&vault).expect("vault nuevo");

    let runtime = vault.join(".tepochcalli");
    for scope in ["venv", "db", "models", "bin", "config"] {
        let root = runtime.join(scope);
        std::fs::create_dir_all(&root).expect("runtime scope");
        for index in 0..2_000 {
            std::fs::write(root.join(format!("f{index}.bin")), b"x").expect("synthetic file");
        }
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("directorio anidado");
        for index in 0..200 {
            std::fs::write(nested.join(format!("f{index}.bin")), b"x").expect("nested file");
        }
    }
    std::fs::write(runtime.join(".install-state"), b"F1\nF2\nF3\nF4\nF5\nF6\n")
        .expect("stage marker");
    std::fs::write(vault.join("nota-usuario.md"), "# mía\n".as_bytes()).expect("user note");

    let cancel = CancelToken::new();
    cancel.cancel();
    assert!(cancel.is_cancelled(), "fired by cancellation");

    let started = Instant::now();
    let mut progress: Vec<String> = Vec::new();
    let report = tepochcalli::rollback_install_with_progress(&vault, &snapshot, &mut |line| {
        progress.push(line.to_string());
    });
    let wall = started.elapsed();
    eprintln!(
        "rollback_tiempo: elapsed_ms={} wall_ms={} compensado={:?} lineas={}",
        report.elapsed_ms,
        wall.as_millis(),
        report.compensated,
        progress.len()
    );

    // (p) compensation does not stay mute: real lines, with the path and total.
    assert!(
        progress
            .iter()
            .any(|line| line.starts_with("rollback: removing .tepochcalli")),
        "runtime deletion publishes its progress: {progress:?}"
    );
    assert!(
        progress
            .iter()
            .any(|line| line.contains("entries") && line.contains('/')),
        "progress carries real counts: {progress:?}"
    );

    // (a) `verify()` still measures the same: zero installer residue and the
    // note written during the run declared as preserved content.
    assert_eq!(
        report.leftovers,
        Vec::<String>::new(),
        "verify declara cero restos: {report:?}"
    );
    assert_eq!(
        report.preserved.len(),
        1,
        "verify declares the note: {report:?}"
    );
    assert!(
        report.preserved[0].contains("user content"),
        "the note is preserved content, not a residue: {report:?}"
    );
    assert!(!runtime.exists(), "the runtime was completely undone");
    assert_eq!(
        std::fs::read(vault.join("nota-usuario.md")).expect("the note survives"),
        "# mía\n".as_bytes()
    );
    // (b) closing time is measured, published and does not pass the ceiling.
    assert!(
        report.elapsed_ms > 0,
        "rollback measures its duration: {report:?}"
    );
    assert!(
        wall <= Duration::from_secs(15),
        "rollback ≤15 s measured, took {wall:?}"
    );
    let announce = between(LIFECYCLE_SRC, "fn announce_rollback(", "\n}\n");
    let elapsed_at = announce
        .find("install: rollback elapsed_ms=")
        .expect("elapsed_ms is emitted in announce_rollback");
    let done_at = announce.find("install: undone:").unwrap_or(announce.len());
    assert!(
        elapsed_at < done_at,
        "elapsed_ms is the FIRST line: {announce}"
    );

    // (c) the notice only exists in the cancellation branch with no installed version.
    let guard = "if cancelled && installed_version(vault).is_none() {";
    let guarded = between(announce, guard, "\n    }\n");
    assert!(
        guarded.contains(MESSAGE),
        "the notice requires cancellation and absence of a version: {guarded}"
    );
    assert_eq!(
        announce.matches(MESSAGE).count(),
        1,
        "a single emission of the notice, inside the guard"
    );
}

/// P1: Esc after I1 (V-19 included) is a `UserAborted` with the token
/// LIVE (there was no SIGINT). The decision cannot depend on where the 41 came from:
/// there are stage writes, so rollback must compensate.
#[test]
fn esc_despues_de_i1_compensa_aunque_el_token_este_vivo() {
    const ABORT: u8 = 41;

    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    ensure_vault_dir(&vault).expect("vault nuevo");
    for stage in [Stage::I1, Stage::I2, Stage::I3, Stage::I4] {
        mark_phase_done(vault.as_path(), stage);
    }
    std::fs::write(vault.join(".tepochcalli/.install-intent"), b"AGENTS.md\n").expect("I1 intent");
    let esc = CancelToken::new();
    assert!(
        !esc.is_cancelled(),
        "Esc returns from dialoguer without firing the token"
    );
    let wrote = snapshot.wrote_phases(&vault);
    assert!(wrote, "I1–I4 are writes of THIS run");

    assert_eq!(
        WizardError::UserAborted.exit_code(),
        ABORT,
        "the 10-46 table does not change"
    );
    assert!(
        esc.should_compensate(ABORT, wrote),
        "with I1–I4 written, the prompt's 41 has something to undo"
    );

    // Compensation removes what this run wrote (markers and
    // intent) and declares it measured: the vault returns to the snapshot.
    let report = rollback_install(&vault, &snapshot);
    assert_eq!(report.leftovers, Vec::<String>::new(), "{report:?}");
    for stage in [Stage::I1, Stage::I4] {
        assert!(
            !is_phase_done(vault.as_path(), stage),
            "{stage:?} cannot survive the rollback"
        );
    }
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "the I1 intent does not survive either"
    );
}

/// V-05/V-10 intact: an Esc BEFORE I1 left no stage writes ⇒ 41
/// with no rollback.
#[test]
fn esc_antes_de_i1_sale_41_sin_compensar_y_sin_escrituras() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    ensure_vault_dir(&vault).expect("vault nuevo");
    assert!(
        !vault.join(".tepochcalli/.install-intent").exists(),
        "before I1 there is no payload artifact"
    );
    let esc = CancelToken::new();

    assert!(
        !snapshot.wrote_phases(&vault),
        "the preamble leaves no stage writes"
    );
    assert!(
        !esc.should_compensate(WizardError::UserAborted.exit_code(), false),
        "with no stage writes, the prompt's 41 does not compensate"
    );
}

/// The wiring cannot decide by the code alone again: the write
/// evidence travels to `should_compensate` from the run's snapshot.
#[cfg(unix)]
#[test]
fn run_phases_and_rollback_pasa_la_evidencia_de_escritura() {
    let run = between(
        LIFECYCLE_SRC,
        "fn run_phases_and_rollback(",
        "fn announce_rollback(",
    );
    let evidence = run
        .find("wrote_phases(")
        .unwrap_or_else(|| panic!("the write evidence is not consulted: {run}"));
    let decision = run
        .find("should_compensate(code, wrote)")
        .unwrap_or_else(|| panic!("the decision does not receive the evidence: {run}"));
    assert!(
        evidence < decision,
        "the evidence is measured BEFORE deciding: {run}"
    );
}

/// Source of the command dispatch (per-command guard).
#[cfg(unix)]
const COMMANDS_SRC: &str = include_str!("../src/cli/commands.rs");

/// Body of `start` up to the next `pub(crate) fn` function.
#[cfg(unix)]
fn command_body<'a>(src: &'a str, start: &str) -> &'a str {
    let from = src
        .find(start)
        .unwrap_or_else(|| panic!("no start {start:?}"));
    let tail = &src[from..];
    match tail.find("\npub(crate) fn ") {
        Some(to) => &tail[..to],
        None => tail,
    }
}

/// P1: the THREE commands install their `SigintGuard` over their own token and
/// pass it to their operation. The menu guard (`home`) dies before the
/// dispatch: if it survived it would absorb the signal into a token nobody polls.
#[cfg(unix)]
#[test]
fn los_tres_comandos_instalan_su_propio_sigint_guard() {
    // (command, operation that must receive the token, wiring fragment)
    let cases = [
        (
            "run_config_embedder",
            "run_embedder_change(",
            "cancel: cancel.clone()",
        ),
        (
            "run_uninstall_cmd",
            "run_uninstall_with_cancel(",
            "&cancel)",
        ),
        ("run_update_cmd", "run_update_with_cancel(", "&cancel)"),
    ];
    for (command, operation, wiring) in cases {
        let body = command_body(COMMANDS_SRC, &format!("pub(crate) fn {command}("));
        let token = body
            .find("CancelToken::new()")
            .unwrap_or_else(|| panic!("{command}: does not create its own token: {body}"));
        let guard = body
            .find("SigintGuard::new(&cancel)")
            .unwrap_or_else(|| panic!("{command}: no SigintGuard over its token: {body}"));
        let call = body
            .find(operation)
            .unwrap_or_else(|| panic!("{command}: does not call {operation}: {body}"));
        assert!(
            token < guard && guard < call,
            "{command}: token, guard and operation, in that order: {body}"
        );
        let wired = if command == "run_config_embedder" {
            body[guard..].contains(wiring)
        } else {
            body.lines()
                .find(|line| line.contains(operation))
                .is_some_and(|line| line.contains(wiring))
        };
        assert!(
            wired,
            "{command}: the operation does not receive the token: {body}"
        );
    }

    let guard = HOME_SRC
        .find("let mut prompt_guard = Some(SigintGuard::new(&prompt));")
        .expect("the menu translates SIGINT to the prompt token");
    let dropped = HOME_SRC
        .find("drop(prompt_guard.take());")
        .expect("the menu guard is removed before dispatching");
    let dispatch = HOME_SRC.find("fn dispatch(").expect("the menu dispatch");
    assert!(
        guard < dropped && dropped < dispatch,
        "the menu guard dies before each command: {HOME_SRC}"
    );
}

/// A deletion failing during compensation names the PATH and the REASON:
/// `.tepochcalli` as a file makes `remove_scope` reject the scope without
/// touching permissions (deterministic also as root).
#[cfg(unix)]
#[test]
fn un_error_de_borrado_nombra_la_ruta_y_la_causa() {
    let dir = tmp();
    let vault = dir.path().join("vault");
    let snapshot = InstallSnapshot::capture(&vault).expect("vault fixture snapshot");
    ensure_vault_dir(&vault).expect("vault nuevo");
    std::fs::write(vault.join(".tepochcalli"), b"not-a-directory").expect("runtime file");

    let report = rollback_install(&vault, &snapshot);

    let error = report.error.clone().unwrap_or_default();
    assert!(
        error.starts_with(".tepochcalli: "),
        "the deletion error names the path: {error:?}"
    );
    assert!(
        error.contains("permission denied"),
        "and the typed reason: {error:?}"
    );
}
