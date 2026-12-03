//! Embedder menu (D7.1): the 5 paths, hardware badges, resource facts.

/// ADR-020 §4.5: `revision` es commit SHA de 40 hex — nunca branch ni tag.
/// Compartido por catálogo, gate y re-entrada; una sola regla pura, sin I/O.
#[must_use]
pub fn is_sha40_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `[embedding].provider` (ADR-021): los bytes exactos del TOML, sin
/// duplicar literales. `as_str` es la fuente única; un valor desconocido en
/// una config ajena no se inventa (`TryFrom` falla y el caller conserva su
/// fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// `provider = "local"` (snapshot HF materializado en el vault).
    Local,
    /// `provider = "litellm"` (API externa; el modo público es `api`).
    Api,
    /// `provider = "none"` (instalación degradada, ruta 5).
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

/// Un `provider` que no es ninguno de los tres bytes canónicos.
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

#[cfg(test)]
mod tests {
    use super::Provider;

    /// ADR-021: estos son los bytes de `tepochcalli.toml`; no se renombran.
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
}

/// The 5 menu exits from ADR-007 §D7.1, in menu order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderChoice {
    /// Path 1: primera fila del catálogo (sin preselección, ADR-020 §4.1).
    PresetDefault,
    /// Path 2: larger preset (`BAAI/bge-m3` / `all-MiniLM-L6-v2`).
    PresetLarge,
    /// Path 3: free HuggingFace model id (gate test-embed decides).
    HuggingFaceId,
    /// Path 4: external API via LiteLLM (key lives in gitignored config).
    ExternalApi,
    /// Path 5: configure later — degraded install, no initial index.
    ConfigureLater,
}

/// Hardware badge per menu row (D8.2; computed in T10, type frozen here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// Comfortable margin (≥50% headroom over declared `rec_ram_gb`).
    Recommended,
    /// Fits but tight.
    Viable,
    /// Exceeds RAM or needs a missing GPU — still selectable (D8.3).
    NotRecommended,
    /// Host probe failed; showing declared numbers without a badge.
    Unknown,
}

/// Numbers shown before selecting a row (D8.1); every figure carries its
/// provenance (`medido` | `estimado` | `declarado`) at render time (T11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceFacts {
    /// Disk footprint in MB.
    pub disk_mb: u64,
    /// RAM needed in MB.
    pub ram_mb: u64,
}
