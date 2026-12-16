//! `uv` bootstrap spike: download the official release binary with SHA-256
//! verification. Never executes remote scripts (`install.sh`/`install.ps1`):
//! only released artifacts with checksums (OM-5).

use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::domain::CancelToken;

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("checksum mismatch for {url}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        url: String,
        expected: String,
        actual: String,
    },
    #[error("bad sha256 hex (want 64 hex chars)")]
    BadChecksumFormat,
    /// Transfer over the defensive cap (`MAX_TRANSFER_BYTES`): a hostile
    /// server cannot dictate allocation (payload real tens de MB).
    #[error("transfer of {url} exceeds the {max_bytes}-byte cap")]
    TooLarge { url: String, max_bytes: u64 },
    /// Cancelación del usuario (mismo significado que en `CommandRunner`).
    #[error("download cancelled")]
    Cancelled,
    #[error(transparent)]
    Http(#[from] ureq::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub struct UvAsset {
    pub os: &'static str,
    pub arch: &'static str,
    pub filename: &'static str,
    pub sha256_hex: &'static str,
}

/// Official release base (astral-sh/uv GitHub releases, no remote scripts).
pub const UV_RELEASE_BASE: &str = "https://github.com/astral-sh/uv/releases/download";

/// Pinned `uv` (repo canonical: Justfile + `ci.yml` pin **0.13.16**).
pub const UV_VERSION: &str = "0.13.16";

pub const UV_ASSETS: &[UvAsset] = &[
    UvAsset {
        os: "linux",
        arch: "x86_64",
        filename: "uv-x86_64-unknown-linux-gnu.tar.gz",
        sha256_hex: "26978cb79bfc8ce241cbe9d991003bd83a261c4e585d54c8a02901ee4783f806",
    },
    UvAsset {
        os: "linux",
        arch: "aarch64",
        filename: "uv-aarch64-unknown-linux-gnu.tar.gz",
        sha256_hex: "749fd234af76f25cbcce0d2d2e9be86e3c0d66fbfe41d8154f29f29b9face1fe",
    },
    UvAsset {
        os: "macos",
        arch: "x86_64",
        filename: "uv-x86_64-apple-darwin.tar.gz",
        sha256_hex: "e76e05d64074f93886ea529d35cbadea6e416761c901912ccf2e921529b51ef2",
    },
    UvAsset {
        os: "macos",
        arch: "aarch64",
        filename: "uv-aarch64-apple-darwin.tar.gz",
        sha256_hex: "6705a3fdf9d789910aeb02bcd0b5aa865c62e7a524c5ef997599f263d98ec94c",
    },
    UvAsset {
        os: "windows",
        arch: "x86_64",
        filename: "uv-x86_64-pc-windows-msvc.zip",
        sha256_hex: "340717c4fb84fe07e4ffe8fa44c2108626992f7a0c8607dfe780ff7cb915c351",
    },
];

/// Asset for an explicit platform pair (test seam; production passes the
/// build's own `std::env::consts` values via [`uv_asset_for_current_platform`]).
#[must_use]
pub fn uv_asset_for(os: &str, arch: &str) -> Option<&'static UvAsset> {
    UV_ASSETS.iter().find(|a| a.os == os && a.arch == arch)
}

/// Asset matching this build's platform, if the table covers it.
#[must_use]
pub fn uv_asset_for_current_platform() -> Option<&'static UvAsset> {
    uv_asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// Release download URL for `asset` (pinned version, official release).
#[must_use]
pub fn uv_download_url(asset: &UvAsset) -> String {
    format!("{UV_RELEASE_BASE}/{UV_VERSION}/{}", asset.filename)
}

fn decode_sha256(hex: &str) -> Result<[u8; 32], FetchError> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(FetchError::BadChecksumFormat);
    }
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
        let s = std::str::from_utf8(chunk).map_err(|_| FetchError::BadChecksumFormat)?;
        out[i] = u8::from_str_radix(s, 16).map_err(|_| FetchError::BadChecksumFormat)?;
    }
    Ok(out)
}

/// Cap de la transferencia verificada (payload/`uv`): los assets reales
/// suman decenas de MB; 2 GiB deja margen x10 por cannon. Guarda de bomba:
/// un servidor hostil no dicta la asignación (L2-2).
pub const MAX_TRANSFER_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Budget para recibir las cabeceras de respuesta (ureq
/// `timeout_recv_response`, verificado en ureq-3.5.0 `src/config.rs`). Deja de
/// aplicarse en cuanto llegan las cabeceras: el body ya no lo acota, así que
/// enlaces lentos no abortan a mitad de la descarga de decenas de MB.
const TIMEOUT_RECV_RESPONSE: Duration = Duration::from_secs(60);

/// Watchdog de inactividad por lectura (ureq `timeout_per_read`, verificado en
/// ureq-3.5.0 `src/config.rs`): se reinicia en cada transporte-read, de modo
/// que solo corta un stream estancado/infinito (la protección que motivaba el
/// `timeout_global`), no un cuerpo grande que baja lento pero avanza.
const TIMEOUT_PER_READ: Duration = Duration::from_secs(120);

/// Budget para establecer la conexión (ureq `timeout_connect`, verificado en
/// ureq-3.5.0 `src/config.rs`): ni `recv_response` ni `per_read` cubren DNS ni
/// TCP-connect, y el `timeout_global` retirado sí lo cubría.
const TIMEOUT_CONNECT: Duration = Duration::from_secs(60);

/// GET `url`, verify SHA-256, then write `dest`. The file is written ONLY
/// after the hash matches, so a corrupt download never lands on disk.
/// Redirects follow the client's bounded default; never runs scripts.
pub fn fetch_verified(
    url: &str,
    dest: &Path,
    expected_sha256_hex: &str,
    cancel: Option<&CancelToken>,
) -> Result<(), FetchError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(FetchError::Cancelled);
    }
    let expected = decode_sha256(expected_sha256_hex)?;
    // Sin `timeout_global`: ese budget cubría TODO incluido leer el body,
    // así que un enlace <17 MB/s abortaba a mitad del payload (cap 2 GiB /
    // 120 s). Los tres budgets de arriba acotan cabeceras, conexión y
    // estancamiento, no la duración total del cuerpo.
    let config = ureq::Agent::config_builder()
        .timeout_recv_response(Some(TIMEOUT_RECV_RESPONSE))
        .timeout_per_read(Some(TIMEOUT_PER_READ))
        .timeout_connect(Some(TIMEOUT_CONNECT))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent.get(url).call()?;
    // Lectura por chunks con abort al vencer el cap: un cuerpo que miente
    // (o traita stream infinito) aborta sin componer una asignación del cap.
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1 << 16];
    let mut body = response.body_mut().as_reader();
    loop {
        let n = body.read(&mut chunk)?;
        // shortcut: se sondea por chunk leído; una conexión que no entrega
        // ningún byte aguanta el timeout de cabeceras/lectura. Para abortar
        // ese caso haría falta un watcher de socket.
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(FetchError::Cancelled);
        }
        if n == 0 {
            break;
        }
        if bytes.len() as u64 + n as u64 > MAX_TRANSFER_BYTES {
            return Err(FetchError::TooLarge {
                url: url.to_string(),
                max_bytes: MAX_TRANSFER_BYTES,
            });
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    let digest = Sha256::digest(&bytes);
    if digest[..] != expected {
        return Err(FetchError::ChecksumMismatch {
            url: url.to_string(),
            expected: expected_sha256_hex.to_string(),
            actual: digest.iter().map(|b| format!("{b:02x}")).collect(),
        });
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, &bytes)?;
    Ok(())
}
