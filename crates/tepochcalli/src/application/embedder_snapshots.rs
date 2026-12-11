//! Listado de snapshots de `MODEL_DIR` (C1/D1/R1, ADR-023 §4.1).
//!
//! Solo metadata (nombres, directorios, pesos): sin hash ni red, lo que la
//! etapa de listado tiene que mostrar en <3 s. Lo comparten el cambio C1–C3,
//! el borrado D1–D3 y (en S6) el remove R1–R4.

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
    /// Peso en bytes (suma de ficheros, sin seguir enlaces).
    pub bytes: u64,
}

/// Peso de un directorio (solo metadata, sin hash ni red): lo que C1/D1/R1
/// tienen que mostrar en <3 s.
fn dir_bytes(dir: &Path) -> u64 {
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(top) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&top) else {
            continue;
        };
        for entry in entries.flatten() {
            // shortcut: metadato propio sin seguir enlaces (un `MODEL_DIR`
            // con escape por symlink lo rechaza la frontera B′ del MCP).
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

/// Snapshots de `MODEL_DIR` ordenados por nombre (ya lo ordena
/// `snapshot_names`, que excluye el workspace `.cache/`). Solo metadata.
/// El inventario SOLO lista directorios pineados (`<slug>@<sha40>`): la raíz
/// de `MODEL_DIR` es también `HF_HOME`, y el hub deja allí su bookkeeping
/// (`.check_for_update_done`, `.agent_harnesses.json`, `xet/`…), que no es
/// un snapshot. `snapshot_names` sigue amplio a propósito para la purga.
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

/// Peso en GB con 2 decimales (la cifra de C1/D1/R1).
#[must_use]
pub fn format_gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
}

/// Embedder activo del TOML (`None` si no hay config o no la escribió el wizard).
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

/// `true` cuando el snapshot pertenece al modelo activo (compara por slug,
/// la MISMA fórmula de `snapshot_dir`/D59).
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

/// C1/D1: nombre, directorio y peso en GB con su badge (`update` si existe —
/// re-elegirlo re-descarga al SHA HEAD — o `install` si no; `delete` en D1).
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
