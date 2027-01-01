//! List of snapshots of `MODEL_DIR` (C1/D1/R1, ADR-023 §4.1).
//!
//! Only metadata (names, directories, weights): no hash or network, what the
//! listing stage has to display in <3 s. It is shared by change C1–C3,
//! deletion D1–D3, and (in S6) remove R1–R4.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::embedder_config::config_text;
use super::model_dir;
use super::model_download::{model_slug, snapshot_is_materialized, snapshot_names};
use super::snapshots::snapshot_name_is_pinned;
use super::text::{config_value, provider_of};
use crate::domain::{Provider, WizardError};
use crate::ports::{Ui, NO_DEFAULT};

/// Entry of `MODEL_DIR`: name `<slug>@<sha>`, directory and weight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntry {
    /// Name of the directory (`<slug>@<sha-40>`).
    pub name: String,
    /// Snapshot directory under `MODEL_DIR`.
    pub dir: PathBuf,
    /// Preferred-format weight in bytes (ADR-036): only the file(s)
    /// `transformers` loads count; duplicate formats never count — never
    /// the raw directory sum.
    pub bytes: u64,
}

impl SnapshotEntry {
    /// Slug portion of `<slug>@<sha>` (the model id encoded with `__`).
    #[must_use]
    pub fn slug(&self) -> &str {
        self.name
            .rsplit_once('@')
            .map_or(self.name.as_str(), |(slug, _)| slug)
    }

    /// HF id rebuilt from the slug (`BAAI__bge-m3` → `BAAI/bge-m3`).
    /// shortcut: the slug encoding is lossy for ids containing `__`
    /// (unrepresentable distinctly); rebuild when no other source exists.
    #[must_use]
    pub fn hf_id(&self) -> String {
        self.slug().replace("__", "/")
    }

    /// Pinned sha (after the last `@`), verbatim.
    #[must_use]
    pub fn sha(&self) -> &str {
        self.name.rsplit_once('@').map_or("", |(_, sha)| sha)
    }

    /// First 7 chars of the sha (V-11 row).
    #[must_use]
    pub(crate) fn sha7(&self) -> &str {
        let sha = self.sha();
        sha.get(..7).unwrap_or(sha)
    }
}

/// Extensions accepted by the recursive weight fallback.
const WEIGHT_EXTS: [&str; 4] = ["safetensors", "bin", "pt", "pth"];

/// Weight file with the size from the same metadata lookup.
type WeightFile = (PathBuf, u64);

/// Size of `path` when it is an existing readable regular file (follows symlinks).
fn file_bytes(path: &Path) -> Option<u64> {
    // Open first: metadata alone succeeds on an unreadable (`chmod 000`) file.
    std::fs::File::open(path).ok()?;
    std::fs::metadata(path)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
}

/// Shards of a sharded `model.safetensors.index.json`: unique, relative
/// (no absolute/parent-escape) and all present; `None` on any guard failure
/// (malformed/empty index, escaping name, missing shard).
fn index_shards(dir: &Path) -> Option<Vec<WeightFile>> {
    let text = std::fs::read_to_string(dir.join("model.safetensors.index.json")).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&text).ok()?;
    let weight_map = parsed.get("weight_map")?.as_object()?;
    if weight_map.is_empty() {
        return None;
    }
    let mut names = BTreeSet::new();
    for value in weight_map.values() {
        let name = value.as_str()?;
        let candidate = Path::new(name);
        // Symlinked snapshots stay readable (HF links to ../../blobs/); only
        // escaping components are rejected.
        if candidate
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return None;
        }
        names.insert(name.to_string());
    }
    names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            file_bytes(&path).map(|bytes| (path, bytes))
        })
        .collect()
}

/// Root `model.safetensors` > `pytorch_model.bin` single-file weights.
fn root_preferred_file(dir: &Path) -> Option<Vec<WeightFile>> {
    ["model.safetensors", "pytorch_model.bin"]
        .into_iter()
        .find_map(|name| {
            let path = dir.join(name);
            file_bytes(&path).map(|bytes| vec![(path, bytes)])
        })
}

/// Root `model-*.safetensors` shards, sorted by path.
fn root_model_shards(dir: &Path) -> Option<Vec<WeightFile>> {
    let mut shards: Vec<WeightFile> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("model-") && name.ends_with(".safetensors")) {
                return None;
            }
            file_bytes(&path).map(|bytes| (path, bytes))
        })
        .collect();
    shards.sort_by(|a, b| a.0.cmp(&b.0));
    (!shards.is_empty()).then_some(shards)
}

/// Recursive fallback: weight formats only (`WEIGHT_EXTS`), `optimizer.pt`
/// excluded, does not follow directory symlinks.
fn recursive_weight_files(dir: &Path) -> Option<Vec<WeightFile>> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(top) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&top) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() && !meta.file_type().is_symlink() {
                stack.push(path);
            } else if entry.file_name().to_string_lossy() != "optimizer.pt"
                && WEIGHT_EXTS
                    .iter()
                    .any(|suffix| path.extension().is_some_and(|ext| ext == *suffix))
            {
                if let Some(entry) = file_bytes(&path).map(|bytes| (path, bytes)) {
                    found.push(entry);
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    (!found.is_empty()).then_some(found)
}

/// Files `transformers` loads from the snapshot root — mirror of
/// `flow/vram.py:_preferred_weight_files` (110-156): sharded index >
/// `model.safetensors` > `pytorch_model.bin` > root `model-*.safetensors`
/// shards > recursive fallback (weight formats only, `optimizer.pt` excluded).
/// `None` = unreadable (missing dir, malformed/missing-shard index, no
/// weight file): displayed as unknown, never as a raw sum.
fn preferred_weight_files(dir: &Path) -> Option<Vec<WeightFile>> {
    if dir.join("model.safetensors.index.json").is_file() {
        return index_shards(dir);
    }
    root_preferred_file(dir)
        .or_else(|| root_model_shards(dir))
        .or_else(|| recursive_weight_files(dir))
}

/// Preferred-format weight of a snapshot in bytes (metadata only, no
/// hash or network): what C1/D1/R1 and the V-11 rows display.
fn preferred_weight_bytes(dir: &Path) -> u64 {
    preferred_weight_files(dir).map_or(0, |files| files.iter().map(|(_, bytes)| *bytes).sum())
}

/// Snapshots of `MODEL_DIR` sorted by name (already sorted by
/// `snapshot_names`, which excludes the `.cache/` workspace). Metadata only.
/// The inventory ONLY lists pinned directories (`<slug>@<sha40>`): the root
/// of `MODEL_DIR` is also `HF_HOME`, and the hub leaves its bookkeeping
/// there (`.check_for_update_done`, `.agent_harnesses.json`, `xet/`…), which
/// is not a snapshot. `snapshot_names` remains broad on purpose for purging.
#[must_use]
pub fn list_snapshots(models_base: &Path) -> Vec<SnapshotEntry> {
    snapshot_names(models_base)
        .into_iter()
        .filter(|name| snapshot_name_is_pinned(name))
        .filter_map(|name| {
            let dir = models_base.join(&name);
            // symlink_metadata: a symlinked snapshot directory is not listed.
            let meta = std::fs::symlink_metadata(&dir).ok()?;
            meta.is_dir().then(|| SnapshotEntry {
                bytes: preferred_weight_bytes(&dir),
                name,
                dir,
            })
        })
        .collect()
}

/// Displayed snapshot weight (ADR-036): preferred-format bytes with an
/// honest binary unit, labelled "Weights". Zero (no readable weight
/// file) is `Weights unknown`, never a fabricated number.
#[must_use]
pub fn format_weights(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes == 0 {
        "Weights unknown".to_string()
    } else if bytes < 1024 * 1024 {
        format!("Weights {bytes} B")
    } else if bytes < 1024 * 1024 * 1024 {
        format!("Weights {:.2} MiB", bytes as f64 / MIB)
    } else {
        format!("Weights {:.2} GiB", bytes as f64 / (MIB * 1024.0))
    }
}

/// Label of the V-11 "type a new id" row (ADR-020 Amendment 2026-12-29).
pub(crate) const TYPE_NEW_LABEL: &str = "Type a new HuggingFace ID";

/// `true` when the entry is the configured model+revision (a missing
/// configured revision — legacy TOML without `revision` — matches by
/// model only, the pre-S3 rule). The one active predicate for V-11 rows,
/// the scan panel and the weight line; compares by slug (lossless), not by
/// the rebuilt hf-id.
pub(crate) fn entry_is_active(
    entry: &SnapshotEntry,
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> bool {
    let Some(model) = active_model else {
        return false;
    };
    entry.slug() == model_slug(model)
        && active_revision.is_none_or(|revision| revision == entry.sha())
}

/// Badge suffix of an active entry (`" (active)"` / `""`).
fn active_mark(
    entry: &SnapshotEntry,
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> &'static str {
    if entry_is_active(entry, active_model, active_revision) {
        " (active)"
    } else {
        ""
    }
}

/// V-11 row (ADR-020 Amendment 2026-12-29): `<hf-id> @ <sha7> (<weight>)
/// [(active)]`, weight = [`format_weights`] of the preferred-format bytes.
#[must_use]
pub fn snapshot_row(
    entry: &SnapshotEntry,
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> String {
    let mark = active_mark(entry, active_model, active_revision);
    format!(
        "{} @ {} ({}){mark}",
        entry.hf_id(),
        entry.sha7(),
        format_weights(entry.bytes)
    )
}

/// All V-11 rows for `entries` (pure rendering; no preselection).
#[must_use]
pub fn snapshot_rows(
    entries: &[SnapshotEntry],
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> Vec<String> {
    entries
        .iter()
        .map(|entry| snapshot_row(entry, active_model, active_revision))
        .collect()
}

/// V-11 select choices paired with their label, in option order: snapshot
/// rows, then "Type a new HuggingFace ID", then "Cancel".
pub(crate) fn v11_pairs(
    entries: &[SnapshotEntry],
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> Vec<(String, SnapshotChoice)> {
    let mut pairs: Vec<(String, SnapshotChoice)> = entries
        .iter()
        .map(|entry| {
            (
                snapshot_row(entry, active_model, active_revision),
                SnapshotChoice::Snapshot {
                    model: entry.hf_id(),
                    sha: entry.sha().to_string(),
                },
            )
        })
        .collect();
    pairs.push((TYPE_NEW_LABEL.to_string(), SnapshotChoice::TypeNew));
    pairs.push((
        super::embedder_options::CANCEL_LABEL.to_string(),
        SnapshotChoice::Cancel,
    ));
    pairs
}

/// V-11 select options: snapshot rows + "Type a new HuggingFace ID" +
/// "Cancel" (nothing preselected — `NO_DEFAULT` at the `Ui` seam).
#[must_use]
pub fn v11_options(
    entries: &[SnapshotEntry],
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> Vec<String> {
    v11_pairs(entries, active_model, active_revision)
        .into_iter()
        .map(|(label, _)| label)
        .collect()
}

/// Outcome of the V-11 snapshot selector shared by install and change.
#[derive(Clone)]
pub(crate) enum SnapshotChoice {
    /// An installed materialized snapshot (hf id + pinned sha).
    Snapshot { model: String, sha: String },
    /// "Type a new HuggingFace ID" row.
    TypeNew,
    /// "Cancel" row.
    Cancel,
}

/// Materialized snapshots of the vault's `MODEL_DIR` (pinned and complete).
/// Single fallback policy for every caller (wizard V-11 and change): a
/// `model_dir::resolve` error falls back to `model_dir::default_dir(vault)`,
/// same as `rollback.rs`.
#[must_use]
pub(crate) fn materialized_snapshots(vault: &Path) -> Vec<SnapshotEntry> {
    let models_base = model_dir::resolve(vault).unwrap_or_else(|_| model_dir::default_dir(vault));
    list_snapshots(&models_base)
        .into_iter()
        .filter(|entry| snapshot_is_materialized(&entry.dir))
        .collect()
}

/// Shared V-11 selector prompt (install/UI path and change path): snapshot
/// rows + "Type a new HuggingFace ID" + "Cancel" (`NO_DEFAULT`, pinned text
/// and index mapping).
pub(crate) fn prompt_snapshot_choice(
    ui: &dyn Ui,
    entries: &[SnapshotEntry],
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> Result<SnapshotChoice, WizardError> {
    let pairs = v11_pairs(entries, active_model, active_revision);
    let refs: Vec<&str> = pairs.iter().map(|(label, _)| label.as_str()).collect();
    let index = ui.select("Installed model snapshot", &refs, NO_DEFAULT)?;
    Ok(pairs
        .get(index)
        .map_or(SnapshotChoice::Cancel, |(_, choice)| choice.clone()))
}

/// Active TOML Embedder (`None` if there is no config or the wizard did not write
/// it).
pub(crate) struct ActiveModel {
    pub(crate) provider: Provider,
    pub(crate) model: Option<String>,
    pub(crate) revision: Option<String>,
}

pub(crate) fn active_model(vault: &Path) -> Option<ActiveModel> {
    let body = config_text(vault)?;
    Some(ActiveModel {
        provider: provider_of(&body)?,
        model: config_value(&body, "model"),
        revision: config_value(&body, "revision"),
    })
}

/// C1/D1: name, directory and weight with its badge (`update` if it
/// exists — re-select it and re-download to the SHA HEAD — or `install` if
/// not; `delete` in D1).
pub(crate) fn scan_panel(
    entries: &[SnapshotEntry],
    active: Option<&ActiveModel>,
    badge: &str,
) -> String {
    let mut out = String::from("Installed model snapshots:\n");
    if entries.is_empty() {
        out.push_str("(none)\n");
    }
    let active_model = active.and_then(|active| active.model.as_deref());
    let active_revision = active.and_then(|active| active.revision.as_deref());
    for entry in entries {
        let mark = active_mark(entry, active_model, active_revision);
        out.push_str(&format!(
            "{}  {}  {}  [{badge}]{mark}\n",
            entry.name,
            entry.dir.display(),
            format_weights(entry.bytes),
        ));
    }
    match active.and_then(|active| active.model.clone()) {
        Some(model) => out.push_str(&format!("active embedder: {model}\n")),
        None => out.push_str("no embedder configured\n"),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        entry_is_active, format_weights, preferred_weight_bytes, preferred_weight_files,
        scan_panel, snapshot_row, snapshot_rows, v11_options, v11_pairs, ActiveModel,
        SnapshotChoice,
    };
    use crate::application::SnapshotEntry;
    use crate::domain::Provider;
    use std::path::PathBuf;

    fn write(dir: &std::path::Path, rel: &str, bytes: usize) {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("fixture dir");
        }
        std::fs::write(path, vec![7u8; bytes]).expect("fixture file");
    }

    fn entry(name: &str, bytes: u64) -> SnapshotEntry {
        SnapshotEntry {
            name: name.to_string(),
            dir: PathBuf::from("/models").join(name),
            bytes,
        }
    }

    fn write_index(dir: &std::path::Path, body: &str) {
        std::fs::write(dir.join("model.safetensors.index.json"), body).expect("index fixture");
    }

    /// gap7: an absolute or parent-dir shard name in `weight_map` is
    /// rejected (never read outside the snapshot).
    #[test]
    fn preferred_weights_reject_absolute_and_parent_shard_names() {
        let absolute_dir = tempfile::tempdir().expect("tempdir");
        let absolute = absolute_dir
            .path()
            .join("outside.safetensors")
            .display()
            .to_string();
        write_index(
            absolute_dir.path(),
            &format!("{{\"weight_map\":{{\"a\":\"{absolute}\"}}}}"),
        );
        assert!(
            preferred_weight_files(absolute_dir.path()).is_none(),
            "absolute shard name is rejected"
        );
        write_index(
            absolute_dir.path(),
            "{\"weight_map\":{\"a\":\"/etc/passwd\"}}",
        );
        assert!(
            preferred_weight_files(absolute_dir.path()).is_none(),
            "absolute /etc/passwd shard name is rejected"
        );
        let parent_dir = tempfile::tempdir().expect("tempdir");
        write_index(
            parent_dir.path(),
            "{\"weight_map\":{\"a\":\"../outside.safetensors\"}}",
        );
        assert!(
            preferred_weight_files(parent_dir.path()).is_none(),
            "parent-dir shard name is rejected"
        );
        assert_eq!(preferred_weight_bytes(parent_dir.path()), 0);
    }

    /// gap7: malformed JSON, an empty `weight_map` or a missing shard make
    /// the weight unknown instead of summing anything.
    #[test]
    fn preferred_weights_reject_malformed_empty_and_missing_shard_index() {
        let malformed = tempfile::tempdir().expect("tempdir");
        write_index(malformed.path(), "{not json");
        assert!(preferred_weight_files(malformed.path()).is_none());
        assert_eq!(preferred_weight_bytes(malformed.path()), 0);

        let empty = tempfile::tempdir().expect("tempdir");
        write_index(empty.path(), "{\"weight_map\":{}}");
        assert!(preferred_weight_files(empty.path()).is_none());

        let missing = tempfile::tempdir().expect("tempdir");
        write_index(
            missing.path(),
            "{\"weight_map\":{\"a\":\"model-00001-of-00002.safetensors\"}}",
        );
        assert!(preferred_weight_files(missing.path()).is_none());
        assert_eq!(preferred_weight_bytes(missing.path()), 0);
    }

    /// gap7: root `model-*.safetensors` shards are used when there is no
    /// index and no single preferred weight file.
    #[test]
    fn preferred_weights_fall_back_to_root_model_shards() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "model-00001-of-00002.safetensors", 100);
        write(dir.path(), "model-00002-of-00002.safetensors", 200);
        write(dir.path(), "pytorch_model-00001-of-00002.bin", 999_999);
        assert_eq!(preferred_weight_bytes(dir.path()), 300);
    }

    /// gap8: the scan panel marks `(active)` only when the configured
    /// revision matches; a legacy TOML without `revision` still matches by
    /// slug.
    #[test]
    fn scan_panel_active_mark_honours_the_configured_revision() {
        let sha_a = "1111111111111111111111111111111111111111";
        let sha_b = "2222222222222222222222222222222222222222";
        let e = entry(&format!("BAAI__bge-m3@{sha_a}"), 10);
        let mismatched = ActiveModel {
            provider: Provider::Local,
            model: Some("BAAI/bge-m3".to_string()),
            revision: Some(sha_b.to_string()),
        };
        let panel = scan_panel(std::slice::from_ref(&e), Some(&mismatched), "update");
        assert!(
            !panel.contains("(active)"),
            "different revision is not active:\n{panel}"
        );
        assert!(!entry_is_active(&e, Some("BAAI/bge-m3"), Some(sha_b)));
        let legacy = ActiveModel {
            provider: Provider::Local,
            model: Some("BAAI/bge-m3".to_string()),
            revision: None,
        };
        let panel = scan_panel(std::slice::from_ref(&e), Some(&legacy), "update");
        assert!(
            panel.contains("(active)"),
            "legacy TOML without revision matches by slug:\n{panel}"
        );
        assert!(entry_is_active(&e, Some("BAAI/bge-m3"), None));
    }

    /// ADR-036 preferred-format rule (mirror of `flow/vram.py:110-172`):
    /// `model.safetensors` wins; a duplicate `pytorch_model.bin` and other
    /// formats never count.
    #[test]
    fn preferred_weight_counts_only_model_safetensors() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "model.safetensors", 1_000);
        write(dir.path(), "pytorch_model.bin", 999_999);
        write(dir.path(), "onnx/model.onnx", 555_555);
        write(dir.path(), "config.json", 2);
        assert_eq!(preferred_weight_bytes(dir.path()), 1_000);
    }

    /// Sharded index: only the unique shards named in `weight_map` count.
    #[test]
    fn preferred_weight_counts_index_shards_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "model-00001-of-00002.safetensors", 100);
        write(dir.path(), "model-00002-of-00002.safetensors", 200);
        write(dir.path(), "pytorch_model.bin", 999_999);
        std::fs::write(
            dir.path().join("model.safetensors.index.json"),
            "{\"weight_map\":{\"a\":\"model-00001-of-00002.safetensors\",\
             \"b\":\"model-00002-of-00002.safetensors\",\
             \"c\":\"model-00001-of-00002.safetensors\"}}",
        )
        .expect("index fixture");
        assert_eq!(preferred_weight_bytes(dir.path()), 300);
    }

    /// AB-03: a symlinked snapshot directory is not listed.
    #[cfg(unix)]
    #[test]
    fn list_snapshots_skips_symlinked_snapshot_dirs() {
        let base = tempfile::tempdir().expect("models base");
        let real = tempfile::tempdir().expect("real snapshot");
        let name = "BAAI__bge-m3@2222222222222222222222222222222222222222";
        std::fs::write(real.path().join("model.safetensors"), vec![7u8; 10])
            .expect("weight fixture");
        std::os::unix::fs::symlink(real.path(), base.path().join(name))
            .expect("symlinked snapshot dir");
        let listed = super::list_snapshots(base.path());
        assert!(
            listed.is_empty(),
            "symlinked snapshot dir is not listed: {listed:?}"
        );
    }

    /// AI-05: an unreadable weight file is skipped; all unreadable ⇒ unknown.
    #[cfg(unix)]
    #[test]
    fn recursive_weight_skips_unreadable_files() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("tempdir");
        let weight = dir.path().join("weights.bin");
        std::fs::write(&weight, vec![7u8; 10]).expect("weight fixture");
        std::fs::set_permissions(&weight, std::fs::Permissions::from_mode(0o000))
            .expect("chmod 000");
        let bytes = preferred_weight_bytes(dir.path());
        let _ = std::fs::set_permissions(&weight, std::fs::Permissions::from_mode(0o600));
        assert_eq!(bytes, 0, "unreadable weight is unknown, not sized");
    }

    /// Fallback: recursive weight formats only, `optimizer.pt` excluded.
    #[test]
    fn preferred_weight_fallback_recurses_and_excludes_optimizer() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "sub/weights.bin", 40);
        write(dir.path(), "optimizer.pt", 999_999);
        write(dir.path(), "notes.txt", 123);
        assert_eq!(preferred_weight_bytes(dir.path()), 40);
    }

    #[test]
    fn format_weights_labels_an_honest_unit() {
        assert_eq!(format_weights(0), "Weights unknown");
        assert_eq!(format_weights(512), "Weights 512 B");
        assert_eq!(format_weights(1_500_000), "Weights 1.43 MiB");
        assert_eq!(format_weights(1_610_612_736), "Weights 1.50 GiB");
    }

    /// RD-10: the paired list order matches `v11_options` and maps each row.
    #[test]
    fn v11_pairs_order_matches_options() {
        let sha = "2222222222222222222222222222222222222222";
        let entries = [entry(&format!("BAAI__bge-m3@{sha}"), 10)];
        let pairs = v11_pairs(&entries, Some("BAAI/bge-m3"), Some(sha));
        let labels: Vec<String> = pairs.iter().map(|(label, _)| label.clone()).collect();
        assert_eq!(
            labels,
            v11_options(&entries, Some("BAAI/bge-m3"), Some(sha)),
            "pairs order is the option order"
        );
        assert!(matches!(pairs[0].1, SnapshotChoice::Snapshot { .. }));
        assert!(matches!(pairs[1].1, SnapshotChoice::TypeNew));
        assert!(matches!(pairs[2].1, SnapshotChoice::Cancel));
    }

    /// V-11 row (ADR-020 Amendment 2026-12-29): `<hf-id> @ <sha7> (<weight>)
    /// [(active)]`; active = configured model AND revision.
    #[test]
    fn snapshot_row_renders_hf_id_sha7_weights_and_active_mark() {
        let sha = "2222222222222222222222222222222222222222";
        let e = entry(&format!("BAAI__bge-m3@{sha}"), 1_500_000);
        assert_eq!(
            snapshot_row(&e, Some("BAAI/bge-m3"), Some(sha)),
            "BAAI/bge-m3 @ 2222222 (Weights 1.43 MiB) (active)"
        );
        assert_eq!(
            snapshot_row(
                &e,
                Some("BAAI/bge-m3"),
                Some("1111111111111111111111111111111111111111")
            ),
            "BAAI/bge-m3 @ 2222222 (Weights 1.43 MiB)",
            "same model, different revision is not active"
        );
        let rows = snapshot_rows(&[e], None, None);
        assert_eq!(rows.len(), 1);
        let options = v11_options(&[], None, None);
        assert_eq!(
            options,
            ["Type a new HuggingFace ID", "Cancel"],
            "with no snapshots only typed/cancel remain (NO_DEFAULT)"
        );
    }
}
