//! Layout y materialización de los snapshots de modelo (`<slug>@<sha>`, D59).
//!
//! `MODEL_DIR` del vault → `<models>/<slug>@<sha>/`; la MISMA fórmula que
//! `tepochcalli_flow.config.Config.embedding_model_path`. Aquí viven el
//! nombre, la lectura de nombres, la purga de parciales y la regla de
//! materialización que comparten el writer, el gate y el rollback.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::is_sha40_revision;

use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;

/// Base canónica de modelos del vault (`<vault>/.tepochcalli/models`, ADR-023
/// §4.3 default): I2 descarga aquí, el gate y el rollback la comparten.
#[must_use]
pub fn models_base_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(MODELS_DIR)
}

/// Workspace `.cache/` del flow: la librería limpia los blobs
/// interrumpidos en su `finally`, así que no sirve para reanudar entre
/// procesos; se conserva como workspace, nunca se purga.
pub(super) const MODEL_CACHE_DIR: &str = ".cache";

/// `BAAI/bge-m3` → `BAAI__bge-m3`: un id con `/` no puede anidar el
/// directorio del snapshot. Espejo de `tepochcalli_flow.config.model_slug`.
#[must_use]
pub fn model_slug(model: &str) -> String {
    model.replace('/', "__")
}

/// Snapshot estable del modelo: `<models>/<slug>@<sha>/` — la MISMA fórmula
/// que `tepochcalli_flow.config.Config.embedding_model_path` (D59).
#[must_use]
pub fn snapshot_dir(models_base: &Path, model: &str, revision: &str) -> PathBuf {
    models_base.join(format!("{}@{revision}", model_slug(model)))
}

/// Prefijo `<slug>@` de los snapshots del modelo: el directorio que crea
/// `snapshot_dir` empieza así; D2, el gate y la reutilización offline lo
/// comparan.
#[must_use]
pub fn snapshot_prefix(model: &str) -> String {
    format!("{}@", model_slug(model))
}

/// Nombres de los snapshots de `models_base` (R-offline-2). `.cache/` se
/// excluye: `purge_new_snapshots` la conserva como workspace.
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

/// Borra SOLO los snapshots que no estaban en `before`: el snapshot canónico
/// y el workspace `.cache/` nunca se tocan. Errores de fs se ignoran
/// (higiene, no dato del usuario).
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

/// `true` cuando el snapshot existe, trae `config.json` y al menos un peso
/// real (`*.safetensors` o `*.bin`) con bytes. Es MÁS estricta que el read
/// path (`model_store.is_materialized`, que acepta cualquier dir no vacío):
/// el `.cache/` lo escribe HF aunque la descarga muera, y un snapshot parcial
/// (solo `config.json`, SIGKILL) no carga. Los snapshots de HF enlazan a
/// `../../blobs/`: el tamaño se mide sobre el destino del enlace.
/// El writer, el gate y el rollback usan esta regla.
#[must_use]
pub fn snapshot_is_materialized(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let mut found = (false, false);
    visit_snapshot(dir, &mut found);
    found.0 && found.1
}

/// Recorre el árbol del snapshot buscando `(config.json, peso con bytes)`.
/// No sigue enlaces de directorio (evita ciclos); sí sigue enlaces de fichero
/// para medir el blob real.
fn visit_snapshot(dir: &Path, found: &mut (bool, bool)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue; // enlace roto: no cuenta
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

/// V-18/P2: conserva los snapshots materializados y purga el resto de lo
/// nuevo (parciales de una descarga cancelada, sueltos o directorios a
/// medias). Un snapshot es `<slug>@<sha-40>` con `config.json` y pesos
/// (`snapshot_is_materialized`); cualquier otro nombre nuevo se purga aunque
/// tenga contenido (nunca lo materializó el instalador).
/// Devuelve `true` si borró algo.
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
            // Suelto o enlace: se desvincula sin seguirlo.
            std::fs::remove_file(&path).map_err(|_| ())
        };
        if outcome.is_ok() {
            removed = true;
        }
    }
    removed
}

/// `true` cuando el nombre es un snapshot pineado (`<slug>@<sha-40>`, la
/// MISMA fórmula de `snapshot_dir`/D59).
fn snapshot_name_is_pinned(name: &str) -> bool {
    name.rsplit_once('@')
        .is_some_and(|(_, sha)| is_sha40_revision(sha))
}

/// `true` cuando `path` es un enlace (nunca se sigue para decidir el borrado).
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
