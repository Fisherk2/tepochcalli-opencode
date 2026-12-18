//! Layout and materialization of model snapshots (`<slug>@<sha>`, D59).
//!
//! `MODEL_DIR` from vault → `<models>/<slug>@<sha>/`; the SAME formula as
//! `tepochcalli_flow.config.Config.embedding_model_path`. Here live the
//! name, the reading of names, the purging of partials and the
//! materialization rule that the writer, the gate and the rollback share.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::is_sha40_revision;

/// Workspace `.cache/` from flow: the library cleans interrupted blobs
/// in its `finally`, so it is not useful for resuming between
/// processes; It is kept as a workspace, it is never purged.
pub(super) const MODEL_CACHE_DIR: &str = ".cache";

/// `BAAI/bge-m3` → `BAAI__bge-m3`: an id with `/` cannot nest the snapshot
/// directory. Mirror of `tepochcalli_flow.config.model_slug`.
#[must_use]
pub fn model_slug(model: &str) -> String {
    model.replace('/', "__")
}

/// Stable model snapshot: `<models>/<slug>@<sha>/` — the SAME formula as
/// `tepochcalli_flow.config.Config.embedding_model_path` (D59).
#[must_use]
pub fn snapshot_dir(models_base: &Path, model: &str, revision: &str) -> PathBuf {
    models_base.join(format!("{}@{revision}", model_slug(model)))
}

/// `<slug>@` prefix of model snapshots: the directory created by
/// `snapshot_dir` starts like this; D2, gate and offline reuse compare
/// it.
#[must_use]
pub fn snapshot_prefix(model: &str) -> String {
    format!("{}@", model_slug(model))
}

/// Names of the `models_base` snapshots (R-offline-2). `.cache/` is
/// excluded: `purge_new_snapshots` retains it as a workspace.
#[must_use]
pub fn snapshot_names(models_base: &Path) -> BTreeSet<String> {
    std::fs::read_dir(models_base)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != MODEL_CACHE_DIR)
                .collect()
        })
        .unwrap_or_default()
}

/// Delete ONLY the snapshots that were not in `before`: the canonical
/// snapshot and the `.cache/` workspace are never touched. fs errors are
/// ignored (hygiene, not user data).
pub fn purge_new_snapshots(models_base: &Path, before: &BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(models_base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != MODEL_CACHE_DIR && !before.contains(&name) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// `true` when the snapshot exists, fetches `config.json` and at least one
/// real weight (`*.safetensors` or `*.bin`) with bytes. It is MORE strict
/// than the read path (`model_store.is_materialized`, which accepts any
/// non-empty dir): the `.cache/` is written by HF even if the download dies,
/// and a partial snapshot (only `config.json`, SIGKILL) does not load. HF
/// snapshots link to `../../blobs/`: size is measured over the link
/// destination. The writer, gate and rollback use this rule.
#[must_use]
pub fn snapshot_is_materialized(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let mut found = (false, false);
    visit_snapshot(dir, &mut found);
    found.0 && found.1
}

/// Walks through the snapshot tree looking for `(config.json, weight with
/// bytes)`. Does not follow directory links (avoids cycles); it does follow
/// file links to measure the current blob.
fn visit_snapshot(dir: &Path, found: &mut (bool, bool)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue; // broken link: does not count
        };
        if meta.is_dir() {
            let is_link = entry.file_type().is_ok_and(|entry| entry.is_symlink());
            if !is_link && name != MODEL_CACHE_DIR {
                visit_snapshot(&path, found);
            }
        } else if meta.is_file() {
            if name == "config.json" {
                found.0 = true;
            } else if is_weight_name(&name) && meta.len() > 0 {
                found.1 = true;
            }
        }
        if found.0 && found.1 {
            return;
        }
    }
}

/// Peso real del snapshot: formato seguro (safetensors) o pickle (`*.bin`).
fn is_weight_name(name: &str) -> bool {
    name.ends_with(".safetensors") || name.ends_with(".bin")
}

/// V-18/P2: preserves the materialized snapshots and purges the rest of the
/// new (partials from a canceled download, loose or half directories). A
/// snapshot is `<slug>@<sha-40>` with `config.json` and weights
/// (`snapshot_is_materialized`); any other new names are purged even if they
/// have content (never materialized by the installer). Returns `true` if you
/// deleted something.
#[must_use]
pub fn retain_complete_purge_new(models_base: &Path, before: &BTreeSet<String>) -> bool {
    let Ok(entries) = std::fs::read_dir(models_base) else {
        return false;
    };
    let mut removed = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == MODEL_CACHE_DIR || before.contains(&name) {
            continue;
        }
        let path = entry.path();
        let complete =
            path.is_dir() && snapshot_name_is_pinned(&name) && snapshot_is_materialized(&path);
        if complete {
            continue;
        }
        let outcome = if path.is_dir() && !is_symlink(&path) {
            std::fs::remove_dir_all(&path).map_err(|_| ())
        } else {
            // Loose or linked: unlink without following
            // it.
            std::fs::remove_file(&path).map_err(|_| ())
        };
        if outcome.is_ok() {
            removed = true;
        }
    }
    removed
}

/// `true` when the name is a pinned snapshot (`<slug>@<sha-40>`, SAME
/// formula as `snapshot_dir`/D59).
pub(super) fn snapshot_name_is_pinned(name: &str) -> bool {
    name.rsplit_once('@')
        .is_some_and(|(_, sha)| is_sha40_revision(sha))
}

/// `true` when `path` is a link (never followed to decide deletion).
fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "abcdef1234567890abcdef1234567890abcdef12";

    /// `BAAI/bge-m3` → UN nivel de directorio, no una ruta anidada (misma
    /// fórmula que `tepochcalli_flow.config.model_slug`, D59).
    #[test]
    fn slug_y_snapshot_siguen_la_formula_del_flow() {
        assert_eq!(model_slug("BAAI/bge-m3"), "BAAI__bge-m3");
        assert_eq!(
            model_slug("paraphrase-multilingual-MiniLM-L12-v2"),
            "paraphrase-multilingual-MiniLM-L12-v2"
        );
        assert_eq!(
            snapshot_dir(Path::new("/m"), "BAAI/bge-m3", SHA),
            Path::new("/m").join(format!("BAAI__bge-m3@{SHA}"))
        );
    }

    /// R-offline-2: la purga borra SOLO lo que nació durante la descarga
    /// cancelada; el snapshot previo y el workspace `.cache/` sobreviven.
    #[test]
    fn purge_borra_solo_el_snapshot_nuevo() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let old = base.path().join("old@sha");
        let new = base.path().join("new@sha");
        if let Err(err) = std::fs::create_dir_all(&old) {
            panic!("mkdir old: {err}");
        }
        let before = snapshot_names(base.path());
        for dir in [&new, &base.path().join(".cache")] {
            if let Err(err) = std::fs::create_dir_all(dir) {
                panic!("mkdir: {err}");
            }
        }
        if let Err(err) =
            std::fs::write(base.path().join(".cache").join("partial.incomplete"), b"x")
        {
            panic!("write cache: {err}");
        }
        purge_new_snapshots(base.path(), &before);
        assert!(old.is_dir(), "un modelo previo legítimo nunca se toca");
        assert!(
            !new.exists(),
            "el parcial de la descarga cancelada se borra"
        );
        assert!(
            base.path().join(".cache/partial.incomplete").is_file(),
            "`.cache/` se conserva como workspace"
        );
    }

    /// V-18/P2: el rollback conserva el snapshot completo y purga solo el
    /// parcial; el workspace `.cache/` y lo previo sobreviven.
    #[test]
    fn retain_conserva_el_snapshot_completo_y_purga_el_parcial() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const DONE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let old = base.path().join(format!("old@{OLD}"));
        let done = base.path().join(format!("new@{DONE}"));
        let partial = base.path().join("half@incomplete");
        for dir in [&old, &done, &partial, &base.path().join(".cache")] {
            if let Err(err) = std::fs::create_dir_all(dir) {
                panic!("mkdir: {err}");
            }
        }
        if let Err(err) = std::fs::write(done.join("config.json"), b"{}") {
            panic!("write config: {err}");
        }
        if let Err(err) = std::fs::write(done.join("model.safetensors"), b"x") {
            panic!("write: {err}");
        }
        assert!(snapshot_is_materialized(&done));
        assert!(!snapshot_is_materialized(&partial));
        assert!(!snapshot_is_materialized(&base.path().join(".cache")));
        let before: BTreeSet<String> = BTreeSet::from([format!("old@{OLD}")]);
        assert!(retain_complete_purge_new(base.path(), &before));
        assert!(old.is_dir(), "lo previo nunca se toca");
        assert!(done.is_dir(), "el snapshot completo se conserva");
        assert!(!partial.exists(), "el parcial se purga");
        assert!(
            base.path().join(".cache").is_dir(),
            "`.cache/` se conserva como workspace"
        );
        assert!(!retain_complete_purge_new(base.path(), &before));
    }

    #[test]
    fn snapshot_names_tolerates_a_missing_models_dir() {
        let Ok(base) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        assert!(snapshot_names(&base.path().join("no-existe")).is_empty());
        purge_new_snapshots(&base.path().join("no-existe"), &BTreeSet::new());
    }
}
