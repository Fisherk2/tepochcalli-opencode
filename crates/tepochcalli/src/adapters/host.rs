//! Real [`crate::ports::HostProbe`] over `sysinfo` plus a `PATH` GPU lookup.
//!
//! Never crashes the install (AC-e): every method returns `None` when the
//! probe fails, and the menu falls back to declared preset numbers (D8.2).
//! GPU absence is an empty list, never an error (AC-d).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sysinfo::{Disks, System};

use crate::ports::{GpuInfo, GpuProbeOutcome, GpuVendor, HostFacts, HostProbe};

/// Bytes per GiB; the port contract reports GiB floats.
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Short leash for the GPU tools; a hung `*-smi` must not stall install.
const GPU_TIMEOUT: Duration = Duration::from_secs(5);
/// NVIDIA tool (ADR-027): one csv line `name, compute_cap` whose CC picks
/// the cu126/cu130 torch wheel.
const NVIDIA_SMI_ARGS: &[&str] = &["--query-gpu=name,compute_cap", "--format=csv,noheader"];
/// AMD tool (ADR-028): `--showproduct` carries per-GPU `Product Name` and
/// `GFX Version: gfxNNNN` lines; `--showproductname` (name-only, the
/// pre-ADR-028 path) is the fallback when the name line is absent.
const ROCM_SMI_PRODUCT_ARGS: &[&str] = &["--showproduct"];
const ROCM_SMI_NAME_ARGS: &[&str] = &["--showproductname"];

/// Parse the CC of a line `name, 6.1` from nvidia-smi: split in the LAST
/// comma (name does not have commas, but split rules), trim, and `maj.min` →
/// `(u8, u8)`; any failure ⇒ `None` (GPU exists, CC unknown).
fn parse_compute_capability(line: &str) -> Option<(u8, u8)> {
    let (_, cc) = line.rsplit_once(',')?;
    let (major, minor) = cc.trim().split_once('.')?;
    Some((major.trim().parse().ok()?, minor.trim().parse().ok()?))
}

/// Name of the first line of the probe: in nvidia-smi it goes before
/// the last comma (`name, 6.1`); in rocm-smi the entire line is the
/// name.
fn gpu_name(line: &str, has_cc: bool) -> String {
    if has_cc {
        if let Some((name, _)) = line.rsplit_once(',') {
            return name.trim().to_string();
        }
    }
    line.trim().to_string()
}

/// `sysinfo` reports 0 on failure; 0 bytes of RAM means "probe failed".
fn nonzero_gib(bytes: u64) -> Option<f64> {
    if bytes == 0 {
        None
    } else {
        Some(bytes as f64 / BYTES_PER_GIB)
    }
}

/// First `name` (or `name.exe`, for Windows layouts browsed from anywhere)
/// found under `dirs`, else `None`. A single lookup with a single .exe rule:
/// `tool_present_in` and the GPU probe share this function.
#[must_use]
pub fn find_tool_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().find_map(|dir| {
        let bare = dir.join(name);
        let exe = dir.join(format!("{name}.exe"));
        if bare.is_file() {
            Some(bare)
        } else if exe.is_file() {
            Some(exe)
        } else {
            None
        }
    })
}

/// The current `PATH` dirs of the process (S-4/L4-5): sole source for the
/// prereqs check (obsidian/opencode from `main`) and for the GPU cross-OS
/// probe (`gpu()` from the probe).
#[must_use]
pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

/// Run `program` and return its full stdout; `None` on spawn failure,
/// non-zero exit, or `timeout`. A timed-out child is orphaned (it exits on
/// its own; `*-smi` tools are short-lived).
fn run_full_output(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let program = program.to_path_buf();
    let owned: Vec<String> = args.iter().map(ToString::to_string).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let out = Command::new(&program).args(&owned).output().ok();
        let _ = tx.send(out);
    });
    let out = rx.recv_timeout(timeout).ok()??;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run `program` and take the first non-empty stdout line.
fn run_first_line(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    run_full_output(program, args, timeout).and_then(|text| {
        text.lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string)
    })
}

/// Parse the output of `rocm-smi --showproduct` (ADR-028): name from the
/// first line `Product Name`/`Marketing Name` and gfx from the first line
/// `GFX Version: gfxNNNN` (lowercase, as is). Multi-GPU: they rule the
/// first occurrences (the first GPU in the tool, as in NVIDIA). No readable
/// identifier on a line ⇒ that data `None`.
fn parse_rocm_showproduct(text: &str) -> (Option<String>, Option<String>) {
    fn after_last_colon(line: &str) -> Option<String> {
        let value = line.rsplit(':').next()?.trim();
        (!value.is_empty()).then(|| value.to_string())
    }
    let mut name: Option<String> = None;
    let mut gfx: Option<String> = None;
    for line in text.lines() {
        if gfx.is_none() && line.contains("GFX Version") {
            gfx = after_last_colon(line)
                .map(|value| value.to_lowercase())
                .filter(|value| value.starts_with("gfx"));
        }
        if name.is_none() && (line.contains("Product Name") || line.contains("Marketing Name")) {
            name = after_last_colon(line);
        }
    }
    (name, gfx)
}

/// [`HostProbe`] over `sysinfo` (RAM/disk) and `nvidia-smi`/`rocm-smi` (GPU).
#[derive(Debug, Default, Clone, Copy)]
pub struct SysHostProbe;

impl HostProbe for SysHostProbe {
    fn ram_total_gb(&self) -> Option<f64> {
        Self::cached_facts().ram_total_gb
    }

    fn ram_available_gb(&self) -> Option<f64> {
        Self::cached_facts().ram_available_gb
    }

    fn disk_free_gb(&self, path: &Path) -> Option<f64> {
        // Canonicalize for the prefix match; fall back to the raw path.
        let probe = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let disks = Disks::new_with_refreshed_list().ok()?;
        let disk = disks
            .iter()
            .filter(|d| probe.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())?;
        nonzero_gib(disk.available_space())
    }

    fn gpus(&self) -> Vec<GpuInfo> {
        Self::cached_facts().gpus
    }

    /// Same cached probe as `gpus()`: the real `any_tool` outcome without
    /// re-probing.
    fn gpu_probe_outcome(&self, _gpus: &[GpuInfo]) -> GpuProbeOutcome {
        Self::cached_facts().gpu_probe_outcome
    }

    /// A single `System::new_all()` per run (L5-1): the snapshot caches
    /// RAM and GPU — the cross-OS GPU probe travels within the same
    /// snapshot.
    fn snapshot(&self) -> HostFacts {
        Self::cached_facts()
    }
}

impl SysHostProbe {
    /// Memorized snapshot of the process (menus calls 4+ times).
    fn cached_facts() -> HostFacts {
        let cached = CACHE.lock().ok().and_then(|guard| guard.clone());
        match cached {
            Some(facts) => facts,
            None => {
                let sys = System::new_all().ok();
                let (gpus, gpu_probe_outcome) = gpu_probe_in(&path_dirs());
                let facts = HostFacts {
                    ram_total_gb: sys.as_ref().and_then(|s| nonzero_gib(s.total_memory())),
                    ram_available_gb: sys.as_ref().and_then(|s| nonzero_gib(s.available_memory())),
                    gpus,
                    gpu_probe_outcome,
                };
                if let Ok(mut guard) = CACHE.lock() {
                    *guard = Some(facts.clone());
                }
                facts
            }
        }
    }
}

static CACHE: std::sync::Mutex<Option<HostFacts>> = std::sync::Mutex::new(None);

/// Cross-OS GPU probe via `find_tool_in` (same source as `PATH`, L4-5); The
/// installation never crashes: failure/absence of a tool skips silently.
/// ADR-028: BOTH tools are tested (no early return) and the result has one
/// entry per vendor detected; In each one, its first GPU controls
/// (intra-vendor heterogeneous: declared shortcut, ADR-027 §consequences).
/// S3c: the outcome is typed — a present tool with no usable output is
/// `Failed`, no tool at all is `ToolAbsent` (never conflated).
fn gpu_probe_in(dirs: &[PathBuf]) -> (Vec<GpuInfo>, GpuProbeOutcome) {
    let mut gpus = Vec::new();
    let mut any_tool = false;
    if let Some(program) = find_tool_in("nvidia-smi", dirs) {
        any_tool = true;
        if let Some(line) = run_first_line(&program, NVIDIA_SMI_ARGS, GPU_TIMEOUT) {
            gpus.push(GpuInfo {
                vendor: GpuVendor::Nvidia,
                compute_capability: parse_compute_capability(&line),
                gfx_arch: None,
                name: gpu_name(&line, true),
            });
        }
    }
    if let Some(program) = find_tool_in("rocm-smi", dirs) {
        any_tool = true;
        let text =
            run_full_output(&program, ROCM_SMI_PRODUCT_ARGS, GPU_TIMEOUT).unwrap_or_default();
        let (mut name, gfx) = parse_rocm_showproduct(&text);
        if name.is_none() {
            name = run_first_line(&program, ROCM_SMI_NAME_ARGS, GPU_TIMEOUT);
        }
        if name.is_some() || gfx.is_some() {
            gpus.push(GpuInfo {
                vendor: GpuVendor::Amd,
                compute_capability: None,
                gfx_arch: gfx,
                name: name.unwrap_or_else(|| "AMD GPU".to_string()),
            });
        }
    }
    let outcome = GpuProbeOutcome::from_probe(any_tool, &gpus);
    (gpus, outcome)
}

#[cfg(test)]
mod tests {
    use super::{gpu_name, gpu_probe_in, parse_compute_capability, parse_rocm_showproduct};
    use crate::ports::GpuProbeOutcome;

    #[cfg(unix)]
    fn fake_tool(dir: &std::path::Path, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join(name);
        std::fs::write(&path, body).expect("fake tool");
        let mut mode = std::fs::metadata(&path)
            .expect("fake tool meta")
            .permissions();
        mode.set_mode(0o755);
        std::fs::set_permissions(&path, mode).expect("chmod fake tool");
    }

    /// S3c: tool absent (no `nvidia-smi`/`rocm-smi` in PATH) is a typed
    /// outcome, distinct from a failed probe.
    #[test]
    fn gpu_probe_outcome_is_tool_absent_without_any_tool() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (gpus, outcome) = gpu_probe_in(&[dir.path().to_path_buf()]);
        assert!(gpus.is_empty());
        assert_eq!(outcome, GpuProbeOutcome::ToolAbsent);
    }

    /// S3c: tool present but non-zero/garbage output is `Failed`, never
    /// conflated with "no GPU".
    #[cfg(unix)]
    #[test]
    fn gpu_probe_outcome_is_failed_when_tool_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_tool(dir.path(), "nvidia-smi", "#!/bin/sh\nexit 3\n");
        let (gpus, outcome) = gpu_probe_in(&[dir.path().to_path_buf()]);
        assert!(gpus.is_empty());
        assert_eq!(outcome, GpuProbeOutcome::Failed);
    }

    #[cfg(unix)]
    #[test]
    fn gpu_probe_outcome_is_detected_when_tool_answers() {
        let dir = tempfile::tempdir().expect("tempdir");
        fake_tool(
            dir.path(),
            "nvidia-smi",
            "#!/bin/sh\necho 'GeForce RTX 4070, 8.9'\n",
        );
        let (gpus, outcome) = gpu_probe_in(&[dir.path().to_path_buf()]);
        assert_eq!(gpus.len(), 1);
        assert_eq!(outcome, GpuProbeOutcome::Detected);
    }

    #[test]
    fn cc_parses_the_csv_line_and_fails_closed() {
        assert_eq!(
            parse_compute_capability("GeForce GTX 1050, 6.1"),
            Some((6, 1))
        );
        assert_eq!(
            parse_compute_capability("GeForce RTX 4090, 8.9"),
            Some((8, 9))
        );
        assert_eq!(parse_compute_capability("GeForce GTX 1050"), None);
        assert_eq!(parse_compute_capability("GPU, seis.uno"), None);
        assert_eq!(parse_compute_capability("GPU,"), None);
        // The split is at the LAST comma: a name with a comma does not break the CC.
        assert_eq!(parse_compute_capability("Weird, GPU, 12.0"), Some((12, 0)));
        assert_eq!(gpu_name("GeForce GTX 1050, 6.1", true), "GeForce GTX 1050");
        assert_eq!(gpu_name("Radeon RX 7900 XTX", false), "Radeon RX 7900 XTX");
        // With no comma on the nvidia path the name stays whole (CC = None above).
        assert_eq!(gpu_name("GeForce GTX 1050", true), "GeForce GTX 1050");
    }

    /// ADR-028: `rocm-smi --showproduct` fixtures — first GPU's name and GFX;
    /// with no readable name it stays `None` (the name fallback is
    /// `--showproductname`, not this parser).
    #[test]
    fn rocm_showproduct_parses_name_and_gfx_of_the_first_gpu() {
        let multi = "\
GPU[0]        : Product Name            : AMD Radeon RX 7900 XTX
GPU[0]        : GFX Version             : gfx1100
GPU[1]        : Product Name            : AMD Radeon RX 7900 XTX
GPU[1]        : GFX Version             : gfx1100
";
        assert_eq!(
            parse_rocm_showproduct(multi),
            (
                Some("AMD Radeon RX 7900 XTX".to_string()),
                Some("gfx1100".to_string())
            )
        );
        // Formato compacto `GPU[n] : GFX Version: gfx942` (evidencia ADR-028).
        assert_eq!(
            parse_rocm_showproduct("GPU[0] : GFX Version: gfx942\n"),
            (None, Some("gfx942".to_string()))
        );
        // Name with no GFX line: known vendor, unknown gfx.
        assert_eq!(
            parse_rocm_showproduct("GPU[0] : Product Name : AMD Radeon RX 6600\n"),
            (Some("AMD Radeon RX 6600".to_string()), None)
        );
        // Marketing Name as an alternate label; uppercase to lowercase.
        assert_eq!(
            parse_rocm_showproduct(
                "GPU[0] : Marketing Name : AMD Instinct MI300X\nGPU[0] : GFX Version: GFX942\n"
            ),
            (
                Some("AMD Instinct MI300X".to_string()),
                Some("gfx942".to_string())
            )
        );
        // Garbage or empty: nothing to declare (the AMD entry is not created).
        assert_eq!(parse_rocm_showproduct(""), (None, None));
        assert_eq!(parse_rocm_showproduct("no gpu here\n"), (None, None));
        // A value after GFX Version that is not gfx is not accepted as arch.
        assert_eq!(
            parse_rocm_showproduct("GPU[0] : GFX Version: unknown\n"),
            (None, None)
        );
    }
}
