//! Medición del rollback contra el snapshot (split de `rollback.rs`, S3):
//! `verify` declara `leftovers`/`preserved` sin afirmar nada sin comprobar.
//! La compensación (`compensate`) queda en `rollback.rs`; ambas mitades
//! comparten [`super::rollback::InstallSnapshot`].

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;

use super::model_dir;
use super::model_download::{snapshot_is_materialized, snapshot_names, MODEL_CACHE_DIR};
use super::rollback::InstallSnapshot;

/// `true` cuando el estado actual coincide con el del snapshot (`None` =
/// ausente).
pub(super) fn bytes_match(path: &Path, before: Option<&[u8]>) -> bool {
    match before {
        Some(bytes) => std::fs::read(path).is_ok_and(|now| now == bytes),
        None => !path.exists(),
    }
}

pub(super) fn relative(vault: &Path, path: &Path) -> String {
    path.strip_prefix(vault)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Raíces que escribe el instalador: una entrada así en el vault nunca es
/// «contenido del usuario» (es un resto si sobrevive al rollback).
fn is_managed_root(name: &OsStr) -> bool {
    [
        super::installer::OPENCODE_DIR,
        super::installer::RUNTIME_DIR,
        super::installer::RESOURCES_DIR,
        super::installer::TEMPLATES_DIR,
        super::installer::AGENTS_MD,
        super::installer::GITIGNORE,
        super::phase8::OPENCODE_JSON,
    ]
    .iter()
    .any(|root| name == OsStr::new(root))
}

/// Mide el resultado contra el snapshot: (`leftovers`, `preserved`).
pub(super) fn verify(vault: &Path, snapshot: &InstallSnapshot) -> (Vec<String>, Vec<String>) {
    let mut preserved = Vec::new();
    if !snapshot.vault_existed && vault.exists() {
        // P1-2: el vault lo creó esta corrida, pero puede haber ficheros del
        // usuario escritos DURANTE el install. Solo se borra si está vacío.
        if let Ok(entries) = std::fs::read_dir(vault) {
            let mut empty = true;
            let mut managed = false;
            for entry in entries.flatten() {
                empty = false;
                managed |= is_managed_root(&entry.file_name())
                    || super::staging::is_staging_name(&entry.file_name());
            }
            if empty {
                let _ = std::fs::remove_dir(vault);
            } else if !managed {
                // Una raíz gestionada que sigue aquí es un resto, no
                // contenido del usuario: la verificación de abajo lo declara.
                preserved.push(format!("user content at {}", vault.display()));
            }
        }
    }
    // R-offline-3 medido: no se afirma un estado sin comprobarlo.
    let mut leftovers = Vec::new();
    if let Ok(entries) = std::fs::read_dir(vault) {
        for entry in entries.flatten() {
            if super::staging::is_staging_name(&entry.file_name()) {
                leftovers.push(relative(vault, &entry.path()));
            }
        }
    }
    let runtime_dir = vault.join(super::installer::RUNTIME_DIR);
    // P2: si lo único que queda del runtime son snapshots conservados, no es
    // un resto — va declarado en `preserved`, nunca en `leftovers`.
    let only_conserved = !snapshot.runtime_existed
        && runtime_contains_only_conserved_models(&runtime_dir, &snapshot.models);
    if !snapshot.runtime_existed && runtime_dir.is_dir() && !only_conserved {
        // Rama fresca: el runtime no existía en el snapshot. Se camina su
        // contenido (acotado) y se itemiza cada resto, en vez de la sola
        // existencia del directorio. `models/` no se camina: sus snapshots
        // conservados van a `preserved` y los parciales ya los declara
        // `models_leftover` abajo.
        leftovers.extend(runtime_leftovers(vault, &runtime_dir));
    } else if runtime_dir.is_dir() != snapshot.runtime_existed && !only_conserved {
        leftovers.push(relative(vault, &runtime_dir));
    }
    let resources_dir = vault.join(super::installer::RESOURCES_DIR);
    if resources_dir.is_dir() != snapshot.resources_existed {
        leftovers.push(relative(vault, &resources_dir));
    }
    // I1 escribe fuera del runtime: sin medirlo, un fichero suyo que
    // sobreviva se daba por «vault como estaba».
    for (scope, before) in &snapshot.scopes {
        let path = vault.join(scope);
        if path.exists() != *before {
            leftovers.push(relative(vault, &path));
        }
    }
    let opencode_json = vault.join(super::phase8::OPENCODE_JSON);
    if !bytes_match(&opencode_json, snapshot.opencode_json.as_deref()) {
        leftovers.push(relative(vault, &opencode_json));
    }
    for (path, before) in [
        (
            super::embedder_menu::config_path(vault),
            snapshot.config.as_deref(),
        ),
        (
            super::phase7::index_meta_path(vault),
            snapshot.index_meta.as_deref(),
        ),
        (
            vault.join(super::installer::INSTALL_STATE_PATH),
            snapshot.state.as_deref(),
        ),
    ] {
        if !bytes_match(&path, before) {
            leftovers.push(relative(vault, &path));
        }
    }
    let models = model_dir::resolve_silent(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
    if models_leftover(&models, &snapshot.models) {
        leftovers.push(relative(vault, &models));
    }
    // P2: los snapshots completos que esta corrida descargó se conservan a
    // propósito — se declaran como conservados, nunca como resto.
    for name in snapshot_names(&models)
        .difference(&snapshot.models)
        .filter(|name| snapshot_is_materialized(&models.join(name)))
    {
        preserved.push(format!("models/{name} (complete snapshot conserved)"));
    }
    (leftovers, preserved)
}

const MAX_RUNTIME_LEFTOVERS: usize = 20;

/// Restos del runtime fresco, itemizados: se caminan las entradas (sin
/// seguir enlaces de directorio) y se publican las primeras
/// `MAX_RUNTIME_LEFTOVERS` rutas relativas; si hay más, una entrada final
/// declara cuántas quedan (`<runtime> (+N more)`). El subárbol `models/`
/// se omite entero (conservados → `preserved`, parciales →
/// `models_leftover`). Sin entradas fuera de `models/`, el propio runtime
/// es el resto.
fn runtime_leftovers(vault: &Path, runtime: &Path) -> Vec<String> {
    fn walk(
        dir: &Path,
        at_runtime_root: bool,
        out: &mut Vec<String>,
        total: &mut usize,
        vault: &Path,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<std::path::PathBuf> =
            entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if at_runtime_root && name == "models" && path.is_dir() {
                continue;
            }
            *total += 1;
            if out.len() < MAX_RUNTIME_LEFTOVERS {
                out.push(relative(vault, &path));
            }
            let is_real_dir = std::fs::symlink_metadata(&path)
                .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
            if is_real_dir {
                walk(&path, false, out, total, vault);
            }
        }
    }
    let mut out = Vec::new();
    let mut total = 0usize;
    walk(runtime, true, &mut out, &mut total, vault);
    if total > MAX_RUNTIME_LEFTOVERS {
        out.push(format!(
            "{} (+{} more)",
            relative(vault, runtime),
            total - MAX_RUNTIME_LEFTOVERS
        ));
    }
    if out.is_empty() {
        out.push(relative(vault, runtime));
    }
    out
}

/// Solo snapshots conservados: cada entrada de `models/` es `.cache` o un
/// snapshot materializado nuevo (P2). Cualquier otro contenido del runtime
/// (o un runtime con algo más que `models/`) sigue siendo un resto.
fn runtime_contains_only_conserved_models(runtime: &Path, before: &BTreeSet<String>) -> bool {
    let Ok(entries) = std::fs::read_dir(runtime) else {
        return false;
    };
    let mut any = false;
    for entry in entries.flatten() {
        any = true;
        if entry.file_name().to_string_lossy() != "models" {
            return false;
        }
    }
    if !any {
        return false;
    }
    let models = runtime.join("models");
    let Ok(m_entries) = std::fs::read_dir(&models) else {
        return false;
    };
    for entry in m_entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == MODEL_CACHE_DIR {
            continue;
        }
        if before.contains(&name) {
            continue;
        }
        if !snapshot_is_materialized(&entry.path()) {
            return false;
        }
    }
    true
}
fn models_leftover(models: &Path, before: &BTreeSet<String>) -> bool {
    snapshot_names(models)
        .difference(before)
        .any(|name| !snapshot_is_materialized(&models.join(name)))
}

/// Tras conservar los snapshots completos (P2), poda `models/` si quedó
/// vacío y el runtime si quedó vacío. Nunca borra contenido con algo dentro.
pub(super) fn prune_empty_ancestors_of(
    models: &Path,
    runtime: &Path,
    vault: &Path,
    compensated: &mut Vec<String>,
) {
    if models.is_dir() && std::fs::remove_dir(models).is_ok() {
        compensated.push(relative(vault, models));
    }
    if runtime.is_dir() && std::fs::remove_dir(runtime).is_ok() {
        compensated.push(relative(vault, runtime));
    }
}

#[cfg(test)]
mod tests {
    use super::bytes_match;
    use std::path::Path;

    #[test]
    fn bytes_match_compares_bytes_and_absence() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config");
        std::fs::write(&path, b"viejo").expect("fixture");
        assert!(bytes_match(&path, Some(b"viejo")), "mismos bytes");
        assert!(!bytes_match(&path, Some(b"nuevo")), "bytes distintos");
        assert!(
            !bytes_match(&path, None),
            "existe pero el snapshot lo daba por ausente"
        );
        let missing = dir.path().join("no-existe");
        assert!(bytes_match(&missing, None), "ausente como en el snapshot");
        assert!(
            !bytes_match(&missing, Some(b"x")),
            "falta lo que el snapshot tenía"
        );
    }

    #[test]
    fn verify_itemises_fresh_runtime_leftovers_except_conserved_models() {
        let vault = tempfile::tempdir().expect("tempdir");
        let snapshot =
            super::super::rollback::InstallSnapshot::capture(vault.path()).expect("snapshot");
        assert!(!snapshot.runtime_existed, "fixture: runtime ausente");
        let runtime = vault.path().join(".tepochcalli");
        // Residuo fresco: shells de flow/db que la compensación no retiró.
        std::fs::create_dir_all(runtime.join("flow/__pycache__")).expect("flow shell");
        std::fs::write(runtime.join("flow/__pycache__/x.pyc"), b"pyc").expect("pyc");
        std::fs::create_dir_all(runtime.join("db")).expect("db vacío");
        for index in 0..25 {
            std::fs::write(runtime.join(format!("zz{index:02}.txt")), b"x\n").expect("extra");
        }
        // Snapshot completo conservado por diseño (P2) + workspace `.cache`.
        let model = runtime
            .join("models/org__model@")
            .join("a".repeat(40).as_str());
        std::fs::create_dir_all(&model).expect("snapshot del modelo");
        std::fs::write(model.join("config.json"), b"{}\n").expect("config del modelo");
        std::fs::write(model.join("model.safetensors"), b"pesos").expect("pesos del modelo");
        std::fs::create_dir_all(runtime.join("models/.cache")).expect(".cache");

        let (leftovers, preserved) = super::verify(vault.path(), &snapshot);

        assert!(
            leftovers.contains(&".tepochcalli/flow".to_string()),
            "el shell de flow se itemiza: {leftovers:?}"
        );
        assert!(
            leftovers.contains(&".tepochcalli/flow/__pycache__/x.pyc".to_string()),
            "el residuo se camina hasta las hojas: {leftovers:?}"
        );
        assert!(
            leftovers.contains(&".tepochcalli/db".to_string()),
            "el db/ vacío se itemiza: {leftovers:?}"
        );
        assert!(
            !leftovers.iter().any(|path| path.contains("models")),
            "los modelos conservados nunca son resto: {leftovers:?}"
        );
        assert!(
            preserved
                .iter()
                .any(|entry| entry.contains("(complete snapshot conserved)")),
            "el snapshot completo va declarado conservado: {preserved:?}"
        );
        // Acotado: 20 rutas + resumen con el resto contado.
        // Total fuera de models/: flow, __pycache__, x.pyc, db y 25 extras = 29.
        assert_eq!(leftovers.len(), 21, "{leftovers:?}");
        assert!(
            leftovers
                .last()
                .is_some_and(|entry| entry.contains("(+9 more)")),
            "el exceso se declara contado: {leftovers:?}"
        );
    }

    #[test]
    fn relative_keeps_the_path_readable_inside_the_vault() {
        let vault = Path::new("/vault");
        let path = Path::new("/vault/.tepochcalli/tepochcalli.toml");
        assert_eq!(
            super::relative(vault, path),
            ".tepochcalli/tepochcalli.toml"
        );
    }
}
