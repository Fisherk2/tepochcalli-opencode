//! T19: borrado bottom-up de un scope de H8 con paralelismo acotado y `std`
//! exclusivamente. Módulo profundo: una única entrada pública ([`remove_scope`])
//! esconde el recorrido, la verificación de frontera, la cola de workers y los
//! contadores. Nunca sigue symlinks: canonicaliza el directorio padre y usa
//! `DirEntry::file_type()`; el destino de un enlace jamás se canoniza.
//!
//! `std::fs::canonicalize` + `starts_with(vault)` acotan cada directorio que se
//! va a vaciar. Los hijos se construyen como `directorio_canónico.join(nombre)`
//! (un solo componente), así que ninguna entrada puede escapar del vault.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::domain::{CancelToken, WizardError};

use super::maintenance::{map_fs, Removal};

/// Techo de workers por fase (decisión T19; sin dependencias).
const WORKERS: usize = 8;

/// Tope de rutas por lote: el llamador ve avance real entre lotes sin que el
/// coste de lanzar workers por lote pese.
const BATCH: usize = 512;

/// Cadencia máxima de los informes de avance (≈4 por segundo).
const REPORT_EVERY: Duration = Duration::from_millis(250);

/// Avance del borrado: entradas desvinculadas y total conocido del scope
/// (`files + dirs + raíz`, calculado en el recorrido previo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemovalProgress {
    /// Entradas desvinculadas hasta este informe.
    pub done: u64,
    /// Total que este scope tenía al empezar; `0` solo si aún no se contó.
    pub total: u64,
}

#[derive(Clone, Copy)]
enum Op {
    File,
    Dir,
}

/// Borra `scope` (directorio bajo `vault`) sin seguir symlinks. `NotFound` es
/// no-op; un fichero corrupted en lugar de directorio falla tipado. Cualquier
/// error de worker se propaga: nunca se informa éxito parcial.
pub fn remove_scope(
    vault: &Path,
    scope: &Path,
    cancel: &CancelToken,
) -> Result<Removal, WizardError> {
    remove_scope_with_progress(vault, scope, cancel, &mut |_| {})
}

/// Igual que [`remove_scope`] y, además, informa del avance por lotes REALES
/// (entradas desvinculadas y total del scope) como mucho ~4 veces/s.
pub fn remove_scope_with_progress(
    vault: &Path,
    scope: &Path,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(&RemovalProgress),
) -> Result<Removal, WizardError> {
    let kind = match std::fs::symlink_metadata(scope) {
        Ok(metadata) => metadata.file_type(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Removal::default()),
        Err(err) => return Err(map_fs(err)),
    };
    if !kind.is_dir() {
        return Err(WizardError::PermissionDenied);
    }
    let vault_root = vault.canonicalize().map_err(map_fs)?;
    let root = scope.canonicalize().map_err(map_fs)?;
    if !root.starts_with(&vault_root) {
        return Err(WizardError::PermissionDenied);
    }

    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    collect(&root, &vault_root, 0, cancel, &mut files, &mut dirs)?;
    files.sort();
    dirs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let total_entries = (files.len() + dirs.len() + 1) as u64;

    let mut reporter = Reporter {
        on_progress,
        last: None,
    };
    let mut total = Removal::default();
    for batch in files.chunks(BATCH) {
        total = accumulate(total, run_batch(batch, Op::File, cancel)?);
        reporter.report(total.entries_removed, total_entries);
    }
    let mut start = 0;
    while start < dirs.len() {
        let depth = dirs[start].0;
        let end = dirs[start..]
            .iter()
            .position(|(entry_depth, _)| *entry_depth != depth)
            .map_or(dirs.len(), |offset| start + offset);
        // Los niveles más profundos se vacían primero: ningún `remove_dir`
        // ve un hijo vivo, aunque los workers corran en paralelo en el nivel.
        let level: Vec<PathBuf> = dirs[start..end]
            .iter()
            .map(|(_, path)| path.clone())
            .collect();
        for batch in level.chunks(BATCH) {
            total = accumulate(total, run_batch(batch, Op::Dir, cancel)?);
            reporter.report(total.entries_removed, total_entries);
        }
        start = end;
    }
    match std::fs::remove_dir(&root) {
        Ok(()) => total.entries_removed += 1,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(map_fs(err)),
    }
    reporter.finish(total.entries_removed, total_entries);
    Ok(total)
}

/// `Deleting .tepochcalli/ (12,340/45,001 entries · 27%)`: entradas reales y,
/// con total conocido del recorrido previo, porcentaje real. Sin total, solo
/// el conteo — nunca un porcentaje inventado.
#[must_use]
pub fn deleting_line(label: &str, advance: &RemovalProgress) -> String {
    let done = thousands(advance.done);
    if advance.total == 0 {
        return format!("{label} ({done} entries)");
    }
    let percent = (u128::from(advance.done) * 100 / u128::from(advance.total)) as u64;
    format!(
        "{label} ({done}/{} entries · {percent}%)",
        thousands(advance.total)
    )
}

/// `12340` → `12,340`.
fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Informes de avance acotados en frecuencia; el último siempre se emite.
struct Reporter<'a> {
    on_progress: &'a mut dyn FnMut(&RemovalProgress),
    last: Option<Instant>,
}

impl Reporter<'_> {
    fn report(&mut self, done: u64, total: u64) {
        let due = self.last.is_none_or(|at| at.elapsed() >= REPORT_EVERY);
        if due {
            self.emit(done, total);
        }
    }

    fn finish(&mut self, done: u64, total: u64) {
        self.emit(done, total);
    }

    fn emit(&mut self, done: u64, total: u64) {
        self.last = Some(Instant::now());
        (self.on_progress)(&RemovalProgress { done, total });
    }
}

/// Recorrido previo (un solo hilo): clasifica rutas Canónicas y comprueba la
/// frontera antes de que cualquier worker desvincule algo.
fn collect(
    dir: &Path,
    vault_root: &Path,
    depth: usize,
    cancel: &CancelToken,
    files: &mut Vec<PathBuf>,
    dirs: &mut Vec<(usize, PathBuf)>,
) -> Result<(), WizardError> {
    let canonical = match dir.canonicalize() {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(map_fs(err)),
    };
    if !canonical.starts_with(vault_root) {
        return Err(WizardError::PermissionDenied);
    }
    let entries = match std::fs::read_dir(&canonical) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(map_fs(err)),
    };
    for entry in entries {
        if cancel.is_cancelled() {
            return Err(WizardError::UserAborted);
        }
        let entry = entry.map_err(map_fs)?;
        let path = canonical.join(entry.file_name());
        if !path.starts_with(vault_root) {
            return Err(WizardError::PermissionDenied);
        }
        // `file_type`, NUNCA `metadata`: un symlink a directorio se desvincula
        // como fichero y su destino (puede estar fuera del vault) no se toca.
        if entry.file_type().map_err(map_fs)?.is_dir() {
            dirs.push((depth + 1, path.clone()));
            collect(&path, vault_root, depth + 1, cancel, files, dirs)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Una cola compartida por `min(8, paths.len())` workers scoped. La barrera
/// implícita al cerrar el `thread::scope` garantiza que la siguiente fase no
/// empiece hasta que todas las entradas de ésta estén resueltas.
fn run_batch(paths: &[PathBuf], op: Op, cancel: &CancelToken) -> Result<Removal, WizardError> {
    if paths.is_empty() {
        return Ok(Removal::default());
    }
    let workers = WORKERS.min(paths.len());
    let queue = Mutex::new(VecDeque::from(paths.to_vec()));
    let removed = AtomicU64::new(0);
    let failed = AtomicBool::new(false);
    let error: Mutex<Option<WizardError>> = Mutex::new(None);

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if cancel.is_cancelled() {
                    record(&error, &failed, WizardError::UserAborted);
                    break;
                }
                if failed.load(Ordering::Relaxed) {
                    break;
                }
                let Some(path) = queue
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .pop_front()
                else {
                    break;
                };
                let outcome = match op {
                    Op::File => std::fs::remove_file(&path),
                    Op::Dir => std::fs::remove_dir(&path),
                };
                match outcome {
                    Ok(()) => {
                        removed.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => {
                        record(&error, &failed, map_fs(err));
                        break;
                    }
                }
            });
        }
    });

    match error.into_inner().unwrap_or_else(PoisonError::into_inner) {
        Some(err) => Err(err),
        None => Ok(Removal {
            entries_removed: removed.load(Ordering::Relaxed),
            workers_used: workers,
        }),
    }
}

fn record(error: &Mutex<Option<WizardError>>, failed: &AtomicBool, err: WizardError) {
    *error.lock().unwrap_or_else(PoisonError::into_inner) = Some(err);
    failed.store(true, Ordering::Relaxed);
}

fn accumulate(total: Removal, batch: Removal) -> Removal {
    Removal {
        entries_removed: total.entries_removed + batch.entries_removed,
        workers_used: total.workers_used.max(batch.workers_used),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_borrado_reporta_lotes_reales_y_cierra_en_el_total() {
        let vault = tempfile::tempdir().expect("vault");
        let scope = vault.path().join("scope");
        std::fs::create_dir_all(scope.join("sub")).expect("dirs");
        for index in 0..600 {
            std::fs::write(scope.join(format!("f{index}")), b"x").expect("file");
        }
        let cancel = CancelToken::new();
        let mut reports: Vec<RemovalProgress> = Vec::new();
        let removal = remove_scope_with_progress(vault.path(), &scope, &cancel, &mut |advance| {
            reports.push(*advance);
        })
        .expect("remove");

        assert!(!scope.exists(), "el scope desaparece");
        let total = removal.entries_removed;
        assert!(total >= 602, "600 ficheros + sub/ + raíz: {total}");
        let first = reports.first().copied().expect("hay informes");
        assert_eq!(
            first.total, total,
            "el total se conoce desde el primer informe"
        );
        assert!(
            first.done > 0 && first.done < total,
            "el primer informe es un lote real, no el final: {first:?}"
        );
        assert_eq!(
            reports.last().map(|advance| advance.done),
            Some(total),
            "el último informe cierra en el total: {reports:?}"
        );
        assert!(
            reports.windows(2).all(|pair| pair[0].done <= pair[1].done),
            "los conteos nunca retroceden: {reports:?}"
        );
    }

    #[test]
    fn la_linea_de_avance_lleva_conteos_reales_y_porcentaje_solo_con_total() {
        let with_total = deleting_line(
            "Deleting .tepochcalli/",
            &RemovalProgress {
                done: 12_340,
                total: 45_001,
            },
        );
        assert_eq!(
            with_total,
            "Deleting .tepochcalli/ (12,340/45,001 entries · 27%)"
        );
        let without_total = deleting_line("Deleting x/", &RemovalProgress { done: 7, total: 0 });
        assert_eq!(without_total, "Deleting x/ (7 entries)");
        assert!(
            !without_total.contains('%'),
            "sin total no se inventa porcentaje: {without_total}"
        );
    }

    #[test]
    fn un_scope_ausente_es_noop_sin_informes() {
        let vault = tempfile::tempdir().expect("vault");
        let cancel = CancelToken::new();
        let mut reports = 0usize;
        let removal = remove_scope_with_progress(
            vault.path(),
            &vault.path().join("nada"),
            &cancel,
            &mut |_| {
                reports += 1;
            },
        )
        .expect("un scope ausente no es un error");
        assert_eq!(removal.entries_removed, 0);
        assert_eq!(reports, 0, "sin trabajo no se informa avance");
    }
}
