//! Embedder V-10 (ADR-020, enmienda 2026-12-03): modos de ejecución y el
//! dispositivo que cada uno fija. Ni catálogo de modelos ni badges: el menú no
//! ofrece modelos, y el ID de HuggingFace se teclea siempre (V-11/V-12).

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

/// Dispositivo válido para `[embedding].device` (ADR-015, S7): `cpu`,
/// `cuda` o `cuda:N` con N numérico. Una sola regla pura para el flag
/// `--device`, V-08 y la re-entrada.
#[must_use]
pub fn is_valid_device(device: &str) -> bool {
    if device == "cpu" || device == "cuda" {
        return true;
    }
    device
        .strip_prefix("cuda:")
        .is_some_and(|index| !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()))
}
/// Las salidas de decisión de V-10, en el orden en que se ofrecen.
///
/// «Cancelar» no es una variante: es [`crate::domain::WizardError::UserAborted`]
/// y no hay elección que escribir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderChoice {
    /// `CPU — use the processor`: embedder local en `device = "cpu"`.
    LocalCpu,
    /// `CUDA [NVIDIA] — use the GPU`: embedder local en GPU NVIDIA (la fila
    /// no se ofrece sin GPU NVIDIA detectada, ADR-028).
    LocalCuda,
    /// `ROCm [AMD] — use the GPU`: embedder local en GPU AMD vía HIP
    /// (ADR-028). Persiste `device = "cuda"` igual que CUDA: en torch el
    /// device HIP se pide como `cuda` y `rocm`/`hip` no son device strings
    /// válidos — solo cambia la rueda instalada.
    LocalRocm,
    /// `API Key — use OpenAI's Embeddings API` (clave en config gitignored).
    ExternalApi,
    /// `Configure later`: instalación degradada, sin índice.
    ConfigureLater,
}

impl EmbedderChoice {
    /// Dispositivo que fija la fila elegida (H9/ADR-015), o `None` en las filas
    /// que no llevan embedder local. Al elegir GPU se conserva el sufijo ya
    /// configurado (`cuda:0` sigue siendo `cuda:0`): la re-entrada no pisa una
    /// elección manual ni degrada un índice a otro device.
    #[must_use]
    pub fn device(self, existing: Option<&str>) -> Option<&str> {
        match self {
            Self::LocalCpu => Some("cpu"),
            // ADR-028: ROCm persiste "cuda" (shim HIP de torch); el sufijo
            // cuda:N vivo se conserva igual que en la fila CUDA.
            Self::LocalCuda | Self::LocalRocm => Some(
                existing
                    .filter(|device| device.starts_with("cuda"))
                    .unwrap_or("cuda"),
            ),
            Self::ExternalApi | Self::ConfigureLater => None,
        }
    }
}

/// Clasificación del modelo elegido contra el hardware del host (D8.2). Es el
/// badge que el usuario ve en la confirmación previa a la descarga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// Comfortable margin (≥50 % over the estimated resident weight).
    Recommended,
    /// Fits but tight.
    Viable,
    /// Exceeds RAM or needs a missing GPU — still selectable (D8.3).
    NotRecommended,
    /// No RAM/weight figure: se declara sin datos, nunca se inventa una cifra.
    Unknown,
}

/// Cifras del modelo que acompañan al badge (D8.1). `None` cuando la API de HF
/// no las dio: la procedencia viaja siempre, y un `None` se pinta `unknown`.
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

    /// S7: `cpu`/`cuda`/`cuda:N` valen; `cuda:` sin índice o con letras no.
    #[test]
    fn solo_cpu_cuda_y_cuda_numerico_son_devices_validos() {
        for valid in ["cpu", "cuda", "cuda:0", "cuda:3"] {
            assert!(is_valid_device(valid), "{valid} debe valer");
        }
        for invalid in ["", "CPU", "cuda:", "cuda:N", "cuda:-1", "gpu", "cpu0"] {
            assert!(!is_valid_device(invalid), "{invalid} no debe valer");
        }
    }

    /// H9/ADR-015: la fila de V-10 decide el device y no hay segundo prompt;
    /// `cuda:N` ya configurado sobrevive a la re-entrada.
    #[test]
    fn local_rows_fix_the_device_and_cuda_keeps_its_index() {
        assert_eq!(EmbedderChoice::LocalCpu.device(None), Some("cpu"));
        assert_eq!(EmbedderChoice::LocalCuda.device(None), Some("cuda"));
        assert_eq!(
            EmbedderChoice::LocalCuda.device(Some("cuda:0")),
            Some("cuda:0"),
            "un cuda:N escrito a mano no se degrada a `cuda`"
        );
        assert_eq!(
            EmbedderChoice::LocalCuda.device(Some("cpu")),
            Some("cuda"),
            "un cpu previo no impide elegir GPU"
        );
        assert_eq!(EmbedderChoice::ExternalApi.device(Some("cuda:0")), None);
        assert_eq!(EmbedderChoice::ConfigureLater.device(None), None);
    }
}
