//! R-offline-3: deshacer una instalación fallida o cancelada.
//!
//! Orden inverso al de ejecución: primero lo que vive FUERA del runtime
//! (`opencode.json` de I1, payload y placeholders de I1) y después el
//! runtime. Dentro de él solo se compensan las etapas que ESTA corrida
//! añadió más allá del snapshot; lo ya hecho antes se respeta. I3 se
//! restaura con los bytes del snapshot: reescribir `provider = "none"`
//! (instalación degradada) está prohibido por R-offline-4.
//! Tras compensar, el rollback MIDE el resultado contra el snapshot y lo
//! declara en un [`RollbackReport`]: quien lo llama ya no afirma «el vault
//! quedó como estaba» sin haberlo comprobado.
//!
//! Excepción P2 (ADR-023 §4.6): los snapshots de modelo MATERIALIZADOS se
//! conservan (acumulación D-015); solo se purgan los parciales.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

#[cfg(unix)]
use crate::domain::CancelToken;
use crate::domain::{Stage, WizardError};

#[cfg(unix)]
use super::removal::deleting_line;

use super::embedder_menu::config_path;
use super::installer::{
    compensate_phase3, compensate_phase4, compensate_phase5, completed_phases, AGENTS_MD,
    GITIGNORE, INSTALL_STATE_PATH, OPENCODE_DIR, RESOURCES_DIR, RUNTIME_DIR, TEMPLATES_DIR,
};
use super::model_dir;
use super::model_download::{retain_complete_purge_new, snapshot_names};
use super::phase7::{compensate_phase7, index_meta_path};
use super::phase8::OPENCODE_JSON;
use super::rollback_verify::{bytes_match, prune_empty_ancestors_of, relative, verify};
use super::staging;

/// Estado del vault justo ANTES del primer write de una corrida de install.
#[derive(Debug)]
pub struct InstallSnapshot {
    pub(super) vault_existed: bool,
    pub(super) runtime_existed: bool,
    pub(super) resources_existed: bool,
    /// Raíces que I1 escribe FUERA del runtime, con su existencia previa.
    pub(super) scopes: Vec<(&'static str, bool)>,
    pub(super) config: Option<Vec<u8>>,
    pub(super) opencode_json: Option<Vec<u8>>,
    pub(super) index_meta: Option<Vec<u8>>,
    pub(super) state: Option<Vec<u8>>,
    pub(super) completed: Vec<Stage>,
    pub(super) models: BTreeSet<String>,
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
            models: snapshot_names(&model_dir::resolve_silent(vault)?),
        })
    }

    /// Evidencia de escritura de ESTA corrida: una etapa (el preámbulo no
    /// marca) que el snapshot no tenía. Decide si un 41 compensa: un Esc
    /// en un prompt previo a I1 no deja nada que deshacer; un Esc tras I1
    /// sí.
    #[must_use]
    pub fn wrote_phases(&self, vault: &Path) -> bool {
        completed_phases(vault)
            .into_iter()
            .any(|stage| !self.completed.contains(&stage))
    }

    /// Plan PREDICHO de restauración para cabecera V‑18 (se muestra ANTES de
    /// compensar): las mismas etapas que `compensate()` deshace (las que esta
    /// corrida añadió sobre el snapshot), en su orden inverso de ejecución.
    /// Es predicción honesta para la cabecera; la verdad medida llega en el
    /// `RollbackReport` y se anuncia al terminar.
    #[must_use]
    pub fn restore_plan(&self, vault: &Path) -> Vec<String> {
        use super::model_download::snapshot_is_materialized;
        let executed: Vec<Stage> = completed_phases(vault)
            .into_iter()
            .filter(|stage| !self.completed.contains(stage))
            .collect();
        let mut plan: Vec<String> = Vec::new();
        if vault.join(staging::STAGING_DIR).exists() {
            plan.push(staging::STAGING_DIR.to_string());
        }
        if executed.contains(&Stage::I1) {
            plan.push(OPENCODE_JSON.to_string());
            plan.push(OPENCODE_DIR.to_string());
        }
        if executed.contains(&Stage::I5) {
            plan.push(relative(vault, &index_meta_path(vault)));
        }
        if executed.contains(&Stage::I4) {
            plan.push(format!("{RUNTIME_DIR}/venv"));
            plan.push(format!("{RUNTIME_DIR}/bin"));
        }
        let models =
            model_dir::resolve_silent(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
        let has_partial = snapshot_names(&models)
            .difference(&self.models)
            .any(|name| !snapshot_is_materialized(&models.join(name)));
        if has_partial {
            plan.push("models (partials purged)".to_string());
        }
        if !self.runtime_existed {
            if let Ok(entries) = std::fs::read_dir(vault.join(RUNTIME_DIR)) {
                for entry in entries.flatten() {
                    // `models/` ya quedó anunciado arriba (conservado P2).
                    if entry.path() == models {
                        continue;
                    }
                    plan.push(relative(vault, &entry.path()));
                }
            }
        } else if !executed.is_empty() {
            plan.push(relative(vault, &config_path(vault)));
            plan.push(relative(vault, &index_meta_path(vault)));
            plan.push(INSTALL_STATE_PATH.to_string());
        }
        if !self.resources_existed && vault.join(RESOURCES_DIR).is_dir() {
            plan.push(RESOURCES_DIR.to_string());
        }
        plan
    }
}

/// Lee un fichero vivo para el snapshot: `Ok(None)` SOLO si no existe. Un
/// fichero ilegible es un error tipado (nunca «ausente»), y `NotFound` es el
/// único kind que puede significar «no existía». Compartido con el rollback del Update.
pub(super) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, WizardError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(super::maintenance::map_fs(err)),
    }
}

/// Restores the snapshotted bytes or removes the file the run created; shared
/// with the Update rollback (`update_backup`).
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

/// Restaura un fichero rastreado: la etiqueta entra solo si los bytes cambian.
fn restore_tracked(path: &Path, before: Option<&[u8]>, label: &str, compensated: &mut Vec<String>) {
    if !bytes_match(path, before) {
        compensated.push(label.to_string());
    }
    restore_or_remove(path, before);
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

/// R-offline-3: deshace una instalación fallida o cancelada y MIDE el
/// resultado. En orden inverso: primero lo que escribe fuera del runtime
/// (I1: merge + payload), después el runtime. Un `--resume` NO revierte lo que ya estaba:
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
    let executed: Vec<Stage> = completed_phases(vault)
        .into_iter()
        .filter(|stage| !snapshot.completed.contains(stage))
        .collect();
    // Un fallo no corta las compensaciones posteriores (el orden inverso y
    // los restos medidos se conservan): se guarda y se propaga al final.
    let mut failure: Option<String> = None;
    // ADR-022: un staging nunca es contenido del usuario; una instalación
    // cancelada puede dejar uno y el rollback lo borra y lo reporta.
    match staging::clear_stale(vault) {
        Ok(true) => compensated.push("staging".to_string()),
        Ok(false) => {}
        Err(err) => failure = Some(format!("{}: {err}", staging::STAGING_DIR)),
    }
    crate::ports::advance_active_stage();
    // I1 deja rastro fuera (y antes) del runtime: compensa primero. I5 deja
    // el sidecar del índice.
    if executed.contains(&Stage::I1) {
        // The snapshot holds the pre-merge bytes.
        restore_or_remove(
            &vault.join(OPENCODE_JSON),
            snapshot.opencode_json.as_deref(),
        );
        compensate_phase3(vault);
        compensated.push("I1".to_string());
        crate::ports::advance_active_stage();
    }
    if executed.contains(&Stage::I5) {
        compensate_phase7(vault);
        compensated.push("I5".to_string());
        crate::ports::advance_active_stage();
    }
    if executed.contains(&Stage::I4) {
        if let Err(err) = compensate_phase5(vault) {
            failure = Some(format!("{RUNTIME_DIR}/venv: {err}"));
        }
        compensate_phase4(vault);
        compensated.push("I4".to_string());
        crate::ports::advance_active_stage();
    }
    // P2 (ADR-023 §4.6): se conservan los snapshots materializados; solo se
    // purgan los parciales. `true` = algo se purgó.
    let models = model_dir::resolve_silent(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
    if retain_complete_purge_new(&models, &snapshot.models) {
        compensated.push("models (partials purged)".to_string());
        crate::ports::advance_active_stage();
    }
    if !snapshot.runtime_existed {
        // Todo el runtime (`bin/`, `venv/`, `db/`, `tepochcalli.toml`,
        // markers) lo creó esta corrida: se va entero MENOS los modelos
        // conservados de arriba.
        let runtime = vault.join(RUNTIME_DIR);
        if runtime.exists() && !runtime.is_dir() {
            // `.tepochcalli` como fichero: `remove_scope` lo rechaza sin
            // tocar permisos (determinista también como root).
            let rel = relative(vault, &runtime);
            failure = Some(format!("{rel}: {}", WizardError::PermissionDenied));
        }
        if let Some(err) =
            remove_runtime_except_models(&runtime, &models, vault, compensated, on_progress)
        {
            failure = Some(err);
        }
        crate::ports::advance_active_stage();
    } else {
        // Config/meta/state van SIEMPRE a los bytes del snapshot: escribirlos
        // iguales no es un cambio (`completed_phases` no distingue una etapa
        // re-ejecutada de una que ya estaba).
        let config = config_path(vault);
        let index_meta = index_meta_path(vault);
        let state = vault.join(INSTALL_STATE_PATH);
        let meta = snapshot.index_meta.as_deref();
        restore_tracked(&config, snapshot.config.as_deref(), "config", compensated);
        restore_tracked(&index_meta, meta, "index-meta", compensated);
        restore_tracked(&state, snapshot.state.as_deref(), "state", compensated);
        crate::ports::advance_active_stage();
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

/// Borra el runtime de esta corrida MENOS `models/`; un fallo no corta el resto.
fn remove_runtime_except_models(
    runtime: &Path,
    models: &Path,
    vault: &Path,
    compensated: &mut Vec<String>,
    on_progress: &mut dyn FnMut(&str),
) -> Option<String> {
    let mut failure = None;
    if let Ok(entries) = std::fs::read_dir(runtime) {
        for entry in entries.flatten() {
            // shortcut: `models/` ya quedó conservado/purgado arriba.
            let path = entry.path();
            if path == models {
                continue;
            }
            match remove_runtime_entry(vault, &path, on_progress) {
                Ok(()) => compensated.push(relative(vault, &path)),
                Err(err) => failure = Some(format!("{}: {err}", relative(vault, &path))),
            }
        }
    }
    prune_empty_ancestors_of(models, runtime, vault, compensated);
    failure
}

/// Una entrada del runtime; el token FRESCO evita reabortar el borrado.
#[cfg(unix)]
fn remove_runtime_entry(
    vault: &Path,
    path: &Path,
    on_progress: &mut dyn FnMut(&str),
) -> Result<(), WizardError> {
    // Los enlaces se desvinculan sin seguirlos; los dirs van por el cierre con
    // avance (la barra ya se cerró: un borrado mudo de minutos parece cuelgue).
    let is_dir = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir());
    if !is_dir {
        return std::fs::remove_file(path).map_err(super::maintenance::map_fs);
    }
    let deleting = format!("rollback: removing {}", relative(vault, path));
    super::removal::remove_scope_with_progress(vault, path, &CancelToken::new(), &mut |advance| {
        on_progress(&deleting_line(&deleting, advance))
    })
    .map(|_| ())
}

#[cfg(windows)]
fn remove_runtime_entry(
    _vault: &Path,
    path: &Path,
    _on_progress: &mut dyn FnMut(&str),
) -> Result<(), WizardError> {
    std::fs::remove_dir_all(path)
        .or_else(|_| std::fs::remove_file(path))
        .map_err(super::maintenance::map_fs)
}

#[cfg(test)]
mod tests {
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
}
