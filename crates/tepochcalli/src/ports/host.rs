//! `HostProbe`: RAM/disk/GPU facts of the host (preamble and GPU rows from
//! V-10).

use std::path::Path;

/// Vendor of a probe GPU (ADR-028): decides which execution rows are
/// offered and which torch wheel lowers the sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    /// NVIDIA (`nvidia-smi`): CUDA rows, cu126/cu130 wheels.
    Nvidia,
    /// AMD (`rocm-smi`): ROCm rows, rocm714 wheel (Linux only, ADR-028).
    Amd,
}

/// A GPU the probe could see (`nvidia-smi` / `rocm-smi` in T5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuInfo {
    /// Human-readable GPU name.
    pub name: String,
    /// Vendor that the probe identified (the tool that responded rules).
    pub vendor: GpuVendor,
    /// Compute capability `(major, minor)` when the probe knows it
    /// (`nvidia-smi --query-gpu=compute_cap`, ADR-027); `None` on the
    /// rocm path or a parse failure. Drives the cu126/cu130 wheel choice.
    pub compute_capability: Option<(u8, u8)>,
    /// gfx architecture (`gfx1100`) only on AMD path (ADR-028); just as
    /// the probe reported it, in lowercase letters. `None` if it could not
    /// be read.
    pub gfx_arch: Option<String>,
}

/// Typed outcome of the `nvidia-smi`/`rocm-smi` probe (S3c,
/// ADR-020/023 Amendment 2026-12-29): "tool absent" and "probe failed"
/// are never conflated as "no GPU".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuProbeOutcome {
    /// No `nvidia-smi`/`rocm-smi` tool found in `PATH`.
    #[default]
    ToolAbsent,
    /// At least one tool present, but it produced no usable GPU output
    /// (non-zero exit, timeout, or spawn failure).
    Failed,
    /// At least one GPU parsed from a tool's output.
    Detected,
}

/// Snapshot of RAM/GPU facts captured ONCE per run (L5-1):
/// `System::new_all()` + GPU probe are the expensive part of the boot; the
/// snapshot stops reprobing per query — the V-10 rows consume it and the
/// probe is touched once (the disk is probed separately, it is per-path).
///
/// ADR-028: the probe tests BOTH tools (without early return) and the
/// snapshot saves one entry per detected vendor, at most one per vendor
/// (the first GPU of each tool is in charge). Empty = no GPU or probe
/// failed — never an error (AC-d).
#[derive(Debug, Clone, PartialEq)]
pub struct HostFacts {
    /// Total RAM in GiB (`None` = probe failed).
    pub ram_total_gb: Option<f64>,
    /// Available RAM in GiB (`None` = probe failed).
    pub ram_available_gb: Option<f64>,
    /// GPUs detectadas (`[]` = absent or probe failed).
    pub gpus: Vec<GpuInfo>,
    /// Typed probe outcome when `gpus` is empty (S3c): tool absent vs
    /// probe failed. `Detected` whenever a GPU was parsed.
    pub gpu_probe_outcome: GpuProbeOutcome,
}

impl HostFacts {
    /// Did the probe see any GPUs? (presence for badges and rows; the
    /// specific vendor is asked with [`HostFacts::gpu_for`]).
    #[must_use]
    pub fn has_gpu(&self) -> bool {
        !self.gpus.is_empty()
    }

    /// First GPU probe of a vendor (`None` if that vendor is not
    /// there).
    #[must_use]
    pub fn gpu_for(&self, vendor: GpuVendor) -> Option<&GpuInfo> {
        self.gpus.iter().find(|gpu| gpu.vendor == vendor)
    }

    /// Primary vendor with NVIDIA precedence (declared shortcut ADR-028
    /// for Update/resume, where there is no choice in memory: with both
    /// GPUs the sync follows NVIDIA; the row choice rules Install).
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

    /// NVIDIA GPU CC probe (`None` without NVIDIA or no known CC,
    /// ADR-027): The only door to the cu126/cu130 mapping of
    /// `sync_extra`.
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

    /// Snapshot RAM/GPU at once (L5-1). Default: call methods — an
    /// implementation can memorize internally (the real adapter), fakes
    /// count probes here.
    fn snapshot(&self) -> HostFacts {
        let gpus = self.gpus();
        let gpu_probe_outcome = if gpus.is_empty() {
            GpuProbeOutcome::ToolAbsent
        } else {
            GpuProbeOutcome::Detected
        };
        HostFacts {
            ram_total_gb: self.ram_total_gb(),
            ram_available_gb: self.ram_available_gb(),
            gpus,
            gpu_probe_outcome,
        }
    }
}
