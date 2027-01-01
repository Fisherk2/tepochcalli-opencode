//! R-offline-1 (T13): which endpoint should `install`/`update` reach before
//! its first write. Pure decision: the polling is done by the `HttpClient`
//! adapter.

/// `install`/`update` network preflight endpoint. `None` = local payload
/// (the one embedded in the default wheel, or `--payload`): I1 does not
/// touch the network on that branch. Only the `--payload-url` override is
/// polled.
#[must_use]
pub fn payload_endpoint(payload_dir: Option<&str>, payload_url: Option<&str>) -> Option<String> {
    match (payload_dir, payload_url) {
        // Conflict already rejected as use (`validate_payload_flags`): no probe.
        (Some(_), Some(_)) => None,
        (_, Some(url)) => Some(url.to_string()),
        // `--payload` local or embedded by default: without sidecar,
        // without asset and without GET to Releases.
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
            "the payload travels in the wheel: neither sidecar nor asset over the network"
        );
    }

    /// `validate_payload_flags` already rejects it as usage; defensive ⇒ no probe.
    #[test]
    fn conflicting_flags_probe_nothing() {
        assert_eq!(
            payload_endpoint(Some("/tmp/payload"), Some("https://override.test/p")),
            None
        );
    }
}
