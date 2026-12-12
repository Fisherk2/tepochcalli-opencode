//! `HostProbe`: RAM / disk / GPU facts del host (preámbulo y filas GPU de V-10).

use std::path::Path;

/// Vendor de una GPU sonda (ADR-028): decide qué filas de ejecución se
/// ofrecen y qué rueda de torch baja el sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    /// NVIDIA (`nvidia-smi`): filas CUDA, ruedas cu126/cu130.
    Nvidia,
    /// AMD (`rocm-smi`): filas ROCm, rueda rocm714 (solo Linux, ADR-028).
    Amd,
}

/// A GPU the probe could see (`nvidia-smi` / `rocm-smi` in T5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuInfo {
    /// Human-readable GPU name.
    pub name: String,
    /// Vendor que la sonda identificó (la herramienta que respondió manda).
    pub vendor: GpuVendor,
    /// Compute capability `(major, minor)` when the probe knows it
    /// (`nvidia-smi --query-gpu=compute_cap`, ADR-027); `None` on the
    /// rocm path or a parse failure. Drives the cu126/cu130 wheel choice.
    pub compute_capability: Option<(u8, u8)>,
    /// Arquitectura gfx (`gfx1100`) solo en la vía AMD (ADR-028); tal cual
    /// la sonda la reportó, en minúsculas. `None` si no se pudo leer.
    pub gfx_arch: Option<String>,
}

/// Snapshot de los facts RAM/GPU capturados UNA VEZ por corrida (L5-1):
/// `System::new_all()` + la sonda GPU son la parte cara del arranque; el
/// snapshot deja de re-probar por pregunta — las filas de V-10 lo consumen y
/// el probe se toca una vez (el disco se sonda aparte, es por-ruta).
///
/// ADR-028: la sonda prueba AMBAS herramientas (sin retorno temprano) y el
/// snapshot guarda una entrada por vendor detectado, como máximo una por
/// vendor (la primera GPU de cada herramienta manda). Vacío = sin GPU o
/// sonda fallida — nunca un error (AC-d).
#[derive(Debug, Clone, PartialEq)]
pub struct HostFacts {
    /// Total RAM in GiB (`None` = probe failed).
    pub ram_total_gb: Option<f64>,
    /// Available RAM in GiB (`None` = probe failed).
    pub ram_available_gb: Option<f64>,
    /// GPUs detectadas (`[]` = absent or probe failed).
    pub gpus: Vec<GpuInfo>,
}

impl HostFacts {
    /// ¿La sonda vio alguna GPU? (presencia para badges y filas; el vendor
    /// concreto se pregunta con [`HostFacts::gpu_for`]).
    #[must_use]
    pub fn has_gpu(&self) -> bool {
        !self.gpus.is_empty()
    }

    /// Primera GPU sonda de un vendor (`None` si ese vendor no está).
    #[must_use]
    pub fn gpu_for(&self, vendor: GpuVendor) -> Option<&GpuInfo> {
        self.gpus.iter().find(|gpu| gpu.vendor == vendor)
    }

    /// Vendor primario con precedencia NVIDIA (atajo declarado ADR-028
    /// para Update/resume, donde no hay elección en memoria: con ambas
    /// GPU el sync sigue a NVIDIA; la elección de fila manda en Install).
    #[must_use]
    pub fn primary_vendor(&self) -> Option<GpuVendor> {
        if self.gpu_for(GpuVendor::Nvidia).is_some() {
            Some(GpuVendor::Nvidia)
        } else if self.gpu_for(GpuVendor::Amd).is_some() {
            Some(GpuVendor::Amd)
        } else {
            None
        }
    }

    /// CC de la GPU NVIDIA sonda (`None` sin NVIDIA o sin CC conocido,
    /// ADR-027): la única puerta al mapeo cu126/cu130 de `sync_extra`.
    #[must_use]
    pub fn compute_capability(&self) -> Option<(u8, u8)> {
        self.gpu_for(GpuVendor::Nvidia)
            .and_then(|gpu| gpu.compute_capability)
    }
}

/// Hardware facts. Every method returns `None` when the probe fails —
/// the menu then falls back to declared preset numbers **without badge**
/// (D8.2) and installation never crashes on a probe error.
pub trait HostProbe {
    /// Total RAM in GiB, or `None` if the probe failed.
    fn ram_total_gb(&self) -> Option<f64>;
    /// Currently available RAM in GiB, or `None` if the probe failed.
    fn ram_available_gb(&self) -> Option<f64>;
    /// Free disk space at `path` in GiB, or `None` if the probe failed.
    fn disk_free_gb(&self, path: &Path) -> Option<f64>;
    /// Detected GPUs (at most one per vendor, ADR-028); empty when absent
    /// **or** the probe failed.
    fn gpus(&self) -> Vec<GpuInfo>;

    /// Snapshot RAM/GPU de una vez (L5-1). Default: llama a los métodos
    /// — una implementación puede memoizar internamente (el adapter real),
    /// los fakes cuentan probes aquí.
    fn snapshot(&self) -> HostFacts {
        HostFacts {
            ram_total_gb: self.ram_total_gb(),
            ram_available_gb: self.ram_available_gb(),
            gpus: self.gpus(),
        }
    }
}
