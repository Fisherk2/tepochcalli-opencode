//! Typed wizard failures → exit codes (plan §5.4) + MCP `E_*` (D27).
//!
//! Ranges are fixed by the spec; the exact number inside each range is the
//! wizard's documented choice. `e_star` maps a failure to its MCP-contract
//! equivalent where one exists, else `None`.

use std::cell::RefCell;

use thiserror::Error;

thread_local! {
    /// El stderr del gate que venció el plazo. `WizardError` es `Copy` y no
    /// puede portar un `String`: el adaptador lo deja aquí y `install` lo
    /// lee para el panel, igual que `GateCause` para el veredicto JSON.
    static LAST_TIMEOUT_STDERR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Veredicto crudo del último subproceso que falló: el status real y la
    /// cola de su stderr (un traceback de Python, un OOM sin código de
    /// salida). Mismo motivo que arriba: `WizardError` es `Copy`.
    static LAST_PHASE_DETAIL: RefCell<Option<PhaseDetail>> = const { RefCell::new(None) };
}

/// Guarda el stderr leído del subprocesso antes de matarlo por timeout.
pub fn stash_timeout_stderr(stderr: String) {
    LAST_TIMEOUT_STDERR.with(|cell| {
        *cell.borrow_mut() = Some(stderr);
    });
}

/// Toma y vacía el stderr del último timeout de esta hebra.
#[must_use]
pub fn take_timeout_stderr() -> Option<String> {
    LAST_TIMEOUT_STDERR.with(|cell| cell.borrow_mut().take())
}

/// Cola del subproceso que falló: 20 líneas y 4 KB como máximo, siempre el
/// final (donde vive el traceback, no el banner de import).
pub const DETAIL_TAIL_LINES: usize = 20;
pub const DETAIL_TAIL_CHARS: usize = 4096;

/// Veredicto crudo que el panel no puede reconstruir desde `WizardError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseDetail {
    /// `exit <code>` o `killed by a signal (no exit code)`.
    pub status: String,
    /// Últimas líneas del stderr del hijo (o un snippet del stdout ilegible).
    pub tail: String,
}

/// `CommandOutput::status` → etiqueta legible. Los dos adaptadores entregan
/// `-1` cuando el hijo murió sin código de salida (OOM/`SIGKILL`).
#[must_use]
pub fn status_label(status: i32) -> String {
    if status < 0 {
        "killed by a signal (no exit code)".to_string()
    } else {
        format!("exit {status}")
    }
}

/// Guarda el status y la cola de `text` para el panel de fallo.
pub fn stash_phase_detail(status: String, text: &str) {
    LAST_PHASE_DETAIL.with(|cell| {
        *cell.borrow_mut() = Some(PhaseDetail {
            status,
            tail: bounded_tail(text),
        });
    });
}

/// Toma y vacía el detalle del último subproceso fallido de esta hebra.
#[must_use]
pub fn take_phase_detail() -> Option<PhaseDetail> {
    LAST_PHASE_DETAIL.with(|cell| cell.borrow_mut().take())
}

/// Últimas [`DETAIL_TAIL_LINES`] líneas, recortadas a [`DETAIL_TAIL_CHARS`].
fn bounded_tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(DETAIL_TAIL_LINES);
    let joined = lines[start..].join("\n");
    let count = joined.chars().count();
    if count <= DETAIL_TAIL_CHARS {
        return joined;
    }
    joined.chars().skip(count - DETAIL_TAIL_CHARS).collect()
}

/// Every way the wizard can fail, with its exit code and `E_*` mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WizardError {
    /// RAM below the 8 GB minimum.
    #[error("insufficient RAM (need 8 GB)")]
    PrereqRam,
    /// Free disk below the 4 GB minimum.
    #[error("insufficient disk space (need 4 GB)")]
    PrereqDisk,
    /// OS/arch combination the wizard does not support.
    #[error("unsupported platform")]
    PrereqPlatform,
    /// Network fetch failed (payload, `uv` binary, model download).
    #[error("download failed")]
    NetDownload,
    /// `--offline` with nothing usable in the local cache.
    #[error("offline with empty cache")]
    OfflineNoCache,
    /// External API key rejected (menu path 4).
    #[error("API key rejected")]
    ApiAuth,
    /// Disk filled up mid-install.
    #[error("disk full")]
    DiskFull,
    /// OS refused a write the install needs.
    #[error("permission denied")]
    PermissionDenied,
    /// Release asset failed its SHA-256 check (or is unparseable).
    #[error("payload corrupt")]
    PayloadCorrupt,
    /// Free HF id is not an embedding model (menu gate, path 3).
    #[error("not an embedding model")]
    ModelInvalid,
    /// Model dims differ from the existing index (index_refresh guard).
    #[error("model/index dimension mismatch")]
    ModelMismatch,
    /// `embed-check` rejected the model while loading it. The real `error_code`
    /// and `detail` travel in the gate carrier, not in this `Copy` enum.
    #[error("model failed to load")]
    ModelLoadFailed,
    /// Gate plazo vencido (imports + descarga): el stderr real viaja en el
    /// portador `take_timeout_stderr`, no en este enum `Copy`.
    #[error("gate timeout after 900 s")]
    Timeout,
    /// A phase failed; whether its compensation ran is measured by the caller
    /// (`RollbackReport`), never claimed here.
    #[error("install phase failed")]
    PhaseFailed,
    /// Bug in the wizard itself (unreachable states, stub paths in T3).
    #[error("internal wizard error")]
    Internal,
    /// The user cancelled (Ctrl-C / declined a required confirm).
    #[error("cancelled by user")]
    UserAborted,
}

impl WizardError {
    /// Exit code: spec range per failure class, exact number documented here.
    #[must_use]
    pub fn exit_code(self) -> u8 {
        match self {
            // 10-19: prerequisites (§5.4).
            Self::PrereqRam => 10,
            Self::PrereqDisk => 11,
            Self::PrereqPlatform => 12,
            // 20-29: network/auth (§5.4; 21/22 pinned by the plan table).
            Self::NetDownload => 20,
            Self::OfflineNoCache => 21,
            Self::ApiAuth => 22,
            // 30-39: filesystem/asset (§5.4).
            Self::DiskFull => 30,
            Self::PermissionDenied => 31,
            Self::PayloadCorrupt => 32,
            // 40..=46: user cancel, model guards, timeout, phase, internal.
            Self::Internal => 40,
            Self::UserAborted => 41,
            Self::PhaseFailed => 42,
            Self::ModelInvalid => 43,
            Self::ModelMismatch => 44,
            Self::ModelLoadFailed => 45,
            Self::Timeout => 46,
        }
    }

    /// MCP-contract `E_*` equivalent where one exists (D27).
    #[must_use]
    pub fn e_star(self) -> Option<&'static str> {
        match self {
            Self::OfflineNoCache => Some("E_OFFLINE_NO_CACHE"),
            Self::ApiAuth => Some("E_API_AUTH"),
            Self::ModelInvalid => Some("E_MODEL_INVALID"),
            Self::ModelMismatch => Some("E_MODEL_MISMATCH"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    //! Tier 1: this table is what the network tests, the failure panel and the
    //! FTR quote; a copy-paste slip between two variants is a wrong diagnosis
    //! shown to the user, so every row is pinned here.

    use super::WizardError;

    /// One row per variant. Not derived from the enum: the point is to pin the
    /// number a user sees, not to restate the `match`.
    const EXIT_CODES: [(WizardError, u8); 16] = [
        (WizardError::PrereqRam, 10),
        (WizardError::PrereqDisk, 11),
        (WizardError::PrereqPlatform, 12),
        (WizardError::NetDownload, 20),
        (WizardError::OfflineNoCache, 21),
        (WizardError::ApiAuth, 22),
        (WizardError::DiskFull, 30),
        (WizardError::PermissionDenied, 31),
        (WizardError::PayloadCorrupt, 32),
        (WizardError::Internal, 40),
        (WizardError::UserAborted, 41),
        (WizardError::PhaseFailed, 42),
        (WizardError::ModelInvalid, 43),
        (WizardError::ModelMismatch, 44),
        (WizardError::ModelLoadFailed, 45),
        (WizardError::Timeout, 46),
    ];

    /// The bands as documented on the enum itself. No wildcard arm: a new
    /// variant breaks this compile instead of silently escaping the tables.
    fn documented_band(error: WizardError) -> std::ops::RangeInclusive<u8> {
        match error {
            WizardError::PrereqRam | WizardError::PrereqDisk | WizardError::PrereqPlatform => {
                10..=19
            }
            WizardError::NetDownload | WizardError::OfflineNoCache | WizardError::ApiAuth => {
                20..=29
            }
            WizardError::DiskFull | WizardError::PermissionDenied | WizardError::PayloadCorrupt => {
                30..=39
            }
            WizardError::Internal
            | WizardError::UserAborted
            | WizardError::PhaseFailed
            | WizardError::ModelInvalid
            | WizardError::ModelMismatch
            | WizardError::ModelLoadFailed
            | WizardError::Timeout => 40..=u8::MAX,
        }
    }

    #[test]
    fn exit_code_table_is_pinned_per_variant() {
        assert_eq!(EXIT_CODES.len(), 16, "one row per variant");
        for (error, code) in EXIT_CODES {
            assert_eq!(error.exit_code(), code, "{error:?} exit code");
        }
        // The two numbers §5.4 pins explicitly.
        assert_eq!(WizardError::OfflineNoCache.exit_code(), 21);
        assert_eq!(WizardError::ApiAuth.exit_code(), 22);
    }

    #[test]
    fn exit_codes_are_unique() {
        // Two variants sharing a code means one of them was copy-pasted and
        // never reviewed: `main` cannot tell the failures apart.
        for (index, (left, left_code)) in EXIT_CODES.iter().enumerate() {
            for (right, right_code) in &EXIT_CODES[index + 1..] {
                assert_ne!(
                    left_code, right_code,
                    "{left:?} and {right:?} share exit code {left_code}"
                );
            }
        }
    }

    #[test]
    fn every_exit_code_falls_in_its_documented_band() {
        for (error, code) in EXIT_CODES {
            let band = documented_band(error);
            assert!(
                band.contains(&code),
                "{error:?} exits {code}, outside its documented band {band:?}"
            );
        }
    }

    #[test]
    fn e_star_table_is_pinned_per_variant() {
        let expected: [(WizardError, Option<&str>); 16] = [
            (WizardError::PrereqRam, None),
            (WizardError::PrereqDisk, None),
            (WizardError::PrereqPlatform, None),
            (WizardError::NetDownload, None),
            (WizardError::OfflineNoCache, Some("E_OFFLINE_NO_CACHE")),
            (WizardError::ApiAuth, Some("E_API_AUTH")),
            (WizardError::DiskFull, None),
            (WizardError::PermissionDenied, None),
            (WizardError::PayloadCorrupt, None),
            (WizardError::Internal, None),
            (WizardError::UserAborted, None),
            (WizardError::PhaseFailed, None),
            (WizardError::ModelInvalid, Some("E_MODEL_INVALID")),
            (WizardError::ModelMismatch, Some("E_MODEL_MISMATCH")),
            // El gate informa su código en el portador, no en el enum `Copy`.
            (WizardError::ModelLoadFailed, None),
            // El timeout informa su stderr en `take_timeout_stderr`.
            (WizardError::Timeout, None),
        ];
        for (error, code) in expected {
            assert_eq!(error.e_star(), code, "{error:?} E_* mapping");
        }
    }

    #[test]
    fn e_star_codes_are_unique_and_carry_the_contract_prefix() {
        let mut seen: Vec<&str> = Vec::new();
        for error in EXIT_CODES.map(|(error, _)| error) {
            let Some(code) = error.e_star() else {
                continue;
            };
            assert!(code.starts_with("E_"), "{error:?} code {code}");
            assert!(!seen.contains(&code), "{error:?} reuses {code}");
            seen.push(code);
        }
        assert_eq!(seen.len(), 4, "the contract defines 4 E_* failures");
    }
}
