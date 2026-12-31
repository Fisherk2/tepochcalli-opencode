//! Backup U1 of the Update + its rollback (ADR-024 §4.1): the 2 configs to
//! `.tepochcalli-backup-<UTC>/` (dir 700, files 600: the TOML has the
//! `api_key`) and byte-by-byte restoration with staging purge. Old backups
//! are never purged: two Updates ⇒ two directories. The only code path that
//! can name `tepochcalli-backup` (ADR-024 §4.3).

use std::path::{Path, PathBuf};

use crate::domain::WizardError;

use super::phase8::OPENCODE_JSON;
use super::staging;
use super::update::UPDATE_BACKUP_PREFIX;

/// The 2 configs alive before the first write, with their previous
/// presence: restore bytes or remove what the run created (never through
/// a link: writing there would contaminate outside the vault).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigBackup {
    /// `.tepochcalli-backup-<UTC>/` in the root of the
    /// vault.
    pub dir: PathBuf,
    /// The TOML existed when copying (if not, the rollback removes the
    /// created one).
    pub had_config: bool,
    /// The `opencode.json` existed when copied (if not, the merged is
    /// removed).
    pub had_opencode: bool,
}

/// U1: copy the 2 configs to the UTC backup (dir 700, files 600). `Ok(None)`
/// when there is nothing to save: Update still has no config network.
pub fn backup_configs(vault: &Path) -> Result<Option<ConfigBackup>, WizardError> {
    let config = super::config_path(vault);
    let opencode = vault.join(OPENCODE_JSON);
    let saved_config = super::rollback::read_optional(&config)?;
    let saved_opencode = super::rollback::read_optional(&opencode)?;
    if saved_config.is_none() && saved_opencode.is_none() {
        return Ok(None);
    }
    // P1: the ignore goes BEFORE copying the `api_key`; a canceled
    // Update between U1 and U3 does not leave the backup exposed in git.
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
            // shortcut: the backup has the `api_key` in clear (deny of
            // the payload + 600 here; its values are never logged).
            super::installer::set_user_private(&target)?;
        }
    }
    Ok(Some(ConfigBackup {
        dir,
        had_config,
        had_opencode,
    }))
}

/// Compact UTC flag `YYYYMMDDTHHMMSSZ` (without `:`: ok on Windows). No deps:
/// the clock lives in `domain::clock` and this layer only formats.
fn utc_stamp() -> String {
    let (secs, _) = crate::domain::clock::unix_now();
    let (year, month, day) = crate::domain::clock::civil_date(secs);
    let (hours, minutes, seconds, _) = crate::domain::clock::hms_millis(secs, 0);
    format!("{year:04}{month:02}{day:02}T{hours:02}{minutes:02}{seconds:02}Z")
}

/// Rollback of the Update: restores ONLY the 2 configs from the U1 backup
/// and purges the staging (ADR-022 mechanism intact). Best-effort: the
/// failure is already underway and an error here does not replace it.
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

/// Restores a config: byte from the backup, or removes the one that the run
/// created (the shared primitive ignores a live link).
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
    if std::fs::symlink_metadata(live).is_ok_and(|meta| meta.is_file()) {
        let _ = super::installer::set_user_private(live);
    }
}

#[cfg(test)]
mod tests {
    use super::utc_stamp;

    #[test]
    fn el_sello_del_backup_es_compacto_utc() {
        let stamp = utc_stamp();
        assert_eq!(stamp.len(), 16, "YYYYMMDDTHHMMSSZ: {stamp}");
        assert!(stamp.ends_with('Z'), "{stamp}");
        assert!(!stamp.contains(':'), "no colons (Windows): {stamp}");
    }
}
