//! Facts of an installed vault for the H5 menu (I/O side).
//!
//! The comparison lives in `domain::version` / `domain::menu`; this module
//! only reads the two inputs: the canonical version (ADR-014) and which
//! embedder arm the vault is configured with.

use std::path::Path;

use super::embedder_config::config_path;
use super::installer::RUNTIME_DIR;
use super::text::{config_value, provider_of};
use crate::domain::Provider;

/// Installed canonical version: `version` of `[project]` in
/// `.tepochcalli/pyproject.toml`. Missing or illegible file ⇒ `None`
/// (the only case that the spec calls "there is no pyproject in the
/// destination").
#[must_use]
pub fn installed_version(vault: &Path) -> Option<String> {
    let body = std::fs::read_to_string(vault.join(RUNTIME_DIR).join("pyproject.toml")).ok()?;
    config_value(&body, "version")
}

/// Version that manages the wizard (that of the package/release,
/// D-007).
#[must_use]
pub fn wizard_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// How the embedder (H5) is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedderPresence {
    /// `provider = "litellm"` in `tepochcalli.toml` (external
    /// API).
    ExternalApi,
    /// `.tepochcalli/models/` with at least one entry.
    LocalModel,
    /// Neither external API nor local models (degraded or foreign
    /// installation).
    None,
}

#[must_use]
pub fn embedder_presence(vault: &Path) -> EmbedderPresence {
    let external = std::fs::read_to_string(config_path(vault))
        .ok()
        .is_some_and(|body| provider_of(&body) == Some(Provider::Api));
    if external {
        return EmbedderPresence::ExternalApi;
    }
    let models = vault.join(RUNTIME_DIR).join("models");
    if std::fs::read_dir(models).is_ok_and(|mut entries| entries.next().is_some()) {
        EmbedderPresence::LocalModel
    } else {
        EmbedderPresence::None
    }
}

/// Header detail for `.tepochcalli/tepochcalli.toml`: local ⇒
/// `<model-id> (<device>)`; external API ⇒ `<model-id> (api)` (the
/// provider distinguishes it in config — never `(device: not set)` for
/// an API model). Missing model ⇒ `not configured`. Reads the real
/// config only — never a default model (ADR-020).
#[must_use]
pub fn embedder_header(vault: &Path) -> String {
    let body = std::fs::read_to_string(config_path(vault)).unwrap_or_default();
    let model = config_value(&body, "model").filter(|model| !model.is_empty());
    let Some(model) = model else {
        return "not configured".to_string();
    };
    if provider_of(&body) == Some(Provider::Api) {
        return format!("{model} (api)");
    }
    let device = config_value(&body, "device")
        .filter(|device| !device.is_empty())
        .unwrap_or_else(|| "device: not set".to_string());
    format!("{model} ({device})")
}

/// Complete operation header (rendered port screen) for
/// `ProgressSpec.header`: real vault versions + ESC warning with the
/// installed version (or the wizard version if there is no installation
/// yet).
pub(crate) fn operation_header(vault: &Path, title: &str, intro: &str, scopes: &[&str]) -> String {
    let installed = installed_version(vault);
    let wizard = wizard_version();
    let absolute = std::path::absolute(vault)
        .unwrap_or_else(|_| vault.to_path_buf())
        .to_string_lossy()
        .into_owned();
    crate::ports::operation_screen(
        wizard,
        installed.as_deref(),
        &embedder_header(vault),
        &absolute,
        title,
        intro,
        scopes,
        &crate::ports::esc_rollback_warning(installed.as_deref().unwrap_or(wizard)),
    )
    .render()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn vault() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn reads_the_canonical_version_and_tolerates_a_missing_file() {
        let dir = vault();
        let runtime = dir.path().join(RUNTIME_DIR);
        fs::create_dir_all(&runtime).expect("create runtime");
        fs::write(
            runtime.join("pyproject.toml"),
            "[project]\nname = \"tepochcalli-flow\"\nversion = \"0.1.0\"\n",
        )
        .expect("write pyproject");

        assert_eq!(installed_version(dir.path()).as_deref(), Some("0.1.0"));
        assert_eq!(installed_version(&dir.path().join("elsewhere")), None);
    }

    #[test]
    fn wizard_version_is_a_parseable_semver() {
        assert!(crate::domain::Version::parse(wizard_version()).is_some());
    }

    #[test]
    fn litellm_config_means_external_api() {
        let dir = vault();
        let config = config_path(dir.path());
        fs::create_dir_all(config.parent().expect("config parent")).expect("create config dir");
        fs::write(&config, "[embedding]\nprovider = \"litellm\"\n").expect("write config");

        assert_eq!(embedder_presence(dir.path()), EmbedderPresence::ExternalApi);
    }

    #[test]
    fn models_dir_means_local_model() {
        let dir = vault();
        fs::create_dir_all(dir.path().join(RUNTIME_DIR).join("models").join("hub"))
            .expect("create models");

        assert_eq!(embedder_presence(dir.path()), EmbedderPresence::LocalModel);
    }

    #[test]
    fn embedder_header_reads_the_model_and_device_from_the_config() {
        let dir = vault();
        let config = config_path(dir.path());
        fs::create_dir_all(config.parent().expect("config parent")).expect("create config dir");
        fs::write(
            &config,
            "[embedding]\nprovider = \"local\"\nmodel = \"BAAI/bge-m3\"\ndevice = \"cuda:0\"\n",
        )
        .expect("write config");
        assert_eq!(embedder_header(dir.path()), "BAAI/bge-m3 (cuda:0)");
    }

    #[test]
    fn embedder_header_is_honest_when_the_config_is_missing_or_partial() {
        let missing = vault();
        assert_eq!(embedder_header(missing.path()), "not configured");

        let external = vault();
        let config = config_path(external.path());
        fs::create_dir_all(config.parent().expect("config parent")).expect("create config dir");
        fs::write(
            &config,
            "[embedding]\nprovider = \"litellm\"\nmodel = \"openai/text-embedding-3-small\"\n",
        )
        .expect("write config");
        assert_eq!(
            embedder_header(external.path()),
            "openai/text-embedding-3-small (api)"
        );
    }

    #[test]
    fn empty_models_dir_or_absent_runtime_is_none() {
        let dir = vault();
        fs::create_dir_all(dir.path().join(RUNTIME_DIR).join("models")).expect("create models");
        assert_eq!(embedder_presence(dir.path()), EmbedderPresence::None);

        let bare = vault();
        assert_eq!(embedder_presence(bare.path()), EmbedderPresence::None);
    }
}
