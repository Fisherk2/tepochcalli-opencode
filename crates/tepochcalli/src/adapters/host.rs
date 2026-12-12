//! Real [`crate::ports::HostProbe`] over `sysinfo` plus a `PATH` GPU lookup.
//!
//! Never crashes the install (AC-e): every method returns `None` when the
//! probe fails, and the menu falls back to declared preset numbers (D8.2).
//! GPU absence is an empty list, never an error (AC-d).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sysinfo::{Disks, System};

use crate::ports::{GpuInfo, GpuVendor, HostFacts, HostProbe};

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

/// Parsea el CC de una línea `name, 6.1` de nvidia-smi: split en la ÚLTIMA
/// coma (el nombre no lleva comas, pero el split manda), trim, y `maj.min`
/// → `(u8, u8)`; cualquier fallo ⇒ `None` (la GPU existe, el CC no se sabe).
fn parse_compute_capability(line: &str) -> Option<(u8, u8)> {
    let (_, cc) = line.rsplit_once(',')?;
    let (major, minor) = cc.trim().split_once('.')?;
    Some((major.trim().parse().ok()?, minor.trim().parse().ok()?))
}

/// Nombre de la primera línea de la sonda: en nvidia-smi va antes de la
/// última coma (`name, 6.1`); en rocm-smi la línea entera es el nombre.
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
/// found under `dirs`, else `None`. Una sola lookup con una sola regla .exe:
/// `tool_present_in` y la sonda de GPU comparten esta función.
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

/// Los dirs reales del `PATH` del proceso (S-4/L4-5): única fuente para el
/// chequeo de prereqs (obsidian/opencode desde `main`) y para la sonda GPU
/// cross-OS (`gpu()` del probe).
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

/// Parsea la salida de `rocm-smi --showproduct` (ADR-028): nombre de la
/// primera línea `Product Name`/`Marketing Name` y gfx de la primera línea
/// `GFX Version: gfxNNNN` (minúsculas, tal cual). Multi-GPU: mandan las
/// primeras ocurrencias (la primera GPU de la herramienta, como en NVIDIA).
/// Sin identificador legible en una línea ⇒ ese dato `None`.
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
        let disks = Disks::new_with_refreshed_list();
        let disk = disks
            .list()
            .iter()
            .filter(|d| probe.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())?;
        nonzero_gib(disk.available_space())
    }

    fn gpus(&self) -> Vec<GpuInfo> {
        Self::cached_facts().gpus
    }

    /// Una sola `System::new_all()` por corrida (L5-1): el snapshot cachea
    /// RAM y GPU — la sonda GPU cross-OS viaja dentro del mismo snapshot.
    fn snapshot(&self) -> HostFacts {
        Self::cached_facts()
    }
}

impl SysHostProbe {
    /// Snapshot memoizado del proceso (los menús llaman 4+ veces).
    fn cached_facts() -> HostFacts {
        let cached = CACHE.lock().ok().and_then(|guard| guard.clone());
        match cached {
            Some(facts) => facts,
            None => {
                let mut sys = System::new_all();
                sys.refresh_memory();
                let facts = HostFacts {
                    ram_total_gb: nonzero_gib(sys.total_memory()),
                    ram_available_gb: nonzero_gib(sys.available_memory()),
                    gpus: gpu_probe(),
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

/// Sonda GPU cross-OS via `find_tool_in` (misma fuente de `PATH`, L4-5);
/// nunca crashea la instalación: fallo/ausencia de una herramienta se salta
/// en silencio. ADR-028: se prueban AMBAS herramientas (sin retorno
/// temprano) y el resultado lleva una entrada por vendor detectado; en
/// cada una manda su primera GPU (heterogéneos intra-vendor: atajo
/// declarado, ADR-027 §consecuencias).
fn gpu_probe() -> Vec<GpuInfo> {
    let dirs = path_dirs();
    let mut gpus = Vec::new();
    if let Some(program) = find_tool_in("nvidia-smi", &dirs) {
        if let Some(line) = run_first_line(&program, NVIDIA_SMI_ARGS, GPU_TIMEOUT) {
            gpus.push(GpuInfo {
                vendor: GpuVendor::Nvidia,
                compute_capability: parse_compute_capability(&line),
                gfx_arch: None,
                name: gpu_name(&line, true),
            });
        }
    }
    if let Some(program) = find_tool_in("rocm-smi", &dirs) {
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
    gpus
}

#[cfg(test)]
mod tests {
    use super::{gpu_name, parse_compute_capability, parse_rocm_showproduct};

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
        // El split es en la ÚLTIMA coma: un nombre con coma no rompe el CC.
        assert_eq!(parse_compute_capability("Weird, GPU, 12.0"), Some((12, 0)));
        assert_eq!(gpu_name("GeForce GTX 1050, 6.1", true), "GeForce GTX 1050");
        assert_eq!(gpu_name("Radeon RX 7900 XTX", false), "Radeon RX 7900 XTX");
        // Sin coma en la vía nvidia el nombre queda entero (CC = None arriba).
        assert_eq!(gpu_name("GeForce GTX 1050", true), "GeForce GTX 1050");
    }

    /// ADR-028: fixtures de `rocm-smi --showproduct` — nombre y GFX de la
    /// primera GPU; sin nombre legible queda `None` (el fallback de nombre
    /// es `--showproductname`, no este parser).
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
        // Nombre sin línea GFX: vendor conocido, gfx desconocido.
        assert_eq!(
            parse_rocm_showproduct("GPU[0] : Product Name : AMD Radeon RX 6600\n"),
            (Some("AMD Radeon RX 6600".to_string()), None)
        );
        // Marketing Name como etiqueta alternativa; mayúsculas a minúsculas.
        assert_eq!(
            parse_rocm_showproduct(
                "GPU[0] : Marketing Name : AMD Instinct MI300X\nGPU[0] : GFX Version: GFX942\n"
            ),
            (
                Some("AMD Instinct MI300X".to_string()),
                Some("gfx942".to_string())
            )
        );
        // Basura o vacío: nada que declarar (la entrada AMD no se crea).
        assert_eq!(parse_rocm_showproduct(""), (None, None));
        assert_eq!(parse_rocm_showproduct("no gpu here\n"), (None, None));
        // Un valor tras GFX Version que no es gfx no se acepta como arch.
        assert_eq!(
            parse_rocm_showproduct("GPU[0] : GFX Version: unknown\n"),
            (None, None)
        );
    }
}
