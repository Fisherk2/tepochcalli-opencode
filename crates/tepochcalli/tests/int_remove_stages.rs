//! S6 · internal `remove_stages` paths (audit 6.13, gap 5): the
//! `is_pending_remove` heuristic, the R2→R4 order with a partial failure in R3
//! and the cancellation leaving the staging (ADR-022 §5).
//!
//! Tier `int_`: real FS (`tempfile`) and UI fakes (`TapUi`); no test
//! spawns the binary. Hand-built pre-staging states live in
//! `int_cancel_scopes.rs`; here the REAL `run_uninstall*` path is exercised
//! with failure and cancellation mid-run.

mod common;

use std::path::{Path, PathBuf};

use common::{helpers, LogSink, TapUi};
use tepochcalli::application::maintenance::{run_uninstall, run_uninstall_with_cancel};
use tepochcalli::domain::{CancelToken, MenuAction, WizardError};
use tepochcalli::ports::{MenuView, Ui};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir for the remove paths")
}

/// Complete vault: harness (R2), MODEL_DIR + config (R3/R4) and user content
/// remove never enumerates.
fn seed(vault: &Path) {
    std::fs::create_dir_all(vault.join(".opencode/agents")).expect("harness dir");
    std::fs::write(vault.join(".opencode/agents/x.md"), "x\n").expect("harness file");
    std::fs::write(vault.join("opencode.json"), "{}\n").expect("opencode.json");
    let runtime = vault.join(".tepochcalli");
    let snapshot = runtime.join("models").join(SNAPSHOT);
    std::fs::create_dir_all(&snapshot).expect("MODEL_DIR");
    std::fs::write(snapshot.join("config.json"), "{}").expect("snapshot file");
    std::fs::write(
        runtime.join("tepochcalli.toml"),
        "[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    std::fs::create_dir_all(vault.join("00-resources")).expect("recursos");
    std::fs::write(vault.join("00-resources/nota.md"), "# mía\n").expect("user note");
    std::fs::write(vault.join("AGENTS.md"), "# AGENTS\n").expect("AGENTS.md");
}

fn staging_of(vault: &Path) -> PathBuf {
    vault.join(".tepochcalli-staging")
}

/// Fixture `<slug>@<sha-40>` snapshot (D59): child of MODEL_DIR that this
/// target makes read-only to fail R3's deletion.
const SNAPSHOT: &str = "slug@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// (a) positive: staging with harness + vault WITHOUT harness ⇒ the heuristic
/// detects it as a pending remove, announces it via log (F7, no titled
/// panel) and finishes it BEFORE moving anything new.
#[test]
fn staging_con_harness_y_vault_sin_harness_se_como_finish_removal() {
    let vault = tmp();
    seed(vault.path());
    // An interrupted remove left the vault with no harness (R2 already took it out).
    std::fs::remove_dir_all(vault.path().join(".opencode")).expect("quita harness");
    std::fs::remove_file(vault.path().join("opencode.json")).expect("quita opencode.json");
    let staging = staging_of(vault.path());
    std::fs::create_dir_all(staging.join(".opencode")).expect("staging with harness");
    std::fs::write(staging.join(".opencode/agents.md"), "staged\n").expect("harness staged");

    let ui = TapUi::new(vec![], vec![]);
    let sink = LogSink::install();
    let report = run_uninstall(&ui, vault.path()).expect("the run finishes the remove");
    LogSink::uninstall();

    assert!(report.removed);
    let log = sink.text();
    assert!(
        log.contains(&staging.display().to_string())
            && log.contains("Completing the pending deletion"),
        "the log names the pending staging being finished: {log}"
    );
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.iter().any(|title| title == "Finish removal"),
        "no titled in-bar screen (F7): {titles:?}"
    );
    assert!(!staging.exists(), "the pending staging is finished");
    assert!(
        !vault.path().join(".opencode").exists(),
        "the staged harness does not return to the vault"
    );
    assert!(!vault.path().join("opencode.json").exists());
    assert!(
        !vault.path().join(".tepochcalli").exists(),
        "after Finish removal, R3+R4 delete the runtime"
    );
    // The user's is never enumerated (V-18).
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n"
    );
}

/// (a) negative: cancelled install/update staging (it brings a harness) with the
/// vault INTACT is NOT a pending remove — it is silently discarded at the
/// start and the run does the normal remove with no "Finish removal".
#[test]
fn staging_de_install_con_vault_intacto_se_descarta_en_silencio() {
    let vault = tmp();
    seed(vault.path());
    let staging = staging_of(vault.path());
    std::fs::create_dir_all(staging.join(".opencode")).expect("install staging");
    std::fs::write(staging.join(".opencode/nuevo.md"), "payload\n").expect("payload staged");

    let ui = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui, vault.path()).expect("remove normal");

    assert!(report.removed);
    let all = ui.panels();
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        !titles.contains(&"Finish removal"),
        "the intact vault resumes nothing: {titles:?}"
    );
    assert!(!staging.exists(), "the staging is discarded at the start");
    for gone in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(
            !vault.path().join(gone).exists(),
            "{gone} is deleted in the normal remove"
        );
    }
}

/// (b) failure at R3's RENAME (read-only runtime ⇒ EACCES): R4 never
/// moves, what R2 already moved is returned and the vault stays intact — the
/// `remove_inner` contract itself ("failing at rename returns what was already
/// moved"). Root is skipped (CAP_DAC_OVERRIDE): same pattern as
/// `int_rollback_integrity`.
#[cfg(unix)]
#[test]
fn fallo_al_mover_r3_devuelve_r2_y_no_ejecuta_r4() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o555))
        .expect("read-only runtime");

    let ui = TapUi::new(vec![], vec![]);
    let err = run_uninstall(&ui, vault.path()).expect_err("R3 cannot rename");

    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755))
        .expect("restores permissions for cleanup");

    assert_eq!(
        err,
        WizardError::PermissionDenied,
        "rename EACCES maps to a typed error"
    );
    // R2 was undone: the harness returns to the vault.
    assert!(
        vault.path().join(".opencode/agents/x.md").is_file(),
        "R2 restaurado"
    );
    assert!(
        vault.path().join("opencode.json").is_file(),
        "R2 restaurado"
    );
    // R4 did not run: the runtime (with its models) stays in the vault.
    assert!(
        runtime.join("models").is_dir(),
        "R3 failed and R4 never moved"
    );
    assert!(
        !staging_of(vault.path()).exists(),
        "the staging closes after returning what was moved"
    );
    let all = ui.panels();
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        titles.contains(&"Remove interrupted"),
        "the failure is declared: {titles:?}"
    );
    assert!(
        !titles.contains(&"Remove complete"),
        "no false success: {titles:?}"
    );
    assert!(vault.path().join("AGENTS.md").is_file());
}

/// (b) failure at DELETING R3 (read-only MODEL_DIR ⇒ EACCES when unlinking):
/// R2 is already deleted, R4 does not run, the staging stays for the
/// next run and that one finishes it — without touching the user's. It is the other
/// side of the `remove_inner` contract ("failing at deletion leaves the staging").
#[cfg(unix)]
#[test]
fn fallo_al_borrado_de_r3_deja_el_staging_para_la_siguiente_corrida() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    // The child inside MODEL_DIR is read-only: R3's rename uses the
    // parent's permissions (`models`, 0755) and DOES rename; the deleter cannot
    // unlink the snapshot's `config.json` (EACCES) and fails in R3.
    let snapshot = vault.path().join(".tepochcalli/models").join(SNAPSHOT);
    std::fs::set_permissions(&snapshot, std::fs::Permissions::from_mode(0o555))
        .expect("read-only snapshot");

    let ui = TapUi::new(vec![], vec![]);
    let err = run_uninstall(&ui, vault.path()).expect_err("R3 cannot be deleted");

    assert_eq!(err, WizardError::PermissionDenied);
    let staging = staging_of(vault.path());
    assert!(
        staging.join(".tepochcalli").is_dir(),
        "R4 did not run: the runtime stays whole in the staging"
    );
    assert!(
        staging.join("models").is_dir(),
        "R3 moved MODEL_DIR but could not delete it"
    );
    assert!(
        !vault.path().join(".opencode").exists() && !vault.path().join("opencode.json").exists(),
        "R2 was indeed deleted before R3's failure"
    );
    let all = ui.panels();
    let titles: Vec<&str> = all.iter().map(|(title, _)| title.as_str()).collect();
    assert!(
        titles.contains(&"Remove interrupted"),
        "the failure names the staging: {titles:?}"
    );
    assert!(
        !titles.contains(&"Remove complete"),
        "no false success: {titles:?}"
    );

    // The next run finishes it (ADR-022 §5): restore the mode so that
    // deleting the staging can unlink the snapshot entries.
    std::fs::set_permissions(
        staging.join("models").join(SNAPSHOT),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("restores the snapshot for cleanup");
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("the second run finishes");
    assert!(!report.removed, "nothing managed remains to remove");
    assert!(!staging.exists(), "the residual staging is eliminated");
    assert!(!vault.path().join(".tepochcalli").exists());
    for kept in ["AGENTS.md", "00-resources/nota.md"] {
        assert!(vault.path().join(kept).exists(), "{kept} intacto");
    }
}

/// (c) cancellation mid-remove (upon emitting the R1 scan via log,
/// after opening the path and before the first rename): ADR-022 §5 — the staging
/// stays, nothing moved and the next run eliminates it; `AGENTS.md` and
/// `00-resources/` are never touched. The trigger is the log sink: since
/// F7 the scan is no longer a panel observable by the fake Ui.
#[test]
fn cancelacion_deja_el_staging_y_la_siguiente_corrida_lo_elimina() {
    let vault = tmp();
    seed(vault.path());
    let cancel = CancelToken::new();
    let ui = TapUi::new(vec![], vec![]);
    let _sink = LogSink::install_cancelling("Installed model snapshots:", cancel.clone());

    let err = run_uninstall_with_cancel(&ui, vault.path(), &cancel)
        .expect_err("a cancelled remove aborts in a typed way");
    LogSink::uninstall();
    assert_eq!(err, WizardError::UserAborted);

    let staging = staging_of(vault.path());
    assert!(
        staging.is_dir(),
        "ADR-022 §5: the staging stays for the next run"
    );
    for scope in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(
            vault.path().join(scope).exists(),
            "{scope} intact: the cancellation was before the first rename"
        );
    }

    // Second run: eliminates the residual staging and completes the remove.
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("the second run finishes");
    assert!(report.removed);
    assert!(!staging.exists(), "the second run eliminates the staging");
    for gone in [".opencode", "opencode.json", ".tepochcalli"] {
        assert!(!vault.path().join(gone).exists(), "{gone} borrado");
    }
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n",
        "ADR-022 §5: 00-resources/ is never touched"
    );
}

/// (a) P0: if the put-back fails, closing the staging would delete what did not return.
/// The put-back failure is forced deterministically: `rename_into` deems
/// a vanished source moved (NotFound ⇒ Ok) and the put-back does not find it;
/// the real failing rename is R3 with the read-only runtime.
/// An incoming 0555 vault does not serve as the scenario: `staging::open` could not
/// create the staging (rename requires write on both parents).
#[cfg(unix)]
#[test]
fn put_back_fallido_no_cierra_el_staging() {
    use std::os::unix::fs::PermissionsExt as _;

    if helpers::running_as_root() {
        eprintln!("skipped: running as root (CAP_DAC_OVERRIDE)");
        return;
    }

    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    let ui = RemoveFaultUi::new(vault.path());

    let err = run_uninstall(&ui, vault.path()).expect_err("R3 cannot rename");
    assert_eq!(err, WizardError::PermissionDenied);

    let staging = staging_of(vault.path());
    assert!(
        staging.exists(),
        "the put-back failed: the staging does not close (closing it would lose what was staged)"
    );
    // The put-back did return what it could: the harness is back.
    assert!(
        vault.path().join(".opencode/agents/x.md").is_file(),
        "R2's put-back was attempted and returned to the vault"
    );
    let (_, body) = ui
        .inner
        .panels()
        .into_iter()
        .rev()
        .find(|(title, _)| title == "Remove interrupted")
        .expect("the failure is declared");
    assert!(
        body.contains(&staging.display().to_string()),
        "the panel names the staging preserving the entries: {body}"
    );
    assert!(
        body.contains("rerun `uvx tepochcalli remove` to finish"),
        "the panel says how to finish: {body}"
    );

    // Restored permissions ⇒ the second run finishes the remove.
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755))
        .expect("restores the runtime for cleanup");
    let ui2 = TapUi::new(vec![], vec![]);
    let report = run_uninstall(&ui2, vault.path()).expect("the second run finishes");
    assert!(report.removed);
    assert!(!staging.exists(), "the residual staging is eliminated");
    for gone in [".opencode", ".tepochcalli"] {
        assert!(!vault.path().join(gone).exists(), "{gone} borrado");
    }
    assert!(vault.path().join("AGENTS.md").is_file());
}

/// (b) per-entry heuristic: a staging with ONLY `models` (R3/R4 half-way) and
/// the harness intact in the vault is a pending remove — before it was discarded
/// because the heuristic only looked at the harness, and deletion continued.
#[test]
fn staging_solo_con_models_y_vault_sin_el_se_detecta_y_termina() {
    let vault = tmp();
    seed(vault.path());
    let runtime = vault.path().join(".tepochcalli");
    // An interrupted remove left `models` in the staging and the vault without it.
    std::fs::remove_dir_all(runtime.join("models")).expect("removes MODEL_DIR from the vault");
    let staging = staging_of(vault.path());
    let staged_model = staging.join("models").join(SNAPSHOT);
    std::fs::create_dir_all(&staged_model).expect("models staged");
    std::fs::write(staged_model.join("config.json"), "{}").expect("staged snapshot");

    let ui = TapUi::new(vec![], vec![]);
    let sink = LogSink::install();
    let report = run_uninstall(&ui, vault.path()).expect("the run finishes the remove");
    LogSink::uninstall();

    assert!(report.removed);
    let log = sink.text();
    assert!(
        log.contains("Completing the pending deletion"),
        "the staging with no harness is detected and announced via log: {log}"
    );
    let titles: Vec<String> = ui.panels().into_iter().map(|(title, _)| title).collect();
    assert!(
        !titles.iter().any(|title| title == "Finish removal"),
        "no titled in-bar screen (F7): {titles:?}"
    );
    assert!(!staging.exists(), "the pending staging is finished");
    assert!(
        !vault.path().join(".opencode").exists(),
        "the vault's intact harness is deleted in R2"
    );
    assert!(!runtime.exists(), "R4 deletes the runtime");
    assert!(vault.path().join("AGENTS.md").is_file());
    assert_eq!(
        std::fs::read_to_string(vault.path().join("00-resources/nota.md")).expect("nota"),
        "# mía\n",
        "00-resources/ is never touched"
    );
}

/// UI preparing the failed put-back upon entering the cancellable work
/// (after planning the moves, before the first rename): it deletes
/// `opencode.json` — `rename_into` deems NotFound as moved and the put-back
/// cannot find the source — and leaves the runtime read-only so that the
/// real R3 rename fails. (The trigger was the pre-bar panel; the
/// 2026-12-10 correction deletes it and `run_cancellable` keeps the
/// same deterministic pre-rename point.)
#[cfg(unix)]
struct RemoveFaultUi {
    inner: TapUi,
    json: PathBuf,
    runtime: PathBuf,
}

#[cfg(unix)]
impl RemoveFaultUi {
    fn new(vault: &Path) -> Self {
        Self {
            inner: TapUi::new(vec![], vec![]),
            json: vault.join("opencode.json"),
            runtime: vault.join(".tepochcalli"),
        }
    }
}

#[cfg(unix)]
impl Ui for RemoveFaultUi {
    fn select(
        &self,
        prompt: &str,
        options: &[&str],
        default_index: usize,
    ) -> Result<usize, WizardError> {
        self.inner.select(prompt, options, default_index)
    }

    fn input(&self, prompt: &str, default: Option<&str>) -> Result<String, WizardError> {
        self.inner.input(prompt, default)
    }

    fn input_secret(&self, prompt: &str) -> Result<String, WizardError> {
        self.inner.input_secret(prompt)
    }

    fn panel(&self, title: &str, body: &str) {
        self.inner.panel(title, body);
    }

    fn run_cancellable(&self, _title: &str, _cancel: &CancelToken, work: &mut dyn FnMut()) {
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::remove_file(&self.json).expect("deletes opencode.json before the rename");
        std::fs::set_permissions(&self.runtime, std::fs::Permissions::from_mode(0o555))
            .expect("read-only runtime");
        work();
    }

    fn menu(&self, view: &MenuView<'_>) -> Result<MenuAction, WizardError> {
        self.inner.menu(view)
    }
}

// The old `CancelAtScan` (firing upon seeing the R1 panel) is retired with
// F7: the scan goes via log and the equivalent deterministic trigger is
// `LogSink::install_cancelling` over the scan's first line.
