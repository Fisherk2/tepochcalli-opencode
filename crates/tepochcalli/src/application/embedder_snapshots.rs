//! List of snapshots of `MODEL_DIR` (C1/D1/R1, ADR-023 §4.1).
//!
//! Only metadata (names, directories, weights): no hash or network, what the
//! listing stage has to display in <3 s. It is shared by change C1–C3,
//! deletion D1–D3, and (in S6) remove R1–R4.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use super::embedder_config::config_text;
use super::model_download::{model_slug, snapshot_names};
use super::snapshots::snapshot_name_is_pinned;
use super::text::{config_value, provider_of};
use crate::domain::Provider;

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
    /// HF id rebuilt from the slug (`BAAI__bge-m3` → `BAAI/bge-m3`).
    /// shortcut: the slug encoding is lossy for ids containing `__`
    /// (unrepresentable distinctly); rebuild when no other source exists.
    #[must_use]
    pub fn hf_id(&self) -> String {
        self.name
            .rsplit_once('@')
            .map(|(slug, _)| slug.replace("__", "/"))
            .unwrap_or_else(|| self.name.clone())
    }

    /// Pinned sha (after the last `@`), verbatim.
    #[must_use]
    pub fn sha(&self) -> &str {
        self.name.rsplit_once('@').map_or("", |(_, sha)| sha)
    }

    /// First 7 chars of the sha (V-11 row).
    #[must_use]
    pub fn sha7(&self) -> &str {
        let sha = self.sha();
        sha.get(..7).unwrap_or(sha)
    }
}

/// Files `transformers` loads from the snapshot root — mirror of
/// `flow/vram.py:_preferred_weight_files` (110-156): sharded index >
/// `model.safetensors` > `pytorch_model.bin` > root `model-*.safetensors`
/// shards > recursive fallback (weight formats only, `optimizer.pt` excluded).
/// `None` = unreadable (missing dir, malformed/missing-shard index, no
/// weight file): displayed as unknown, never as a raw sum.
fn preferred_weight_files(dir: &Path) -> Option<Vec<PathBuf>> {
    let index = dir.join("model.safetensors.index.json");
    if index.is_file() {
        let text = std::fs::read_to_string(&index).ok()?;
        let parsed: serde_json::Value = serde_json::from_str(&text).ok()?;
        let weight_map = parsed.get("weight_map")?.as_object()?;
        if weight_map.is_empty() {
            return None;
        }
        let mut names = BTreeSet::new();
        for value in weight_map.values() {
            let name = value.as_str()?;
            let candidate = Path::new(name);
            if candidate.is_absolute() || candidate.components().any(|c| c == Component::ParentDir)
            {
                return None;
            }
            names.insert(name.to_string());
        }
        let shards: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
        if !shards.iter().all(|shard| shard.is_file()) {
            return None;
        }
        return Some(shards);
    }
    for preferred in ["model.safetensors", "pytorch_model.bin"] {
        let candidate = dir.join(preferred);
        if candidate.is_file() {
            return Some(vec![candidate]);
        }
    }
    let mut shards: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    name.starts_with("model-") && name.ends_with(".safetensors")
                })
        })
        .collect();
    shards.sort();
    if !shards.is_empty() {
        return Some(shards);
    }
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
                && ["safetensors", "bin", "pt", "pth"]
                    .iter()
                    .any(|suffix| path.extension().is_some_and(|ext| ext == *suffix))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    (!found.is_empty()).then_some(found)
}

/// Preferred-format weight of a snapshot in bytes (metadata only, no
/// hash or network): what C1/D1/R1 and the V-11 rows display.
fn preferred_weight_bytes(dir: &Path) -> u64 {
    preferred_weight_files(dir).map_or(0, |files| {
        files
            .iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum()
    })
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
            dir.is_dir().then(|| SnapshotEntry {
                bytes: preferred_weight_bytes(&dir),
                name,
                dir,
            })
        })
        .collect()
}

/// Weight in GB with 2 decimal places (legacy figure, kept for existing
/// callers/tests; snapshot display uses [`format_weights`]).
#[must_use]
pub fn format_gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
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
pub const TYPE_NEW_LABEL: &str = "Type a new HuggingFace ID";

/// `true` when the entry is the configured model+revision (a missing
/// configured revision — legacy TOML without `revision` — matches by
/// model only, the pre-S3 rule).
fn entry_is_active(
    entry: &SnapshotEntry,
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> bool {
    let Some(model) = active_model else {
        return false;
    };
    // Compare by slug (lossless), not by the rebuilt hf-id.
    let slug = entry
        .name
        .rsplit_once('@')
        .map_or(entry.name.as_str(), |(slug, _)| slug);
    slug == model_slug(model) && active_revision.is_none_or(|revision| revision == entry.sha())
}

/// V-11 row (ADR-020 Amendment 2026-12-29): `<hf-id> @ <sha7> (<weight>)
/// [(active)]`, weight = [`format_weights`] of the preferred-format bytes.
#[must_use]
pub fn snapshot_row(
    entry: &SnapshotEntry,
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> String {
    let mark = if entry_is_active(entry, active_model, active_revision) {
        " (active)"
    } else {
        ""
    };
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

/// V-11 select options: snapshot rows + "Type a new HuggingFace ID" +
/// "Cancel" (nothing preselected — `NO_DEFAULT` at the `Ui` seam).
#[must_use]
pub fn v11_options(
    entries: &[SnapshotEntry],
    active_model: Option<&str>,
    active_revision: Option<&str>,
) -> Vec<String> {
    let mut options = snapshot_rows(entries, active_model, active_revision);
    options.push(TYPE_NEW_LABEL.to_string());
    options.push(super::embedder_options::CANCEL_LABEL.to_string());
    options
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

/// `true` when the snapshot is the active model+revision (compare by
/// slug, SAME formula as `snapshot_dir`/D59; a configured revision, when
/// present, must also match — S3c active rule).
fn is_active_snapshot(name: &str, active: Option<&ActiveModel>) -> bool {
    let Some(active) = active else {
        return false;
    };
    let Some(model) = active.model.as_deref() else {
        return false;
    };
    name.rsplit_once('@').is_some_and(|(slug, sha)| {
        slug == model_slug(model)
            && active
                .revision
                .as_deref()
                .is_none_or(|revision| revision == sha)
    })
}

/// C1/D1: name, directory and weight in GB with its badge (`update` if it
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
    for entry in entries {
        let mark = if is_active_snapshot(&entry.name, active) {
            " (active)"
        } else {
            ""
        };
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
    use super::{format_weights, preferred_weight_bytes, snapshot_row, snapshot_rows, v11_options};
    use crate::application::SnapshotEntry;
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
