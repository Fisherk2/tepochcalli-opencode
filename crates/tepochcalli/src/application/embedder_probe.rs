//! Probe manual del embedder API (beta.17, F1.3): UNA llamada al endpoint
//! elegido, solo cuando el usuario la pide en V-12. Con base URL el wizard
//! habla HTTP directo por el puerto [`HttpClient`]; sin base delega en el
//! subcomando `embed-probe` del flow vía el python del venv (si existe en
//! este momento). La clave nunca viaja por argv: cabecera Bearer en memoria
//! o env del hijo. El veredicto es un token de causa cerrado (F1.5), sin
//! cuerpos del proveedor ni mensajes con la clave.

use std::path::Path;
use std::time::Instant;

use crate::domain::WizardError;
use crate::ports::{CommandRunner, HttpClient, HttpPostError};

use super::flow_cli::{probe_timeout, run_flow_cli};
use super::flow_contract::FLOW_MODULE;
use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};
use super::text::{json_bool, json_escape, json_string, json_u32, json_u64};

/// Veredicto del probe: éxito medido, fallo clasificado o no disponible
/// (sin base y sin venv en este momento ⇒ equivale a saltar con aviso).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiProbeOutcome {
    /// Dimensiones del primer vector y latencia medida de la llamada.
    Ok { dims: u32, latency_ms: u64 },
    /// Causa cerrada F1.5: `auth` | `not_found` | `bad_request` |
    /// `rate_limited` | `timeout` | `network`.
    Failed { cause: &'static str },
    /// Sin endpoint conocido ni venv disponible: no se hizo llamada alguna.
    Unavailable,
}

/// Presupuesto del POST directo con base (F1.3: llamada corta y acotada).
pub const PROBE_HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Subcomando del flow para la ruta sin base (el wizard no conoce endpoints
/// nativos de proveedores: `mistral/…` lo resuelve LiteLLM en el venv).
const EMBED_PROBE_SUBCOMMAND: &str = "embed-probe";
/// Entradas del probe por env del hijo: la clave jamás en argv (F1.3).
const PROBE_MODEL_ENV: &str = "TEPOCHCALLI_PROBE_MODEL";
const PROBE_API_KEY_ENV: &str = "TEPOCHCALLI_PROBE_API_KEY";
const PROBE_API_VERSION_ENV: &str = "TEPOCHCALLI_PROBE_API_VERSION";

/// UNA llamada al endpoint elegido por el usuario (nunca automática):
/// con base, POST directo `{base}/embeddings`; sin base, el subcomando
/// `embed-probe` en el venv del vault si el intérprete ya existe en este
/// momento (en un install fresco aún no: `Unavailable`, que el llamador
/// trata como Skip con aviso — nunca bloquea ni reordena stages).
pub fn probe_api_model(
    http: &dyn HttpClient,
    proc: &dyn CommandRunner,
    vault: &Path,
    model: &str,
    api_base: Option<&str>,
    api_key: &str,
) -> ApiProbeOutcome {
    match api_base.map(str::trim).filter(|base| !base.is_empty()) {
        Some(base) => probe_http(http, base.trim_end_matches('/'), model, api_key),
        None => probe_subprocess(proc, vault, model, api_key),
    }
}

fn probe_http(http: &dyn HttpClient, base: &str, model: &str, api_key: &str) -> ApiProbeOutcome {
    let url = format!("{base}/embeddings");
    let body = format!(
        "{{\"model\": \"{}\", \"input\": \"test\"}}",
        json_escape(model)
    );
    let started = Instant::now();
    match http.post_bearer_json(&url, api_key, &body, PROBE_HTTP_TIMEOUT) {
        Err(HttpPostError::Timeout) => ApiProbeOutcome::Failed { cause: "timeout" },
        Err(HttpPostError::Network) => ApiProbeOutcome::Failed { cause: "network" },
        Ok((status, bytes)) if (200..300).contains(&status) => {
            match dims_from_body(&bytes) {
                Some(dims) => ApiProbeOutcome::Ok {
                    dims,
                    latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                },
                // Éxito HTTP con cuerpo inutilizable: vocabulario cerrado,
                // sin el cuerpo crudo (decisión de hueco F1.3/F1.5).
                None => ApiProbeOutcome::Failed {
                    cause: "bad_request",
                },
            }
        }
        Ok((status, _)) => ApiProbeOutcome::Failed {
            cause: cause_for_status(status),
        },
    }
}

/// Causas F1.5 por status: 401/403 auth; 404 not_found; 429 rate_limited;
/// resto de 4xx bad_request; 3xx/5xx ⇒ network (proveedor caído o mal
/// dirigido, sin cuerpo nunca).
fn cause_for_status(status: u16) -> &'static str {
    match status {
        401 | 403 => "auth",
        404 => "not_found",
        429 => "rate_limited",
        400..500 => "bad_request",
        _ => "network",
    }
}

/// Dims = longitud de `data[0].embedding` en el cuerpo OpenAI-style.
fn dims_from_body(bytes: &[u8]) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let embedding = value.get("data")?.get(0)?.get("embedding")?.as_array()?;
    u32::try_from(embedding.len()).ok()
}

fn probe_subprocess(
    proc: &dyn CommandRunner,
    vault: &Path,
    model: &str,
    api_key: &str,
) -> ApiProbeOutcome {
    let python = venv_python(&vault.join(RUNTIME_DIR).join(VENV_DIR_NAME));
    if !python.is_file() {
        return ApiProbeOutcome::Unavailable;
    }
    let env: [(&str, &str); 3] = [
        (PROBE_MODEL_ENV, model),
        (PROBE_API_KEY_ENV, api_key),
        (PROBE_API_VERSION_ENV, ""),
    ];
    let args = ["-m", FLOW_MODULE, EMBED_PROBE_SUBCOMMAND];
    match run_flow_cli(proc, vault, &args, &env, None, None, probe_timeout()) {
        Ok(out) => match json_bool(&out.stdout, "ok") {
            Some(true) => match (
                json_u32(&out.stdout, "dims"),
                json_u64(&out.stdout, "latency_ms"),
            ) {
                (Some(dims), Some(latency_ms)) => ApiProbeOutcome::Ok { dims, latency_ms },
                _ => ApiProbeOutcome::Unavailable,
            },
            Some(false) => ApiProbeOutcome::Failed {
                cause: closed_cause(json_string(&out.stdout, "cause").as_deref()),
            },
            None => ApiProbeOutcome::Unavailable,
        },
        Err(WizardError::Timeout) => ApiProbeOutcome::Failed { cause: "timeout" },
        // Spawn/status roto del hijo: infraestructura, no veredicto — el
        // llamador lo muestra como no disponible y guarda con aviso.
        Err(_) => ApiProbeOutcome::Unavailable,
    }
}

/// Vocabulario cerrado F1.5: cualquier otra cosa del hijo cae a `network`.
fn closed_cause(raw: Option<&str>) -> &'static str {
    match raw {
        Some("auth") => "auth",
        Some("not_found") => "not_found",
        Some("bad_request") => "bad_request",
        Some("rate_limited") => "rate_limited",
        Some("timeout") => "timeout",
        _ => "network",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::WizardError;
    use crate::ports::{CommandOutput, HttpPostError};
    use std::cell::RefCell;
    use std::time::Duration;

    /// Http fake del probe: outcome guionizado y registro de la llamada.
    struct StubHttp {
        outcome: Result<(u16, Vec<u8>), HttpPostError>,
        seen: RefCell<Vec<(String, String, String)>>,
    }

    impl StubHttp {
        fn new(outcome: Result<(u16, Vec<u8>), HttpPostError>) -> Self {
            Self {
                outcome,
                seen: RefCell::new(Vec::new()),
            }
        }
    }

    impl HttpClient for StubHttp {
        fn get(&self, _url: &str) -> Result<Vec<u8>, WizardError> {
            Err(WizardError::NetDownload)
        }
        fn download(&self, _url: &str, _dest: &Path, _sha: &str) -> Result<(), WizardError> {
            Err(WizardError::NetDownload)
        }
        fn probe(&self, _url: &str) -> Result<(), WizardError> {
            Ok(())
        }
        fn post_bearer_json(
            &self,
            url: &str,
            bearer: &str,
            body: &str,
            _timeout: Duration,
        ) -> Result<(u16, Vec<u8>), HttpPostError> {
            self.seen
                .borrow_mut()
                .push((url.to_string(), bearer.to_string(), body.to_string()));
            self.outcome.clone()
        }
    }

    /// Registro de un spawn: `(programa, argv, env)`.
    type SeenCall = (String, Vec<String>, Vec<(String, String)>);

    /// Proc fake: salida guionizada y registro de argv+env (sin spawn).
    struct StubProc {
        output: Result<CommandOutput, WizardError>,
        seen: RefCell<Vec<SeenCall>>,
    }

    impl StubProc {
        fn new(output: Result<CommandOutput, WizardError>) -> Self {
            Self {
                output,
                seen: RefCell::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for StubProc {
        fn run(
            &self,
            program: &str,
            args: &[&str],
            _cwd: &Path,
            env: &[(&str, &str)],
        ) -> Result<CommandOutput, WizardError> {
            self.seen.borrow_mut().push((
                program.to_string(),
                args.iter().map(|arg| arg.to_string()).collect(),
                env.iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            ));
            self.output.clone()
        }
    }

    fn vault_with_venv() -> tempfile::TempDir {
        let vault = tempfile::tempdir().expect("tempdir");
        let python = super::super::installer::venv_python(
            &vault
                .path()
                .join(super::super::installer::RUNTIME_DIR)
                .join(super::super::installer::VENV_DIR_NAME),
        );
        std::fs::create_dir_all(python.parent().expect("venv dir")).expect("venv dir");
        std::fs::write(&python, b"").expect("python fake");
        vault
    }

    fn dead_proc() -> StubProc {
        StubProc::new(Err(WizardError::Internal))
    }

    #[test]
    fn http_ok_measures_dims_and_posts_once_to_the_composed_path() {
        let http = StubHttp::new(Ok((
            200,
            br#"{"data":[{"embedding":[0.1,0.2,0.3,0.4]}]}"#.to_vec(),
        )));
        let vault = tempfile::tempdir().expect("tempdir");
        let outcome = probe_api_model(
            &http,
            &dead_proc(),
            vault.path(),
            "embed-x",
            Some("https://api.example.com/v1"),
            "sk-secret",
        );
        assert!(
            matches!(outcome, ApiProbeOutcome::Ok { dims: 4, .. }),
            "dims del primer vector: {outcome:?}"
        );
        let seen = http.seen.borrow();
        assert_eq!(seen.len(), 1, "exactamente una llamada");
        assert_eq!(seen[0].0, "https://api.example.com/v1/embeddings");
        assert_eq!(seen[0].1, "sk-secret", "bearer solo en memoria");
        assert!(
            seen[0].2.contains("\"model\": \"embed-x\""),
            "{}",
            seen[0].2
        );
        assert!(seen[0].2.contains("\"input\": \"test\""), "{}", seen[0].2);
    }

    #[test]
    fn http_statuses_classify_into_the_closed_cause_vocabulary() {
        for (status, cause) in [
            (401, "auth"),
            (403, "auth"),
            (404, "not_found"),
            (400, "bad_request"),
            (422, "bad_request"),
            (429, "rate_limited"),
            (500, "network"),
        ] {
            let http = StubHttp::new(Ok((status, b"provider body sk-secret".to_vec())));
            let vault = tempfile::tempdir().expect("tempdir");
            let outcome = probe_api_model(
                &http,
                &dead_proc(),
                vault.path(),
                "embed-x",
                Some("https://api.example.com/v1"),
                "sk-secret",
            );
            assert_eq!(
                outcome,
                ApiProbeOutcome::Failed { cause },
                "status {status}"
            );
            assert!(
                !format!("{outcome:?}").contains("sk-secret"),
                "la clave no viaja ni en el veredicto"
            );
        }
    }

    #[test]
    fn http_transport_errors_classify_timeout_and_network() {
        for (error, cause) in [
            (HttpPostError::Timeout, "timeout"),
            (HttpPostError::Network, "network"),
        ] {
            let http = StubHttp::new(Err(error));
            let vault = tempfile::tempdir().expect("tempdir");
            assert_eq!(
                probe_api_model(
                    &http,
                    &dead_proc(),
                    vault.path(),
                    "embed-x",
                    Some("https://api.example.com/v1"),
                    "sk-secret",
                ),
                ApiProbeOutcome::Failed { cause },
                "{error:?}"
            );
        }
    }

    #[test]
    fn http_200_with_unparseable_body_is_a_classified_failure() {
        let http = StubHttp::new(Ok((200, b"not json".to_vec())));
        let vault = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            probe_api_model(
                &http,
                &dead_proc(),
                vault.path(),
                "embed-x",
                Some("https://api.example.com/v1"),
                "sk-secret",
            ),
            ApiProbeOutcome::Failed {
                cause: "bad_request"
            }
        );
    }

    #[test]
    fn subprocess_probe_sends_secrets_by_env_never_argv() {
        let vault = vault_with_venv();
        let proc = StubProc::new(Ok(CommandOutput {
            status: 0,
            stdout: "{\"ok\":true,\"dims\":7,\"latency_ms\":42}\n".to_string(),
            stderr: String::new(),
        }));
        let outcome = probe_api_model(
            &StubHttp::new(Err(HttpPostError::Network)),
            &proc,
            vault.path(),
            "mistral/embed-1",
            None,
            "sk-secret",
        );
        assert_eq!(
            outcome,
            ApiProbeOutcome::Ok {
                dims: 7,
                latency_ms: 42
            }
        );
        let seen = proc.seen.borrow();
        assert_eq!(seen.len(), 1, "un solo spawn");
        assert_eq!(
            seen[0].1,
            ["-m", "tepochcalli_flow", "embed-probe"],
            "argv fijo sin secretos"
        );
        assert!(
            seen[0].2.contains(&(
                "TEPOCHCALLI_PROBE_MODEL".to_string(),
                "mistral/embed-1".to_string()
            )),
            "modelo por env: {:?}",
            seen[0].2
        );
        assert!(
            seen[0].2.contains(&(
                "TEPOCHCALLI_PROBE_API_KEY".to_string(),
                "sk-secret".to_string()
            )),
            "clave por env del hijo"
        );
        assert!(
            seen[0]
                .2
                .contains(&("TEPOCHCALLI_PROBE_API_VERSION".to_string(), String::new())),
            "api_version vacía en esta ruta"
        );
    }

    #[test]
    fn subprocess_probe_maps_the_child_cause_verbatim() {
        let vault = vault_with_venv();
        let proc = StubProc::new(Ok(CommandOutput {
            status: 0,
            stdout: "{\"ok\":false,\"cause\":\"auth\"}\n".to_string(),
            stderr: String::new(),
        }));
        assert_eq!(
            probe_api_model(
                &StubHttp::new(Err(HttpPostError::Network)),
                &proc,
                vault.path(),
                "mistral/embed-1",
                None,
                "sk-secret",
            ),
            ApiProbeOutcome::Failed { cause: "auth" }
        );
    }

    #[test]
    fn subprocess_probe_without_venv_is_unavailable_without_spawning() {
        let vault = tempfile::tempdir().expect("tempdir sin venv");
        let proc = dead_proc();
        assert_eq!(
            probe_api_model(
                &StubHttp::new(Err(HttpPostError::Network)),
                &proc,
                vault.path(),
                "mistral/embed-1",
                None,
                "sk-secret",
            ),
            ApiProbeOutcome::Unavailable
        );
        assert!(proc.seen.borrow().is_empty(), "sin venv no hay spawn");
    }

    #[test]
    fn subprocess_probe_timeout_classifies_as_timeout() {
        let vault = vault_with_venv();
        let proc = StubProc::new(Err(WizardError::Timeout));
        assert_eq!(
            probe_api_model(
                &StubHttp::new(Err(HttpPostError::Network)),
                &proc,
                vault.path(),
                "mistral/embed-1",
                None,
                "sk-secret",
            ),
            ApiProbeOutcome::Failed { cause: "timeout" }
        );
    }
}
