//! Artefactos `[embedding]` del wizard: cuerpos de config, escritura atómica
//! e lectura de vuelta (F6).
//!
//! La cabecera es del caller y el cuerpo lo ponen los builders: así el
//! artefacto que escribe el swap conserva sus bytes (trazabilidad).

use std::path::{Path, PathBuf};

use crate::domain::{is_sha40_revision, Provider, WizardError};

use super::embedder_menu::Phase6Report;
use super::installer::{set_user_private, RUNTIME_DIR};
use super::text::{config_value, provider_is_none, provider_of, toml_escape};

/// Config file name at the root of `.tepochcalli/` (gitignored by file, never
/// committed — ADR-021). Written via temp + rename (never half-written).
const CONFIG_FILE: &str = "tepochcalli.toml";

/// Header line of `[embedding]` configs this wizard writes — provenance is
/// caller-specific and stays byte-identical per artifact (trazabilidad):
/// install paths carry the F6 blurb, the swap path the D8.4 one. The whole
/// line is the parameter; the builders never invent its text.
pub(super) const F6_LOCAL_HEADER: &str =
    "generado por `tepochcalli install` (F6) — re-entrada: `tepochcalli config embedder`";
pub(super) const F6_EXTERNAL_HEADER: &str =
    "generado por `tepochcalli install` (F6) — gitignored, nunca commitear";
pub(super) const F6_NONE_HEADER: &str =
    "generado por `tepochcalli install` (F6, salida 5) — re-entrada: `tepochcalli config embedder`";

/// `provider = "local"` con el modelo, su `revision` (SHA) cuando se conoce y
/// el dispositivo ELEGIDO (H9/ADR-015 (b)): sin esa clave el read path cae al
/// default del flow y puede no coincidir con el snapshot materializado (D59).
pub(super) fn local_config(
    header: &str,
    model: &str,
    revision: Option<&str>,
    device: &str,
) -> String {
    let mut body = format!(
        "# {header}\n[embedding]\nprovider = \"{}\"\nmodel = \"{}\"\n",
        Provider::Local.as_str(),
        toml_escape(model)
    );
    if let Some(sha) = revision {
        body.push_str(&format!("revision = \"{}\"\n", toml_escape(sha)));
    }
    body.push_str(&format!("device = \"{}\"\n", toml_escape(device)));
    body
}

pub(super) fn external_config(header: &str, model: &str, api_key: &str) -> String {
    format!(
        "# {header}\n\
         [embedding]\n\
         provider = \"{}\"\n\
         model = \"{}\"\n\
         api_key = \"{}\"\n",
        Provider::Api.as_str(),
        toml_escape(model),
        toml_escape(api_key)
    )
}

pub(super) fn none_config(header: &str) -> String {
    format!(
        "# {header}\n\
         [embedding]\n\
         provider = \"{}\"\n",
        Provider::None.as_str()
    )
}

/// Constancia de la concesión interactiva (ADR-020 §4.4). Solo se añade tras
/// un `ui.select` explícito: el flag NO se hereda —bajo `--non-interactive` el
/// guard rechaza cualquier descarga nueva aunque el TOML ya lo traiga—; lo
/// único que autoriza sin preguntar es cargar un snapshot ya materializado
/// (lo resuelve el runtime del flow, no el wizard).
pub(super) fn with_trust_remote_code(body: &str) -> String {
    format!("{body}trust_remote_code = true\n")
}

/// Escribe el `.tmp` sin ventana legible: la API key no debe existir un
/// instante con el modo de la umask. En Unix nace 0600 directamente
/// (`OpenOptions::mode`); Windows conserva el `set_user_private` posterior.
fn write_private(tmp: &Path, body: &str) -> Result<(), WizardError> {
    use std::io::Write as _;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(tmp)
        .map_err(|_| WizardError::PermissionDenied)?;
    file.write_all(body.as_bytes())
        .map_err(|_| WizardError::PermissionDenied)
}

/// Temp file + rename: a failed write never leaves half a config, and a
/// preexisting config stays byte-identical unless the gate passed. Ambas
/// ramas de fallo limpian el `.tmp` best-effort (L2-5): el vacío no queda
/// como residuo del runtime (usuario lo ve en Obsidian).
pub(super) fn write_config(vault: &Path, body: &str) -> Result<(), WizardError> {
    // shortcut: every fs failure maps to `PermissionDenied` (T7 convention;
    // T15 refines the panel). El `.tmp` vive junto al destino, en la raíz del
    // runtime, para que el rename sea atómico dentro del mismo directorio.
    let dir = vault.join(RUNTIME_DIR);
    std::fs::create_dir_all(&dir).map_err(|_| WizardError::PermissionDenied)?;
    let tmp = dir.join(format!("{CONFIG_FILE}.tmp"));
    write_private(&tmp, body)?;
    set_user_private(&tmp)?;
    match std::fs::rename(&tmp, dir.join(CONFIG_FILE)) {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            Err(WizardError::PermissionDenied)
        }
    }
}

/// Vault-absolute config path at the root of `.tepochcalli/` (ADR-021).
/// Single source for the T14 artifact check; there is no `config/` dir and no
/// migration from it — the owner decided against both.
#[must_use]
pub fn config_path(vault: &Path) -> PathBuf {
    vault.join(RUNTIME_DIR).join(CONFIG_FILE)
}

/// `true` cuando la config del vault delega el embedding en un API externo
/// (provider = "litellm"): brazo D7.3 del guard offline (L3-5) — esa
/// configuración no necesita modelos locales. Best-effort: config ausente
/// o ilegible ⇒ false (el guard cae en los demás brazos).
#[must_use]
pub fn litellm_config_present(vault: &Path) -> bool {
    std::fs::read_to_string(config_path(vault))
        .map(|body| provider_of(&body) == Some(Provider::Api))
        .unwrap_or(false)
}

/// Rebuild the F6 report from an existing config (for `--resume`: skip the
/// menu, keep the recorded provider/model/revision). `None` when no config exists.
#[must_use]
pub fn read_completed_report(vault: &Path) -> Option<Phase6Report> {
    let body = std::fs::read_to_string(config_path(vault)).ok()?;
    if provider_is_none(&body) {
        return Some(Phase6Report::configure_later());
    }
    let provider = config_value(&body, "provider")?;
    let model = config_value(&body, "model");
    // ADR-020 §4.5: un branch/tag leído del TOML nunca se pinea para el gate.
    let revision = config_value(&body, "revision").filter(|revision| is_sha40_revision(revision));
    Some(Phase6Report {
        provider,
        model,
        revision,
        device: config_value(&body, "device"),
        dims: None,
        rss_peak_bytes: None,
    })
}

/// F6 compensation (T14): fall back to salida 5 — a COMPLETE degraded
/// install (`provider = "none"`), never a failed one. Only the config is
/// written; `models/`, `db/` and user files are untouched.
pub fn compensate_phase6(vault: &Path) -> Result<(), WizardError> {
    write_config(vault, &none_config(F6_NONE_HEADER))
}

#[cfg(test)]
mod tests {
    use super::{
        config_path, external_config, local_config, none_config, read_completed_report,
        with_trust_remote_code, write_config, write_private, F6_EXTERNAL_HEADER, F6_LOCAL_HEADER,
        F6_NONE_HEADER,
    };

    #[test]
    fn config_bodies_combine_the_caller_header_byte_identically() {
        // Trazabilidad del artefacto: la cabecera es del caller, el cuerpo lo
        // ponen los generadores. Comillas/barras van en medio del escape.
        let body = local_config(F6_LOCAL_HEADER, "BAAI/bge-m3", None, "cpu");
        assert_eq!(
            body,
            "# generado por `tepochcalli install` (F6) — re-entrada: `tepochcalli config embedder`\n\
             [embedding]\n\
             provider = \"local\"\n\
             model = \"BAAI/bge-m3\"\n\
             device = \"cpu\"\n"
        );
        // Con SHA, `revision` va entre `model` y `device` (D59).
        let pinned = local_config(F6_LOCAL_HEADER, "BAAI/bge-m3", Some("5617a9f"), "cpu");
        assert_eq!(
            pinned,
            "# generado por `tepochcalli install` (F6) — re-entrada: `tepochcalli config embedder`\n\
             [embedding]\n\
             provider = \"local\"\n\
             model = \"BAAI/bge-m3\"\n\
             revision = \"5617a9f\"\n\
             device = \"cpu\"\n"
        );
        assert_eq!(
            external_config(F6_EXTERNAL_HEADER, "m\"a\\b", "sk-1"),
            "# generado por `tepochcalli install` (F6) — gitignored, nunca commitear\n\
             [embedding]\n\
             provider = \"litellm\"\n\
             model = \"m\\\"a\\\\b\"\n\
             api_key = \"sk-1\"\n"
        );
        assert_eq!(
            none_config(F6_NONE_HEADER),
            "# generado por `tepochcalli install` (F6, salida 5) — re-entrada: `tepochcalli config embedder`\n\
             [embedding]\n\
             provider = \"none\"\n"
        );
    }

    /// ADR-020 §4.5: un branch/tag leído del TOML no se ofrece al gate.
    #[test]
    fn read_completed_report_discards_a_non_sha_revision() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let body = local_config(F6_LOCAL_HEADER, "m", Some("main"), "cpu");
        if let Err(err) = write_config(vault.path(), &body) {
            panic!("write_config: {err:?}");
        }
        let report = read_completed_report(vault.path()).expect("config local ⇒ reporte");
        assert_eq!(report.revision, None, "«main» no es SHA de 40 hex");
    }

    /// ADR-020 §4.4: la constancia es una clave más de `[embedding]`, escrita
    /// por el mismo `write_config`; el cuerpo previo queda byte-idéntico.
    #[test]
    fn trust_remote_code_is_appended_inside_the_embedding_section() {
        let body = local_config(F6_LOCAL_HEADER, "acme/embed", None, "cpu");
        let with_consent = with_trust_remote_code(&body);
        assert!(with_consent.starts_with(&body), "solo se añade al final");
        assert!(with_consent.contains("[embedding]\n"));
        assert!(with_consent.ends_with("trust_remote_code = true\n"));
        assert_eq!(with_consent.matches("trust_remote_code").count(), 1);
    }

    /// H9/ADR-015 (b): el cuerpo escribe el device ELEGIDO, no un `cpu` fijo.
    #[test]
    fn local_config_writes_the_chosen_device() {
        let body = local_config(F6_LOCAL_HEADER, "m", None, "cuda");
        assert!(body.contains("device = \"cuda\""), "got:\n{body}");
        assert!(!body.contains("device = \"cpu\""), "got:\n{body}");
    }

    /// `--resume` reconstruye el reporte CON su device: el artefacto y el
    /// reporte no divergen (H9).
    #[test]
    fn read_completed_report_keeps_the_device() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let body = local_config(F6_LOCAL_HEADER, "m", None, "cuda:0");
        if let Err(err) = write_config(vault.path(), &body) {
            panic!("write_config: {err:?}");
        }
        let report = read_completed_report(vault.path()).expect("config local ⇒ reporte");
        assert_eq!(report.device.as_deref(), Some("cuda:0"));
    }

    /// ADR-021: el config vive en la raíz de `.tepochcalli/` (sin `config/`),
    /// y la clave en claro sigue siendo usuario-privada (0600).
    #[cfg(unix)]
    #[test]
    fn config_is_written_at_the_runtime_root_with_mode_600() {
        use std::os::unix::fs::PermissionsExt as _;

        let vault = tempfile::tempdir().expect("tempdir");
        write_config(
            vault.path(),
            "[embedding]\nprovider = \"litellm\"\napi_key = \"sk-ficticia\"\n",
        )
        .expect("write_config");

        let live = vault.path().join(".tepochcalli/tepochcalli.toml");
        assert_eq!(config_path(vault.path()), live, "ruta canónica del config");
        let body = std::fs::read_to_string(&live).expect("config en la raíz del runtime");
        assert!(
            body.contains("sk-ficticia"),
            "config escrito y leído de vuelta"
        );
        let mode = std::fs::metadata(&live)
            .expect("metadata del config")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "clave en claro ⇒ 600, mode {mode:o}");
        assert!(
            !vault.path().join(".tepochcalli/config").exists(),
            "no se recrea el antiguo config/"
        );
    }

    /// L2-5: un rename que falla (destino ocupado por un dir) limpia el
    /// `.tmp` best-effort — la raíz del runtime no queda con residuo.
    #[test]
    fn failed_rename_cleans_the_config_tmp() {
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        let live = config_path(vault.path());
        if let Err(err) = std::fs::create_dir_all(&live) {
            panic!("sabotage: live config como dir: {err}");
        }
        assert_eq!(
            write_config(vault.path(), "[embedding]\nprovider = \"local\"\n"),
            Err(crate::domain::WizardError::PermissionDenied)
        );
        let tmp = live.with_extension("toml.tmp");
        assert!(
            !tmp.exists(),
            "el .tmp debe quedarse limpio tras el fallo, no como residuo"
        );
    }

    /// La config lleva la clave de la ruta 4 en claro: usuario-privado
    /// aunque la umask del proceso sea abierta (L2-1).
    #[cfg(unix)]
    #[test]
    fn write_config_leaves_the_config_user_private() {
        use std::os::unix::fs::PermissionsExt;
        let Ok(vault) = tempfile::tempdir() else {
            panic!("tempdir");
        };
        if let Err(err) = write_config(vault.path(), "[embedding]\nprovider = \"litellm\"\n") {
            panic!("write_config: {err:?}");
        }
        let Ok(meta) = std::fs::metadata(config_path(vault.path())) else {
            panic!("config debe existir tras write_config");
        };
        let mode = meta.permissions().mode();
        assert_eq!(mode & 0o077, 0, "sin rwx para grupo/otros, mode {mode:o}");
    }

    /// El `.tmp` lleva la API key: debe nacer 0600, no 0666 & ~umask con un
    /// `chmod` posterior (esa ventana era legible por grupo/otros).
    #[cfg(unix)]
    #[test]
    fn config_tmp_is_created_user_private() {
        use std::os::unix::fs::PermissionsExt;

        let vault = tempfile::tempdir().expect("tempdir");
        let tmp = vault.path().join("tepochcalli.toml.tmp");
        write_private(&tmp, "api_key = \"sk-ficticia\"\n").expect("write_private");
        let mode = std::fs::metadata(&tmp)
            .expect("metadata del .tmp")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "el .tmp nace 0600, mode {mode:o}");
    }
}
