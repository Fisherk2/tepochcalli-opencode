//! UI tests (T6): `HeadlessUi` scripted answers + typed errors, and the
//! `install --non-interactive` binary path never blocking on closed stdin.

mod common;

use std::collections::VecDeque;
use std::process::Stdio;
use std::time::Duration;

use common::helpers::bin;
use common::{FakeHttp, FakePayload, FakeProc, ProgressTapUi};
use tepochcalli::adapters::{HeadlessUi, TtyUi};
use tepochcalli::domain::WizardError;
use tepochcalli::ports::Ui;
use tepochcalli::UpdateDeps;

#[test]
fn headless_returns_scripted_answers_in_order() {
    let ui = HeadlessUi::new(
        VecDeque::from([2]),
        VecDeque::from(["/tmp/vault".to_string()]),
    );
    assert_eq!(ui.select("embedder?", &["a", "b", "c"], 0).unwrap(), 2);
    assert_eq!(ui.input("vault?", None).unwrap(), "/tmp/vault".to_string());
}

#[test]
fn headless_missing_answer_is_a_typed_error_never_a_guess() {
    let ui = HeadlessUi::new(VecDeque::new(), VecDeque::new());
    assert_eq!(
        ui.select("embedder?", &["a", "b"], 0).unwrap_err(),
        WizardError::UserAborted
    );
    assert_eq!(
        ui.input("vault?", None).unwrap_err(),
        WizardError::UserAborted
    );
}

#[test]
fn headless_ignores_fallback_defaults_instead_of_guessing() {
    // Even with a `default` offered, an empty script is a typed error.
    let ui = HeadlessUi::new(VecDeque::new(), VecDeque::new());
    assert_eq!(
        ui.input("vault?", Some("/default")).unwrap_err(),
        WizardError::UserAborted
    );
}

#[test]
fn headless_out_of_range_select_is_a_typed_error() {
    let ui = HeadlessUi::new(VecDeque::from([9]), VecDeque::new());
    assert_eq!(
        ui.select("embedder?", &["a", "b"], 0).unwrap_err(),
        WizardError::UserAborted
    );
}

#[test]
fn for_install_answers_the_v10_row_indices_from_main() {
    // L3-4: the constructor does not hardcode indices — main passes the real row of
    // `embedder_rows`. skip-model ⇒ the "Configure later" row (2 with no GPU).
    let ui = HeadlessUi::for_install(2, 0, true);
    assert_eq!(
        ui.select("embedder?", &["cpu", "api", "later", "cancel"], 0)
            .unwrap(),
        2
    );
    // The vault param was dead: `--vault`/cwd resolve the directory,
    // so the `input` queue is not spent asking for it.
    assert_eq!(
        ui.input("vault?", None).unwrap_err(),
        WizardError::UserAborted
    );
    // With no skip-model the answer is row 0 (`LocalCpu`) and there is no second
    // device prompt: the V-10 row already decides it (H9/ADR-015).
    let ui = HeadlessUi::for_install(2, 0, false);
    assert_eq!(
        ui.select("embedder?", &["cpu", "api", "later", "cancel"], 0)
            .unwrap(),
        0
    );
    assert_eq!(
        ui.select("Dispositivo de inferencia", &["cpu"], 0)
            .unwrap_err(),
        WizardError::UserAborted,
        "the device is not asked again"
    );
}

#[test]
fn tty_ui_panel_renders_without_panicking_off_terminal() {
    // No TTY in CI: the panel must degrade to plain text, never panic.
    TtyUi.panel("E_PROBE", "probe body");
    HeadlessUi::new(VecDeque::new(), VecDeque::new()).panel("E_PROBE", "probe body");
}

/// `install --non-interactive --skip-model` with stdin closed and no `--vault`
/// must target the process cwd (never prompt) and terminate fast. The dead
/// proxy makes I4 fail deterministically before any real download.
#[test]
fn install_non_interactive_with_closed_stdin_uses_cwd_and_terminates() {
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let target = cwd.path().to_path_buf();
    let payload = tempfile::tempdir().expect("payload fixture dir");
    // The I4 state root is per user: keep the child off the developer's real
    // `~/.local/state` (which may predate the private-root check).
    let state = tempfile::tempdir().expect("state fixture");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = bin()
            .args([
                "install",
                "--non-interactive",
                "--skip-model",
                "--payload",
                payload.path().to_str().expect("utf8 tmp"),
            ])
            .current_dir(cwd.path())
            .env("XDG_STATE_HOME", state.path())
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        let _ = tx.send(out);
    });
    let out = rx
        .recv_timeout(Duration::from_secs(15))
        .expect("install --non-interactive --skip-model must not block on closed stdin");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(&format!(
            "install: target: {}",
            target.to_str().expect("utf8 tmp")
        )),
        "the absolute cwd must be announced before any write, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("vault selection failed"),
        "no vault question may be asked, got:\n{stderr}"
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "the dead proxy must fail I4 fast, got:\n{stderr}"
    );
}

/// Same, with explicit `--vault` + `--payload`: the install stages run for
/// real with closed stdin, and the binary must TERMINATE — never block on a
/// prompt. What it exits with depends on the network (online I4 downloads
/// `uv` and the empty fixture payload then fails I5 ⇒ 42; offline I4 fails
/// first ⇒ 20), so only the documented exit ranges are asserted, never a
/// specific reason.
#[test]
fn install_non_interactive_with_vault_flag_terminates() {
    // I1 needs a payload tree; an empty dir still yields placeholders.
    let payload = tempfile::tempdir().expect("payload fixture dir");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = bin()
            .args([
                "install",
                "--non-interactive",
                "--skip-model",
                "--vault",
                "/tmp/tepochcalli-t6-probe",
                "--payload",
                payload.path().to_str().expect("utf8 tmp"),
            ])
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        let _ = tx.send(out);
    });
    // A hang detector, not a performance budget: I4/I5 are real downloads.
    let out = rx.recv_timeout(Duration::from_secs(180)).expect(
        "install --non-interactive --vault blocked on closed stdin (still running after 180 s)",
    );
    // Documented wizard exit codes (`WizardError::exit_code`, src/domain/error.rs):
    // 10-19 prerequisites, 20-29 network/auth, 30-39 filesystem/asset,
    // 40+ user cancel / model guards / phase failure / internal (40-44); 0 = clean.
    let code = out
        .status
        .code()
        .expect("no exit code: the binary was killed by a signal");
    assert!(
        matches!(code, 0 | 10..=19 | 20..=29 | 30..=39 | 40..=46),
        "exit {code} is outside the documented wizard ranges, stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// --- T21: progress states of the three flows --------------------------

/// Minimal real lock (beta.22): identical in vault and payload so the
/// delta is empty and U5 can skip with the verified venv.
const LOCK_TEXT: &str = "version = 1\n\n[[package]]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n[[package]]\nname = \"huggingface-hub\"\nversion = \"2.6.9\"\n\n[[package]]\nname = \"torch\"\nversion = \"2.15.0+cpu\"\n";

/// Payload of the 5 managed scopes, each in its real form.
fn five_scope_payload() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("payload fixture");
    for (rel, body) in [
        (".opencode/agents/a.md", "a\n"),
        (".tepochcalli/pyproject.toml", "version = \"0.1.0\"\n"),
        (".tepochcalli/uv.lock", LOCK_TEXT),
        (".gitignore", "*.bak\n"),
        ("opencode.json", "{}\n"),
        ("AGENTS.md", "# a\n"),
    ] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("payload dirs");
        std::fs::write(path, body).expect("payload file");
    }
    dir
}

/// Update declares U1, U2, staging, validation, one milestone per published entry
/// (the payload's 2, not the `opencode.json` U2 merges), U4, U5 and the
/// closing: 9 sub-milestones, all marked upon finishing.
#[test]
fn update_progress_declara_un_hito_por_paso_y_llena_la_barra() {
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = five_scope_payload();
    // U4/U5 skip by artifact (venv + `none` TOML): the runners are never
    // used and the test stays with no network nor real venv.
    std::fs::create_dir_all(vault.path().join(".tepochcalli/venv/bin")).expect("venv dir");
    std::fs::write(vault.path().join(".tepochcalli/venv/bin/python"), b"python")
        .expect("venv python");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            vault.path().join(".tepochcalli/venv/bin/python"),
            std::fs::Permissions::from_mode(0o755),
        )
        .expect("python ejecutable");
    }
    let site = vault
        .path()
        .join(".tepochcalli/venv/lib/python3.12/site-packages");
    std::fs::create_dir_all(site.join("tepochcalli_mcp")).expect("paquete mcp");
    std::fs::create_dir_all(site.join("torch-2.15.0+cpu.dist-info")).expect("torch cpu");
    std::fs::write(vault.path().join(".tepochcalli/.installed-extra"), b"cpu\n")
        .expect("marker extra");
    std::fs::write(vault.path().join(".tepochcalli/uv.lock"), LOCK_TEXT).expect("lock fixture");
    std::fs::write(
        vault.path().join(".tepochcalli/tepochcalli.toml"),
        b"[embedding]\nprovider = \"none\"\n",
    )
    .expect("runtime config");
    let ui = ProgressTapUi::default();
    let proc = FakeProc::scripted([]);
    let http = FakeHttp::new(std::collections::HashMap::new());
    let deps = UpdateDeps {
        proc: &proc,
        http: &http,
        host: common::no_gpu_host(),
        non_interactive: true,
    };

    let report =
        tepochcalli::run_update(&FakePayload::new(payload.path()), &ui, vault.path(), &deps);

    assert!(report.is_ok(), "update must finish: {report:?}");
    assert_eq!(
        ui.specs().len(),
        1,
        "update must declare a single progress screen"
    );
    assert_eq!(
        ui.specs()[0].steps,
        10,
        "U1 + U2 + staging + validation + permissions + 2 publishes + U4 + U5 + Done"
    );
    assert_eq!(ui.done()[0], 10, "all sub-milestones are marked");
}

/// With a single scope present, remove declares R1 (list) + that scope (R2) +
/// the staging closing (3): it never announces what does not exist.
#[test]
fn uninstall_progress_declara_r1_mas_solo_los_scopes_presentes() {
    let vault = tempfile::tempdir().expect("vault fixture");
    std::fs::write(vault.path().join("opencode.json"), b"{}").expect("scope fixture");
    let ui = ProgressTapUi::default();

    let report = tepochcalli::run_uninstall(&ui, vault.path());

    assert!(report.is_ok(), "uninstall must finish: {report:?}");
    assert_eq!(ui.specs().len(), 1);
    assert_eq!(
        ui.specs()[0].steps,
        3,
        "R1 + 1 present scope (R2) + closing; absent scopes are not announced"
    );
    assert_eq!(ui.done()[0], 3, "R1, scope and closing are marked");
}

/// With no TTY the bar is a no-op: work runs inline and stderr stays
/// parseable (`--non-interactive` criterion, no T21 regression).
#[test]
fn install_non_interactive_no_escribe_estados_de_progreso() {
    let cwd = tempfile::tempdir().expect("cwd fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let state = tempfile::tempdir().expect("state fixture");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = bin()
            .args([
                "install",
                "--non-interactive",
                "--skip-model",
                "--payload",
                payload.path().to_str().expect("utf8 tmp"),
            ])
            .current_dir(cwd.path())
            .env("XDG_STATE_HOME", state.path())
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .stdin(Stdio::null())
            .output()
            .expect("spawn binary");
        let _ = tx.send(out);
    });
    let out = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("install --non-interactive must finish with no TTY");
    let stderr = String::from_utf8_lossy(&out.stderr);
    for marker in [" elapsed ", "ETA ", "█", "Cancelar — Esc"] {
        assert!(
            !stderr.contains(marker),
            "no progress drawn with no TTY; found `{marker}`:\n{stderr}"
        );
    }
}
