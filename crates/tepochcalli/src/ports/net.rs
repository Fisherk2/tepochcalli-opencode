//! `HttpClient`: fetch bytes and download assets with SHA-256 verification.

use std::path::Path;
use std::time::Duration;

use crate::domain::{CancelToken, WizardError};

/// Transporte del POST del probe de API (beta.17): el status HTTP viaja en
/// el `Ok` para clasificar la causa en el llamador; el `Err` separa solo
/// plazo vencido de red caída — jamás lleva URLs con clave, cuerpos ni
/// mensajes del proveedor (nada que filtrar por construcción).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpPostError {
    /// El presupuesto de tiempo venció a mitad de la llamada.
    Timeout,
    /// DNS/conexión/TLS/reset: no hubo respuesta utilizable.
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
    /// POST JSON mínimo del probe manual de API (beta.17, F1.3): devuelve
    /// `(status, cuerpo)` sin convertir el status en error — clasificar es
    /// trabajo del llamador. El bearer viaja solo en la cabecera, en memoria.
    /// Default conservador `Network` para los fakes que no modelan el probe.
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
