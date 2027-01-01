//! Shared flow-CLI subprocess trunk: every stage that talks to
//! `tepochcalli_flow` (I5 gate and the metadata probe) agrees here (was:
//! five hand-copied interpreter/env/status blocks — H1: only the retired
//! swap and phase7 carried the interpreter guard). I1 no longer spawns
//! Python at all.
//!
//! The caller keeps its parser and its locals; only the spawn trunk is
//! shared. `HF_TOKEN` travels only in the child env, never logged.

use std::path::Path;

use crate::domain::error::{stash_phase_detail, stash_timeout_stderr, status_label};
use crate::domain::{CancelToken, WizardError};
use crate::ports::{CommandOutput, CommandRunner};

use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};

/// Model cache dir, sandboxed under the vault via `HF_HOME` (shared by the
/// I2 download, I5 gate and C2 download: fetched once, reused every pass).
/// `pub(super)`: I2 derives the stable path of the snapshot from here.
pub(super) const MODELS_DIR: &str = "models";

/// Thread deadlines (L3-6): the gate measures RSS from an embed (generous:
/// model download included); repo metadata probe (without weights) is a short
/// call (120 s). A crash crash kills typing, the installer never hangs.
///
/// Gate default 1800 s (S2, beta.11 evidence on NTFS/fuseblk): A cold run
/// died at 900 s without a single line of child progress; the imports ML
/// phase alone measured 269.4 s hot and the import-check 175.3 s cold /
/// 60.4 s hot — 900 s does not cover the cold start.
pub(super) const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1800);

/// Reserved status in `CommandOutput` for a timeout verdict delivered by a
/// `CommandRunner` (the actual adapter delivers `Err(Timeout)` and the double
/// simulates it here): it is never a flow exit code.
pub(super) const TIMEOUT_STATUS: i32 = i32::MIN;
pub(super) const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Effective time of the metadata probe (ADR-020 §4.4): the production
/// default, unless `TEPOCHCALLI_PROBE_TIMEOUT_SECS` raises it — in fuseblk
/// the complete suite stretched the cold imports above 120 s and the gate was
/// red due to latency, not due to wiring. Invalid values or 0 fall to the
/// default.
pub(super) fn probe_timeout() -> std::time::Duration {
    std::env::var("TEPOCHCALLI_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map_or(PROBE_TIMEOUT, std::time::Duration::from_secs)
}

/// Effective time of the `embed-check` gate (S2): the production default
/// ([`GATE_TIMEOUT`], 1800 s), unless raised/lowered by
/// `TEPOCHCALLI_GATE_TIMEOUT_SECS` — same pattern as the probe. Invalid
/// or 0 ⇒ default.
pub(super) fn gate_timeout() -> std::time::Duration {
    std::env::var("TEPOCHCALLI_GATE_TIMEOUT_SECS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .filter(|secs| *secs > 0)
        .map_or(GATE_TIMEOUT, std::time::Duration::from_secs)
}

/// Run the vault venv interpreter with its model-cache sandbox and the
/// caller's argv. A vault without the interpreter means I4 never ran: typed
/// `Internal`, never a spawn attempt. A non-zero child status is
/// `PhaseFailed`; the caller owns parsing the stdout payload.
pub(super) fn run_flow_cli(
    proc: &dyn CommandRunner,
    vault: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
    token: Option<&str>,
    cancel: Option<&CancelToken>,
    timeout: std::time::Duration,
) -> Result<CommandOutput, WizardError> {
    // shortcut: a vault without the venv interpreter means I4 never ran;
    // same class as I4's missing-`uv` check (typed, never a spawn attempt).
    let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
    if !python.is_file() {
        return Err(WizardError::Internal);
    }
    let models = vault
        .join(RUNTIME_DIR)
        .join(MODELS_DIR)
        .to_string_lossy()
        .into_owned();
    let program = python.to_str().ok_or(WizardError::Internal)?.to_string();
    let mut env: Vec<(&str, &str)> = vec![
        ("HF_HOME", &models),
        ("SENTENCE_TRANSFORMERS_HOME", &models),
    ];
    env.extend_from_slice(extra_env);
    if let Some(secret) = token {
        // shortcut: the token travels only in the child env (T11g redacts all
        // UI/log surfaces; a generic env-scrubber is T15 scope).
        env.push(("HF_TOKEN", secret));
    }
    let result = match cancel {
        Some(cancel) => proc.run_cancellable(&program, args, vault, &env, timeout, cancel),
        None => proc.run_with_timeout(&program, args, vault, &env, timeout),
    };
    let out = match result {
        Ok(out) => out,
        // The adapter has already typed the expired deadline: never set it to
        // PhaseFailed.
        Err(WizardError::Timeout) => return Err(WizardError::Timeout),
        Err(err) => return Err(err),
    };
    if out.status == TIMEOUT_STATUS {
        // The gate's live stderr crosses the port at `CommandOutput`.
        stash_timeout_stderr(out.stderr);
        return Err(WizardError::Timeout);
    }
    if out.status != 0 {
        // The current status and queue of the stderr travel to the panel
        // (T15): without them, a Python traceback or an OOM looked like a
        // silent 42.
        stash_phase_detail(status_label(out.status), &out.stderr);
        return Err(WizardError::PhaseFailed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    type Script = VecDeque<Result<CommandOutput, WizardError>>;
    type RecordedCall = (String, Vec<String>, Vec<(String, String)>);

    struct RecordingProc {
        calls: RefCell<Vec<RecordedCall>>,
        script: RefCell<Script>,
    }

    impl CommandRunner for RecordingProc {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            _cwd: &Path,
            env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            self.calls.borrow_mut().push((
                program.to_string(),
                args.iter().map(ToString::to_string).collect(),
                env.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ));
            self.script
                .borrow_mut()
                .pop_front()
                .unwrap_or(Err(WizardError::Internal))
        }
    }

    fn out() -> CommandOutput {
        CommandOutput {
            status: 0,
            stdout: "{\"ok\":true}".to_string(),
            stderr: String::new(),
        }
    }

    fn fake_venv(vault: &Path) {
        let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
        if let Some(parent) = python.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                panic!("venv fixture: {err}");
            }
        }
        if let Err(err) = std::fs::write(&python, b"fake-python") {
            panic!("python fixture: {err}");
        }
    }

    fn proc_with(script: Script) -> RecordingProc {
        RecordingProc {
            calls: RefCell::new(Vec::new()),
            script: RefCell::new(script),
        }
    }

    #[test]
    fn run_flow_cli_sets_the_sandbox_and_the_token_in_child_env_only() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let proc = proc_with(VecDeque::from(vec![Ok(out())]));
        let got = run_flow_cli(
            &proc,
            vault.path(),
            &["-m", "tepochcalli_flow", "refresh"],
            &[],
            Some("hf-secret"),
            None,
            PROBE_TIMEOUT,
        );
        let got = match got {
            Ok(out) => out,
            Err(err) => panic!("cli run: {err:?}"),
        };
        assert_eq!(got.stdout, "{\"ok\":true}");
        let calls = proc.calls.borrow();
        assert_eq!(calls.len(), 1, "a single call");
        let (program, args, env) = &calls[0];
        let expected = venv_python(&vault.path().join(RUNTIME_DIR).join(VENV_DIR_NAME));
        let expected_path = match expected.to_str() {
            Some(path) => path.to_string(),
            None => panic!("venv path utf-8"),
        };
        assert_eq!(program, &expected_path, "program = venv interpreter");
        assert_eq!(
            args.iter().map(String::as_str).collect::<Vec<_>>(),
            ["-m", "tepochcalli_flow", "refresh"]
        );
        for key in ["HF_HOME", "SENTENCE_TRANSFORMERS_HOME"] {
            let value = match env
                .iter()
                .find_map(|(k, v)| (k == key).then_some(v.as_str()))
            {
                Some(value) => value,
                None => panic!("the child's env carries {key}: {env:?}"),
            };
            assert!(
                value.ends_with("/models") || value.ends_with("\\models"),
                "the sandbox points to the vault's models/: {env:?}"
            );
        }
        let token = match env
            .iter()
            .find_map(|(k, v)| (k == "HF_TOKEN").then_some(v.as_str()))
        {
            Some(token) => token,
            None => panic!("HF_TOKEN in the child's env: {env:?}"),
        };
        assert_eq!(token, "hf-secret");
        // The token travels only in the child's env: never in argv nor program.
        assert!(!program.contains("hf-secret"));
        assert!(!args.iter().any(|arg| arg.contains("hf-secret")));
    }

    #[test]
    fn missing_interpreter_is_internal_without_any_spawn() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        let proc = proc_with(VecDeque::from(vec![Ok(out())]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-m", "tepochcalli_flow"],
                &[],
                None,
                None,
                PROBE_TIMEOUT,
            ),
            Err(WizardError::Internal)
        );
        assert!(proc.calls.borrow().is_empty(), "no spawn without a venv");
    }

    #[test]
    fn timeout_gate_devuelve_46_y_conserva_stderr_del_gate() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        // The gate left its real verdict before exhausting the deadline (T18).
        let gate = "{\"ok\":false,\"error_code\":\"E_GATE_TIMEOUT\",\"detail\":\"hf_xet: connection reset\"}";
        let _ = crate::application::flow_contract::parse_gate(gate).expect_err("gate rechazado");
        // The watcher exhausts the deadline: live stderr travels in the CommandOutput
        // with the reserved status, it is not lost in the kill.
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: i32::MIN,
            stdout: String::new(),
            stderr: "hf_xet: connection reset".to_string(),
        })]));
        let err = run_flow_cli(
            &proc,
            vault.path(),
            &["-m", "tepochcalli_flow", "embed-check", "--model", "m"],
            &[],
            None,
            None,
            GATE_TIMEOUT,
        )
        .expect_err("the expired deadline is a typed error");
        assert_eq!(
            std::time::Duration::from_secs(1800),
            GATE_TIMEOUT,
            "gate deadline covering cold start on NTFS + download"
        );
        assert_eq!(err.exit_code(), 46, "typed timeout, not PhaseFailed");
        assert!(
            !err.to_string().contains("compensated"),
            "with no cause flattening: {err}"
        );
        let stderr = crate::domain::error::take_timeout_stderr().expect("expired gate's stderr");
        assert!(
            stderr.contains("hf_xet: connection reset"),
            "live stderr in the carrier: {stderr}"
        );
        let cause = crate::application::take_gate_cause()
            .expect("the gate's real cause survives the timeout");
        assert!(
            cause.context().contains("hf_xet: connection reset"),
            "live stderr in the panel: {}",
            cause.context()
        );
    }

    #[test]
    fn non_zero_status_is_phase_failed_and_extra_env_reaches_the_child() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let _ = crate::domain::error::take_phase_detail();
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: 3,
            stdout: String::new(),
            stderr: "ModuleNotFoundError: torch".to_string(),
        })]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-c", "probe"],
                &[("TEPOCHCALLI_ROOT", ".")],
                None,
                None,
                PROBE_TIMEOUT,
            ),
            Err(WizardError::PhaseFailed)
        );
        // The real status and the stderr tail survive the `Copy` enum.
        let detail = crate::domain::error::take_phase_detail().expect("child's detail");
        assert_eq!(detail.status, "exit 3");
        assert!(
            detail.tail.contains("ModuleNotFoundError: torch"),
            "the panel receives the real cause: {detail:?}"
        );
        let calls = proc.calls.borrow();
        assert_eq!(calls.len(), 1, "a single call");
        let (_, _, env) = &calls[0];
        let root = match env
            .iter()
            .find_map(|(k, v)| (k == "TEPOCHCALLI_ROOT").then_some(v.as_str()))
        {
            Some(root) => root,
            None => panic!("TEPOCHCALLI_ROOT of the extra_env: {env:?}"),
        };
        assert_eq!(root, ".");
        assert!(
            env.iter().all(|(k, _)| k != "HF_TOKEN"),
            "with no token: {env:?}"
        );
    }

    /// OOM (`SIGKILL`, `status.code() == None` → `-1` in the port): the panel
    /// must say signal, never an invented exit code.
    #[test]
    fn a_signal_death_is_labelled_as_a_signal_not_an_exit_code() {
        let vault = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(err) => panic!("tempdir: {err}"),
        };
        fake_venv(vault.path());
        let proc = proc_with(VecDeque::from(vec![Ok(CommandOutput {
            status: -1,
            stdout: String::new(),
            stderr: "Killed".to_string(),
        })]));
        assert_eq!(
            run_flow_cli(
                &proc,
                vault.path(),
                &["-m", "tepochcalli_flow", "refresh"],
                &[],
                None,
                None,
                PROBE_TIMEOUT,
            ),
            Err(WizardError::PhaseFailed)
        );
        let detail = crate::domain::error::take_phase_detail().expect("child's detail");
        assert_eq!(detail.status, "killed by a signal (no exit code)");
        assert!(detail.tail.contains("Killed"), "{detail:?}");
    }

    /// Restores the variable upon drop: `set_var` mutates the whole test process.
    struct EnvGuard(&'static str, Option<std::ffi::OsString>);

    impl EnvGuard {
        fn set(key: &'static str, value: Option<&str>) -> Self {
            let previous = std::env::var_os(key);
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
            Self(key, previous)
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.1.take() {
                Some(value) => std::env::set_var(self.0, value),
                None => std::env::remove_var(self.0),
            }
        }
    }

    const PROBE_KEY: &str = "TEPOCHCALLI_PROBE_TIMEOUT_SECS";
    const GATE_KEY: &str = "TEPOCHCALLI_GATE_TIMEOUT_SECS";

    #[test]
    fn probe_timeout_defaults_to_120s_and_only_a_positive_int_overrides_it() {
        let unset = EnvGuard::set(PROBE_KEY, None);
        assert_eq!(probe_timeout(), PROBE_TIMEOUT, "production default");
        drop(unset);

        let valid = EnvGuard::set(PROBE_KEY, Some("300"));
        assert_eq!(probe_timeout(), std::time::Duration::from_secs(300));
        drop(valid);

        for bad in ["0", "soon", "-5", ""] {
            let guard = EnvGuard::set(PROBE_KEY, Some(bad));
            assert_eq!(probe_timeout(), PROBE_TIMEOUT, "invalid {bad:?}");
            drop(guard);
        }
    }

    #[test]
    fn gate_timeout_defaults_to_1800s_and_only_a_positive_int_overrides_it() {
        let unset = EnvGuard::set(GATE_KEY, None);
        assert_eq!(gate_timeout(), GATE_TIMEOUT, "production default");
        drop(unset);

        let valid = EnvGuard::set(GATE_KEY, Some("2400"));
        assert_eq!(gate_timeout(), std::time::Duration::from_secs(2400));
        drop(valid);

        for bad in ["0", "soon", "-5", ""] {
            let guard = EnvGuard::set(GATE_KEY, Some(bad));
            assert_eq!(gate_timeout(), GATE_TIMEOUT, "invalid {bad:?}");
            drop(guard);
        }
    }
}
