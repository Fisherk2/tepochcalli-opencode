//! `HttpClient`: fetch bytes and download assets with SHA-256 verification.

use std::path::Path;

use crate::domain::{CancelToken, WizardError};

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
    /// Igual que `download`, pero honra la cancelación compartida (T2):
    /// token disparado ⇒ `UserAborted` sin escribir el destino. El default
    /// comprueba el token antes de delegar; el adaptante real sondea también
    /// durante la transferencia, igual que `CommandRunner::run_cancellable`.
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
    /// R-offline-1: sonda fail-fast de alcanzabilidad ANTES del primer write.
    /// `Ok(())` = el host respondió (cualquier status HTTP cuenta, 404 incluido:
    /// la pregunta es «¿hay red?», no «¿existe el asset?»). Fallo de transporte
    /// ⇒ `NetDownload`.
    fn probe(&self, url: &str) -> Result<(), WizardError>;
}
