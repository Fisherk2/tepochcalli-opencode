//! Backup U1 del Update + su rollback (ADR-024 §4.1): los 2 configs a
//! `.tepochcalli-backup-<UTC>/` (dir 700, ficheros 600: el TOML lleva la
//! `api_key`) y restauración byte-a-byte con purga del staging. Los backups
//! viejos nunca se purgan: dos Updates ⇒ dos directorios. La única ruta de
//! código que puede nombrar `tepochcalli-backup` (ADR-024 §4.3).

use std::path::{Path, PathBuf};

use crate::domain::WizardError;

use super::phase8::OPENCODE_JSON;
use super::staging;
use super::update::UPDATE_BACKUP_PREFIX;

/// Los 2 configs vivos antes del primer escrito, con su presencia previa:
/// restaura bytes o retira lo que la corrida creó (nunca a través de un
/// enlace: escribir ahí contaminaría fuera del vault).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigBackup {
    /// `.tepochcalli-backup-<UTC>/` en la raíz del vault.
    pub dir: PathBuf,
    /// El TOML existía al copiar (si no, el rollback retira el creado).
    pub had_config: bool,
    /// El `opencode.json` existía al copiar (si no, se retira el fusionado).
    pub had_opencode: bool,
}

/// U1: copia los 2 configs al backup UTC (dir 700, ficheros 600). `Ok(None)`
/// cuando no hay nada que guardar: el Update sigue sin red de configs.
pub fn backup_configs(vault: &Path) -> Result<Option<ConfigBackup>, WizardError> {
    let config = super::config_path(vault);
    let opencode = vault.join(OPENCODE_JSON);
    let saved_config = super::rollback::read_optional(&config)?;
    let saved_opencode = super::rollback::read_optional(&opencode)?;
    if saved_config.is_none() && saved_opencode.is_none() {
        return Ok(None);
    }
    // P1: el ignore va ANTES de copiar la `api_key`; un Update cancelado
    // entre U1 y U3 no deja el backup expuesto en git.
    super::update::ensure_gitignore(vault)?;
    let stamp = utc_stamp();
    let dir = staging::allocate_dir(&vault.join(format!("{UPDATE_BACKUP_PREFIX}{stamp}")))?;
    super::failure::ensure_private_dir(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let had_config = saved_config.is_some();
    let had_opencode = saved_opencode.is_some();
    for (saved, name) in [
        (saved_config, "tepochcalli.toml"),
        (saved_opencode, OPENCODE_JSON),
    ] {
        if let Some(bytes) = saved {
            let target = dir.join(name);
            std::fs::write(&target, &bytes).map_err(|_| WizardError::PermissionDenied)?;
            // shortcut: el backup lleva la `api_key` en claro (deny del
            // payload + 600 aquí; nunca se loguean sus valores).
            super::installer::set_user_private(&target)?;
        }
    }
    Ok(Some(ConfigBackup {
        dir,
        had_config,
        had_opencode,
    }))
}

/// Marca UTC compacta `YYYYMMDDTHHMMSSZ` (sin `:`: vale en Windows). Sin deps:
/// el reloj vive en `domain::clock` y esta capa solo formatea.
fn utc_stamp() -> String {
    let (secs, _) = crate::domain::clock::unix_now();
    let (year, month, day) = crate::domain::clock::civil_date(secs);
    let (hours, minutes, seconds, _) = crate::domain::clock::hms_millis(secs, 0);
    format!("{year:04}{month:02}{day:02}T{hours:02}{minutes:02}{seconds:02}Z")
}

/// Rollback del Update: restaura SOLO los 2 configs desde el backup U1 y
/// purga el staging (mecanismo ADR-022 intacto). Best-effort: el fallo ya va
/// en camino y un error aquí no lo sustituye.
pub fn rollback_update(vault: &Path, backup: Option<&ConfigBackup>) {
    if let Some(saved) = backup {
        restore_one(
            &super::config_path(vault),
            &saved.dir.join("tepochcalli.toml"),
            saved.had_config,
        );
        restore_one(
            &vault.join(OPENCODE_JSON),
            &saved.dir.join(OPENCODE_JSON),
            saved.had_opencode,
        );
    }
    let _ = staging::clear_stale(vault);
}

/// Restaura un config: bytes del backup, o retira el que la corrida creó (la
/// primitiva compartida ignora un enlace vivo).
fn restore_one(live: &Path, saved: &Path, had: bool) {
    let before = if had {
        match std::fs::read(saved) {
            Ok(bytes) => Some(bytes),
            Err(_) => return,
        }
    } else {
        None
    };
    super::rollback::restore_or_remove(live, before.as_deref());
}

#[cfg(test)]
mod tests {
    use super::utc_stamp;

    #[test]
    fn el_sello_del_backup_es_compacto_utc() {
        let stamp = utc_stamp();
        assert_eq!(stamp.len(), 16, "YYYYMMDDTHHMMSSZ: {stamp}");
        assert!(stamp.ends_with('Z'), "{stamp}");
        assert!(!stamp.contains(':'), "sin dos puntos (Windows): {stamp}");
    }
}
