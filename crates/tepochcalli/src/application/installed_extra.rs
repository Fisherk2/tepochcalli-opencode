//! Extra effective venv torch (amendment beta.20, FZ-4): the `torch`
//! present in the venv (`torch-*.dist-info`) is the evidence; the
//! `.tepochcalli/.installed-extra` marker saves the last registered extra
//! (verified sync or `config embedder`) as a backup. `installer_venv.rs`
//! does not grow: an already resolved extra travels to `sync_extra` as a
//! synthetic triple.

use std::io::Write as _;
use std::path::Path;

use crate::domain::WizardError;
use crate::ports::{CommandRunner, GpuVendor};

use super::installer::{runtime_dir, venv_python, VENV_DIR_NAME};

/// Marker of the last registered extra (sync or `config embedder`;
/// trimmed; unknown is ignored). The venv sends via
/// [`derived_from_venv`].
pub const INSTALLED_EXTRA_PATH: &str = ".tepochcalli/.installed-extra";

/// Known Extras: The same literals that `sync_extra` can return.
const KNOWN_EXTRAS: [&str; 4] = ["cpu", "cu126", "cu130", "rocm714"];

/// Validates an extra (trimmed) against known
/// ones.
fn known(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    KNOWN_EXTRAS.iter().copied().find(|extra| *extra == trimmed)
}

/// Synthetic parameters for sync `(device, vendor, cc)`.
pub(crate) type SyncParams = (Option<&'static str>, Option<GpuVendor>, Option<(u8, u8)>);

/// Extra that `device`/vendor/CC sync will install (venv `sync_extra`).
#[must_use]
pub fn extra_for_sync(
    device: Option<&str>,
    vendor: Option<GpuVendor>,
    cc: Option<(u8, u8)>,
) -> &'static str {
    super::installer_venv::sync_extra(device, vendor, cc)
}

/// Synthetic triple that `sync_extra` maps exactly to `extra`: U4/U5 and
/// V-19 reuse an already resolved extra without re-polling the host or
/// touching `installer_venv.rs`. `None` = unknown extra.
#[must_use]
pub(crate) fn params_for_extra(extra: &str) -> Option<SyncParams> {
    match extra {
        "cpu" => Some((None, None, None)),
        "cu126" => Some((Some("cuda"), Some(GpuVendor::Nvidia), Some((6, 0)))),
        "cu130" => Some((Some("cuda"), Some(GpuVendor::Nvidia), Some((8, 0)))),
        "rocm714" => Some((Some("cuda"), Some(GpuVendor::Amd), None)),
        _ => None,
    }
}

/// Record `extra` as the last extra registered (after a verified sync or
/// after writing the `config embedder` TOML). venv sends via
/// [`derived_from_venv`]; the marker is the endorsement. Best-effort: An IO
/// failure does not break the operation. Reject `.tepochcalli`
/// symlink/no-dir and use a single tmp (`create_new`) + `rename` to not
/// follow links when writing.
pub fn record_sync(vault: &Path, extra: &str) {
    let Some(extra) = known(extra) else {
        return;
    };
    let path = vault.join(INSTALLED_EXTRA_PATH);
    let Some(parent) = path.parent() else {
        return;
    };
    let Ok(meta) = std::fs::symlink_metadata(parent) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return;
    }
    let tmp = parent.join(format!(".installed-extra.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let Ok(mut file) = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
    else {
        return;
    };
    if file.write_all(format!("{extra}\n").as_bytes()).is_err() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    drop(file);
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Reads the validated marker (`None` if missing, unreadable or
/// unknown).
#[must_use]
pub fn read_marker(vault: &Path) -> Option<&'static str> {
    let body = std::fs::read_to_string(vault.join(INSTALLED_EXTRA_PATH)).ok()?;
    known(&body)
}

/// Derives the extra from venv's `torch-*.dist-info`
/// (`lib/python*/site-packages` on Unix, `Lib/site-packages` on Windows). No
/// recognizable suffix ⇒ `None`; two recognized suffixes that do not match are
/// ambiguous evidence ⇒ `None` (marker decides).
#[must_use]
pub fn derived_from_venv(vault: &Path) -> Option<&'static str> {
    let venv = runtime_dir(vault).join(VENV_DIR_NAME);
    let mut sites = Vec::new();
    if let Ok(entries) = std::fs::read_dir(venv.join("lib")) {
        sites.extend(
            entries
                .flatten()
                .map(|entry| entry.path().join("site-packages"))
                .filter(|site| site.is_dir()),
        );
    }
    let win = venv.join("Lib").join("site-packages");
    if win.is_dir() {
        sites.push(win);
    }
    let mut found = None;
    for site in sites {
        let Ok(entries) = std::fs::read_dir(site) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(extra) = name.to_str().and_then(torch_extra_from_dist_info) else {
                continue;
            };
            match found {
                None => found = Some(extra),
                Some(prev) if prev == extra => {}
                Some(_) => return None,
            }
        }
    }
    found
}

fn torch_extra_from_dist_info(name: &str) -> Option<&'static str> {
    let version = name.strip_prefix("torch-")?.strip_suffix(".dist-info")?;
    let (_, suffix) = version.rsplit_once('+')?;
    match suffix {
        "cpu" => Some("cpu"),
        "cu126" => Some("cu126"),
        "cu130" => Some("cu130"),
        "rocm7.14" => Some("rocm714"),
        _ => None,
    }
}

/// Extra actually installed: venv `torch` commands (done); the marker is the
/// fallback if the venv does not give readable evidence.
#[must_use]
pub fn effective_extra(vault: &Path) -> Option<&'static str> {
    derived_from_venv(vault).or_else(|| read_marker(vault))
}

/// Positive-evidence incompatibility (TD-92): a persisted `cuda`/`cuda:N`
/// device over a CPU-only torch extra can never run — the flow precheck
/// (`E_DEVICE_UNSUPPORTED`) would reject every load. Unknown extra (`None`)
/// is NOT rejected here: with no evidence the FS check stays silent and the
/// runtime/gate precheck stays the typed proof.
#[must_use]
pub fn device_extra_incompatible(device: Option<&str>, extra: Option<&str>) -> bool {
    matches!(device, Some(d) if d == "cuda" || d.starts_with("cuda:")) && extra == Some("cpu")
}

/// Remedy named in every device-incompatibility detail (single remedy).
pub const DEVICE_REMEDY: &str =
    "remedy: `uvx tepochcalli config embedder` and choose a compatible device (e.g. cpu)";

/// Cheap device probe (no model load): `torch` itself is the oracle — a
/// tiny kernel on the requested device fails on a CPU wheel, an unavailable
/// CUDA, an out-of-range index or an arch the wheel does not compile. The
/// device travels as `argv[1]`, never interpolated into the script.
const DEVICE_CHECK: &str = "import sys, torch; d = sys.argv[1]; \
assert torch.cuda.is_available(), f'device {d!r}: CUDA not available in this torch build'; \
assert float((torch.ones(3, device=d) + 1).sum().cpu()) == 6.0, f'device {d!r}: kernel did not run'";

/// Runs [`DEVICE_CHECK`] with the venv interpreter; non-zero status is a
/// typed `PhaseFailed` (the caller stashes the remedy detail). Non-CUDA
/// devices are a no-op — cpu/mps/auto run on any wheel.
pub fn run_device_probe(
    proc: &dyn CommandRunner,
    vault: &Path,
    device: &str,
) -> Result<(), WizardError> {
    if !(device == "cuda" || device.starts_with("cuda:")) {
        return Ok(());
    }
    let project = runtime_dir(vault);
    let python = venv_python(&project.join(VENV_DIR_NAME));
    let interpreter = python.to_str().ok_or(WizardError::Internal)?;
    let out = proc.run_with_timeout(
        interpreter,
        &["-P", "-c", DEVICE_CHECK, device],
        &project,
        &[],
        std::time::Duration::from_secs(120),
    )?;
    if out.status == 0 {
        Ok(())
    } else {
        Err(WizardError::PhaseFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        derived_from_venv, device_extra_incompatible, effective_extra, params_for_extra,
        read_marker, record_sync, run_device_probe, DEVICE_CHECK, INSTALLED_EXTRA_PATH,
    };
    use crate::domain::WizardError;
    use crate::ports::{CommandOutput, CommandRunner};
    use std::cell::RefCell;
    use std::path::Path;

    /// Records argv and answers with a scripted status (probe fake).
    struct ProbeFake {
        status: i32,
        calls: RefCell<Vec<Vec<String>>>,
    }

    impl CommandRunner for ProbeFake {
        fn run(
            &self,
            _program: &str,
            args: &[&str],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|arg| (*arg).to_string()).collect());
            Ok(CommandOutput {
                status: self.status,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn vault_with_dist_info(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("vault fixture");
        let site = dir
            .path()
            .join(".tepochcalli/venv/lib/python3.12/site-packages");
        std::fs::create_dir_all(&site).expect("site-packages");
        for name in names {
            std::fs::create_dir_all(site.join(name)).expect("dist-info");
        }
        dir
    }

    fn empty_vault() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("vault fixture");
        std::fs::create_dir(dir.path().join(".tepochcalli")).expect("runtime dir");
        dir
    }

    #[test]
    fn marker_roundtrip_validates_and_ignores_unknown() {
        let dir = empty_vault();
        record_sync(dir.path(), "cu126");
        assert_eq!(read_marker(dir.path()), Some("cu126"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join(INSTALLED_EXTRA_PATH)).expect("marker"),
            "cu126\n"
        );
        std::fs::write(dir.path().join(INSTALLED_EXTRA_PATH), "  rocm714 \n").expect("marker");
        assert_eq!(read_marker(dir.path()), Some("rocm714"));
        std::fs::write(dir.path().join(INSTALLED_EXTRA_PATH), "bogus\n").expect("marker");
        assert_eq!(read_marker(dir.path()), None, "unknown is ignored");
        record_sync(dir.path(), "bogus");
        assert_eq!(
            std::fs::read_to_string(dir.path().join(INSTALLED_EXTRA_PATH)).expect("marker"),
            "bogus\n",
            "an unknown extra does not overwrite the marker"
        );
    }

    #[test]
    fn derives_the_torch_extra_from_dist_info() {
        for (name, expected) in [
            ("torch-2.15.0+cpu.dist-info", Some("cpu")),
            ("torch-2.14.1+cu126.dist-info", Some("cu126")),
            ("torch-2.14.1+cu130.dist-info", Some("cu130")),
            ("torch-2.14.1+rocm7.14.dist-info", Some("rocm714")),
            ("torch-2.14.1.dist-info", None),
            ("torch-2.14.1+mdk.dist-info", None),
            ("torchvision-0.1+cu130.dist-info", None),
        ] {
            let vault = vault_with_dist_info(&[name]);
            assert_eq!(derived_from_venv(vault.path()), expected, "{name}");
        }
        let conflict =
            vault_with_dist_info(&["torch-2.14.1+cpu.dist-info", "torch-3.99.0+cu130.dist-info"]);
        assert_eq!(
            derived_from_venv(conflict.path()),
            None,
            "conflicting suffixes ⇒ ambiguous evidence"
        );
        let win = tempfile::tempdir().expect("vault fixture");
        std::fs::create_dir_all(
            win.path()
                .join(".tepochcalli/venv/Lib/site-packages/torch-2.14.1+cu126.dist-info"),
        )
        .expect("dist-info windows");
        assert_eq!(derived_from_venv(win.path()), Some("cu126"));
    }

    #[test]
    fn effective_prefers_the_venv_over_the_marker() {
        let vault = vault_with_dist_info(&["torch-2.14.1+cu126.dist-info"]);
        record_sync(vault.path(), "cpu");
        assert_eq!(effective_extra(vault.path()), Some("cu126"));
        let marked = empty_vault();
        record_sync(marked.path(), "rocm714");
        assert_eq!(effective_extra(marked.path()), Some("rocm714"));
        let none = empty_vault();
        assert_eq!(effective_extra(none.path()), None);
    }

    #[test]
    fn record_sync_is_best_effort_and_rejects_bad_parents() {
        let as_file = tempfile::tempdir().expect("vault fixture");
        std::fs::write(as_file.path().join(".tepochcalli"), b"not a dir").expect("file parent");
        record_sync(as_file.path(), "cpu");
        assert_eq!(read_marker(as_file.path()), None);

        let missing = tempfile::tempdir().expect("vault fixture");
        record_sync(missing.path(), "cpu");
        assert_eq!(
            read_marker(missing.path()),
            None,
            "with no runtime nothing is created"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let dir = tempfile::tempdir().expect("vault fixture");
            let outside = tempfile::tempdir().expect("outside fixture");
            symlink(outside.path(), dir.path().join(".tepochcalli")).expect("symlink padre");
            record_sync(dir.path(), "cu126");
            assert_eq!(read_marker(dir.path()), None, "padre symlink rechazado");
            assert!(!outside.path().join(".installed-extra").exists());

            let dir = empty_vault();
            let victim = outside.path().join("victim");
            std::fs::write(&victim, b"intact").expect("victim fixture");
            let tmp = dir.path().join(format!(
                ".tepochcalli/.installed-extra.{}.tmp",
                std::process::id()
            ));
            symlink(&victim, &tmp).expect("symlink tmp");
            record_sync(dir.path(), "cu126");
            assert_eq!(std::fs::read(&victim).expect("victim"), b"intact");
            assert_eq!(read_marker(dir.path()), Some("cu126"));
            assert!(
                !tmp.exists(),
                "the tmp symlink is removed without being followed"
            );
        }
    }

    /// TD-92: only positive evidence convicts — `cuda*` over the `cpu`
    /// extra; GPU extras (cu126/cu130/rocm714) and cpu devices pass, and
    /// unknown evidence (`None`) never rejects on FS alone.
    #[test]
    fn device_extra_incompatible_only_for_cuda_over_cpu_torch() {
        for device in ["cuda", "cuda:0", "cuda:9"] {
            assert!(
                device_extra_incompatible(Some(device), Some("cpu")),
                "{device} over cpu torch"
            );
            for extra in ["cu126", "cu130", "rocm714"] {
                assert!(
                    !device_extra_incompatible(Some(device), Some(extra)),
                    "{device} over {extra} torch"
                );
            }
            assert!(
                !device_extra_incompatible(Some(device), None),
                "{device} unknown"
            );
        }
        for device in ["cpu", "mps", "auto"] {
            assert!(
                !device_extra_incompatible(Some(device), Some("cpu")),
                "{device}"
            );
            assert!(
                !device_extra_incompatible(Some(device), Some("cu130")),
                "{device}"
            );
        }
        assert!(!device_extra_incompatible(None, Some("cpu")), "no device");
    }

    /// TD-92 probe: device travels as argv (never interpolated), a capable
    /// fake passes and a failing kernel/CUDA exits typed; non-CUDA is a no-op.
    #[test]
    fn device_probe_passes_argv_and_types_failure() {
        let vault = tempfile::tempdir().expect("vault fixture");
        let ok = ProbeFake {
            status: 0,
            calls: RefCell::new(Vec::new()),
        };
        run_device_probe(&ok, vault.path(), "cuda:2").expect("capable fake passes");
        let calls = ok.calls.borrow();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0][0], "-P");
        assert_eq!(calls[0][1], "-c");
        assert_eq!(calls[0][2], DEVICE_CHECK, "script is the shared constant");
        assert_eq!(calls[0][3], "cuda:2", "device as argv, not interpolated");
        drop(calls);

        let bad = ProbeFake {
            status: 1,
            calls: RefCell::new(Vec::new()),
        };
        assert_eq!(
            run_device_probe(&bad, vault.path(), "cuda"),
            Err(WizardError::PhaseFailed),
            "cpu torch / no CUDA / bad index / unsupported arch ⇒ typed failure"
        );
        assert_eq!(
            run_device_probe(&bad, vault.path(), "cpu"),
            Ok(()),
            "non-CUDA devices never probe"
        );
        assert_eq!(bad.calls.borrow().len(), 1, "cpu device spawns nothing");
    }

    #[test]
    fn synthetic_triple_round_trips_through_sync_extra() {
        for extra in ["cpu", "cu126", "cu130", "rocm714"] {
            let (device, vendor, cc) = params_for_extra(extra).expect("extra conocido");
            assert_eq!(
                super::super::installer_venv::sync_extra(device, vendor, cc),
                extra,
                "{extra}"
            );
        }
        assert!(params_for_extra("bogus").is_none());
    }
}
