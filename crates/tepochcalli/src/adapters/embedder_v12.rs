//! Pantalla V-12 y su bucle de captura/probe (extraído de `ui_wizard` en el
//! corrector beta.17, I6: extracción mecánica sin cambio de comportamiento).
//! `plan_input` delega aquí la rama ExternalApi; el `Select` final
//! Accept/Cancel sigue siendo de `plan_input`, como el de V-11.

use std::path::Path;

use crate::adapters::ui_screen::{Decoration, Screen, KEYS_MENU};
use crate::adapters::ui_wizard::{base, progress_screen, scopes_lines};
use crate::adapters::StdCommandRunner;
use crate::application::embedder_menu::preselect_external_model;
use crate::application::{probe_api_model, ApiProbeOutcome, HomeView, LastProbe};
use crate::domain::failure::note_secrets;
use crate::domain::{CancelToken, WizardError};
use crate::ports::{emit_log, HostProbe, HttpClient, ProgressSpec, Ui};

/// V-12 (beta.18, D-UI1): cuerpo = ficheros a tocar + aviso de la clave
/// únicamente. Sin etiquetas de campo ni líneas falsas «▶️ Type…»: cada
/// campo llega UNA vez, en orden base→ID→clave, con el prompt de `dialoguer`
/// llevando etiqueta+ejemplo+ayuda (ver `plan_v12_input`).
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

/// Valida la base de V-12 (beta.17, spec-installer-wizard §Enmienda beta.17):
/// vacío ⇒ `Ok(None)`; si no, `https` obligatoria (salvo `http` en loopback
/// `localhost`/`127.0.0.1`/`::1`), sin userinfo, query ni fragment y sin el
/// sufijo `/embeddings`. Devuelve la URL recortada (espacios y `/` final
/// fuera, esquema en minúsculas) o la línea de error que se repinta antes de
/// re-pedir. Corrector de seguridad L1: ASCII total (espejo del loader
/// Python); host por etiquetas `[A-Za-z0-9-]` no vacías (IPv6 con corchetes
/// exento); path sin `" \ < > { } | ^ \`` ni `%` (`_`/`~`/`.`/`-` quedan).
/// Parser manual mínimo: el crate no depende de un parser de URLs.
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
    // L1(b): etiquetas de host no vacías de `[A-Za-z0-9-]` (el IPv6 entre
    // corchetes conserva su validez; `127.0.0.1` pasa: etiquetas numéricas).
    let bracketed = authority.starts_with('[');
    if !bracketed
        && !host.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    {
        return Err(INVALID);
    }
    // L1(c): charset del path tras la autoridad (sin `%`: nada de escapes
    // que el loader Python no vería igual).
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
    // Espejo del loader Python (`urlparse`): el esquema es case-insensitive.
    let https = scheme.eq_ignore_ascii_case("https");
    let http_loopback = scheme.eq_ignore_ascii_case("http") && loopback;
    if !https && !http_loopback {
        return Err(INVALID);
    }
    // Info: esquema normalizado a minúsculas al guardar; el resto verbatim.
    Ok(Some(format!("{}://{rest}", scheme.to_ascii_lowercase())))
}

/// Sanitiza el ID de modelo de V-12 (beta.18, D-UI2; corrector L3): trim; no
/// vacío; sin whitespace/control ni formato Cf (bidi/ZWSP) interior; sin
/// `://`, `"`, `\` ni backtick; sin `-` inicial; ≤512 BYTES (denylist
/// deliberada, ADR-020). Error estático, sin eco.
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

/// ¿La clave capturada es utilizable (beta.18, D-UI2)? Booleano a propósito:
/// trim, no vacía, sin control ni whitespace interior — jamás devuelve la clave.
fn is_valid_api_key(raw: &str) -> bool {
    let key = raw.trim();
    !key.is_empty() && !key.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

/// Línea SOLO-HOST del probe (beta.18, D-PROBE): autoridad pelada de la base
/// ya validada (sin esquema/path/userinfo/clave); sin base, texto fijo del venv.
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

/// A11y-I2: cláusula accionable por causa cerrada del probe (F1.5); el token
/// viaja entre paréntesis y la frase dice qué corregir, sin genéricos.
fn probe_failure_clause(cause: &str) -> &'static str {
    match cause {
        "auth" => "check the API key",
        "not_found" | "bad_request" => "check the base URL and model ID",
        "rate_limited" => "wait and retry",
        _ => "check the connection and retry",
    }
}

/// Rama ExternalApi de `plan_input` (V-12): captura base→ID→clave con
/// repintado ante inválidos, selección manual del probe (espejo de la puerta
/// V-20: default Skip, Esc aborta vía el puerto) y preselección en el buzón
/// al salir por éxito, skip o no-disponible. Un probe ejecutado y fallido
/// nunca preselecciona: el bucle vuelve a capturar con el error retenido en
/// la pantalla base (A11y-I1). El Accept/Cancel final lo hace `plan_input`.
pub(crate) fn plan_v12_input(
    ui: &dyn Ui,
    view: &HomeView,
    scopes: &[&str],
    http: &dyn HttpClient,
    host: &dyn HostProbe,
) -> Result<(), WizardError> {
    // F1.3: tras capturar y validar los campos, el usuario elige
    // «Test embedded model?» (espejo de la puerta V-20: default
    // Skip, Esc aborta vía el puerto, nunca se salta a escondidas).
    // Solo si elige Test hay exactamente UNA llamada; si falla, se
    // vuelve a V-12 a corregir SIN preseleccionar nada (cero config
    // escrita desde esta rama). Skip o no-disponible guardan con el
    // aviso «configuration untested» en esta misma pantalla.
    let proc = StdCommandRunner;
    let vault_path = Path::new(&view.vault);
    // A11y-I1: la pantalla vive FUERA del bucle — tras un probe
    // fallido se reutiliza como base (con su línea de error) en vez
    // de recrearla limpia, que `clear_screen` borraría al instante.
    let mut screen = api_screen(view, scopes);
    let (api_base, id, key, last_probe) = loop {
        ui.screen_panel(&screen.render());
        // V-12 beta.18 (D-UI1/D-UI2): base opcional → ID → clave, UN prompt
        // por campo con etiqueta+ejemplo+ayuda. Inválido o vacío repinta la
        // MISMA pantalla base con línea ⚠️ estática (sin eco de lo tecleado,
        // jamás de la clave) y re-pide el mismo prompt; Esc sigue cancelando
        // vía el puerto. El vacío ya no aborta en silencio.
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
        // L2: la clave recién capturada entra en el registro del
        // scrubber ANTES del probe, para que log y paneles la tapen
        // aunque un stderr ajeno la repita.
        note_secrets(&[key.trim()]);
        let want_test = ui.select(
            "Test embedded model? (Enter = Skip, Esc = exit)",
            &["Skip", "Test embedded model"],
            0,
        )? == 1;
        // S8: solo el éxito ejecutado deja evidencia; skip, no
        // disponible o fallo (que re-pide) viajan con `None`.
        let mut last_probe: Option<LastProbe> = None;
        if !want_test {
            screen
                .body
                .push_str("\n⚠️ Configuration untested (probe skipped by you).\n");
            break (api_base, id, key, last_probe);
        }
        // D-PROBE (beta.18): la única llamada corre dentro de una pantalla
        // de operación estilo V-13 (spinner+barra, banner/stage, 1 hito) —
        // espejo del spec de `run_change_stages` (application/embedder_stages.rs,
        // donde la gate V-20 corre anidada). La línea de log inicial es
        // SOLO-HOST, sin clave ni userinfo.
        let spec = ProgressSpec {
            title: "Testing embedded model".to_string(),
            steps: 1,
            eta: None,
            stage: Some("C"),
            header: Some(progress_screen(view, "🟣 Change Embedder 🟣", scopes).render()),
            banner: "Testing embedded model",
        };
        // shortcut: los llamadores de `plan_input` no enhebran un CancelToken
        // real (el de cli/home es local y no llega aquí); el probe está
        // acotado por PROBE_HTTP_TIMEOUT (30 s) / timeout del subproceso.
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
                // A11y-I1/I2: la línea de error queda EN la pantalla
                // base del bucle (la siguiente iteración la repinta
                // retenida, no limpia) y nombra la acción por causa.
                screen.body.push_str(&format!(
                    "\n⚠️ Probe failed ({cause}): {}.\n",
                    probe_failure_clause(cause)
                ));
                ui.screen_panel(&screen.render());
            }
        }
    };
    // Un proveedor API no descarga pesos locales: la línea va
    // integrada en esta misma pantalla repintada (sin panel aparte).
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
            spec: crate::domain::menu_spec(crate::domain::installed_state(None, "0.1.0-beta.21")),
            wizard: "0.1.0-beta.21".to_string(),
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
