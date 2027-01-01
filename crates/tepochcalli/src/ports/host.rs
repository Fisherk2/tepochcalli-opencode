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

impl GpuProbeOutcome {
    /// Outcome of a probe that found `gpus` with `any_tool` present in
    /// `PATH`: a detected GPU always wins.
    #[must_use]
    pub fn from_probe(any_tool: bool, gpus: &[GpuInfo]) -> Self {
        if !gpus.is_empty() {
            Self::Detected
        } else if any_tool {
            Self::Failed
        } else {
            Self::ToolAbsent
        }
    }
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
#[derive(Debug, Clone, PartialEq, Default)]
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

    /// `true` when a probe tool was present but produced no usable GPU
    /// (mirrors `GpuProbeOutcome::from_probe`: empty `gpus` + `Failed`).
    #[must_use]
    pub fn gpu_probe_failed(&self) -> bool {
        self.gpus.is_empty() && self.gpu_probe_outcome == GpuProbeOutcome::Failed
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

    /// Typed GPU probe outcome for [`HostProbe::snapshot`]. Default: no
    /// tool assumed (`ToolAbsent`/`Detected` from `gpus`); a probe that
    /// knows its tool presence overrides this hook.
    fn gpu_probe_outcome(&self, gpus: &[GpuInfo]) -> GpuProbeOutcome {
        GpuProbeOutcome::from_probe(false, gpus)
    }

    /// Snapshot RAM/GPU at once (L5-1). Default: call methods — an
    /// implementation can memorize internally (the real adapter), fakes
    /// count probes here.
    fn snapshot(&self) -> HostFacts {
        let gpus = self.gpus();
        HostFacts {
            ram_total_gb: self.ram_total_gb(),
            ram_available_gb: self.ram_available_gb(),
            gpu_probe_outcome: self.gpu_probe_outcome(&gpus),
            gpus,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        gpus: Vec<GpuInfo>,
        any_tool: bool,
    }

    impl HostProbe for Fake {
        fn ram_total_gb(&self) -> Option<f64> {
            None
        }
        fn ram_available_gb(&self) -> Option<f64> {
            None
        }
        fn disk_free_gb(&self, _path: &Path) -> Option<f64> {
            None
        }
        fn gpus(&self) -> Vec<GpuInfo> {
            self.gpus.clone()
        }
        fn gpu_probe_outcome(&self, gpus: &[GpuInfo]) -> GpuProbeOutcome {
            GpuProbeOutcome::from_probe(self.any_tool, gpus)
        }
    }

    fn nvidia() -> GpuInfo {
        GpuInfo {
            name: "nvidia".to_string(),
            vendor: GpuVendor::Nvidia,
            compute_capability: None,
            gfx_arch: None,
        }
    }

    /// gap17: the default `snapshot()` derives the outcome through the hook
    /// (ToolAbsent vs Failed vs Detected), and a detected GPU always wins.
    #[test]
    fn snapshot_default_derives_the_probe_outcome_from_the_hook() {
        let absent = Fake {
            gpus: Vec::new(),
            any_tool: false,
        };
        assert_eq!(
            absent.snapshot().gpu_probe_outcome,
            GpuProbeOutcome::ToolAbsent
        );
        let failed = Fake {
            gpus: Vec::new(),
            any_tool: true,
        };
        assert_eq!(failed.snapshot().gpu_probe_outcome, GpuProbeOutcome::Failed);
        let detected = Fake {
            gpus: vec![nvidia()],
            any_tool: false,
        };
        assert_eq!(
            detected.snapshot().gpu_probe_outcome,
            GpuProbeOutcome::Detected
        );
        let both = Fake {
            gpus: vec![nvidia()],
            any_tool: true,
        };
        assert_eq!(both.snapshot().gpu_probe_outcome, GpuProbeOutcome::Detected);
    }

    /// The hook's default (no override) assumes no tool in PATH.
    #[test]
    fn default_hook_reports_tool_absent_without_gpus_and_detected_with_one() {
        struct GpusOnly(Vec<GpuInfo>);
        impl HostProbe for GpusOnly {
            fn ram_total_gb(&self) -> Option<f64> {
                None
            }
            fn ram_available_gb(&self) -> Option<f64> {
                None
            }
            fn disk_free_gb(&self, _path: &Path) -> Option<f64> {
                None
            }
            fn gpus(&self) -> Vec<GpuInfo> {
                self.0.clone()
            }
        }
        assert_eq!(
            GpusOnly(Vec::new()).snapshot().gpu_probe_outcome,
            GpuProbeOutcome::ToolAbsent
        );
        assert_eq!(
            GpusOnly(vec![nvidia()]).snapshot().gpu_probe_outcome,
            GpuProbeOutcome::Detected
        );
    }
}
