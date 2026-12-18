//! V-12 screen and its capture/probe loop (extracted from `ui_wizard` in
//! beta.17 checker, I6: mechanical extraction without behavior change).
//! `plan_input` delegates the ExternalApi branch here; the final `Select`
//! Accept/Cancel is still from `plan_input`, like the one in V-11.

use std::path::Path;

use crate::adapters::ui_screen::{Decoration, Screen, KEYS_MENU};
use crate::adapters::ui_wizard::{base, progress_screen, scopes_lines};
use crate::adapters::StdCommandRunner;
use crate::application::embedder_menu::preselect_external_model;
use crate::application::{probe_api_model, ApiProbeOutcome, HomeView, LastProbe};
use crate::domain::failure::note_secrets;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{emit_log, HostProbe, HttpClient, ProgressSpec, Ui};

/// V-12 (beta.18, D-UI1): body = files to touch + password prompt only. No
/// field labels or fake "▶️ Type..." lines: each field arrives ONE time, in
/// base→ID→key order, with the `dialoguer` prompt carrying
/// label+example+help (see `plan_v12_input`).
#[must_use]
pub fn api_screen(view: &HomeView, scopes: &[&str]) -> Screen {
    let mut body = scopes_lines(scopes);
    body.push_str(
        "\n⚠️ Your key is stored in `.tepochcalli/tepochcalli.toml` \
         (mode 600 and gitignored).\n",
    );
    let mut screen = base(
        view,
        "🟣 Change Embedder 🟣",
        None,
        Some(KEYS_MENU),
        Decoration::Angles,
        body,
    );
    screen.intro =
        Some("The following files/directories will be replaced and updated:".to_string());
    screen
}

/// Validate V-12 base (beta.17, spec-installer-wizard §Amendment beta.17):
/// empty ⇒ `Ok(None)`; otherwise, `https` mandatory (except `http` in
/// loopback `localhost`/`127.0.0.1`/`::1`), without userinfo, query or
/// fragment and without the `/embeddings` suffix. Returns the trimmed URL
/// (spaces and trailing `/` out, lowercase scheme) or the error line that is
/// repainted before re-requesting. L1 Security Checker: Full ASCII (Python
/// loader mirror); host by non-empty `[A-Za-z0-9-]` labels (IPv6 with
/// brackets exempt); path without `" \ < > { } | ^ \`` nor `%`
/// (`_`/`~`/`.`/`-` remain). Minimal manual parser: the crate does not depend
/// on a URL parser.
fn validated_api_base(raw: &str) -> Result<Option<String>, &'static str> {
    const INVALID: &str = "Invalid provider base URL: https is required \
                           (http only on loopback), with no userinfo, query or fragment. \
                           (e.g. https://host/v1, with no spaces)";
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let base = trimmed.trim_end_matches('/');
    if base.is_empty()
        || !base.is_ascii()
        || base.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        || base.contains('?')
        || base.contains('#')
    {
        return Err(INVALID);
    }
    if base.ends_with("/embeddings") {
        return Err(
            "Invalid provider base URL: remove the /embeddings suffix — the base \
             ends at the API level (e.g. .../v1), without /embeddings.",
        );
    }
    let Some((scheme, rest)) = base.split_once("://") else {
        return Err(INVALID);
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(INVALID);
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, after)) = bracketed.split_once(']') else {
            return Err(INVALID);
        };
        let port = if after.is_empty() {
            None
        } else if let Some(port) = after.strip_prefix(':') {
            Some(port)
        } else {
            return Err(INVALID);
        };
        (host, port)
    } else if let Some((host, port)) = authority.split_once(':') {
        (host, Some(port))
    } else {
        (authority, None)
    };
    if host.is_empty() || port.is_some_and(|port| !matches!(port.parse::<u32>(), Ok(1..=65535))) {
        return Err(INVALID);
    }
    // L1(b): non-empty host tags of `[A-Za-z0-9-]` (IPv6 in square brackets
    // remains valid; `127.0.0.1` passes: numeric tags).
    let bracketed = authority.starts_with('[');
    if !bracketed
        && !host.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    {
        return Err(INVALID);
    }
    // L1(c): charset of the path after the authority (without `%`: no
    // escapes that the Python loader would not see the same).
    let path = rest.split_once('/').map_or("", |(_, path)| path);
    if path.chars().any(|c| {
        matches!(
            c,
            '"' | '\\' | '<' | '>' | '{' | '}' | '|' | '^' | '`' | '%'
        )
    }) {
        return Err(INVALID);
    }
    let loopback = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1";
    // Python loader mirror (`urlparse`): the scheme is case-insensitive.
    let https = scheme.eq_ignore_ascii_case("https");
    let http_loopback = scheme.eq_ignore_ascii_case("http") && loopback;
    if !https && !http_loopback {
        return Err(INVALID);
    }
    // Info: outline normalized to lowercase when saving; the rest verbatim.
    Ok(Some(format!("{}://{rest}", scheme.to_ascii_lowercase())))
}

/// Sanitize V-12 model ID (beta.18, D-UI2; checker L3): trim; not empty; no
/// whitespace/control or Cf format (bidi/ZWSP) inside; no `://`, `"`, `\` or
/// backtick; no leading `-`; ≤512 BYTES (deliberate denylist, ADR-020).
/// Static error, no echo.
fn validated_model_id(raw: &str) -> Result<String, &'static str> {
    const INVALID: &str = "Invalid model ID: no spaces, control characters, \
                           quotes, backslash or backtick, and no leading '-' \
                           (e.g. nvidia/nemotron-3.5-embed-8b:free).";
    let id = raw.trim();
    if id.is_empty()
        || id.starts_with('-')
        || id.len() > 512
        || id.chars().any(|ch| {
            ch.is_whitespace()
                || ch.is_control()
                || ch == '"'
                || ch == '\\'
                || ch == '`'
                || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                              | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
        })
    {
        return Err(INVALID);
    }
    if id.contains("://") {
        return Err(
            "Invalid model ID: it looks like a URL — separate base and ID \
             (the URL goes in the base field).",
        );
    }
    Ok(id.to_string())
}

/// Is the captured key usable (beta.18, D-UI2)? Boolean on purpose: trim, not
/// empty, no control or inner whitespace — never returns the key.
fn is_valid_api_key(raw: &str) -> bool {
    let key = raw.trim();
    !key.is_empty() && !key.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

/// Probe SOLO-HOST line (beta.18, D-PROBE): authority stripped from base already
/// validated (no schema/path/userinfo/key); no base, fixed venv text.
fn probe_host_line(api_base: Option<&str>) -> String {
    match api_base {
        Some(base) => {
            let rest = base.split("://").nth(1).unwrap_or(base);
            let authority = rest.split('/').next().unwrap_or(rest);
            let host = authority.rsplit('@').next().unwrap_or(authority);
            format!("POST {host}/embeddings — 1 call (probe)")
        }
        None => "embed-probe via venv — 1 call".to_string(),
    }
}

/// A11y-I2: actionable clause due to closed cause of the probe (F1.5); the
/// token travels between parentheses and the phrase says what to correct,
/// without generics.
fn probe_failure_clause(cause: &str) -> &'static str {
    match cause {
        "auth" => "check the API key",
        "not_found" | "bad_request" => "check the base URL and model ID",
        "rate_limited" => "wait and retry",
        _ => "check the connection and retry",
    }
}

/// ExternalApi branch of `plan_input` (V-12): capture base→ID→key with
/// invalid repaint, manual selection of the probe (V-20 door mirror: default
/// Skip, Esc aborts via the port) and preselection in the mailbox when
/// exiting by success, skip or not-available. A probe run and failed never
/// preselects: the loop recaptures with the error retained on the base
/// screen (A11y-I1). The final Accept/Cancel is done by `plan_input`.
pub(crate) fn plan_v12_input(
    ui: &dyn Ui,
    view: &HomeView,
    scopes: &[&str],
    http: &dyn HttpClient,
    host: &dyn HostProbe,
) -> Result<(), WizardError> {
    // F1.3: after capturing and validating the fields, the user
    // chooses "Test embedded model?" (V-20 door mirror: default
    // Skip, Esc aborts via port, never skips secretly). Only if you
    // choose Test is there exactly ONE call; if it fails, it goes
    // back to V-12 to fix WITHOUT preselecting anything (zero
    // config written from this branch). Skip or not-available saved
    // with the “configuration untested” notice on this same screen.
    let proc = StdCommandRunner;
    let vault_path = Path::new(&view.vault);
    // A11y-I1: the screen lives OUTSIDE the loop — after a failed
    // probe it is reused as a base (with its error line) instead of
    // recreated clean, which `clear_screen` would instantly clear.
    let mut screen = api_screen(view, scopes);
    let (api_base, id, key, last_probe) = loop {
        ui.screen_panel(&screen.render());
        // V-12 beta.18 (D-UI1/D-UI2): optional base → ID → key, ONE prompt
        // per field with label+example+help. Invalid or empty, it repaints
        // the SAME base screen with a static ⚠️ line (without echo of what
        // was typed, never of the password) and re-requests the same prompt;
        // Esc continues to cancel via the port. An empty field no longer
        // aborts in silence.
        let api_base = loop {
            let raw = ui.input(
                "Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings)",
                None,
            )?;
            match validated_api_base(&raw) {
                Ok(base) => break base,
                Err(line) => {
                    let mut retry = screen.clone();
                    retry.body.push_str(&format!("\n⚠️ {line}\n"));
                    ui.screen_panel(&retry.render());
                }
            }
        };
        let id = loop {
            let raw = ui.input(
                "Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)",
                None,
            )?;
            match validated_model_id(&raw) {
                Ok(id) => break id,
                Err(line) => {
                    let mut retry = screen.clone();
                    retry.body.push_str(&format!("\n⚠️ {line}\n"));
                    ui.screen_panel(&retry.render());
                }
            }
        };
        let key = loop {
            let raw = ui.input_secret("API Key (not shown on screen)")?;
            if is_valid_api_key(&raw) {
                break raw.trim().to_string();
            }
            let mut retry = screen.clone();
            retry.body.push_str(
                "\n⚠️ Invalid API key: it must be non-empty with no spaces \
                 (check the key and retry).\n",
            );
            ui.screen_panel(&retry.render());
        };
        // L2: the newly captured key enters the scrubber log BEFORE
        // the probe, so that log and panels cover it even if a
        // foreign stderr repeats it.
        note_secrets(&[key.trim()]);
        let want_test = ui.select(
            "Test embedded model? (Enter = Skip, Esc = exit)",
            &["Skip", "Test embedded model"],
            0,
        )? == 1;
        // S8: only executed success leaves evidence; skip,
        // unavailable or failure (re-ordering) travel with
        // `None`.
        let mut last_probe: Option<LastProbe> = None;
        if !want_test {
            screen
                .body
                .push_str("\n⚠️ Configuration untested (probe skipped by you).\n");
            break (api_base, id, key, last_probe);
        }
        // D-PROBE (beta.18): the only call runs inside a V-13 style operation
        // screen (spinner+bar, banner/stage, 1 milestone) — mirror of the
        // `run_change_stages` spec (application/embedder_stages.rs, where the
        // V-20 gate runs nested). The initial log line is HOST-ONLY, without
        // password or userinfo.
        let spec = ProgressSpec {
            title: "Testing embedded model".to_string(),
            steps: 1,
            eta: None,
            stage: Some("C"),
            header: Some(progress_screen(view, "🟣 Change Embedder 🟣", scopes).render()),
            banner: "Testing embedded model",
        };
        // shortcut: `plan_input` callers don't thread an actual CancelToken
        // (the one in cli/home is local and doesn't get here); the probe is
        // bounded by PROBE_HTTP_TIMEOUT (30 s) / thread timeout.
        let cancel = CancelToken::new();
        let probe_line = probe_host_line(api_base.as_deref());
        let mut outcome: Option<ApiProbeOutcome> = None;
        ui.run_stages(&spec, &cancel, &mut |progress| {
            progress.set_stage(Some("Testing embedded model"));
            emit_log(&probe_line);
            outcome = Some(probe_api_model(
                http,
                &proc,
                vault_path,
                id.trim(),
                api_base.as_deref(),
                key.trim(),
            ));
            progress.advance();
        });
        match outcome.unwrap_or(ApiProbeOutcome::Unavailable) {
            ApiProbeOutcome::Ok { dims, latency_ms } => {
                screen.body.push_str(&format!(
                    "\nEmbedding OK: dims={dims}, latency={latency_ms}ms\n"
                ));
                last_probe = Some(LastProbe { dims, latency_ms });
                break (api_base, id, key, last_probe);
            }
            ApiProbeOutcome::Unavailable => {
                screen.body.push_str(
                    "\n⚠️ Probe unavailable (no venv python yet): \
                     configuration untested.\n",
                );
                break (api_base, id, key, last_probe);
            }
            ApiProbeOutcome::Failed { cause } => {
                // A11y-I1/I2: the error line remains ON the base
                // screen of the loop (the next iteration repaints it
                // held, not clean) and names the action by cause.
                screen.body.push_str(&format!(
                    "\n⚠️ Probe failed ({cause}): {}.\n",
                    probe_failure_clause(cause)
                ));
                ui.screen_panel(&screen.render());
            }
        }
    };
    // An API provider does not download local weights: the line is
    // integrated into this same repainted screen (without a separate
    // panel).
    screen.body.push_str("\nDownload: none (API model)\n");
    ui.screen_panel(&screen.render());
    preselect_external_model(id.trim(), api_base.as_deref(), key.trim(), last_probe, host);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// beta.17 (F1.1): https obligatoria salvo loopback en http; sin
    /// userinfo/query/fragment ni sufijo `/embeddings`; recorte de espacios
    /// y de `/` final al guardar. Vacío ⇒ `None` (válido, sin escritura).
    #[test]
    fn api_base_validation_follows_the_frozen_contract() {
        for valid in [
            "",
            "  ",
            "https://opencode.ai/inference/go/openai/v1",
            "https://opencode.ai/inference/go/openai/v1/",
            " http://localhost:8000/v1 ",
            "http://127.0.0.1:8000/v1",
            "http://[::1]:8000/v1",
            "https://api.example.com:8443/v2",
            "HTTPS://api.example.com/v1",
            "http://localhost:65535/v1",
            "https://h/my_api/v1",
        ] {
            assert!(validated_api_base(valid).is_ok(), "válida: {valid:?}");
        }
        assert_eq!(validated_api_base("").unwrap(), None);
        assert_eq!(
            validated_api_base(" https://x/v1/ ").unwrap().as_deref(),
            Some("https://x/v1")
        );
        // Info: el esquema se normaliza a minúsculas; host/path verbatim.
        assert_eq!(
            validated_api_base("HTTPS://API.EXAMPLE.COM/v1")
                .unwrap()
                .as_deref(),
            Some("https://API.EXAMPLE.COM/v1")
        );
        for invalid in [
            "http://example.com/v1",
            "https://user@api.example.com/v1",
            "https://user:pw@api.example.com/v1",
            "https://api.example.com/v1?q=1",
            "https://api.example.com/v1#frag",
            "https://api.example.com/v1/embeddings",
            "https://api.example.com/v1/embeddings/",
            "ftp://api.example.com/v1",
            "api.example.com/v1",
            "https://api.example.com/v 1",
            "https:///v1",
            "https://api.example.com:xx/v1",
            "https://api.example.com:99999/v1",
            "https://api.example.com:0/v1",
            "https://exämple.com/v1",
            "https://a..b/v1",
            "https://my_host/v1",
            "https://under_score.example.com/v1",
            "https://h/v%31",
            "https://h/\"x\"",
            "https://h/v\\1",
            "https://h/<x>",
        ] {
            assert!(
                validated_api_base(invalid).is_err(),
                "inválida: {invalid:?}"
            );
        }
        // A11y-Minor2: el genérico nombra un ejemplo usable al final.
        let generic = validated_api_base("http://example.com/v1").unwrap_err();
        assert!(
            generic.contains("(e.g. https://host/v1, with no spaces)"),
            "ejemplo en el mensaje genérico: {generic}"
        );
    }

    /// D-UI2: tabla del ID de modelo — los válidos de proveedor no se rompen;
    /// vacío, espacios/control, `://`, comillas/backslash/backtick, `-`
    /// inicial y >512 chars se rechazan (la línea jamás nombra lo tecleado).
    #[test]
    fn model_id_validation_follows_d_ui2() {
        for valid in [
            "qwen3-embedding-8b",
            "nvidia/nemotron-3.5-embed-8b:free",
            "nvidia/nemotron-3.5-embed-8b",
            "openai/text-embedding-3-small",
            "mistral/embed-1",
            " nemotron-3.5 ",
            "a-b_c.d/e:f",
        ] {
            assert_eq!(
                validated_model_id(valid).unwrap(),
                valid.trim(),
                "válido: {valid:?}"
            );
        }
        assert_eq!(validated_model_id(&"a".repeat(512)).unwrap().len(), 512);
        // L3: la longitud es por BYTES: 256×`é` = 512 bytes pasa; 257 no.
        assert!(validated_model_id(&"é".repeat(256)).is_ok(), "512 bytes");
        assert!(validated_model_id(&"é".repeat(257)).is_err(), "514 bytes");
        for invalid in [
            "",
            "   ",
            "a b",
            "a\tb",
            "a\u{1}b",
            "a://b",
            "https://x/y",
            "-x",
            "a\"b",
            "a\\b",
            "a`b",
            "nvidia/\u{202e}evil",
            "a\u{200b}b",
            "a\u{feff}b",
        ] {
            assert!(
                validated_model_id(invalid).is_err(),
                "inválido: {invalid:?}"
            );
        }
        assert!(validated_model_id(&"a".repeat(513)).is_err(), "513 bytes");
        // La guía base/ID se conserva para el caso URL (pin int_ui_wizard).
        let url_line = validated_model_id("a://b").unwrap_err();
        assert!(url_line.contains("separate base and ID"), "{url_line}");
    }

    /// D-UI2: la clave solo se juzga (booleano, sin devolverla): trim, no
    /// vacía, sin whitespace ni control interior tras el trim.
    #[test]
    fn api_key_validation_follows_d_ui2() {
        for valid in ["sk-test", " sk-test-123 ", "a.b:c_d-e"] {
            assert!(is_valid_api_key(valid), "válida: {valid:?}");
        }
        for invalid in [
            "",
            "   ",
            "sk test",
            "sk\ttest",
            "sk\u{1}test",
            "sk\u{7f}test",
        ] {
            assert!(!is_valid_api_key(invalid), "inválida: {invalid:?}");
        }
    }

    /// D-PROBE: la línea de log es solo-host (autoridad pelada, sin path ni
    /// userinfo defensivo) o el texto fijo sin base; jamás lleva la clave.
    #[test]
    fn probe_host_line_is_host_only() {
        assert_eq!(
            probe_host_line(Some("https://api.example.com/v1")),
            "POST api.example.com/embeddings — 1 call (probe)"
        );
        assert_eq!(
            probe_host_line(Some("https://api.example.com:8443/v2")),
            "POST api.example.com:8443/embeddings — 1 call (probe)"
        );
        assert_eq!(
            probe_host_line(Some("http://localhost:8000/v1")),
            "POST localhost:8000/embeddings — 1 call (probe)"
        );
        assert_eq!(
            probe_host_line(Some("https://user@api.example.com/v1")),
            "POST api.example.com/embeddings — 1 call (probe)",
            "userinfo defensivo fuera aunque la base validada no lo trae"
        );
        assert_eq!(probe_host_line(None), "embed-probe via venv — 1 call");
    }

    /// D-UI1: el cuerpo de V-12 no lleva etiquetas de campo ni líneas falsas
    /// «▶️ Type…»; solo ficheros a tocar + aviso de clave (600/gitignored).
    #[test]
    fn api_screen_body_has_no_fake_field_prompts() {
        let view = HomeView {
            spec: crate::domain::menu_spec(crate::domain::installed_state(None, "0.1.0-beta.22")),
            wizard: "0.1.0-beta.22".to_string(),
            installed: None,
            embedder: crate::application::EmbedderPresence::None,
            embedder_detail: "not configured".to_string(),
            vault: "/tmp/tepochcalli-vault".to_string(),
        };
        let rendered = api_screen(&view, &[".tepochcalli/tepochcalli.toml"]).render();
        for forbidden in [
            "▶️ Type",
            "Provider base URL",
            "Enter your OpenAI API model ID",
            "API Key:",
        ] {
            assert!(
                !rendered.contains(forbidden),
                "sin `{forbidden}` en V-12:\n{rendered}"
            );
        }
        for expected in [".tepochcalli/tepochcalli.toml", "600", "gitignored"] {
            assert!(
                rendered.contains(expected),
                "falta `{expected}`:\n{rendered}"
            );
        }
    }
}
