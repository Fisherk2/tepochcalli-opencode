//! F3 payload adapters: [`LocalPayload`] copies a tree (the one embedded in
//! the wheel by default, or `--payload`), [`ReleasePayload`] fetches an
//! explicit `--payload-url` asset with SHA-256. Both merge WITHOUT overwrite
//! and never write outside the vault.
//!
//! Second Writing-Outside-Dir surface after T2 (`archive.rs`): the merge
//! itself is join-checked against the canonical vault, and payload symlinks
//! are never followed — only regular files are copied as plain files.
//!
//! Umbral de líneas (tramo 501-700, justificado): dominio único — adapters
//! de payload, walker único merge/overwrite y sus pruebas Tier 1.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::adapters::archive::extract_tar_gz;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{backup_path, HttpClient, MergeReport, OverwriteJournal, PayloadSource};

use super::http::UreqHttpClient;

/// `.obsidian/` never crosses the merge, in either direction (user settings
/// win unconditionally; a payload copy would clobber them).
const OBSIDIAN_DIR: &str = ".obsidian";
/// Scratch dir for release extraction, inside the vault so no cross-device
/// move is needed; removed after the merge (best-effort).
const STAGE_DIR: &str = ".tepochcalli/.payload-stage";

/// Directorio del payload dentro de la rueda (`<venv>/obsidian-workspace/`).
const PAYLOAD_DIR_NAME: &str = "obsidian-workspace";
/// Override de depuración/e2e: apunta el payload embebido a otro directorio.
pub const ENV_PAYLOAD_DIR: &str = "TEPOCHCALLI_PAYLOAD_DIR";
/// Ficheros/dirs que deben existir para que el payload sea utilizable en F3.
const PAYLOAD_REQUIRED: &[&str] = &[
    "AGENTS.md",
    "opencode.json",
    ".tepochcalli/uv.lock",
    ".tepochcalli/flow",
    ".tepochcalli/mcp",
];

/// Resuelve el payload que viaja en la rueda, sin red en ningún caso:
/// `TEPOCHCALLI_PAYLOAD_DIR` → `<venv>/obsidian-workspace/` (dos padres del
/// binario) → `CARGO_MANIFEST_DIR/../../obsidian-workspace/` (`cargo run` y
/// tests). Un override explícito inválido es `PayloadCorrupt`, nunca un
/// fallback silencioso ni una descarga.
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

/// Host de una URL form: `scheme://host[:port]/path`. Devuelve `""` cuando
/// no lo sabe parsear (los callers tratan lo desconocido como NO loopback).
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // IPv6 entre corchetes antes del split de port; bare host, port fuera.
    if let Some(stripped) = authority.strip_prefix('[') {
        return stripped.split(']').next().unwrap_or_default().to_string();
    }
    authority.split(':').next().unwrap_or_default().to_string()
}

/// `true` cuando el host de `url` es loopback (127.x/::1/localhost):
/// la única familia http PermitSpool sin confirmación (dev/tests — el
/// operador es el propio mirror).
#[must_use]
pub fn is_loopback_base(url: &str) -> bool {
    matches!(host_of(url).as_str(), "127.0.0.1" | "::1" | "localhost")
        || host_of(url).ends_with(".localhost")
}

/// `true` cuando la base pide http sin ser loopback: exigirá sesame
/// TUI antes del transporte (L4-2).
#[must_use]
pub fn mirror_http_non_loopback(url: &str) -> bool {
    url.split_once("://")
        .map(|(scheme, _)| scheme.eq_ignore_ascii_case("http"))
        .unwrap_or(false)
        && !is_loopback_base(url)
}

/// Copies a local dir tree — `--payload <ruta>`, for dev and tests.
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

    fn materialize_overwrite(
        &self,
        dest: &Path,
        scopes: &[&str],
        journal: &mut OverwriteJournal,
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        overwrite_tree(&self.src, dest, scopes, journal, cancel)
    }
}

/// Fetches `tepochcalli-workspace-<ver>.tar.gz` with SHA-256 verification
/// (URL + checksum are constructor inputs; T19 supplies the real values).
#[derive(Debug, Clone)]
pub struct ReleasePayload {
    url: String,
    expected_sha256: String,
    /// Token de la corrida (F3/H7): la descarga verificada lo sondea por chunk.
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

    /// Asocia el token compartido sin cambiar la firma de `PayloadSource`
    /// (ni la de `run_phase3`): solo afecta a la descarga de este asset.
    #[must_use]
    pub fn with_cancel(mut self, cancel: &CancelToken) -> Self {
        self.cancel = Some(cancel.clone());
        self
    }

    /// Descarga verificada (SHA-gated) → extrae en `stage`; el asset no se
    /// queda en el stage (no debe llegar nunca al vault). En F3 el watcher
    /// debe poder abortar la descarga sin esperar el timeout de red (T2).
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

    /// Ciclo de dos fases compartido: stage limpio → descarga+extracción →
    /// `run` (merge u overwrite) → stage borrado. Un fallo deja el vault como
    /// estaba y borra el stage (y el runtime dir si quedó vacío).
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

    fn materialize_overwrite(
        &self,
        dest: &Path,
        scopes: &[&str],
        journal: &mut OverwriteJournal,
        cancel: Option<&CancelToken>,
    ) -> Result<(), WizardError> {
        self.with_stage(dest, cancel.or(self.cancel.as_ref()), |stage| {
            overwrite_tree(stage, dest, scopes, journal, cancel)
        })
    }
}

/// Empty `dir`, creating it (an interrupted F3 may leave a stale stage).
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

/// Rechaza cualquier componente de `rel` que ya exista como symlink bajo
/// `root`: `join_checked` es léxico y `fs::copy`/`create_dir_all` siguen
/// enlaces, así que un destino enlazado escribiría fuera del vault (L2-8).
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

/// Política del walker compartido (excluyentes): `Merge` (F3) no pisa nada y
/// acumula el [`MergeReport`]; `Overwrite` (H7) solo visita `scopes`, hace
/// `.bak` y journal.
enum EntryPolicy<'a> {
    Merge(&'a mut MergeReport),
    Overwrite(&'a [&'a str], &'a mut OverwriteJournal),
}

/// Walker único de F3/H7: canonicaliza la raíz, filtra `.obsidian/` (y
/// `scopes` en H7), ignora symlinks y solo copia ficheros regulares, con
/// `join_checked` + `reject_symlink_ancestors` antes de cada destino. El
/// journal (H7) va antes del copy que protege y `cancel` se chequea por entrada.
fn walk_tree(
    src: &Path,
    dest: &Path,
    policy: &mut EntryPolicy<'_>,
    cancel: Option<&CancelToken>,
) -> Result<(), WizardError> {
    fs::create_dir_all(dest).map_err(map_io)?;
    // La raíz del vault no puede ser un enlace: escribiría el payload fuera.
    if fs::symlink_metadata(dest).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(WizardError::PayloadCorrupt);
    }
    // Canonicalize once: every target below is checked against this root.
    let root = dest
        .canonicalize()
        .map_err(|_| WizardError::PermissionDenied)?;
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
            // Primer componente entero: `.opencode-evil/` no es `.opencode/`.
            let admitted = rel.components().next().is_some_and(|first| {
                let first = first.as_os_str();
                first != std::ffi::OsStr::new(OBSIDIAN_DIR)
                    && match policy {
                        EntryPolicy::Merge(_) => true,
                        EntryPolicy::Overwrite(scopes, _) => scopes
                            .iter()
                            .any(|scope| first == std::ffi::OsStr::new(scope)),
                    }
            });
            if !admitted {
                continue;
            }
            // Lectura SIN seguir enlaces: un symlink real o colgante cae en la
            // rama de skip — nunca como fichero que `fs::copy` materialice (L2-8).
            let kind = fs::symlink_metadata(entry.path())
                .map_err(|_| WizardError::PayloadCorrupt)?
                .file_type();
            if !kind.is_dir() && !kind.is_file() {
                if let EntryPolicy::Merge(report) = policy {
                    report.skipped.push(root.join(&rel));
                }
                continue;
            }
            let target = join_checked(&root, &rel)?;
            reject_symlink_ancestors(&root, &rel)?;
            if kind.is_dir() {
                fs::create_dir_all(&target).map_err(map_io)?;
                stack.push(entry.path());
            } else if let EntryPolicy::Merge(report) = policy {
                merge_file(&entry.path(), &target, report)?;
            } else if let EntryPolicy::Overwrite(_, journal) = policy {
                // `overwrite_file` revalida (defensa en profundidad; se prueba solo).
                overwrite_file(&entry.path(), &root, &rel, journal)?;
            }
        }
    }
    Ok(())
}

/// Política `Merge` para un fichero regular: un destino existente queda
/// byte-intacto en `skipped`; si no existe, se copia y entra en `written`.
fn merge_file(entry: &Path, target: &Path, report: &mut MergeReport) -> Result<(), WizardError> {
    if target.exists() {
        report.skipped.push(target.to_path_buf());
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(map_io)?;
    }
    fs::copy(entry, target).map_err(map_io)?;
    // Si el walk muere después, este report se pierde: un parcial de F3 lo
    // detecta la verificación de `rollback_install` contra el snapshot.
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

/// `true` when both files hold the same bytes (idempotent update: an
/// unchanged file is neither rewritten nor backed up).
fn same_bytes(left: &Path, right: &Path) -> bool {
    // Lengths differ ⇒ contents differ: never read multi-GB files to see it.
    let len = |path: &Path| fs::metadata(path).map(|meta| meta.len()).ok();
    if len(left) != len(right) || len(left).is_none() {
        return false;
    }
    fs::read(left).is_ok_and(|a| fs::read(right).is_ok_and(|b| a == b))
}

/// Copy `src` over `root/rel`, saving the previous bytes as `<ruta>.bak`
/// and journaling both halves. Identical content is a no-op.
fn overwrite_file(
    src: &Path,
    root: &Path,
    rel: &Path,
    journal: &mut OverwriteJournal,
) -> Result<(), WizardError> {
    let target = join_checked(root, rel)?;
    reject_symlink_ancestors(root, rel)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(map_io)?;
    }
    if target.exists() {
        if same_bytes(src, &target) {
            return Ok(());
        }
        let backup = backup_path(&target);
        // Un `.bak` preexistente puede ser un enlace: borrarlo (el enlace, no su
        // destino) antes del copy evita escribir a través de él fuera del vault.
        let _ = fs::remove_file(&backup);
        fs::copy(&target, &backup).map_err(map_io)?;
        journal.backed_up.push(target.clone());
    }
    // Journal BEFORE the copy: a copy that dies half-way still leaves the
    // partial deletable by the caller's rollback.
    journal.written.push(target.clone());
    fs::copy(src, &target).map_err(map_io)?;
    Ok(())
}

/// Overwrite ONLY the entries under `scopes` (H7 `update`): every replaced
/// file is backed up as `<ruta>.bak` first, identical content is a no-op,
/// and nothing outside the scopes is even visited. Mismos guards que
/// [`merge_tree`] (walker único). An error leaves `journal` with what was
/// already done, for rollback by the caller (H7
/// [`crate::application::update::rollback_overwrite`]). A cancelled `cancel`
/// aborts at the next entry with [`WizardError::UserAborted`] (journal intact,
/// rollback restores the bytes already replaced).
pub fn overwrite_tree(
    src: &Path,
    dest: &Path,
    scopes: &[&str],
    journal: &mut OverwriteJournal,
    cancel: Option<&CancelToken>,
) -> Result<(), WizardError> {
    walk_tree(
        src,
        dest,
        &mut EntryPolicy::Overwrite(scopes, journal),
        cancel,
    )
}

#[cfg(test)]
mod tests {
    //! Tier 1: `embedded_payload_dir` resolves the wheel payload without a
    //! silent fallback, and `join_checked` is the private gate that keeps a
    //! payload entry inside the vault — both are unreachable or redundant from
    //! `tests/`.

    use super::{embedded_payload_dir, join_checked, overwrite_file, ENV_PAYLOAD_DIR};
    use crate::domain::WizardError;
    use std::path::{Path, PathBuf};

    /// Restaura la variable de entorno aunque el test falle: los tests unitarios
    /// comparten proceso y un override filtrado haría trampas al hermano.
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

    /// El override explícito gana y se valida: un directorio incompleto es un
    /// fallo tipado, no un salto silencioso al payload del repo (ni a la red).
    #[test]
    fn embedded_payload_dir_prefers_a_validated_env_override() {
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

    /// Sin override, `current_exe()` apunta al binario de tests (sin payload a
    /// dos padres) y el fallback del manifest encuentra el payload del repo.
    #[test]
    fn embedded_payload_dir_falls_back_to_the_repo_tree() {
        let _guard = clean_env();

        let dir = embedded_payload_dir().expect("repo payload");
        assert!(dir.join("AGENTS.md").is_file(), "{}", dir.display());
        assert!(dir.join(".tepochcalli/uv.lock").is_file());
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

    /// Si el copy falla, el journal debe permitir a `rollback_overwrite`
    /// borrar el parcial: sin entrada, el fichero a medias (o el destino
    /// recién creado) quedaría huérfano tras un rollback de H7.
    #[test]
    fn overwrite_file_journals_the_target_before_copying() {
        let Ok(root) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let missing = root.path().join("no-existe.md");
        let mut journal = crate::ports::OverwriteJournal::default();

        let outcome = overwrite_file(&missing, root.path(), Path::new("x.md"), &mut journal);

        assert!(outcome.is_err(), "copiar un src inexistente falla");
        assert_eq!(
            journal.written,
            vec![root.path().join("x.md")],
            "el destino entra al journal ANTES del copy"
        );
    }

    #[test]
    fn overwrite_file_rejects_escape_entries() {
        // Escritura: un `rel` con `..` (inalcanzable desde un walk real, pero
        // defensa en profundidad) jamás escribe fuera del vault.
        let src = std::env::temp_dir().join("tepochcalli-overwrite-escape");
        let _ = std::fs::remove_dir_all(&src);
        std::fs::create_dir_all(&src).expect("src fixture");
        std::fs::write(src.join("evil.md"), b"x").expect("fixture write");
        let root = std::env::temp_dir().join("tepochcalli-overwrite-root");
        std::fs::create_dir_all(&root).expect("root fixture");
        let mut journal = crate::ports::OverwriteJournal::default();
        for rel in ["../evil.md", "/etc/passwd"] {
            assert_eq!(
                overwrite_file(&src.join("evil.md"), &root, Path::new(rel), &mut journal),
                Err(WizardError::PayloadCorrupt),
                "{rel} escapes the vault"
            );
        }
        assert!(journal.written.is_empty() && journal.backed_up.is_empty());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&root);
    }
}
