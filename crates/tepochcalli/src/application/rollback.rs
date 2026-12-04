//! R-offline-3: deshacer una instalación fallida o cancelada.
//!
//! Orden inverso al de ejecución: primero lo que vive FUERA del runtime
//! (`opencode.json` de F8, payload y placeholders de F3) y después el
//! runtime. Dentro de él solo se compensan las fases que ESTA corrida
//! añadió más allá del snapshot; lo ya hecho antes se respeta. F6 se
//! restaura con los bytes del snapshot: `compensate_phase6` escribiría
//! `provider = "none"` (instalación degradada), prohibido por R-offline-4.
//! Tras compensar, el rollback MIDE el resultado contra el snapshot y lo
//! declara en un [`RollbackReport`]: quien lo llama ya no afirma «el vault
//! quedó como estaba» sin haberlo comprobado.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;
use std::time::Instant;

#[cfg(unix)]
use crate::domain::CancelToken;
use crate::domain::{Phase, WizardError};

#[cfg(unix)]
use super::removal::deleting_line;

use super::embedder_gate::{models_snapshot, purge_partials};
use super::embedder_menu::config_path;
use super::installer::{
    compensate_phase3, compensate_phase4, compensate_phase5, completed_phases, AGENTS_MD,
    GITIGNORE, INSTALL_STATE_PATH, OPENCODE_DIR, RESOURCES_DIR, RUNTIME_DIR, TEMPLATES_DIR,
};
use super::phase7::{compensate_phase7, index_meta_path};
use super::phase8::OPENCODE_JSON;
use super::staging;

/// Estado del vault justo ANTES del primer write de una corrida de install.
#[derive(Debug)]
pub struct InstallSnapshot {
    vault_existed: bool,
    runtime_existed: bool,
    resources_existed: bool,
    /// Raíces que F3/F8 escriben FUERA del runtime, con su existencia previa.
    scopes: Vec<(&'static str, bool)>,
    config: Option<Vec<u8>>,
    opencode_json: Option<Vec<u8>>,
    index_meta: Option<Vec<u8>>,
    state: Option<Vec<u8>>,
    completed: Vec<Phase>,
    models: BTreeSet<String>,
}

impl InstallSnapshot {
    /// Captura read-only (nunca crea nada). Se llama ANTES de
    /// `ensure_vault_dir`: un vault inexistente es un estado válido.
    ///
    /// Un fichero que existe y no se puede leer (EACCES, EISDIR, EMFILE, EIO)
    /// es un error tipado, nunca «no existía»: registrarlo como ausente haría
    /// que el rollback lo borrase, con el modelo/device/API key dentro.
    pub fn capture(vault: &Path) -> Result<Self, WizardError> {
        Ok(Self {
            vault_existed: vault.is_dir(),
            runtime_existed: vault.join(RUNTIME_DIR).is_dir(),
            resources_existed: vault.join(RESOURCES_DIR).is_dir(),
            scopes: [OPENCODE_DIR, TEMPLATES_DIR, AGENTS_MD, GITIGNORE]
                .into_iter()
                .map(|scope| (scope, vault.join(scope).exists()))
                .collect(),
            config: read_optional(&config_path(vault))?,
            opencode_json: read_optional(&vault.join(OPENCODE_JSON))?,
            index_meta: read_optional(&index_meta_path(vault))?,
            state: read_optional(&vault.join(INSTALL_STATE_PATH))?,
            completed: completed_phases(vault),
            models: models_snapshot(vault),
        })
    }

    /// Evidencia de escritura de ESTA corrida: una fase ≥F3 (marcador o
    /// artefacto) que el snapshot no tenía. Decide si un 41 compensa: un Esc
    /// en un prompt previo a F3 no deja nada que deshacer; un Esc tras F3-F5
    /// sí. Las fases F1/F2 no cuentan (se marcan antes del primer prompt).
    #[must_use]
    pub fn wrote_phases(&self, vault: &Path) -> bool {
        completed_phases(vault).into_iter().any(|phase| {
            phase.order_index() >= Phase::F3.order_index() && !self.completed.contains(&phase)
        })
    }
}

/// Lee un fichero vivo para el snapshot: `Ok(None)` SOLO si no existe. Un
/// fichero ilegible es un error tipado (nunca «ausente»), y `NotFound` es el
/// único kind que puede significar «no existía». Compartido con el swap.
pub(super) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, WizardError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(super::maintenance::map_fs(err)),
    }
}

/// Restores the snapshotted bytes or removes the file the run created; shared
/// with the swap rollback (`swap::rollback`).
pub(super) fn restore_or_remove(target: &Path, before: Option<&[u8]>) {
    // Un target que es un enlace no se toca: escribir a través de él
    // contaminaría su destino fuera del vault (L2-8). Se deja el enlace y la
    // verificación `bytes_match` lo reportará como resto.
    if std::fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    match before {
        Some(bytes) => {
            let _ = std::fs::write(target, bytes);
        }
        None => {
            let _ = std::fs::remove_file(target);
        }
    }
}

/// Resultado MEDIDO del rollback contra el snapshot: qué se deshizo, qué
/// sobrevivió sin ser del instalador y qué quedó sin poder compensar.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RollbackReport {
    /// Rótulos de lo que esta corrida deshizo (vacío = no había nada).
    pub compensated: Vec<String>,
    /// Rutas relativas que siguen presentes y no deberían.
    pub leftovers: Vec<String>,
    /// Contenido del usuario que se conservó a propósito (no es un resto).
    pub preserved: Vec<String>,
    /// Milisegundos que tardó el cierre; se publica para explicar la espera.
    pub elapsed_ms: u128,
    /// Error de borrado durante la compensación, en su propia clave: no es
    /// una fase deshecha ni un resto medido.
    pub error: Option<String>,
}

impl RollbackReport {
    /// `true` cuando no quedó ningún resto del instalador.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.leftovers.is_empty()
    }
}

/// `true` cuando el estado actual coincide con el del snapshot (`None` =
/// ausente).
fn bytes_match(path: &Path, before: Option<&[u8]>) -> bool {
    match before {
        Some(bytes) => std::fs::read(path).is_ok_and(|now| now == bytes),
        None => !path.exists(),
    }
}

fn relative(vault: &Path, path: &Path) -> String {
    path.strip_prefix(vault)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Raíces que escribe el instalador: una entrada así en el vault nunca es
/// «contenido del usuario» (es un resto si sobrevive al rollback).
fn is_managed_root(name: &OsStr) -> bool {
    [
        OPENCODE_DIR,
        RUNTIME_DIR,
        RESOURCES_DIR,
        TEMPLATES_DIR,
        AGENTS_MD,
        GITIGNORE,
        OPENCODE_JSON,
    ]
    .iter()
    .any(|root| name == OsStr::new(root))
}

/// R-offline-3: deshace una instalación fallida o cancelada y MIDE el
/// resultado. En orden inverso: primero lo que escribe fuera del runtime
/// (F8 → F3), después el runtime. Un `--resume` NO revierte lo que ya estaba:
/// solo las fases que esta corrida añadió más allá de `snapshot.completed`.
///
/// Publica su avance por `emit_progress`: borrar el runtime entero (51k
/// entradas medidas) tarda minutos y una compensación muda parece un cuelgue.
pub fn rollback_install(vault: &Path, snapshot: &InstallSnapshot) -> RollbackReport {
    rollback_install_with_progress(vault, snapshot, &mut crate::ports::emit_progress)
}

/// Igual que [`rollback_install`] con un sumidero de avance explícito (los
/// tests capturan las líneas; producción usa el stderr del puerto).
pub fn rollback_install_with_progress(
    vault: &Path,
    snapshot: &InstallSnapshot,
    on_progress: &mut dyn FnMut(&str),
) -> RollbackReport {
    let started = Instant::now();
    let mut compensated = Vec::new();
    let error = compensate(vault, snapshot, &mut compensated, on_progress).err();
    // Un error de borrado NO puede callar la medición: `verify` corre igual y
    // declara los restos; el error viaja en su propia clave del informe.
    let (leftovers, preserved) = verify(vault, snapshot);
    RollbackReport {
        compensated,
        leftovers,
        preserved,
        elapsed_ms: started.elapsed().as_millis(),
        error,
    }
}

/// Deshace lo que esta corrida añadió más allá del snapshot y acumula los
/// rótulos de lo que efectivamente se deshizo. Los fallos de borrado se
/// propagan con la ruta y el motivo (`<ruta>: <causa>`): el informe medido los
/// publica tal cual. `Err` es un `String`: el `WizardError` es `Copy` y no
/// puede nombrar qué ruta falló.
fn compensate(
    vault: &Path,
    snapshot: &InstallSnapshot,
    compensated: &mut Vec<String>,
    on_progress: &mut dyn FnMut(&str),
) -> Result<(), String> {
    #[cfg(windows)]
    let _ = &on_progress;
    let executed: Vec<Phase> = completed_phases(vault)
        .into_iter()
        .filter(|phase| !snapshot.completed.contains(phase))
        .collect();
    // Un fallo no corta las compensaciones posteriores (el orden inverso y
    // los restos medidos se conservan): se guarda y se propaga al final.
    let mut failure: Option<String> = None;
    // ADR-022: a staging dir is never user content. A cancelled install may
    // leave one (forced exit); the rollback removes it and reports it.
    match staging::clear_stale(vault) {
        Ok(true) => compensated.push("staging".to_string()),
        Ok(false) => {}
        Err(err) => failure = Some(format!("{}: {err}", staging::STAGING_DIR)),
    }
    // F8/F7/F3 dejan rastro fuera (o antes) del runtime: compensan primero.
    if executed.contains(&Phase::F8) {
        // The snapshot holds the pre-merge bytes.
        restore_or_remove(
            &vault.join(OPENCODE_JSON),
            snapshot.opencode_json.as_deref(),
        );
        compensated.push("F8".to_string());
    }
    if executed.contains(&Phase::F7) {
        compensate_phase7(vault);
        compensated.push("F7".to_string());
    }
    if executed.contains(&Phase::F3) {
        compensate_phase3(vault);
        compensated.push("F3".to_string());
    }
    if !snapshot.runtime_existed {
        // Todo el runtime (F4/F5/F6/F7, `bin/`, `venv/`, `db/`, `models/`,
        // `tepochcalli.toml`, markers) lo creó esta corrida: se va entero. El token es
        // FRESCO: el rollback corre DESPUÉS del disparo de cancelación y no
        // debe volver a abortar a mitad del borrado.
        #[cfg(unix)]
        let cancel = CancelToken::new();
        let runtime = vault.join(RUNTIME_DIR);
        let name = relative(vault, &runtime);
        #[cfg(unix)]
        let outcome = {
            // El avance va por líneas (`rollback: removing … — n/total`): la
            // barra ya se cerró y un borrado mudo de minutos parece cuelgue.
            let deleting = format!("rollback: removing {name}");
            super::removal::remove_scope_with_progress(vault, &runtime, &cancel, &mut |advance| {
                on_progress(&deleting_line(&deleting, advance))
            })
            .map(|_| ())
        };
        #[cfg(windows)]
        let outcome = std::fs::remove_dir_all(&runtime).map_err(super::maintenance::map_fs);
        match outcome {
            Ok(()) => compensated.push("runtime".to_string()),
            Err(err) => failure = Some(format!("{name}: {err}")),
        }
    } else {
        // Config/meta/state van SIEMPRE a los bytes del snapshot: escribirlos
        // iguales no es un cambio, y `completed_phases` no distingue una fase
        // re-ejecutada de una que ya estaba (los artefactos también cuentan).
        let config = config_path(vault);
        if !bytes_match(&config, snapshot.config.as_deref()) {
            compensated.push("config".to_string());
        }
        restore_or_remove(&config, snapshot.config.as_deref());
        if executed.contains(&Phase::F5) {
            if let Err(err) = compensate_phase5(vault) {
                failure = Some(format!("{RUNTIME_DIR}/venv: {err}"));
            }
        }
        if executed.contains(&Phase::F4) {
            compensate_phase4(vault);
        }
        if models_snapshot(vault) != snapshot.models {
            compensated.push("models".to_string());
        }
        purge_partials(vault, &snapshot.models);
        let index_meta = index_meta_path(vault);
        if !bytes_match(&index_meta, snapshot.index_meta.as_deref()) {
            compensated.push("index-meta".to_string());
        }
        restore_or_remove(&index_meta, snapshot.index_meta.as_deref());
        let state = vault.join(INSTALL_STATE_PATH);
        if !bytes_match(&state, snapshot.state.as_deref()) {
            compensated.push("state".to_string());
        }
        restore_or_remove(&state, snapshot.state.as_deref());
    }
    if !snapshot.resources_existed {
        // `remove_dir` se niega si hay algo: el contenido del usuario manda.
        let resources = vault.join(RESOURCES_DIR);
        if resources.is_dir() && std::fs::remove_dir(&resources).is_ok() {
            compensated.push("resources".to_string());
        }
    }
    failure.map_or(Ok(()), Err)
}

/// Mide el resultado contra el snapshot: (`leftovers`, `preserved`).
fn verify(vault: &Path, snapshot: &InstallSnapshot) -> (Vec<String>, Vec<String>) {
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
                    || staging::is_staging_name(&entry.file_name());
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
            if staging::is_staging_name(&entry.file_name()) {
                leftovers.push(relative(vault, &entry.path()));
            }
        }
    }
    let runtime_dir = vault.join(RUNTIME_DIR);
    if runtime_dir.is_dir() != snapshot.runtime_existed {
        leftovers.push(relative(vault, &runtime_dir));
    }
    let resources_dir = vault.join(RESOURCES_DIR);
    if resources_dir.is_dir() != snapshot.resources_existed {
        leftovers.push(relative(vault, &resources_dir));
    }
    // F3/F8 escriben fuera del runtime: sin medirlo, un fichero suyo que
    // sobreviva se daba por «vault como estaba».
    for (scope, before) in &snapshot.scopes {
        let path = vault.join(scope);
        if path.exists() != *before {
            leftovers.push(relative(vault, &path));
        }
    }
    let opencode_json = vault.join(OPENCODE_JSON);
    if !bytes_match(&opencode_json, snapshot.opencode_json.as_deref()) {
        leftovers.push(relative(vault, &opencode_json));
    }
    for (path, before) in [
        (config_path(vault), snapshot.config.as_deref()),
        (index_meta_path(vault), snapshot.index_meta.as_deref()),
        (vault.join(INSTALL_STATE_PATH), snapshot.state.as_deref()),
    ] {
        if !bytes_match(&path, before) {
            leftovers.push(relative(vault, &path));
        }
    }
    if models_snapshot(vault) != snapshot.models {
        leftovers.push(relative(vault, &runtime_dir.join("models")));
    }
    (leftovers, preserved)
}

#[cfg(test)]
mod tests {
    use super::bytes_match;
    use std::path::Path;

    #[cfg(unix)]
    #[test]
    fn read_optional_solo_es_none_cuando_el_fichero_no_existe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("no-existe");
        assert_eq!(
            super::read_optional(&missing),
            Ok(None),
            "ausente es el ÚNICO caso que vale None"
        );
        let legible = dir.path().join("legible");
        std::fs::write(&legible, b"vivo").expect("fixture");
        assert_eq!(super::read_optional(&legible), Ok(Some(b"vivo".to_vec())));
        // EISDIR (Linux): existe y no se puede leer ⇒ error tipado, no `None`.
        assert_eq!(
            super::read_optional(dir.path()),
            Err(crate::domain::WizardError::PermissionDenied),
            "un directorio no es un fichero ausente"
        );
    }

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
    fn relative_keeps_the_path_readable_inside_the_vault() {
        let vault = Path::new("/vault");
        let path = Path::new("/vault/.tepochcalli/tepochcalli.toml");
        assert_eq!(
            super::relative(vault, path),
            ".tepochcalli/tepochcalli.toml"
        );
    }
}
