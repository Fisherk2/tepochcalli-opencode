//! List of snapshots of `MODEL_DIR` (C1/D1/R1, ADR-023 §4.1).
//!
//! Only metadata (names, directories, weights): no hash or network, what the
//! listing stage has to display in <3 s. It is shared by change C1–C3,
//! deletion D1–D3, and (in S6) remove R1–R4.

use std::path::{Path, PathBuf};

use super::embedder_config::config_text;
use super::model_download::{model_slug, snapshot_names};
use super::snapshots::snapshot_name_is_pinned;
use super::text::{config_value, provider_of};
use crate::domain::Provider;

/// Entrada de `MODEL_DIR`: nombre `<slug>@<sha>`, directorio y peso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntry {
    /// Nombre del directorio (`<slug>@<sha-40>`).
    pub name: String,
    /// Directorio del snapshot bajo `MODEL_DIR`.
    pub dir: PathBuf,
    /// Weight in bytes (sum of files, without following
    /// links).
    pub bytes: u64,
}

/// Weight of a directory (metadata only, no hash or network): what
/// C1/D1/R1 have to display in <3 s.
fn dir_bytes(dir: &Path) -> u64 {
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(top) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&top) else {
            continue;
        };
        for entry in entries.flatten() {
            // shortcut: own metadata without following links (a
            // `MODEL_DIR` escaped by symlink is rejected by the MCP border
            // B′).
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_dir() && !meta.file_type().is_symlink() {
                stack.push(entry.path());
            } else if meta.is_file() {
                bytes += meta.len();
            }
        }
    }
    bytes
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
                bytes: dir_bytes(&dir),
                name,
                dir,
            })
        })
        .collect()
}

/// Weight in GB with 2 decimal places (the figure of
/// C1/D1/R1).
#[must_use]
pub fn format_gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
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

/// `true` when the snapshot belongs to the active model (compare by slug,
/// SAME formula as `snapshot_dir`/D59).
fn is_active_snapshot(name: &str, active: Option<&ActiveModel>) -> bool {
    let Some(active) = active else {
        return false;
    };
    let Some(model) = active.model.as_deref() else {
        return false;
    };
    name.split_once('@')
        .is_some_and(|(slug, _)| slug == model_slug(model))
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
            format_gb(entry.bytes),
        ));
    }
    match active.and_then(|active| active.model.clone()) {
        Some(model) => out.push_str(&format!("active embedder: {model}\n")),
        None => out.push_str("no embedder configured\n"),
    }
    out
}
