//! `HttpClient`: fetch bytes and download assets with SHA-256 verification.

use std::path::Path;
use std::time::Duration;

use crate::domain::{CancelToken, WizardError};

/// API probe POST transport (beta.17): HTTP status travels on `Ok` to
/// classify the cause on the caller; The `Err` only separates the expired
/// deadline from the downed network — it never contains URLs with
/// passwords, bodies or messages from the provider (nothing to filter by
/// construction).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpPostError {
    /// The time budget expired midway through the call.
    Timeout,
    /// DNS/connection/TLS/reset: no usable response.
    Network,
}

/// Network access (release payload, `uv` binary, HF API estimates).
/// The `--offline` path (T14) bypasses this port entirely.
pub trait HttpClient {
    /// GET `url` fully into memory.
    fn get(&self, url: &str) -> Result<Vec<u8>, WizardError>;
    /// Same as `get` but with a short, fail-fast budget for a UI preview
    /// (HF metadata shown before the user confirms). Defaults to `get`.
    fn get_bounded(&self, url: &str) -> Result<Vec<u8>, WizardError> {
        self.get(url)
    }
    /// Download `url` to `dest`, failing unless its SHA-256 matches.
    fn download(&self, url: &str, dest: &Path, expected_sha256: &str) -> Result<(), WizardError>;
    /// Same as `download`, but honors shared cancellation (T2): token fired
    /// ⇒ `UserAborted` without writing the destination. The default checks
    /// the token before delegating; the current adapter also polls during
    /// the transfer, just like `CommandRunner::run_cancellable`.
    fn download_cancellable(
        &self,
        url: &str,
        dest: &Path,
        expected_sha256: &str,
        cancel: &CancelToken,
    ) -> Result<(), WizardError> {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        self.download(url, dest, expected_sha256)
    }
    /// R-offline-1: fail-fast reachability probe BEFORE the first write.
    /// `Ok(())` = the host responded (any HTTP status counts, including 404: the
    /// question is "is there a network?", not "does the asset exist?").
    /// Transport failure ⇒ `NetDownload`.
    fn probe(&self, url: &str) -> Result<(), WizardError>;
    /// POST JSON minimum from manual API probe (beta.17, F1.3): returns
    /// `(status, body)` without converting status to error — classifying is
    /// the caller's job. The bearer travels alone at the head, in memory.
    /// Default conservative `Network` for fakes that do not model the probe.
    fn post_bearer_json(
        &self,
        _url: &str,
        _bearer: &str,
        _body: &str,
        _timeout: Duration,
    ) -> Result<(u16, Vec<u8>), HttpPostError> {
        Err(HttpPostError::Network)
    }
}
