//! Probe manual embedder API (beta.17, F1.3): ONE call to the chosen
//! endpoint, only when the user requests it in V-12. Based on URL the
//! wizard speaks direct HTTP through the port [`HttpClient`]; baseless
//! delegates to the `embed-probe` subcommand of flow via venv's python (if
//! it exists at this time). The key never travels via argv:Bearer header in
//! memory or child env. The verdict is a closed cause token (F1.5), with no
//! provider bodies or key messages.

use std::path::Path;
use std::time::Instant;

use crate::domain::WizardError;
use crate::ports::{CommandRunner, HttpClient, HttpPostError};

use super::flow_cli::{probe_timeout, run_flow_cli};
use super::flow_contract::FLOW_MODULE;
use super::installer::{venv_python, RUNTIME_DIR, VENV_DIR_NAME};
use super::text::{json_bool, json_escape, json_string, json_u32, json_u64};

/// Prob verdict: measured success, classified failure or not available
/// (no base and no venv at this time ⇒ equivalent to jump with
/// warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiProbeOutcome {
    /// Dimensions of the first vector and measured latency of the
    /// call.
    Ok { dims: u32, latency_ms: u64 },
    /// Causa cerrada F1.5: `auth` | `not_found` | `bad_request` |
    /// `rate_limited` | `timeout` | `network`.
    Failed { cause: &'static str },
    /// No known endpoint or venv available: no call was made.
    Unavailable,
}

/// Direct POST budget with base (F1.3: short and bounded call).
pub const PROBE_HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Subcommand of the flow for the path without base (the wizard does not
/// know native endpoints of providers: `mistral/…` is resolved by LiteLLM
/// in the venv).
const EMBED_PROBE_SUBCOMMAND: &str = "embed-probe";
/// Probe entries by child env: key never in argv (F1.3).
const PROBE_MODEL_ENV: &str = "TEPOCHCALLI_PROBE_MODEL";
const PROBE_API_KEY_ENV: &str = "TEPOCHCALLI_PROBE_API_KEY";
const PROBE_API_VERSION_ENV: &str = "TEPOCHCALLI_PROBE_API_VERSION";

/// ONE call to the endpoint chosen by the user (never automatic): based,
/// direct POST `{base}/embeddings`; baseless, the `embed-probe`
/// subcommand in the vault venv if the interpreter already exists at
/// this time (in a fresh install not yet: `Unavailable`, which the
/// caller treats as Skip with warning — it never blocks or reorders
/// stages).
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
                // HTTP success with unusable body: closed vocabulary,
                // without raw body (gap decision F1.3/F1.5).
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

/// Causes F1.5 by status: 401/403 auth; 404 not_found; 429 rate_limited;
/// rest of 4xx bad_request; 3xx/5xx ⇒ network (provider down or
/// misdirected, no body ever).
fn cause_for_status(status: u16) -> &'static str {
    match status {
        401 | 403 => "auth",
        404 => "not_found",
        429 => "rate_limited",
        400..500 => "bad_request",
        _ => "network",
    }
}

/// Dims = length of `data[0].embedding` in OpenAI-style body.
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
    let args = ["-P", "-m", FLOW_MODULE, EMBED_PROBE_SUBCOMMAND];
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
        // Spawn/broken status of child: infrastructure, no verdict —
        // caller shows it as unavailable and saves with warning.
        Err(_) => ApiProbeOutcome::Unavailable,
    }
}

/// Closed vocabulary F1.5: anything else in the child falls to `network`.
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

    /// Fake Http of the probe: scripted outcome and call record.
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

    /// Record of a spawn: `(program, argv, env)`.
    type SeenCall = (String, Vec<String>, Vec<(String, String)>);

    /// Fake proc: scripted output and argv+env record (no spawn).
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
            "dims of the first vector: {outcome:?}"
        );
        let seen = http.seen.borrow();
        assert_eq!(seen.len(), 1, "exactly one call");
        assert_eq!(seen[0].0, "https://api.example.com/v1/embeddings");
        assert_eq!(seen[0].1, "sk-secret", "bearer only in memory");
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
                "the key travels neither in the verdict"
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
        assert_eq!(seen.len(), 1, "a single spawn");
        assert_eq!(
            seen[0].1,
            ["-P", "-m", "tepochcalli_flow", "embed-probe"],
            "fixed argv with no secrets"
        );
        assert!(
            seen[0].2.contains(&(
                "TEPOCHCALLI_PROBE_MODEL".to_string(),
                "mistral/embed-1".to_string()
            )),
            "model via env: {:?}",
            seen[0].2
        );
        assert!(
            seen[0].2.contains(&(
                "TEPOCHCALLI_PROBE_API_KEY".to_string(),
                "sk-secret".to_string()
            )),
            "key via the child's env"
        );
        assert!(
            seen[0]
                .2
                .contains(&("TEPOCHCALLI_PROBE_API_VERSION".to_string(), String::new())),
            "empty api_version on this path"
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
        let vault = tempfile::tempdir().expect("tempdir with no venv");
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
        assert!(
            proc.seen.borrow().is_empty(),
            "with no venv there is no spawn"
        );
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
