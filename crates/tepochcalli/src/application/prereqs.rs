//! Preamble (prereqs + vault dir). No compensation: neither step touches
//! user data, so there is nothing to roll back (all T7).
//!
//! Re-exported through `application::installer` — the historical public
//! paths (`application::installer::check_prereqs_on`, …) do not change.

use std::path::{Path, PathBuf};

use crate::domain::{VaultPath, WizardError};
use crate::ports::{HostProbe, Ui};

/// Minimum machine RAM in GiB (below aborts, exit 10 — never half-installs).
pub const MIN_RAM_GB: f64 = 8.0;
/// Minimum free disk in GiB at the probe path (below aborts, exit 11).
pub const MIN_DISK_FREE_GB: f64 = 4.0;
/// OS values (`std::env::consts::OS`) the wizard supports (else exit 12).
pub const SUPPORTED_OS: &[&str] = &["linux", "macos", "windows"];
/// Legacy default, kept for API compatibility; the destination now uses the process cwd.
pub const DEFAULT_VAULT_DIR: &str = "./tepochcalli-vault";
/// Desktop tools the wizard warns about but never installs (Non-Goals).
const OBSIDIAN_TOOL: &str = "obsidian";
const OPENCODE_TOOL: &str = "opencode";
/// Writability probe (created + removed); absence afterwards is asserted.
const WRITE_PROBE: &str = ".tepochcalli-write-probe";

/// What the preamble established: the gate inputs plus the best-effort tool sightings.
#[derive(Debug, Clone, PartialEq)]
pub struct PrereqReport {
    /// `std::env::consts::OS` value the gate ran on.
    pub os: String,
    /// RAM the gate judged (`total`, falling back to `available`).
    pub ram_gb: Option<f64>,
    /// Free disk the gate judged at the probe path.
    pub disk_free_gb: Option<f64>,
    /// `obsidian` found on `PATH` (missing only warns).
    pub obsidian_found: bool,
    /// `opencode` found on `PATH` (missing only warns).
    pub opencode_found: bool,
}

/// Whether the wizard supports this `std::env::consts::OS` value.
#[must_use]
pub fn is_supported_os(os: &str) -> bool {
    SUPPORTED_OS.contains(&os)
}

/// `true` when `name` (or `name.exe`) is an executable file under `dirs`.
/// Delegate to the only crate lookup (adapters::host) to avoid duplicating
/// the `.exe` rule; the caller maintains the historical signature (prereqs
/// and tests).
#[must_use]
pub fn tool_present_in(name: &str, dirs: &[PathBuf]) -> bool {
    crate::adapters::find_tool_in(name, dirs).is_some()
}

/// `Some(path)` when `name` (or `name.exe`) is executable under `dirs`
/// (same unique lookup as `tool_present_in`). S2 thus resolves the host's
/// `uvx`; the caller decides the diagnosis when it is `None`.
#[must_use]
pub fn find_tool_path_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    crate::adapters::find_tool_in(name, dirs)
}

fn check_ram(host: &dyn HostProbe) -> Result<Option<f64>, WizardError> {
    // shortcut: probe failure passes — a gate must not abort on unknown data (T10 refines UX).
    let ram = host.ram_total_gb().or_else(|| host.ram_available_gb());
    if ram.is_some_and(|gb| gb < MIN_RAM_GB) {
        return Err(WizardError::PrereqRam);
    }
    Ok(ram)
}

fn check_disk(host: &dyn HostProbe, at: &Path) -> Result<Option<f64>, WizardError> {
    let free = host.disk_free_gb(at);
    if free.is_some_and(|gb| gb < MIN_DISK_FREE_GB) {
        return Err(WizardError::PrereqDisk);
    }
    Ok(free)
}

/// Preamble with explicit seams (OS value + disk probe path + PATH dirs) for
/// `FakeHost` tests (S-4/L4-5): the dirs come from the caller (`main` passes
/// the current reading of `PATH` via `adapters::host::path_dirs`) — the same
/// list feeds the obsidian/opencode check and, in the adapter, the cross-OS
/// GPU probe (a single source of the `PATH`).
pub fn check_prereqs_on(
    host: &dyn HostProbe,
    os: &str,
    disk_probe_path: &Path,
    path_dirs: &[PathBuf],
) -> Result<PrereqReport, WizardError> {
    if !is_supported_os(os) {
        return Err(WizardError::PrereqPlatform);
    }
    let ram_gb = check_ram(host)?;
    let disk_free_gb = check_disk(host, disk_probe_path)?;
    Ok(PrereqReport {
        os: os.to_string(),
        ram_gb,
        disk_free_gb,
        obsidian_found: tool_present_in(OBSIDIAN_TOOL, path_dirs),
        opencode_found: tool_present_in(OPENCODE_TOOL, path_dirs),
    })
}

/// Destination choice: `--vault` wins verbatim; absent or blank means the process cwd.
/// `_ui` stays in the public signature but never prompts — a wizard launched
/// in `Downloads/test` installs there without asking anything.
pub fn resolve_vault_dir(_ui: &dyn Ui, flag: Option<&str>) -> Result<String, WizardError> {
    match flag {
        Some(raw) if !raw.trim().is_empty() => Ok(raw.to_string()),
        _ => std::env::current_dir()
            .map(|cwd| cwd.to_string_lossy().into_owned())
            .map_err(|_| WizardError::PermissionDenied),
    }
}

/// Destination creation: missing dirs are made, existing ones reused as-is (never
/// wiped); a file at the path — or an unwritable dir — is a typed error.
// shortcut: every `create_dir_all` failure maps to `PermissionDenied`; T15 refines the panel.
pub fn ensure_vault_dir(path: &Path) -> Result<VaultPath, WizardError> {
    std::fs::create_dir_all(path).map_err(|_| WizardError::PermissionDenied)?;
    // `--vault` as link (x -> /) would write the probe outside the vault: it
    // is rejected. A linked ancestor (e.g. /tmp) is legitimate.
    if path.exists() && std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(WizardError::PermissionDenied);
    }
    if !path.is_dir() {
        return Err(WizardError::PermissionDenied);
    }
    let probe = path.join(WRITE_PROBE);
    if std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
        .is_err()
    {
        return Err(WizardError::PermissionDenied);
    }
    let _ = std::fs::remove_file(&probe);
    VaultPath::new(&path.to_string_lossy()).ok_or(WizardError::PermissionDenied)
}
