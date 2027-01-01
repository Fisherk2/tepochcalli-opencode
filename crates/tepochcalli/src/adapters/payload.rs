//! I1 payload adapters: [`LocalPayload`] copies a tree (the one embedded in
//! the wheel by default, or `--payload`), [`ReleasePayload`] fetches an
//! explicit `--payload-url` asset with SHA-256. Both merge WITHOUT overwrite
//! and never write outside the vault.
//!
//! Second Writing-Outside-Dir surface after T2 (`archive.rs`): the merge
//! itself is join-checked against the canonical vault, and payload symlinks
//! are never followed — only regular files are copied as plain files.
//!
//! Line threshold (range 501-700, justified): single domain — payload
//! adapters, single merge/overwrite walker and its Tier 1 tests.
//!
//! The walker checks ancestors ONCE per directory (`verified`): before it
//! was `symlink_metadata` per component and per entry (~7k `stat` for a
//! payload of 836 files; in NTFS-3G are seconds).

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::adapters::archive::extract_tar_gz;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{HttpClient, MergeReport, PayloadSource};

use super::http::UreqHttpClient;

/// `.obsidian/` never crosses the merge, in either direction (user settings
/// win unconditionally; a payload copy would clobber them).
const OBSIDIAN_DIR: &str = ".obsidian";
/// Scratch dir for release extraction, inside the vault so no cross-device
/// move is needed; removed after the merge (best-effort).
const STAGE_DIR: &str = ".tepochcalli/.payload-stage";

/// Payload directory inside the wheel (`<venv>/obsidian-workspace/`).
const PAYLOAD_DIR_NAME: &str = "obsidian-workspace";
/// Debug/e2e override: Point the embedded payload to another directory.
pub const ENV_PAYLOAD_DIR: &str = "TEPOCHCALLI_PAYLOAD_DIR";
/// Files/dirs that must exist for the payload to be usable on I1.
const PAYLOAD_REQUIRED: &[&str] = &[
    "AGENTS.md",
    "opencode.json",
    ".tepochcalli/uv.lock",
    ".tepochcalli/flow",
    ".tepochcalli/mcp",
];

/// Resolves the payload that travels on the wheel, without a network in any
/// case: `TEPOCHCALLI_PAYLOAD_DIR` → `<venv>/obsidian-workspace/` (two
/// parents of the binary) → `CARGO_MANIFEST_DIR/../../obsidian-workspace/`
/// (`cargo run` and tests). An invalid explicit override is
/// `PayloadCorrupt`, never a silent fallback or download.
pub fn embedded_payload_dir() -> Result<PathBuf, WizardError> {
    if let Some(raw) = std::env::var_os(ENV_PAYLOAD_DIR) {
        return validate_payload_dir(&PathBuf::from(raw));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(real) = exe.canonicalize() {
            if let Some(venv) = real.parent().and_then(Path::parent) {
                let candidate = venv.join(PAYLOAD_DIR_NAME);
                if validate_payload_dir(&candidate).is_ok() {
                    return Ok(candidate);
                }
            }
        }
    }
    validate_payload_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(PAYLOAD_DIR_NAME),
    )
}

fn validate_payload_dir(dir: &Path) -> Result<PathBuf, WizardError> {
    if !dir.is_dir() || PAYLOAD_REQUIRED.iter().any(|rel| !dir.join(rel).exists()) {
        return Err(WizardError::PayloadCorrupt);
    }
    Ok(dir.to_path_buf())
}

/// Host of a URL form: `scheme://host[:port]/path`. Returns `""` when it
/// does not know how to parse it (callers treat the unknown as NOT
/// loopback).
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // IPv6 in square brackets before port split; bare host, port out.
    if let Some(stripped) = authority.strip_prefix('[') {
        return stripped.split(']').next().unwrap_or_default().to_string();
    }
    authority.split(':').next().unwrap_or_default().to_string()
}

/// Writes the userinfo of a URL (`user:pass@` ⇒ `***@`) preserving
/// scheme, host, port and path. Without userinfo it returns the URL
/// intact.
#[must_use]
pub fn redact_url(url: &str) -> String {
    let (prefix, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), url),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let Some((_, host)) = authority.rsplit_once('@') else {
        return url.to_string();
    };
    format!("{prefix}***@{host}{}", &rest[end..])
}

/// `true` when `url` host is loopback (127.x/::1/localhost): the only
/// http PermitSpool family without confirmation (dev/tests — the
/// operator is the mirror itself).
#[must_use]
pub fn is_loopback_base(url: &str) -> bool {
    matches!(host_of(url).as_str(), "127.0.0.1" | "::1" | "localhost")
        || host_of(url).ends_with(".localhost")
}

/// `true` when base requests http without being loopback: will
/// require sesame TUI before transport (L4-2).
#[must_use]
pub fn mirror_http_non_loopback(url: &str) -> bool {
    url.split_once("://")
        .map(|(scheme, _)| scheme.eq_ignore_ascii_case("http"))
        .unwrap_or(false)
        && !is_loopback_base(url)
}

/// Copies a local dir tree — `--payload <path>`, for dev and tests.
#[derive(Debug, Clone)]
pub struct LocalPayload {
    src: PathBuf,
}

impl LocalPayload {
    /// Serve copies of the tree under `src` (checked at merge time).
    #[must_use]
    pub fn new(src: &Path) -> Self {
        Self {
            src: src.to_path_buf(),
        }
    }
}

impl PayloadSource for LocalPayload {
    fn materialize_report(&self, dest: &Path) -> Result<MergeReport, WizardError> {
        merge_tree(&self.src, dest)
    }

    fn stage_scopes(
        &self,
        dest: &Path,
        scopes: &[&str],
        excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        stage_tree(&self.src, dest, scopes, excludes, cancel)
    }
}

/// Fetches `tepochcalli-workspace-<ver>.tar.gz` with SHA-256 verification
/// (URL + checksum are constructor inputs; T19 supplies the real values).
#[derive(Debug, Clone)]
pub struct ReleasePayload {
    url: String,
    expected_sha256: String,
    /// Run token (I1/H7): verified download polls it by chunk.
    cancel: Option<CancelToken>,
}

impl ReleasePayload {
    /// Fetch `url`, fail unless its SHA-256 matches `expected_sha256`.
    #[must_use]
    pub fn new(url: &str, expected_sha256: &str) -> Self {
        Self {
            url: url.to_string(),
            expected_sha256: expected_sha256.to_string(),
            cancel: None,
        }
    }

    /// Associates the shared token without changing the signature of
    /// `PayloadSource` (nor that of `run_phase3`): it only affects the
    /// download of this asset.
    #[must_use]
    pub fn with_cancel(mut self, cancel: &CancelToken) -> Self {
        self.cancel = Some(cancel.clone());
        self
    }

    /// Download verified (SHA-gated) → extract to `stage`; The asset does
    /// not stay in the stage (it should never reach the vault). In I1 the
    /// watcher must be able to abort the download without waiting for the
    /// network timeout (T2).
    fn stage(&self, stage: &Path, cancel: Option<&CancelToken>) -> Result<(), WizardError> {
        let asset = stage.join("asset.tar.gz");
        let http = UreqHttpClient::new();
        match cancel.or(self.cancel.as_ref()) {
            Some(token) => {
                http.download_cancellable(&self.url, &asset, &self.expected_sha256, token)?
            }
            None => http.download(&self.url, &asset, &self.expected_sha256)?,
        }
        let file = fs::File::open(&asset).map_err(|_| WizardError::PayloadCorrupt)?;
        let outcome = extract_tar_gz(file, stage).map_err(|_| WizardError::PayloadCorrupt);
        // The asset file itself must not be merged into the vault.
        let _ = fs::remove_file(&asset);
        outcome
    }

    /// Shared two-phase cycle: clean stage → download+extract → `run` (merge
    /// or overwrite) → deleted stage. A failure leaves the vault as it was
    /// and deletes the stage (and the runtime will tell if it was empty).
    fn with_stage<T>(
        &self,
        dest: &Path,
        cancel: Option<&CancelToken>,
        run: impl FnOnce(&Path) -> Result<T, WizardError>,
    ) -> Result<T, WizardError> {
        let stage = dest.join(STAGE_DIR);
        reset_dir(&stage)?;
        let outcome = self.stage(&stage, cancel).and_then(|()| run(&stage));
        // Best-effort: residue is harmless (T14 resume clears it).
        let _ = fs::remove_dir_all(&stage);
        if outcome.is_err() {
            if let Some(parent) = stage.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
        outcome
    }
}

impl PayloadSource for ReleasePayload {
    fn materialize_report(&self, dest: &Path) -> Result<MergeReport, WizardError> {
        // Stage inside the vault: download (SHA-gated) → extract → merge →
        // remove stage, so a corrupt asset never touches the user's tree.
        // Any failure removes the stage again: rejection leaves the vault
        // exactly as it was (two-phase guarantee, same as `archive.rs`).
        self.with_stage(dest, self.cancel.as_ref(), |stage| merge_tree(stage, dest))
    }

    fn stage_scopes(
        &self,
        dest: &Path,
        scopes: &[&str],
        excludes: &[&str],
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        self.with_stage(dest, cancel.or(self.cancel.as_ref()), |stage| {
            stage_tree(stage, dest, scopes, excludes, cancel)
        })
    }
}

/// Empty `dir`, creating it (an interrupted I1 may leave a stale stage).
fn reset_dir(dir: &Path) -> Result<(), WizardError> {
    match fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(WizardError::PermissionDenied),
    }
    fs::create_dir_all(dir).map_err(|_| WizardError::PermissionDenied)
}

fn map_io(error: std::io::Error) -> WizardError {
    if error.kind() == ErrorKind::PermissionDenied {
        WizardError::PermissionDenied
    } else {
        WizardError::DiskFull
    }
}

/// Join `rel` onto the canonical vault `root`; escape (defense-in-depth —
/// `rel` comes from a real walk so `..` cannot occur) is `PayloadCorrupt`.
fn join_checked(root: &Path, rel: &Path) -> Result<PathBuf, WizardError> {
    // `starts_with` is a component-prefix test, so `root/..` still passes it:
    // the escape is rejected at the component, not at the joined path.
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

/// Reject any `rel` component that already exists as a symlink under
/// `root`: `join_checked` is lexical and `fs::copy`/`create_dir_all`
/// follow links, so a linked target would write outside the vault (L2-8).
fn reject_symlink_ancestors(root: &Path, rel: &Path) -> Result<(), WizardError> {
    let mut current = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            continue;
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(WizardError::PayloadCorrupt),
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(WizardError::PayloadCorrupt),
        }
    }
    Ok(())
}

/// Shared walker policy (excludes): `Merge` (I1) does not step on anything
/// and accumulates the [`MergeReport`]; `Stage` (H7) copies only `scopes` to
/// an empty staging, without `.obsidian/`, without runtime artifacts
/// (`excludes`) and without following symlinks.
enum EntryPolicy<'a> {
    Merge(&'a mut MergeReport),
    Stage {
        scopes: &'a [&'a str],
        excludes: &'a [&'a str],
    },
}

/// I1/H7 single walker: canonicalize root, filter out `.obsidian/` (and
/// `scopes`/`excludes` on H7), ignore symlinks and only copy regular
/// files. Each destination directory is verified and created only once
/// (`verified`); each file adds verification of its own destination.
/// `cancel` is checked by input.
fn walk_tree(
    src: &Path,
    dest: &Path,
    policy: &mut EntryPolicy<'_>,
    cancel: Option<&CancelToken>,
) -> Result<(), WizardError> {
    fs::create_dir_all(dest).map_err(map_io)?;
    // The root of the vault cannot be a link: it would write the payload
    // outside.
    if fs::symlink_metadata(dest).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(WizardError::PayloadCorrupt);
    }
    // Canonicalize once: every target below is checked against this root.
    let root = dest
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
    let mut verified: HashSet<PathBuf> = HashSet::from([root.clone()]);
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        // Unreadable source (bad `--payload`, corrupt stage) is `PayloadCorrupt`,
        // same convention as the `FakePayload` T4 fake.
        let entries = fs::read_dir(&dir).map_err(|_| WizardError::PayloadCorrupt)?;
        for entry in entries {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(WizardError::UserAborted);
            }
            let entry = entry.map_err(|_| WizardError::PayloadCorrupt)?;
            let rel = entry
                .path()
                .strip_prefix(src)
                .map_err(|_| WizardError::PayloadCorrupt)?
                .to_path_buf();
            // First integer component: `.opencode-evil/` is not `.opencode/`.
            let admitted = rel.components().next().is_some_and(|first| {
                let first = first.as_os_str();
                first != std::ffi::OsStr::new(OBSIDIAN_DIR)
                    && match policy {
                        EntryPolicy::Merge(_) => true,
                        EntryPolicy::Stage { scopes, excludes } => {
                            scopes
                                .iter()
                                .any(|scope| first == std::ffi::OsStr::new(scope))
                                && !excludes
                                    .iter()
                                    .any(|exclude| rel.starts_with(Path::new(exclude)))
                        }
                    }
            });
            if !admitted {
                continue;
            }
            // Reading WITHOUT following links: a real or dangling symlink falls
            // into the skip branch — never as a file that `fs::copy` materializes
            // (L2-8).
            let kind = fs::symlink_metadata(entry.path())
                .map_err(|_| WizardError::PayloadCorrupt)?
                .file_type();
            if !kind.is_dir() && !kind.is_file() {
                if let EntryPolicy::Merge(report) = policy {
                    report.skipped.push(root.join(&rel));
                }
                continue;
            }
            if kind.is_dir() {
                ensure_dir(&root, &rel, &mut verified)?;
                stack.push(entry.path());
                continue;
            }
            let target = join_checked(&root, &rel)?;
            if let Some(parent) = rel.parent() {
                ensure_dir(&root, parent, &mut verified)?;
            }
            reject_symlink_target(&target)?;
            match policy {
                EntryPolicy::Merge(report) => merge_file(&entry.path(), &target, report)?,
                // Staging is empty by construction: a plain copy, no merge.
                EntryPolicy::Stage { .. } => {
                    fs::copy(entry.path(), &target).map_err(map_io)?;
                }
            }
        }
    }
    Ok(())
}

/// Verifies (and creates) a destination directory ONLY once per run: with the
/// parent already verified, the last component is enough; if not, the
/// complete chain.
///
/// `verified` is the proof that `create_dir_all` and `symlink_metadata` are
/// not repeated per file (previously: 1 `stat` per component and entry); The
/// tour always visits the father before his children. shortcut: TOCTOU
/// between this check and the `copy` of the file (previously it was repeated
/// per entry) — one run per vault; Check if the vault goes multi-user or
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
    fs::create_dir_all(&target).map_err(map_io)?;
    verified.insert(target);
    Ok(())
}

/// `true` if `path` exists as link; a reading `Err` is corruption.
fn is_symlink(path: &Path) -> Result<bool, WizardError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.file_type().is_symlink()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(WizardError::PayloadCorrupt),
    }
}

/// The destination of the file cannot be an existing link either: `fs::copy`
/// would follow it and a hanging would create the file OUTSIDE the vault
/// (L2-8).
fn reject_symlink_target(target: &Path) -> Result<(), WizardError> {
    if is_symlink(target)? {
        return Err(WizardError::PayloadCorrupt);
    }
    Ok(())
}

/// `Merge` policy for a regular file: an existing destination is left
/// byte-intact in `skipped`; if it does not exist, it is copied and
/// entered into `written`. The parent already exists: it was created by
/// `ensure_dir` once per directory.
fn merge_file(entry: &Path, target: &Path, report: &mut MergeReport) -> Result<(), WizardError> {
    if target.exists() {
        report.skipped.push(target.to_path_buf());
        return Ok(());
    }
    fs::copy(entry, target).map_err(map_io)?;
    // If the walk dies afterwards, this report is lost: a partial of I1 is
    // detected by the `rollback_install` check against the snapshot.
    report.written.push(target.to_path_buf());
    Ok(())
}

/// Merge the tree at `src` into `dest` without overwrite: pre-existing files
/// stay byte-intact (recorded in `skipped`), `.obsidian/` and symlinks never
/// cross, and every target is join-checked against the canonical `dest`.
// shortcut: unlinkable entries (sockets, fifos, devices) are skipped, never
// materialized; T14 owns the richer compensation policy.
pub fn merge_tree(src: &Path, dest: &Path) -> Result<MergeReport, WizardError> {
    let mut report = MergeReport::default();
    walk_tree(src, dest, &mut EntryPolicy::Merge(&mut report), None)?;
    report.written.sort();
    report.skipped.sort();
    Ok(report)
}

/// Copy ONLY the scoped entries into an empty staging dir (`dest`): no
/// `.obsidian/`, no excluded runtime artifacts, no symlinks, cancelable per
/// entry. Nothing outside `scopes` is visited.
pub fn stage_tree(
    src: &Path,
    dest: &Path,
    scopes: &[&str],
    excludes: &[&str],
    cancel: Option<&CancelToken>,
) -> Result<(), WizardError> {
    walk_tree(
        src,
        dest,
        &mut EntryPolicy::Stage { scopes, excludes },
        cancel,
    )
}

#[cfg(test)]
mod tests {
    //! Tier 1: `embedded_payload_dir` resolves the wheel payload without a
    //! silent fallback, and `join_checked` is the private gate that keeps a
    //! payload entry inside the vault — both are unreachable or redundant from
    //! `tests/`.

    use super::{embedded_payload_dir, join_checked, redact_url, ENV_PAYLOAD_DIR};
    use crate::domain::WizardError;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    /// `std::env` is process-wide: the two env tests must not interleave or one
    /// removes the override the other just set.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Restores the environment variable even if the test fails: unit tests
    /// share the process and a leaked override would cheat the sibling.
    struct EnvGuard(Option<std::ffi::OsString>);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.0 {
                Some(value) => std::env::set_var(ENV_PAYLOAD_DIR, value),
                None => std::env::remove_var(ENV_PAYLOAD_DIR),
            }
        }
    }
    fn clean_env() -> EnvGuard {
        let guard = EnvGuard(std::env::var_os(ENV_PAYLOAD_DIR));
        std::env::remove_var(ENV_PAYLOAD_DIR);
        guard
    }

    /// The explicit override wins and is validated: an incomplete directory is a
    /// typed failure, not a silent jump to the repo payload (nor to the network).
    #[test]
    fn embedded_payload_dir_prefers_a_validated_env_override() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let tmp = tempfile::tempdir().expect("tempdir");
        let payload = tmp.path().join("payload");
        std::fs::create_dir_all(payload.join(".tepochcalli/flow")).expect("flow");
        std::fs::create_dir_all(payload.join(".tepochcalli/mcp")).expect("mcp");
        std::fs::write(payload.join("AGENTS.md"), b"rules").expect("AGENTS");
        std::fs::write(payload.join("opencode.json"), b"{}").expect("opencode");
        std::fs::write(payload.join(".tepochcalli/uv.lock"), b"lock").expect("uv.lock");
        let _guard = clean_env();
        std::env::set_var(ENV_PAYLOAD_DIR, &payload);

        assert_eq!(embedded_payload_dir(), Ok(payload.clone()));
        std::fs::remove_file(payload.join("opencode.json")).expect("remove required file");
        assert_eq!(embedded_payload_dir(), Err(WizardError::PayloadCorrupt));
    }

    /// With no override, `current_exe()` points to the test binary (no payload two
    /// parents up) and the manifest fallback finds the repo payload.
    #[test]
    fn embedded_payload_dir_falls_back_to_the_repo_tree() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let _guard = clean_env();

        let dir = embedded_payload_dir().expect("repo payload");
        assert!(dir.join("AGENTS.md").is_file(), "{}", dir.display());
        assert!(dir.join(".tepochcalli/uv.lock").is_file());
    }

    /// The URL is announced without credentials: `user:token@` ⇒ `***@`.
    #[test]
    fn redact_url_hides_userinfo_and_keeps_the_rest() {
        assert_eq!(
            redact_url("https://user:token@example.com:8443/asset.tgz?x=1"),
            "https://***@example.com:8443/asset.tgz?x=1"
        );
        assert_eq!(
            redact_url("http://localhost:8000/payload"),
            "http://localhost:8000/payload",
            "with no userinfo the URL does not change"
        );
        assert_eq!(
            redact_url("https://token@host/p"),
            "https://***@host/p",
            "a lone user is also redacted"
        );
    }

    #[test]
    fn join_checked_builds_targets_inside_the_root() {
        let root = Path::new("/vault");
        assert_eq!(
            join_checked(root, Path::new("notes/day1.md")),
            Ok(PathBuf::from("/vault/notes/day1.md"))
        );
        assert_eq!(
            join_checked(root, Path::new("")),
            Ok(PathBuf::from("/vault"))
        );
    }

    #[test]
    fn join_checked_rejects_absolute_entries() {
        // An absolute entry replaces the root in `Path::join`; every variant
        // of it must map to `PayloadCorrupt`, never to a path outside the vault.
        let root = Path::new("/vault");
        for escape in ["/etc/passwd", "/vault-evil/x", "/"] {
            assert_eq!(
                join_checked(root, Path::new(escape)),
                Err(WizardError::PayloadCorrupt),
                "{escape} escapes the root"
            );
        }
    }

    #[test]
    fn join_checked_rejects_parent_dir_entries() {
        // `Path::join` keeps `..` as a component, so `root/..` still starts
        // with `root`: `starts_with` alone cannot see the escape.
        let root = Path::new("/vault");
        for escape in ["..", "../etc/passwd", "notes/../../etc/passwd"] {
            assert_eq!(
                join_checked(root, Path::new(escape)),
                Err(WizardError::PayloadCorrupt),
                "{escape} escapes the root"
            );
        }
    }
}
