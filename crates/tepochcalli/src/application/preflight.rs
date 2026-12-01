//! R-offline-1 (T13): qué endpoint debe alcanzar `install`/`update` antes de
//! su primer write. Decisión pura: el sondeo lo hace el adapter `HttpClient`.

/// Endpoint del preflight de red de `install`/`update`. `None` = payload
/// local (el embebido en la rueda por defecto, o `--payload`): F3 no toca la
/// red en esa rama. Solo el override `--payload-url` se sondea.
#[must_use]
pub fn payload_endpoint(payload_dir: Option<&str>, payload_url: Option<&str>) -> Option<String> {
    match (payload_dir, payload_url) {
        // Conflicto ya rechazado como uso (`validate_payload_flags`): sin sonda.
        (Some(_), Some(_)) => None,
        (_, Some(url)) => Some(url.to_string()),
        // `--payload` local o embebido por defecto: sin sidecar, sin asset
        // y sin GET a Releases.
        (Some(_), None) | (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::payload_endpoint;

    #[test]
    fn override_url_wins() {
        assert_eq!(
            payload_endpoint(None, Some("https://override.test/p.tar.gz")),
            Some("https://override.test/p.tar.gz".to_string())
        );
    }

    #[test]
    fn local_payload_needs_no_network() {
        assert_eq!(payload_endpoint(Some("/tmp/payload"), None), None);
    }

    #[test]
    fn embedded_default_probes_nothing() {
        assert_eq!(
            payload_endpoint(None, None),
            None,
            "el payload viaja en la rueda: ni sidecar ni asset por red"
        );
    }

    /// `validate_payload_flags` ya lo rechaza como uso; defensivo ⇒ sin sonda.
    #[test]
    fn conflicting_flags_probe_nothing() {
        assert_eq!(
            payload_endpoint(Some("/tmp/payload"), Some("https://override.test/p")),
            None
        );
    }
}
