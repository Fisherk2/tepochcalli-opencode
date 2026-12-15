//! Pantalla V-12 y su bucle de captura/probe (extraído de `ui_wizard` en el
//! corrector beta.17, I6: extracción mecánica sin cambio de comportamiento).
//! `plan_input` delega aquí la rama ExternalApi; el `Select` final
//! Accept/Cancel sigue siendo de `plan_input`, como el de V-11.

use std::path::Path;

use crate::adapters::ui_screen::{Decoration, Screen, KEYS_MENU};
use crate::adapters::ui_wizard::{base, scopes_lines};
use crate::adapters::StdCommandRunner;
use crate::application::embedder_menu::preselect_external_model;
use crate::application::{probe_api_model, ApiProbeOutcome, HomeView, LastProbe};
use crate::domain::failure::note_secrets;
use crate::domain::WizardError;
use crate::ports::{HostProbe, HttpClient, Ui};

/// V-12 (beta.17): URL base opcional + ID + clave secreta, con los ficheros
/// a tocar al frente y el destino de la clave visible. Los ejemplos de texto
/// (base Go, `qwen3-embedding-8b`) ayudan sin pre-rellenar nada (ADR-020).
#[must_use]
pub fn api_screen(view: &HomeView, scopes: &[&str]) -> Screen {
    let mut body = scopes_lines(scopes);
    body.push_str(
        "\nProvider base URL (optional, e.g. https://opencode.ai/inference/go/openai/v1 \
         — without /embeddings):\n\n\
         ▶️ Type the base URL (leave empty for the provider default)\n\n\
         Enter your OpenAI API model ID (e.g. qwen3-embedding-8b):\n\n\
         ▶️ Type the model ID\n\n\
         API Key:\n\n\
         ▶️ Type the key (it is not shown on screen)\n\n\
         ⚠️ Only embedding-dedicated models are accepted. Your key is stored in \
         `.tepochcalli/tepochcalli.toml` (mode 600 and gitignored).\n",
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
/// fuera) o la línea de error que se repinta antes de re-pedir. Parser manual
/// mínimo: el crate no depende de un parser de URLs y no se añade ninguno.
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
    let loopback = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1";
    // Espejo del loader Python (`urlparse`): el esquema es case-insensitive.
    let https = scheme.eq_ignore_ascii_case("https");
    let http_loopback = scheme.eq_ignore_ascii_case("http") && loopback;
    if !https && !http_loopback {
        return Err(INVALID);
    }
    Ok(Some(base.to_string()))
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
        // V-12 beta.17: base opcional → ID → clave. Base o ID
        // inválidos repintan la pantalla con la línea de error y
        // re-piden (patrón del bucle de V-11); Esc sigue cancelando
        // vía el puerto. ID o clave vacíos abortan como siempre.
        let api_base = loop {
            let raw = ui.input("Provider base URL (optional)", None)?;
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
            let raw = ui.input("Embedding model ID of your API", None)?;
            let id = raw.trim();
            if !id.contains("://") {
                break id.to_string();
            }
            let mut retry = screen.clone();
            retry.body.push_str(
                "\n⚠️ Invalid model ID: it looks like a URL — separate base and ID \
                 (the URL goes in the base field).\n",
            );
            ui.screen_panel(&retry.render());
        };
        let key = ui.input_secret("API Key")?;
        if id.trim().is_empty() || key.trim().is_empty() {
            return Err(WizardError::UserAborted);
        }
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
        match probe_api_model(
            http,
            &proc,
            vault_path,
            id.trim(),
            api_base.as_deref(),
            key.trim(),
        ) {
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
        ] {
            assert!(validated_api_base(valid).is_ok(), "válida: {valid:?}");
        }
        assert_eq!(validated_api_base("").unwrap(), None);
        assert_eq!(
            validated_api_base(" https://x/v1/ ").unwrap().as_deref(),
            Some("https://x/v1")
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
}
