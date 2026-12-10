//! Destino de modelos del wizard (`MODEL_DIR`, ADR-023 §4.3).
//!
//! La fuente es `<vault>/opencode.json → mcp.servers["tepochcalli-rag"]
//! .environment.MODEL_DIR`, la misma que leen el MCP y el flow. Ausente,
//! ilegible o con JSON roto ⇒ default canónico con `tracing::debug!` (nunca
//! un fallo de arranque). Un valor que escapa del vault por `..` o por ruta
//! absoluta es error tipado ANTES de tocar disco.
//!
//! Excepción del symlink: si el valor resuelve EXACTAMENTE al default canónico
//! (`<vault>/.tepochcalli/models`), se acepta y se devuelve SIN resolver, para
//! que `HF_HOME` conserve el enlace al otro disco (mismo criterio que
//! `tepochcalli_flow.config.resolve_models_dir`).
//!
//! Error: [`WizardError::PhaseFailed`] (42) es la variante existente para una
//! config del vault inválida; no se añade código de salida.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use tracing::debug;

use crate::domain::WizardError;

use super::flow_cli::MODELS_DIR;
use super::installer::RUNTIME_DIR;
use super::phase8::{MANAGED_RAG, MODEL_DIR_ENV, OPENCODE_JSON};

/// Default canónico SIN resolver (`<vault>/.tepochcalli/models`): el symlink
/// es legítimo y lo publica `HF_HOME`.
#[must_use]
pub fn default_dir(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(MODELS_DIR)
}

/// Destino efectivo de modelos: el `MODEL_DIR` del `opencode.json` o el
/// default. Frontera B′: `..`, ruta inválida o escape del vault es
/// `PhaseFailed`; el default symlinkeado se acepta sin resolver.
pub fn resolve(vault: &Path) -> Result<PathBuf, WizardError> {
    resolve_with(vault, true)
}

/// Igual que [`resolve`] sin el `DEBUG` del fallback: lo usan la captura y la
/// medición del rollback, que no deben añadir líneas DEBUG al trail de una
/// instalación (contrato S7 de `e2e_log_security`).
pub(crate) fn resolve_silent(vault: &Path) -> Result<PathBuf, WizardError> {
    resolve_with(vault, false)
}

fn resolve_with(vault: &Path, log_fallback: bool) -> Result<PathBuf, WizardError> {
    let default = default_dir(vault);
    let Some(raw) = configured(vault) else {
        if log_fallback {
            debug!(
                "MODEL_DIR ausente o opencode.json ilegible: default {}",
                default.display()
            );
        }
        return Ok(default);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        if log_fallback {
            debug!("MODEL_DIR vacío: default {}", default.display());
        }
        return Ok(default);
    }
    let candidate = Path::new(raw);
    if candidate
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(WizardError::PhaseFailed);
    }
    let root = vault.canonicalize().unwrap_or_else(|_| vault.to_path_buf());
    let anchored = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let Some(resolved) = resolve_lenient(&anchored) else {
        return Err(WizardError::PhaseFailed);
    };
    // El valor canónico se acepta aunque `models` sea un symlink fuera del
    // vault: es el contrato del default (benchmarks/modelos en otro disco).
    if resolve_lenient(&default).is_some_and(|canonical| canonical == resolved) {
        if log_fallback {
            debug!("MODEL_DIR canónico: {raw}");
        }
        return Ok(default);
    }
    if !resolved.starts_with(&root) {
        return Err(WizardError::PhaseFailed);
    }
    if log_fallback {
        debug!("MODEL_DIR: {}", resolved.display());
    }
    Ok(resolved)
}

/// `environment.MODEL_DIR` del servidor gestionado; `None` cubre ausente,
/// JSON roto y cualquier forma que no sea un string (fallback al default).
fn configured(vault: &Path) -> Option<String> {
    let bytes = std::fs::read(vault.join(OPENCODE_JSON)).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    doc.get("mcp")?
        .get("servers")?
        .get(MANAGED_RAG)?
        .get("environment")?
        .get(MODEL_DIR_ENV)?
        .as_str()
        .map(str::to_owned)
}

/// `canonicalize` del prefijo existente (sigue symlinks de directorio) + el
/// resto tal cual; un enlace colgante se sigue a mano porque `canonicalize`
/// falla y un escape por symlink no puede pasar la frontera B′.
fn resolve_lenient(path: &Path) -> Option<PathBuf> {
    resolve_bounded(path, 40)
}

fn resolve_bounded(path: &Path, depth: u8) -> Option<PathBuf> {
    let mut cursor = path.to_path_buf();
    let mut tail: Vec<OsString> = Vec::new();
    loop {
        if let Ok(mut resolved) = cursor.canonicalize() {
            for name in tail.iter().rev() {
                resolved.push(name);
            }
            return Some(resolved);
        }
        let meta = std::fs::symlink_metadata(&cursor);
        if meta.is_ok_and(|meta| meta.file_type().is_symlink()) {
            if depth == 0 {
                return None;
            }
            let target = std::fs::read_link(&cursor).ok()?;
            let mut next = if target.is_absolute() {
                target
            } else {
                cursor.parent()?.join(target)
            };
            for name in tail.iter().rev() {
                next.push(name);
            }
            return resolve_bounded(&next, depth - 1);
        }
        let name = cursor.file_name()?.to_os_string();
        tail.push(name);
        cursor = cursor.parent()?.to_path_buf();
    }
}

#[cfg(test)]
mod tests {
    use super::{default_dir, resolve};
    use crate::domain::WizardError;
    use std::path::{Path, PathBuf};

    fn tmp() -> tempfile::TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    fn write_config(vault: &Path, model_dir: &str) {
        let body = format!(
            "{{\"mcp\":{{\"servers\":{{\"tepochcalli-rag\":{{\"environment\":\
             {{\"MODEL_DIR\":\"{model_dir}\"}}}}}}}}}}\n"
        );
        std::fs::write(vault.join("opencode.json"), body).expect("opencode.json");
    }

    /// Sin `opencode.json` (o con JSON roto) rige el default, sin fallar.
    #[test]
    fn absent_or_broken_config_falls_back_to_the_default() {
        let vault = tmp();
        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
        std::fs::write(vault.path().join("opencode.json"), b"{not json").expect("broken");
        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
    }

    /// Relativa al vault y existe ⇒ se devuelve resuelta (absoluta) dentro.
    #[test]
    fn relative_override_inside_the_vault_is_used() {
        let vault = tmp();
        write_config(vault.path(), "custom-models");
        let root = vault.path().canonicalize().expect("canonical vault");
        assert_eq!(resolve(vault.path()), Ok(root.join("custom-models")));
    }

    /// `..` es escape declarado: error tipado antes de tocar disco.
    #[test]
    fn parent_dir_segments_are_rejected() {
        let vault = tmp();
        write_config(vault.path(), "../fuera");
        assert_eq!(resolve(vault.path()), Err(WizardError::PhaseFailed));
    }

    /// Una absoluta fuera del vault también es B′: error tipado.
    #[test]
    fn absolute_override_outside_the_vault_is_rejected() {
        let vault = tmp();
        let outside = tmp();
        write_config(vault.path(), &outside.path().display().to_string());
        assert_eq!(resolve(vault.path()), Err(WizardError::PhaseFailed));
    }

    /// Default symlinkeado a otro disco: se acepta y se devuelve el default
    /// SIN resolver, que es la ruta que `HF_HOME` debe conservar.
    #[cfg(unix)]
    #[test]
    fn symlinked_default_is_accepted_unresolved() {
        use std::os::unix::fs::symlink;

        let vault = tmp();
        let outside = tmp();
        std::fs::create_dir_all(vault.path().join(".tepochcalli")).expect("runtime");
        symlink(outside.path(), vault.path().join(".tepochcalli/models")).expect("symlink");
        write_config(vault.path(), ".tepochcalli/models");

        assert_eq!(resolve(vault.path()), Ok(default_dir(vault.path())));
        assert_eq!(
            resolve(vault.path()).expect("default"),
            vault.path().join(".tepochcalli/models"),
            "la ruta del enlace no se resuelve"
        );
    }

    /// Valor no-string o ausente en la entrada gestionada ⇒ default.
    #[test]
    fn non_string_model_dir_falls_back_to_the_default() {
        let vault = tmp();
        std::fs::write(
            vault.path().join("opencode.json"),
            b"{\"mcp\":{\"servers\":{\"tepochcalli-rag\":{\"environment\":{\"MODEL_DIR\":7}}}}}",
        )
        .expect("opencode.json");
        let fallback: PathBuf = default_dir(vault.path());
        assert_eq!(resolve(vault.path()), Ok(fallback));
    }
}
