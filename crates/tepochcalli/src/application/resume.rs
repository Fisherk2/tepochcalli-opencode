//! T14: install state (`.install-state` marker), compensation of
//! I1/I4/I5-support helpers and the offline guard — everything `--resume`
//! consults. Re-exported through `application::installer`; the historical
//! public paths do not change.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::domain::{Provider, Stage, WizardError};

use super::embedder_menu::config_path;
use super::flow_cli::MODELS_DIR;
use super::installer::{runtime_dir, INSTALL_INTENT_PATH, VENV_DIR_NAME};
use super::model_download::{snapshot_is_materialized, snapshot_names};
use super::phase7::index_meta_path;
use super::text::{provider_is_none, provider_of};

/// Marker listing completed stages (`I1`.. one per line); D21 resolves
/// `--resume` as artifacts + this marker, never a re-download.
pub const INSTALL_STATE_PATH: &str = ".tepochcalli/.install-state";

/// I1 compensation: remove exactly the files `.install-intent` lists, prune
/// the directories that quedaron vacíos y retira el intent. Pre-existing user
/// files were never listed, so they survive; missing entries are a no-op.
///
/// Un residuo que el intent NO lista (I1 murió antes de escribirlo) no se
/// puede distinguir desde aquí; por eso `rollback_install` lo mide contra el
/// snapshot y lo reporta como resto.
pub fn compensate_phase3(vault: &Path) {
    let intent = vault.join(INSTALL_INTENT_PATH);
    let body = std::fs::read_to_string(&intent).unwrap_or_default();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut target = vault.to_path_buf();
        for part in trimmed.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                continue;
            }
            target.push(part);
        }
        if std::fs::remove_file(&target).is_ok() {
            prune_empty_ancestors(vault, &target);
        }
    }
    let _ = std::fs::remove_file(&intent);
}

/// Sube desde `target` podando directorios VACÍOS; `remove_dir` se niega si
/// tienen algo, y esa negativa es la guarda que protege el contenido del
/// usuario. Nunca toca el vault. Artefactos GENERADOS por la corrida bajo
/// un scope que se está podando (`__pycache__/`, `*.egg-info`: imports del
/// venv editable y el egg-info de `uv sync`) se retiran antes de probar —
/// nunca salen del scope ni de esos nombres exactos.
fn prune_empty_ancestors(vault: &Path, target: &Path) {
    let mut current = target.parent();
    while let Some(dir) = current {
        if dir == vault {
            break;
        }
        purge_generated_artifacts(dir);
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

/// Retira los hijos inmediatos `__pycache__`/`*.egg-info` de `dir` (el
/// egg-info vive en `flow/`, padre del paquete: la poda lo visita al subir).
/// Un enlace se desvincula sin seguirlo; un fichero `*.egg-info` suelto se
/// borra como fichero.
fn purge_generated_artifacts(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let generated = name == "__pycache__" || name.to_string_lossy().ends_with(".egg-info");
        if !generated {
            continue;
        }
        let path = entry.path();
        let is_real_dir = std::fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
        if is_real_dir {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Record `stage` as done in the marker (idempotent: no duplicate lines).
pub fn mark_phase_done(vault: &Path, stage: Stage) {
    let state = vault.join(INSTALL_STATE_PATH);
    if let Some(parent) = state.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut done = completed_from_marker(vault);
    if !done.contains(&stage) {
        done.push(stage);
        done.sort_by_key(|stage: &Stage| stage.order_index());
        let mut body = String::new();
        for stage in &done {
            body.push_str(stage.name());
            body.push('\n');
        }
        let _ = std::fs::write(&state, body);
    }
}

/// Stages the marker file records (never fails: missing file ⇒ empty).
/// Histórico (b10): el `.install-state` legacy trae ids F1–F8; se mapean a
/// las etapas nuevas sin abortar la re-entrada (F1/F2 eran preámbulo y se
/// ignoran: el preámbulo siempre se re-ejecuta).
fn completed_from_marker(vault: &Path) -> Vec<Stage> {
    fn push(out: &mut Vec<Stage>, stage: Stage) {
        if !out.contains(&stage) {
            out.push(stage);
        }
    }
    let body = std::fs::read_to_string(vault.join(INSTALL_STATE_PATH)).unwrap_or_default();
    let mut out = Vec::new();
    for line in body.lines() {
        match line.trim() {
            "I1" => push(&mut out, Stage::I1),
            "I2" => push(&mut out, Stage::I2),
            "I3" => push(&mut out, Stage::I3),
            "I4" => push(&mut out, Stage::I4),
            "I5" => push(&mut out, Stage::I5),
            // Histórico (b10, F1–F8 → etapas; ver ADR-023 §4.2).
            "F1" | "F2" => {}
            "F3" => push(&mut out, Stage::I1),
            "F4" | "F5" => push(&mut out, Stage::I4),
            "F6" => {
                push(&mut out, Stage::I2);
                push(&mut out, Stage::I3);
            }
            "F7" => push(&mut out, Stage::I5),
            "F8" => {
                push(&mut out, Stage::I1);
                push(&mut out, Stage::I5);
            }
            _ => continue,
        }
    }
    out
}

fn venv_python_candidates(vault: &Path) -> [PathBuf; 2] {
    let runtime = runtime_dir(vault);
    [
        runtime.join(VENV_DIR_NAME).join("bin/python"),
        runtime.join(VENV_DIR_NAME).join("Scripts/python.exe"),
    ]
}

/// Nombres de los snapshots materializados de `models/` (se excluye el
/// workspace `.cache/`; un snapshot vacío o solo con bookkeeping no cuenta
/// como descarga hecha).
fn materialized_snapshots(vault: &Path) -> BTreeSet<String> {
    let base = runtime_dir(vault).join(MODELS_DIR);
    snapshot_names(&base)
        .into_iter()
        .filter(|name| snapshot_is_materialized(&base.join(name)))
        .collect()
}

/// Verdict of the artifact check for one stage: `Done` skips (el artefacto
/// corrobora), `Indeterminate` defers to the marker (no decidible), `Missing`
/// FUERZA el re-run (lo borrado se re-instala; el marker solo no salta).
enum ArtifactProbe {
    Done,
    Indeterminate,
    Missing,
}

/// Artifact check per stage. I2 se resuelve por el snapshot materializado
/// (o por la config `none` del camino `--skip-model`); I5 por el sidecar
/// (o por la misma config `none`, que no deja índice por diseño).
fn phase_artifact_probe(vault: &Path, stage: Stage) -> ArtifactProbe {
    match stage {
        Stage::I1 => {
            if vault.join(INSTALL_INTENT_PATH).is_file() {
                ArtifactProbe::Done
            } else {
                ArtifactProbe::Missing
            }
        }
        Stage::I2 => {
            // Sin modelo local no hay nada que descargar: con `none` o API
            // externa I2 es vacía por diseño (camino `--skip-model`, ruta 5).
            if let Ok(body) = std::fs::read_to_string(config_path(vault)) {
                if provider_of(&body).is_some_and(|provider| provider != Provider::Local) {
                    return ArtifactProbe::Done;
                }
            }
            if materialized_snapshots(vault).is_empty() {
                ArtifactProbe::Missing
            } else {
                ArtifactProbe::Done
            }
        }
        Stage::I3 => {
            if config_path(vault).is_file() {
                ArtifactProbe::Done
            } else {
                ArtifactProbe::Missing
            }
        }
        Stage::I4 => {
            if venv_python_candidates(vault)
                .iter()
                .any(|candidate| candidate.is_file())
            {
                ArtifactProbe::Done
            } else {
                ArtifactProbe::Missing
            }
        }
        Stage::I5 => {
            if index_meta_path(vault).is_file() {
                return ArtifactProbe::Done;
            }
            // Camino `--skip-model` / ruta 5: sin índice por diseño.
            match std::fs::read_to_string(config_path(vault)) {
                Ok(body) if provider_is_none(&body) => ArtifactProbe::Done,
                _ => ArtifactProbe::Missing,
            }
        }
        // Otras operaciones aún no marcan etapas (S4–S6 las cablean).
        _ => ArtifactProbe::Indeterminate,
    }
}

/// Marker ∪ artifacts, in install order: what `--resume` may skip.
#[must_use]
pub fn completed_phases(vault: &Path) -> Vec<Stage> {
    let mut done = completed_from_marker(vault);
    for stage in Stage::install_all() {
        if !done.contains(&stage)
            && matches!(phase_artifact_probe(vault, stage), ArtifactProbe::Done)
        {
            done.push(stage);
        }
    }
    done.sort_by_key(|stage: &Stage| stage.order_index());
    done
}

/// `true` when `--resume` may skip `stage` (artifact-first):
/// - I1/I3/I4: el artefacto presente salta; si el artefacto falta NO hay
///   skip (el marker ya no oculta una etapa cuyo producto se borró).
/// - I2/I5: además del snapshot/sidecar, la config `none` cuenta como hecha.
/// - Otras operaciones: manda el marker (sus probes llegan en S4–S6).
#[must_use]
pub fn is_phase_done(vault: &Path, stage: Stage) -> bool {
    let marker = completed_from_marker(vault).contains(&stage);
    match phase_artifact_probe(vault, stage) {
        ArtifactProbe::Done => true,
        ArtifactProbe::Indeterminate => marker,
        ArtifactProbe::Missing => false,
    }
}

/// Offline pre-check (D7.3, brazos OR L3-5), ANTES de tocar el vault: sin
/// nada con que trabajar offline es un fallo limpio `E_OFFLINE_NO_CACHE`
/// (exit 21), nunca un half-write. Dos brazos válidos:
/// 1. payload local + cache de modelo — `(payload_local_ready && cache_ready)`
///    (o ruta artificial skip);
/// 2. un resume cuyo payload ya está local — `resume_payload_local` (I1 por
///    artefacto: la descarga no va a repetirse).
pub fn guard_offline_before_touch(
    offline: bool,
    payload_local_ready: bool,
    cache_ready: bool,
    resume_payload_local: bool,
) -> Result<(), WizardError> {
    if offline && !(payload_local_ready && cache_ready) && !resume_payload_local {
        return Err(WizardError::OfflineNoCache);
    }
    Ok(())
}

/// `true` when `flag` points at an existing local payload tree
/// (`--payload <ruta>`; by default the payload is embedded in the wheel and
/// the CLI also counts `embedded_payload_dir()` as local — see `offline_guard`).
/// The URL override remains the only online payload path.
#[must_use]
pub fn payload_local_ready(flag: Option<&str>) -> bool {
    match flag {
        Some(raw) if !raw.trim().is_empty() => Path::new(raw.trim()).is_dir(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::compensate_phase3;

    #[test]
    fn compensation_purges_generated_artifacts_but_keeps_user_files() {
        let vault = tempfile::tempdir().expect("tempdir");
        let pkg = vault.path().join(".tepochcalli/flow/tepochcalli_flow");
        std::fs::create_dir_all(pkg.join("__pycache__")).expect("pycache");
        std::fs::write(pkg.join("app.py"), b"app\n").expect("app");
        std::fs::write(pkg.join("__pycache__/app.cpython-313.pyc"), b"pyc").expect("pyc");
        let egg = vault
            .path()
            .join(".tepochcalli/flow/tepochcalli_flow.egg-info");
        std::fs::create_dir_all(&egg).expect("egg-info");
        std::fs::write(egg.join("PKG-INFO"), b"info\n").expect("PKG-INFO");
        std::fs::write(
            vault.path().join(".tepochcalli/flow/keep.txt"),
            "mío\n".as_bytes(),
        )
        .expect("fichero del usuario en el scope");
        std::fs::write(
            vault.path().join(".tepochcalli/.install-intent"),
            ".tepochcalli/flow/tepochcalli_flow/app.py\n",
        )
        .expect("intent");

        compensate_phase3(vault.path());

        assert!(
            !pkg.exists(),
            "el paquete podado desaparece con su __pycache__"
        );
        assert!(!egg.exists(), "el egg-info generado también se purga");
        assert_eq!(
            std::fs::read(vault.path().join(".tepochcalli/flow/keep.txt")).expect("keep"),
            "mío\n".as_bytes(),
            "el contenido del usuario en el scope sobrevive"
        );
        assert!(
            vault.path().join(".tepochcalli/flow").is_dir(),
            "el scope con contenido del usuario no se poda"
        );
    }
}
