//! Atomic staging (ADR-022): materialize + validate under
//! `<vault>/.tepochcalli-staging[-N]/` — the vault's own filesystem — and
//! publish with `rename`. Cancelling or failing discards the staging; the
//! destination is never written before validation passes.
//!
//! `rename` is the ONLY publication path: a failed or cross-device rename is a
//! typed error, never a silent copy. Atomicity is per published file (§2.1 of
//! the ADR), not a global vault commit.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::domain::{CancelToken, WizardError};

use super::maintenance::map_fs;

/// Staging directory name, sibling of the managed entries inside the vault.
pub const STAGING_DIR: &str = ".tepochcalli-staging";

/// Why a staged tree is being published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishMode {
    /// Install (ADR-024 §3): inside the managed entries (`is_managed_entry`)
    /// the payload wins an exact-path conflict, so a re-install repairs the
    /// runtime; every other destination is created only when absent.
    Merge,
    /// Update: replace a different destination; identical bytes stay untouched.
    Replace,
}

/// What a publish wrote vs. left byte-intact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishReport {
    /// Destinations this run created or replaced.
    pub written: Vec<PathBuf>,
    /// Destinations left untouched (pre-existing outside the managed entries,
    /// or identical bytes on either mode).
    pub skipped: Vec<PathBuf>,
}

/// `true` for `.tepochcalli-staging` and its `-N` siblings.
#[must_use]
pub fn is_staging_name(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name == STAGING_DIR
        || name.strip_prefix(STAGING_DIR).is_some_and(|rest| {
            rest.strip_prefix('-')
                .is_some_and(|seq| !seq.is_empty() && seq.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// Remove every staging dir a cancelled run left (ADR-022 §2); `true` if any existed.
pub fn clear_stale(vault: &Path) -> Result<bool, WizardError> {
    let stale = list_stale(vault)?;
    stale
        .iter()
        .try_for_each(|dir| fs::remove_dir_all(dir).map_err(map_fs))?;
    Ok(!stale.is_empty())
}

/// Every staging dir under `vault`, sorted; a missing vault is empty.
pub(super) fn list_stale(vault: &Path) -> Result<Vec<PathBuf>, WizardError> {
    let entries = match fs::read_dir(vault) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(map_fs(err)),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(map_fs)?;
        if entry.file_type().map_err(map_fs)?.is_dir() && is_staging_name(&entry.file_name()) {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Claims `base`, else its `-N` sibling under a concurrent run; exhaustion is typed.
pub(super) fn allocate_dir(base: &Path) -> Result<PathBuf, WizardError> {
    let name = base.file_name().ok_or(WizardError::PermissionDenied)?;
    for seq in 0..100u32 {
        let mut dir = base.to_path_buf();
        if seq > 0 {
            let mut suffixed = name.to_os_string();
            suffixed.push(format!("-{seq}"));
            dir.set_file_name(suffixed);
        }
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(map_fs(err)),
        }
    }
    Err(WizardError::PermissionDenied)
}

/// Clean staging dir in the vault, after discarding stale ones; `-N` covers a concurrent run.
///
/// Invariant: ONE run per vault (there is no process lock, and the cut does
/// not add it). `clear_stale` clears all `.tepochcalli-staging[-N]` from the
/// vault — including that of another run — so two simultaneous runs on the
/// same vault are stepped on: the `-N` suffix only covers a
/// `.tepochcalli-staging` that reappears between `clear_stale` and
/// `allocate_dir`, not concurrency.
pub fn open(vault: &Path) -> Result<PathBuf, WizardError> {
    clear_stale(vault)?;
    allocate_dir(&vault.join(STAGING_DIR))
}

/// Recursively discard one staging dir.
pub fn close(staging: &Path) -> Result<(), WizardError> {
    match fs::remove_dir_all(staging) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(map_fs(err)),
        _ => Ok(()),
    }
}

/// Validate that the staged tree is a real directory with no symlink entry.
/// The payload walker already skips symlinks; this is a last gate for the
/// callers that publish scope by scope (Update: all scopes before the first
/// `rename`). [`publish`] does not need to be called: your `collect_files`
/// does this same pass and rejects the same thing BEFORE publishing
/// anything.
pub fn validate(staging: &Path) -> Result<(), WizardError> {
    let meta = fs::symlink_metadata(staging).map_err(|_| WizardError::PayloadCorrupt)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(WizardError::PayloadCorrupt);
    }
    collect_files(staging, staging, &mut Vec::new()).map(|_| ())
}

/// Publish the staged tree by renaming every staged file over `vault/rel`.
/// Missing parent dirs are created; every target is join-checked and its
/// ancestors are symlink-checked. The first rename failure aborts typed —
/// never a copy fallback.
pub fn publish(
    staging: &Path,
    vault: &Path,
    mode: PublishMode,
    cancel: Option<&CancelToken>,
) -> Result<PublishReport, WizardError> {
    let root = vault
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
    let mut files = Vec::new();
    collect_files(staging, staging, &mut files)?;
    publish_files(files, &root, mode, cancel)
}

/// Publish ONE top-level `scope` of the staged tree (a staged dir or file).
/// The update names each published scope, so the whole-tree [`publish`] stays
/// untouched for the callers that do not need that granularity.
pub fn publish_scope(
    staging: &Path,
    vault: &Path,
    scope: &str,
    mode: PublishMode,
    cancel: Option<&CancelToken>,
) -> Result<PublishReport, WizardError> {
    let root = vault
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
    let base = staging.join(scope);
    let mut files = Vec::new();
    match fs::symlink_metadata(&base) {
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(PublishReport::default());
        }
        Err(_) => return Err(WizardError::PayloadCorrupt),
        Ok(meta) if meta.file_type().is_symlink() => return Err(WizardError::PayloadCorrupt),
        Ok(meta) if meta.is_dir() => collect_files(&base, staging, &mut files)?,
        Ok(_) => files.push((base, PathBuf::from(scope))),
    }
    publish_files(files, &root, mode, cancel)
}

/// The single publication loop: sorted targets, symlink-checked ancestors
/// (one verification per directory, cached in `verified`), identical bytes
/// left untouched on `Replace`.
fn publish_files(
    mut files: Vec<(PathBuf, PathBuf)>,
    root: &Path,
    mode: PublishMode,
    cancel: Option<&CancelToken>,
) -> Result<PublishReport, WizardError> {
    files.sort();
    let mut report = PublishReport::default();
    let mut verified: HashSet<PathBuf> = HashSet::from([root.to_path_buf()]);
    for (source, rel) in files {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(WizardError::UserAborted);
        }
        let target = join_checked(root, &rel)?;
        if let Some(parent) = rel.parent() {
            ensure_dir(root, parent, &mut verified)?;
        }
        reject_symlink_target(&target)?;
        if target.exists() {
            let identical = same_bytes(&source, &target);
            let replace = match mode {
                PublishMode::Merge => is_managed_entry(&rel) && !identical,
                PublishMode::Replace => !identical,
            };
            if !replace {
                report.skipped.push(target);
                continue;
            }
        }
        replace_by_rename(&source, &target)?;
        report.written.push(target);
    }
    Ok(report)
}

/// Rename one managed entry (dir or file) into the staging dir (H8). O(1):
/// no bytes are copied before the delete.
pub fn rename_into(source: &Path, staged: &Path) -> Result<(), WizardError> {
    match fs::rename(source, staged) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(map_fs(err)),
    }
}

/// `rename` replaces a file atomically on Unix; Windows refuses an existing
/// target, so the link entry is removed first (documented non-atomic edge).
fn replace_by_rename(source: &Path, target: &Path) -> Result<(), WizardError> {
    #[cfg(windows)]
    match fs::remove_file(target) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(map_fs(err)),
    }
    fs::rename(source, target).map_err(map_fs)
}

/// Recursively collect `(absolute, vault-relative)` regular files. Symlinks
/// are never followed.
fn collect_files(
    dir: &Path,
    root: &Path,
    out: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), WizardError> {
    for entry in fs::read_dir(dir).map_err(|_| WizardError::PayloadCorrupt)? {
        let entry = entry.map_err(|_| WizardError::PayloadCorrupt)?;
        let kind = entry.file_type().map_err(|_| WizardError::PayloadCorrupt)?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map_err(|_| WizardError::PayloadCorrupt)?
            .to_path_buf();
        if kind.is_symlink() {
            return Err(WizardError::PayloadCorrupt);
        }
        if kind.is_dir() {
            collect_files(&path, root, out)?;
        } else if kind.is_file() {
            out.push((path, rel));
        }
    }
    Ok(())
}

/// Entries managed by the payload (ADR-024 §3): `.tepochcalli/**` and
/// `.opencode/**`. Only here a re-install steps on the existing; `opencode.json`
/// is left out because I1 merges it by key (`merge_mcp_config`), not raw.
fn is_managed_entry(rel: &Path) -> bool {
    matches!(rel.components().next(), Some(Component::Normal(name))
        if name == OsStr::new(".tepochcalli") || name == OsStr::new(".opencode"))
}

/// Join `rel` onto the canonical `root`; escape is `PayloadCorrupt`.
fn join_checked(root: &Path, rel: &Path) -> Result<PathBuf, WizardError> {
    let has_escape = rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir));
    let target = root.join(rel);
    if has_escape || !target.starts_with(root) {
        Err(WizardError::PayloadCorrupt)
    } else {
        Ok(target)
    }
}

/// Reject an existing symlink anywhere on `rel`'s path: `rename` would replace
/// the link entry, but a symlinked parent would write outside the vault.
fn reject_symlink_ancestors(root: &Path, rel: &Path) -> Result<(), WizardError> {
    let mut current = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            continue;
        };
        current.push(part);
        if is_symlink(&current)? {
            return Err(WizardError::PayloadCorrupt);
        }
    }
    Ok(())
}

/// Verifies (and creates) a destination directory ONCE per run: with the
/// parent already verified, the last component is enough; if not, the complete
/// chain. Before: 1 `stat` per component and per file (~7k for 836 files, in
/// NTFS-3G it is seconds) and one `create_dir_all` per file. shortcut: TOCTOU
/// between this check and the file's `rename` (previously it was repeated per
/// entry) — one run per vault; Check if the vault goes multi-user or
/// multi-run.
fn ensure_dir(root: &Path, rel: &Path, verified: &mut HashSet<PathBuf>) -> Result<(), WizardError> {
    let target = join_checked(root, rel)?;
    if verified.contains(&target) {
        return Ok(());
    }
    let parent_known = target
        .parent()
        .is_some_and(|parent| verified.contains(parent));
    if parent_known {
        if is_symlink(&target)? {
            return Err(WizardError::PayloadCorrupt);
        }
    } else {
        reject_symlink_ancestors(root, rel)?;
    }
    fs::create_dir_all(&target).map_err(map_fs)?;
    verified.insert(target);
    Ok(())
}

/// `true` if `path` exists as a link; a reading `Err` is corruption.
fn is_symlink(path: &Path) -> Result<bool, WizardError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.file_type().is_symlink()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(WizardError::PayloadCorrupt),
    }
}

/// The destination of the file cannot be an existing link either: on Unix
/// `rename` would replace the link, but a dangling would write it out.
fn reject_symlink_target(target: &Path) -> Result<(), WizardError> {
    if is_symlink(target)? {
        return Err(WizardError::PayloadCorrupt);
    }
    Ok(())
}

/// Same bytes ⇒ no rewrite (an idempotent update keeps mtime and leaves the
/// file untouched).
fn same_bytes(left: &Path, right: &Path) -> bool {
    let len = |path: &Path| fs::metadata(path).map(|meta| meta.len()).ok();
    if len(left) != len(right) || len(left).is_none() {
        return false;
    }
    fs::read(left).is_ok_and(|a| fs::read(right).is_ok_and(|b| a == b))
}

#[cfg(test)]
mod tests {
    use super::{is_staging_name, open, publish, PublishMode, STAGING_DIR};
    use std::ffi::OsStr;

    #[test]
    fn staging_names_are_the_plain_dir_and_its_suffixed_siblings() {
        assert!(is_staging_name(OsStr::new(STAGING_DIR)));
        assert!(is_staging_name(OsStr::new(".tepochcalli-staging-1")));
        assert!(!is_staging_name(OsStr::new(".tepochcalli-staging-evil")));
        assert!(!is_staging_name(OsStr::new(".tepochcalli")));
    }

    /// ADR-024 §3: dentro de las entradas gestionadas (`.tepochcalli/`,
    /// `.opencode/`) gana el payload en conflicto de ruta exacta; todo lo demás
    /// se crea solo si falta, y los extras del usuario nunca se enumeran.
    #[test]
    fn merge_publish_repairs_managed_entries_and_skips_the_rest() {
        let vault = tempfile::tempdir().expect("vault");
        let staging = open(vault.path()).expect("staging");
        for rel in [".opencode/agents/x.md", "AGENTS.md", "00-resources/nota.md"] {
            let path = staging.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("staged dir");
            std::fs::write(path, b"payload").expect("staged file");
        }
        let user = vault.path();
        for dir in [".opencode/agents", ".opencode/mi-skill", "00-resources"] {
            std::fs::create_dir_all(user.join(dir)).expect("user dir");
        }
        std::fs::write(user.join(".opencode/agents/x.md"), b"mio").expect("user file");
        std::fs::write(user.join(".opencode/mi-skill/SKILL.md"), b"extra").expect("user file");
        std::fs::write(user.join("AGENTS.md"), b"mio").expect("user file");
        std::fs::write(user.join("00-resources/nota.md"), b"mio").expect("user file");

        let report = publish(&staging, user, PublishMode::Merge, None).expect("publish");

        assert_eq!(
            std::fs::read(user.join(".opencode/agents/x.md")).expect("managed"),
            b"payload"
        );
        assert_eq!(
            std::fs::read(user.join(".opencode/mi-skill/SKILL.md")).expect("extra"),
            b"extra",
            "un extra del usuario sin contrafigura en el payload sobrevive"
        );
        assert_eq!(
            std::fs::read(user.join("AGENTS.md")).expect("agents"),
            b"mio"
        );
        assert_eq!(
            std::fs::read(user.join("00-resources/nota.md")).expect("nota"),
            b"mio"
        );
        assert_eq!(report.written, vec![user.join(".opencode/agents/x.md")]);
        assert_eq!(report.skipped.len(), 2);
    }

    /// `opencode.json` no se publica en crudo: I1 lo fusiona por clave después
    /// (`merge_mcp_config`), así que un conflicto aquí se salta.
    #[test]
    fn merge_publish_leaves_opencode_json_to_the_key_merge() {
        let vault = tempfile::tempdir().expect("vault");
        let staging = open(vault.path()).expect("staging");
        std::fs::write(staging.join("opencode.json"), b"{\"payload\":true}\n").expect("staged");
        std::fs::write(vault.path().join("opencode.json"), b"{\"user\":true}\n").expect("user");

        let report = publish(&staging, vault.path(), PublishMode::Merge, None).expect("publish");

        assert_eq!(
            std::fs::read(vault.path().join("opencode.json")).expect("user"),
            b"{\"user\":true}\n"
        );
        assert!(report.written.is_empty());
        assert_eq!(report.skipped.len(), 1);
    }

    #[test]
    fn replace_publish_skips_identical_and_replaces_changed() {
        let vault = tempfile::tempdir().expect("vault");
        let staging = open(vault.path()).expect("staging");
        std::fs::write(staging.join("same.md"), b"igual").expect("staged file");
        std::fs::write(staging.join("changed.md"), b"nuevo").expect("staged file");
        std::fs::write(vault.path().join("same.md"), b"igual").expect("user file");
        std::fs::write(vault.path().join("changed.md"), b"viejo").expect("user file");

        let report = publish(&staging, vault.path(), PublishMode::Replace, None).expect("publish");

        assert_eq!(report.written.len(), 1);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(
            std::fs::read(vault.path().join("changed.md")).expect("changed"),
            b"nuevo"
        );
    }
}
