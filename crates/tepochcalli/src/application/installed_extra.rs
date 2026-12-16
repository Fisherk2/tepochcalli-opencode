//! Extra efectivo de torch del venv (enmienda beta.20, FZ-4): el `torch`
//! presente en el venv (`torch-*.dist-info`) es la evidencia; el marker
//! `.tepochcalli/.installed-extra` guarda el último extra registrado (sync
//! verificado o `config embedder`) como respaldo. `installer_venv.rs` no
//! crece: un extra ya resuelto viaja a `sync_extra` como triple sintético.

use std::io::Write as _;
use std::path::Path;

use crate::ports::GpuVendor;

use super::installer::{runtime_dir, VENV_DIR_NAME};

/// Marker del último extra registrado (sync o `config embedder`; trimmed;
/// desconocido se ignora). El venv manda vía [`derived_from_venv`].
pub const INSTALLED_EXTRA_PATH: &str = ".tepochcalli/.installed-extra";

/// Extras conocidos: los mismos literales que `sync_extra` puede devolver.
const KNOWN_EXTRAS: [&str; 4] = ["cpu", "cu126", "cu130", "rocm714"];

/// Valida un extra (trimmed) contra los conocidos.
fn known(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    KNOWN_EXTRAS.iter().copied().find(|extra| *extra == trimmed)
}

/// Parámetros sintéticos de sync `(device, vendor, cc)`.
pub(crate) type SyncParams = (Option<&'static str>, Option<GpuVendor>, Option<(u8, u8)>);

/// Extra que el sync de `device`/vendor/CC instalará (`sync_extra` del venv).
#[must_use]
pub fn extra_for_sync(
    device: Option<&str>,
    vendor: Option<GpuVendor>,
    cc: Option<(u8, u8)>,
) -> &'static str {
    super::installer_venv::sync_extra(device, vendor, cc)
}

/// Triple sintético que `sync_extra` mapea exactamente a `extra`: U4/U5 y
/// V-19 reutilizan un extra ya resuelto sin re-sondear el host ni tocar
/// `installer_venv.rs`. `None` = extra desconocido.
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

/// Graba `extra` como el último extra registrado (tras un sync verificado o
/// tras escribir el TOML de `config embedder`). El venv manda vía
/// [`derived_from_venv`]; el marker es el respaldo. Best-effort: un fallo de
/// IO no rompe la operación. Rechaza `.tepochcalli` symlink/no-dir y usa un
/// tmp único (`create_new`) + `rename` para no seguir enlaces al escribir.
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

/// Lee el marker validado (`None` si falta, ilegible o desconocido).
#[must_use]
pub fn read_marker(vault: &Path) -> Option<&'static str> {
    let body = std::fs::read_to_string(vault.join(INSTALLED_EXTRA_PATH)).ok()?;
    known(&body)
}

/// Deriva el extra del `torch-*.dist-info` del venv (`lib/python*/site-packages`
/// en Unix, `Lib/site-packages` en Windows). Sin sufijo reconocible ⇒ `None`;
/// dos sufijos reconocidos que no coinciden son evidencia ambigua ⇒ `None`
/// (decide el marker).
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

/// Extra realmente instalado: el `torch` del venv manda (hecho); el marker es
/// el respaldo si el venv no da evidencia legible.
#[must_use]
pub fn effective_extra(vault: &Path) -> Option<&'static str> {
    derived_from_venv(vault).or_else(|| read_marker(vault))
}

#[cfg(test)]
mod tests {
    use super::{
        derived_from_venv, effective_extra, params_for_extra, read_marker, record_sync,
        INSTALLED_EXTRA_PATH,
    };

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
        assert_eq!(read_marker(dir.path()), None, "desconocido se ignora");
        record_sync(dir.path(), "bogus");
        assert_eq!(
            std::fs::read_to_string(dir.path().join(INSTALLED_EXTRA_PATH)).expect("marker"),
            "bogus\n",
            "un extra desconocido no pisa el marker"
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
            "sufijos en conflicto ⇒ evidencia ambigua"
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
            "sin runtime no crea nada"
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
            assert!(!tmp.exists(), "el tmp symlink se retira sin seguirse");
        }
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
