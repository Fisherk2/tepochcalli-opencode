//! Embedder V-10 (ADR-020, amendment 2026-12-03): execution modes and the
//! device that each one fixes. Neither model catalog nor badges: the menu does
//! not offer models, and the HuggingFace ID is always typed (V-11/V-12).

/// ADR-020 §4.5: `revision` is 40 hex SHA commit — never branch or tag.
/// Shared by catalog, gate and re-entry; a single pure rule, without I/O.
#[must_use]
pub fn is_sha40_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `[embedding].provider` (ADR-021): The exact bytes of the TOML, without
/// duplicate literals. `as_str` is the single source; an unknown value in a
/// foreign config is not invented (`TryFrom` fails and the caller retains
/// its fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// `provider = "local"` (HF snapshot materialized in the vault).
    Local,
    /// `provider = "litellm"` (external API; public mode is `api`).
    Api,
    /// `provider = "none"` (degraded installation, path 5).
    None,
}

impl Provider {
    /// Bytes exactos escritos en `tepochcalli.toml` (ADR-021).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Api => "litellm",
            Self::None => "none",
        }
    }
}

/// A `provider` that is not any of the three canonical bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownProvider;

impl TryFrom<&str> for Provider {
    type Error = UnknownProvider;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "local" => Ok(Self::Local),
            "litellm" => Ok(Self::Api),
            "none" => Ok(Self::None),
            _ => Err(UnknownProvider),
        }
    }
}

impl std::str::FromStr for Provider {
    type Err = UnknownProvider;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

/// Valid device for `[embedding].device` (ADR-015, S7): `cpu`, `cuda`
/// or `cuda:N` with numeric N. A single pure rule for the `--device`
/// flag, V-08 and re-entry.
#[must_use]
pub fn is_valid_device(device: &str) -> bool {
    if device == "cpu" || device == "cuda" {
        return true;
    }
    device
        .strip_prefix("cuda:")
        .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
}
/// The decision outputs of V-10, in the order in which they are
/// offered.
///
/// "Abort" is not a variant: it is [`crate::domain::WizardError::UserAborted`]
/// and there is no choice to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderChoice {
    /// `CPU — use the processor`: local embedder in `device = "cpu"`.
    LocalCpu,
    /// `CUDA [NVIDIA] — use the GPU`: local embedder on NVIDIA GPU (row not
    /// offered without NVIDIA GPU detected, ADR-028).
    LocalCuda,
    /// `ROCm [AMD] — use the GPU`: local embedder on AMD GPU via HIP
    /// (ADR-028). `device = "cuda"` persists the same as CUDA: in torch
    /// the device HIP is requested as `cuda` and `rocm`/`hip` are not
    /// valid device strings — it only changes the installed wheel.
    LocalRocm,
    /// `API Key — use OpenAI's Embeddings API` (key in the gitignored config).
    ExternalApi,
    /// `Configure later`: degraded installation, no index.
    ConfigureLater,
}

impl EmbedderChoice {
    /// Device that fixes the chosen row (H9/ADR-015), or `None` in the rows
    /// that do not have a local embedder. Choosing GPU preserves the already
    /// configured suffix (`cuda:0` is still `cuda:0`): re-entry does not step
    /// on a manual choice or downgrade an index to another device.
    #[must_use]
    pub fn device(self, existing: Option<&str>) -> Option<&str> {
        match self {
            Self::LocalCpu => Some("cpu"),
            // ADR-028: ROCm persist "cuda" (torch HIP shim); the live
            // cuda:N suffix is preserved the same as in the CUDA row.
            Self::LocalCuda | Self::LocalRocm => Some(
                existing
                    .filter(|device| device.starts_with("cuda"))
                    .unwrap_or("cuda"),
            ),
            Self::ExternalApi | Self::ConfigureLater => None,
        }
    }
}

/// Classification of the chosen model against the host hardware (D8.2). It is
/// the badge that the user sees in the confirmation prior to downloading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// Comfortable margin (≥50 % over the estimated resident weight).
    Recommended,
    /// Fits but tight.
    Viable,
    /// Exceeds RAM or needs a missing GPU — still selectable (D8.3).
    NotRecommended,
    /// No RAM/weight figure: declared without data, a figure is never
    /// invented.
    Unknown,
}

/// Model figures that accompany the badge (D8.1). `None` when the HF API did
/// not give them: the provenance always travels, and a `None` is painted as
/// `unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceFacts {
    /// Estimated disk footprint in MB (suma de `siblings[].size`).
    pub disk_mb: Option<u64>,
    /// Estimated resident RAM in MB (`params × 4 B × 1.3`).
    pub ram_mb: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::{is_valid_device, EmbedderChoice, Provider};

    /// ADR-021: these are `tepochcalli.toml`'s bytes; they are not renamed.
    #[test]
    fn provider_as_str_pins_the_toml_bytes() {
        assert_eq!(Provider::Local.as_str(), "local");
        assert_eq!(Provider::Api.as_str(), "litellm");
        assert_eq!(Provider::None.as_str(), "none");
        for provider in [Provider::Local, Provider::Api, Provider::None] {
            assert_eq!(Provider::try_from(provider.as_str()), Ok(provider));
        }
        assert!(Provider::try_from("otro").is_err());
    }

    /// S7: `cpu`/`cuda`/`cuda:N` are valid; `cuda:` with no index or with letters is not.
    #[test]
    fn solo_cpu_cuda_y_cuda_numerico_son_devices_validos() {
        for valid in ["cpu", "cuda", "cuda:0", "cuda:3"] {
            assert!(is_valid_device(valid), "{valid} must be valid");
        }
        for invalid in ["", "CPU", "cuda:", "cuda:N", "cuda:-1", "gpu", "cpu0"] {
            assert!(!is_valid_device(invalid), "{invalid} must not be valid");
        }
    }

    /// H9/ADR-015: V-10's row decides the device and there is no second prompt;
    /// an already-configured `cuda:N` survives re-entry.
    #[test]
    fn local_rows_fix_the_device_and_cuda_keeps_its_index() {
        assert_eq!(EmbedderChoice::LocalCpu.device(None), Some("cpu"));
        assert_eq!(EmbedderChoice::LocalCuda.device(None), Some("cuda"));
        assert_eq!(
            EmbedderChoice::LocalCuda.device(Some("cuda:0")),
            Some("cuda:0"),
            "a hand-written cuda:N does not degrade to `cuda`"
        );
        assert_eq!(
            EmbedderChoice::LocalCuda.device(Some("cpu")),
            Some("cuda"),
            "a previous cpu does not prevent choosing a GPU"
        );
        assert_eq!(EmbedderChoice::ExternalApi.device(Some("cuda:0")), None);
        assert_eq!(EmbedderChoice::ConfigureLater.device(None), None);
    }
}
