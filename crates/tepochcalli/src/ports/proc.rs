//! `CommandRunner`: run a subprocess with explicit `cwd` + `env`.

use std::path::Path;
use std::time::Duration;

use crate::domain::{CancelToken, WizardError};

/// Captured child output (status code kept as `i32`, as the OS reports it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Process exit status.
    pub status: i32,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
}

/// Runs external commands (`uv`, `python -m tepochcalli_flow`, …). Never `shell =
/// true`: the program path is always explicit. The child stderr is forwarded live
/// to the active live output ([`crate::ports::LiveOutput`]); the `CommandOutput`
/// preserves the full text.
pub trait CommandRunner {
    /// Run `program` with `args` in `cwd` and the given extra `env` pairs.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> Result<CommandOutput, WizardError>;

    /// Run with a hard term (L3-6): a hanging child is KILLED and the result is
    /// the typed `PhaseFailed` — never an eternal hanging installer. Default =
    /// no deadline: spawns without risk of hang remain as they are.
    fn run_with_timeout(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<CommandOutput, WizardError> {
        let _ = timeout;
        self.run(program, args, cwd, env)
    }

    /// Like `run_with_timeout`, but honors `cancel` (R-offline-2): token
    /// already fired ⇒ `UserAborted` without spawn; the real runner also
    /// kills the child halfway through. Default: preflight only.
    fn run_cancellable(
        &self,
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &[(&str, &str)],
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<CommandOutput, WizardError> {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        self.run_with_timeout(program, args, cwd, env, timeout)
    }
}
