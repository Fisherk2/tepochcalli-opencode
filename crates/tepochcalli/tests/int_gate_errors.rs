//! T18: the `embed-check` verdict preserves its real cause (code and
//! detail of the JSON) and stops appropriating `ModelInvalid`, which belongs to the
//! HuggingFace tag pre-filter (route 3). No network nor binary: the gate contract
//! is tested in the parsing and in the text the panel later sees.

use tepochcalli::application::flow_contract::{parse_gate, take_gate_cause, GateCause};
use tepochcalli::domain::WizardError;

/// Rejected gate with the cause the flow emits today (`__main__.py:135`).
fn gate_failure(code: &str, detail: &str) -> String {
    format!("{{\"ok\":false,\"error_code\":\"{code}\",\"detail\":\"{detail}\"}}")
}

#[test]
fn int_gate_errors_preserve_code_and_detail_without_truncation() {
    let detail = "cuda error: no kernel image is available for execution on the device (sm_90)";
    let body = gate_failure("E_MODEL_LOAD_FAILED", detail);
    let err = parse_gate(&body).expect_err("a rejected gate must fail");
    assert_eq!(err, WizardError::ModelLoadFailed, "causa tipada nueva");

    let cause = take_gate_cause().expect("the carrier must survive the parsing");
    assert_eq!(cause.error, err);
    assert_eq!(cause.error_code.as_deref(), Some("E_MODEL_LOAD_FAILED"));
    assert_eq!(
        cause.detail.as_deref(),
        Some(detail),
        "with no detail truncation"
    );
    assert!(
        cause.context().contains(detail),
        "the detail reaches the panel context: {}",
        cause.context()
    );
    // The carrier is consumed only once: no later panel inherits the cause.
    assert!(take_gate_cause().is_none());
}

#[test]
fn int_gate_errors_network_and_load_have_distinct_panel_codes() {
    // Network failure at spawn: there is no JSON, the typed error travels as-is.
    let net = GateCause::from(WizardError::NetDownload);
    let load_body = gate_failure("E_MODEL_LOAD_FAILED", "cuda: device not ready");
    parse_gate(&load_body).expect_err("gate rechazado");
    let load = take_gate_cause().expect("gate carrier");

    assert_ne!(net.error.exit_code(), load.error.exit_code());
    assert_ne!(
        net.context(),
        load.context(),
        "panel and log distinguish the cause"
    );
    assert!(
        load.context().contains("E_MODEL_LOAD_FAILED"),
        "the flow code appears in the panel: {}",
        load.context()
    );
    assert!(net.context().contains("download failed"));
}

#[test]
fn int_gate_errors_no_network_failure_is_model_invalid() {
    for code in ["E_MODEL_LOAD_FAILED", "E_NETWORK_ERROR", "E_MODEL_INVALID"] {
        let body = gate_failure(code, "detalle de carga");
        let err = parse_gate(&body).expect_err("gate rechazado");
        assert_ne!(
            err,
            WizardError::ModelInvalid,
            "an `ok:false` of the gate is never the pre-filter: {code}"
        );
        let cause = take_gate_cause().expect("gate carrier");
        assert!(
            !cause.context().contains("not an embedding model"),
            "the panel cannot lie about the cause: {}",
            cause.context()
        );
    }
}

#[test]
fn int_gate_errors_unknown_or_absent_code_falls_back_to_load_failed() {
    // New codes (or their absence) cannot fall into the HF pre-filter: the
    // typed fallback is `ModelLoadFailed`, with or without a cause carrier.
    for body in [
        "{\"ok\":false,\"error_code\":\"E_FUTURO\",\"detail\":\"causa imprevista\"}",
        "{\"ok\":false,\"detail\":\"sin código\"}",
    ] {
        let err = parse_gate(body).expect_err("gate rechazado");
        assert_eq!(err, WizardError::ModelLoadFailed, "fallback: {body}");
        assert_ne!(err, WizardError::ModelInvalid, "never the pre-filter");
        let cause = take_gate_cause().expect("gate carrier");
        assert_eq!(cause.error, WizardError::ModelLoadFailed);
    }
}

#[test]
fn int_gate_errors_garbled_gate_is_phase_failed_without_carrier() {
    let err = parse_gate("not json at all").expect_err("gate ilegible");
    assert_eq!(err, WizardError::PhaseFailed);
    assert!(
        take_gate_cause().is_none(),
        "a broken gate has no verdict to carry"
    );
}
