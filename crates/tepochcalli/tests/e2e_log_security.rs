//! e2e log-security check (audit 6.13, gaps 1 and 2) against the real
//! binary, not against the pure functions.
//!
//! Gap 1 — redaction: the run carries `HF_TOKEN=hf_…` in the env and provokes
//! a log write with a failing phase (`install` I4 against a dead
//! proxy). No `.log` under the state dir may contain the literal
//! pattern: neither the env token (which the wizard does not even read), nor the
//! canaries that do enter through other seams (vault config). The
//! evidence that a `hf_` canary that DOES enter comes out redacted is pinned by
//! the no-subscriber fallback test (below) and the redaction unit tests.
//!
//! Gap 2 — precedencia de nivel: `TEPOCHCALLI_LOG` > `RUST_LOG` > default,
//! measured with real DEBUG lines: the `log`→`tracing` bridge
//! (`tracing_log`, initialized by `try_init`) converts ureq's `debug!` calls
//! — one per HTTP attempt — into subscriber events, so with `debug`
//! the trail (binary stderr) shows them and with `error` (or the beta default
//! with scope `tepochcalli=debug`) it does not let them through.
//!
//! Tier: `e2e_*` — every test launches the binary (`bin()`), as required by
//! `int_architecture::e2e_tests_spawn_a_process`.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use common::helpers::{bin, stderr_text};

/// Marker of a DEBUG line in the trail format
/// (`[HH:MM:SS.mmm DEBUG stage] message`).
const DEBUG_LINE: &str = " DEBUG ";

/// `HF_TOKEN` of the run: the wizard neither reads it nor passes it to any child
/// (allowlist of `build_command`), so it cannot appear in any log —
/// regression of the `grep -E 'hf_[A-Za-z]|sk-'` gate over the file.
const ENV_TOKEN: &str = "hf_9Qz4Tb7Rm1Xw5Kp2Ld8Vc3Nf6Hs0Gj";

/// `api_key` key of the vault config (seam `secrets_from_vault` →
/// `note_secrets`/`masked` in the failure report).
const CONFIG_KEY: &str = "hf_3Bm7Yq1Zx9Rt5Wp0Kd4Lc8Vn2Hf6Jg";

/// All `.log` files under the run's state dir (recursive).
fn logs_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(logs_under(&path));
        } else if path.extension().is_some_and(|ext| ext == "log") {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Content of each log, for the absence assertions.
fn read_all(logs: &[PathBuf]) -> Vec<(PathBuf, String)> {
    logs.iter()
        .map(|path| {
            let text = std::fs::read_to_string(path)
                .unwrap_or_else(|err| panic!("log ilegible {}: {err}", path.display()));
            (path.clone(), text)
        })
        .collect()
}

/// `install --skip-model` with a local payload and a dead proxy: I1–I3 write
/// and I4 dies trying to download `uv` (exit 20, no real network). The env
/// always carries `HF_TOKEN`; the two log directives are cleared and then
/// the ones requested by the test are set.
fn install_dead_proxy(
    state: &Path,
    payload: &Path,
    vault: &Path,
    tepochcalli_log: Option<&str>,
    rust_log: Option<&str>,
) -> Output {
    let mut cmd = bin();
    cmd.args([
        "install",
        "--non-interactive",
        "--skip-model",
        "--vault",
        vault.to_str().expect("utf8 tmp"),
        "--payload",
        payload.to_str().expect("utf8 tmp"),
    ])
    .env("XDG_STATE_HOME", state)
    .env("LOCALAPPDATA", state)
    .env("ALL_PROXY", "http://127.0.0.1:9")
    .env("HTTPS_PROXY", "http://127.0.0.1:9")
    .env("HF_TOKEN", ENV_TOKEN)
    .env_remove("all_proxy")
    .env_remove("NO_PROXY")
    .env_remove("no_proxy")
    .env_remove("TEPOCHCALLI_LOG")
    .env_remove("RUST_LOG")
    .stdin(Stdio::null());
    if let Some(value) = tepochcalli_log {
        cmd.env("TEPOCHCALLI_LOG", value);
    }
    if let Some(value) = rust_log {
        cmd.env("RUST_LOG", value);
    }
    cmd.output().expect("spawn binary")
}

/// Gap 1: the env token and the `hf_` canaries that do enter through other
/// seams reach NO `.log` in the state dir.
#[cfg(unix)]
#[test]
fn el_token_del_env_y_los_canarios_hf_no_llegan_a_ningun_log_del_state_dir() {
    let state = tempfile::tempdir().expect("state fixture");

    // --- Run 1: install with `HF_TOKEN` in the env (I4 fails) -------------
    // Note: in `--non-interactive` the `Ui` is `HeadlessUi`, whose
    // port-default `run_stages` does NOT emit a trail (the milestone
    // screen is TTY-only); the S7 `run-<pid>.log` is born anyway at startup
    // and here the absence assertion is laid upon the real failure.
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let install = install_dead_proxy(state.path(), payload.path(), vault.path(), None, None);
    assert_eq!(
        install.status.code(),
        Some(20),
        "I4 must fail against the dead proxy:\n{}",
        stderr_text(&install)
    );
    let panel = stderr_text(&install);
    assert!(
        panel.contains("install failed (I4)"),
        "the failure panel goes to stderr:\n{panel}"
    );
    assert!(
        !panel.contains(ENV_TOKEN),
        "the env token is not even read:\n{panel}"
    );
    assert!(
        !logs_under(state.path()).is_empty(),
        "the install debuts its run-<pid>.log"
    );

    let logs = logs_under(state.path());

    // No .log in the state dir contains the literal pattern.
    for (path, text) in read_all(&logs) {
        for needle in [ENV_TOKEN, CONFIG_KEY] {
            assert!(
                !text.contains(needle),
                "leak of {needle} in {}:\n{text}",
                path.display()
            );
        }
        assert!(
            !text.contains("hf_"),
            "`hf_` gate broken in {}:\n{text}",
            path.display()
        );
        assert!(
            !text.contains("sk-"),
            "`sk-` gate broken in {}:\n{text}",
            path.display()
        );
    }
}

/// Canary of the no-subscriber fallback.
const FALLBACK_TOKEN: &str = "hf_fallbackLeak9Qz4Tb7Rm1Xw5Kp2";
const FALLBACK_CHILD: &str = "TEPOCHCALLI_LOG_FALLBACK_CHILD";
const FALLBACK_FILTER: &str = "fallback_sin_subscriber_redacta_el_hf_del_hijo";

/// P1: with `init_logging` failed (`XDG_STATE_HOME` points to a file, so
/// `<base>/tepochcalli` cannot be created) the screen fallback paints
/// the line through `scrub_now`: the `hf_` comes out `[redacted]`. The child is the test
/// binary itself (no TTY, `ActiveOutput` with no bar).
#[test]
fn fallback_sin_subscriber_redacta_el_hf_del_hijo() {
    if std::env::var_os(FALLBACK_CHILD).is_some() {
        use tepochcalli::ports::{
            current_live_output, emit_milestone, emit_progress, ProgressSpec, Ui,
        };

        let guard = tepochcalli::adapters::logging::init_logging();
        assert!(
            guard.is_none(),
            "the unwritable state dir does not initialize"
        );
        assert!(
            !tepochcalli::adapters::logging::logging_active(),
            "no active subscriber"
        );
        let spec = ProgressSpec {
            title: "fallback".to_string(),
            steps: 1,
            eta: None,
            stage: None,
            header: None,
            banner: "",
        };
        tepochcalli::adapters::TtyUi.run_stages(
            &spec,
            &tepochcalli::domain::CancelToken::new(),
            &mut |_progress| {
                let live = current_live_output().expect("run_stages publica salida viva");
                live.log(&format!("child log {FALLBACK_TOKEN}"));
                live.milestone(&format!("child milestone {FALLBACK_TOKEN}"), Duration::ZERO);
                // After the milestone: `milestone` clears the live line and the
                // observer only paints it if it is still set at close.
                live.progress(&format!("child tqdm {FALLBACK_TOKEN} 43%"));
            },
        );
        emit_progress(&format!("emit progress {FALLBACK_TOKEN}"));
        emit_milestone(&format!("emit milestone {FALLBACK_TOKEN}"), Duration::ZERO);
        return;
    }

    let state = tempfile::tempdir().expect("state fixture");
    let blocker = state.path().join("blocker");
    std::fs::write(&blocker, b"file, not a directory").expect("blocker fixture");
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([FALLBACK_FILTER, "--exact", "--nocapture"])
        .env(FALLBACK_CHILD, "1")
        .env("XDG_STATE_HOME", &blocker)
        .env("LOCALAPPDATA", &blocker)
        .env_remove("TEPOCHCALLI_LOG")
        .env_remove("RUST_LOG")
        .stdin(Stdio::null())
        .output()
        .expect("spawn child test");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "the test child failed:\n{stderr}");
    assert!(
        stderr.contains("[redacted]"),
        "the fallback went through the redactor:\n{stderr}"
    );
    assert!(
        !stderr.contains(FALLBACK_TOKEN) && !stderr.contains("hf_"),
        "the `hf_` does not come out literal:\n{stderr}"
    );
}

/// (a) `TEPOCHCALLI_LOG=debug` beats `RUST_LOG=error`: the real trail of the
/// binary does carry DEBUG lines (ureq's HTTP attempts via the bridge
/// `log`→`tracing`).
#[test]
fn precedencia_de_nivel_tepochcalli_log_debug_vence_a_rust_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        Some("debug"),
        Some("error"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 must fail against the dead proxy:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        trail.contains(DEBUG_LINE),
        "TEPOCHCALLI_LOG=debug opens the level in the trail:\n{trail}"
    );
    assert!(!logs_under(state.path()).is_empty(), "run-<pid>.log");
}

/// (b) `TEPOCHCALLI_LOG=error` beats `RUST_LOG=debug`: neither the trail nor the
/// file carry DEBUG lines (the file was written — direct milestones).
#[test]
fn precedencia_de_nivel_tepochcalli_log_error_vence_a_rust_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        Some("error"),
        Some("debug"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 must fail against the dead proxy:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        !trail.contains(DEBUG_LINE),
        "TEPOCHCALLI_LOG=error wins over RUST_LOG=debug in the trail:\n{trail}"
    );
    let logs = logs_under(state.path());
    assert!(!logs.is_empty(), "the install debuts its run-<pid>.log");
    for (path, text) in read_all(&logs) {
        assert!(
            text.contains("install start"),
            "the file was written: {}\n{text}",
            path.display()
        );
        assert!(
            !text.contains(DEBUG_LINE),
            "TEPOCHCALLI_LOG=error wins in the file {}: {text}",
            path.display()
        );
    }
}

/// (c) With no `TEPOCHCALLI_LOG`, `RUST_LOG=debug` does rule: the second rule of
/// the precedence is seen in the real trail, not only in the pure function.
#[test]
fn precedencia_de_nivel_rust_log_abre_el_nivel_sin_tepochcalli_log() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(
        state.path(),
        payload.path(),
        vault.path(),
        None,
        Some("debug"),
    );
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 must fail against the dead proxy:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        trail.contains(DEBUG_LINE),
        "RUST_LOG=debug opens the level when there is no TEPOCHCALLI:\n{trail}"
    );
    assert!(!logs_under(state.path()).is_empty(), "run-<pid>.log");
}

/// (d) With no variable the beta default (`tepochcalli=debug`) is
/// SCOPED: trail and file carry the milestones, but no DEBUG foreign to the
/// crate — the `default_level_name` comment measured in a real process.
#[test]
fn precedencia_de_nivel_sin_variables_el_default_beta_es_cerrado() {
    let state = tempfile::tempdir().expect("state fixture");
    let vault = tempfile::tempdir().expect("vault fixture");
    let payload = tempfile::tempdir().expect("payload fixture");
    let out = install_dead_proxy(state.path(), payload.path(), vault.path(), None, None);
    assert_eq!(
        out.status.code(),
        Some(20),
        "I4 must fail against the dead proxy:\n{}",
        stderr_text(&out)
    );
    let trail = stderr_text(&out);
    assert!(
        !trail.contains(DEBUG_LINE),
        "the scoped beta default lets no foreign DEBUG through:\n{trail}"
    );
    let logs = logs_under(state.path());
    assert!(!logs.is_empty(), "the install debuts its run-<pid>.log");
    for (path, text) in read_all(&logs) {
        assert!(
            text.contains("install start"),
            "the file was written: {}\n{text}",
            path.display()
        );
        assert!(
            !text.contains(DEBUG_LINE),
            "the file also carries no foreign DEBUG {}: {text}",
            path.display()
        );
    }
}
