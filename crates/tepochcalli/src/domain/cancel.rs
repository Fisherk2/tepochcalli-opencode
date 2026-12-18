//! R-offline-2: Cancel signal shared between the UI and the runner.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::error::WizardError;

/// Clonable token: Triggered by the UI and polled by the runner. `Default` =
/// live.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Idempotent: Multiple calls (button + Ctrl+C) are the same trigger.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Decides whether an exit code should compensate. A 41 (cancel) only
    /// compensates if the run left phase WRITES (`wrote`: stage marker or artifact
    /// that the snapshot did not have) or if SIGINT fired the token in the middle
    /// of a phase. An Esc that returns from a prompt without having written (V-05,
    /// V-10/V-11) returns 41 without rollback. The other faults compensate.
    #[must_use]
    pub fn should_compensate(&self, code: u8, wrote: bool) -> bool {
        let aborted = WizardError::UserAborted.exit_code();
        code != 0 && (code != aborted || wrote || self.is_cancelled())
    }
}

#[cfg(test)]
mod tests {
    use super::CancelToken;

    /// `Default` = vivo; `cancel()` es idempotente y el clon comparte el
    /// disparo (la UI cancela, el runner sondea otra copia del mismo token).
    #[test]
    fn token_is_born_alive_and_cancels_through_clones() {
        let token = CancelToken::new();
        let arm = token.clone();
        assert!(!token.is_cancelled(), "un token nuevo está vivo");
        arm.cancel();
        assert!(token.is_cancelled(), "el clon comparte el disparo");
        token.cancel();
        assert!(arm.is_cancelled(), "cancelar dos veces es el mismo disparo");
    }
}
