"""T2: server error taxonomy — canonical payloads, pure domain (plan §5).

Sources of truth:

* tasks/plan.md §5 “Error taxonomy” — legacy `{error:{code,message,details}}`
for `VALIDATION_ERROR`/`INDEX_EMPTY`/`INTERNAL`; `E_*` dialect
`{error:{code,message,fix_hint}}` (+ `details.legacy_code` in
`E_MODEL_MISMATCH`, spec-mcp-server §Structured error codes).
* specs/spec-mcp-server.md §Error handling — “never free text”: the payload
IS the JSON that travels in `content[0].text`.

Key order is asserted with `list(...)`: on the wire the order is part of the
frozen contract (Hyrum, ADR-005). These tests do NOT import infrastructure —
`errors.py` is pure server domain (extended architecture test).
"""

from __future__ import annotations

import json

import pytest
from tepochcalli_mcp import errors


def test_validation_error_uses_the_legacy_shape_with_exact_key_order() -> None:
    """`VALIDATION_ERROR` → `{error:{code,message,details}}` (legacy, plan §5)."""
    payload = errors.validation_error("top_k debe estar en [1,20]; recibido: 21")

    assert list(payload) == ["error"]
    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "VALIDATION_ERROR"
    assert error["message"] == "top_k debe estar en [1,20]; recibido: 21"
    assert error["details"] is None


def test_validation_error_carries_structured_details_when_provided() -> None:
    """The legacy `details` accepts structure (the rejected args), typed object."""
    payload = errors.validation_error("subdir inválido", details={"subdir": "../secreto"})

    assert payload["error"]["details"] == {"subdir": "../secreto"}


def test_index_empty_uses_the_spec_message_and_legacy_shape() -> None:
    """`INDEX_EMPTY` → legacy with the textual message of spec-mcp-server §errors."""
    payload = errors.index_empty()

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INDEX_EMPTY"
    assert error["message"] == "The index does not exist; run index_refresh()."
    assert error["details"] is None


def test_model_mismatch_is_e_dialect_with_legacy_alias_in_details() -> None:
    """`E_MODEL_MISMATCH` → `E_*` dialect + `details.legacy_code = INDEX_STALE_MODEL`.

    spec-mcp-server §Codes: `code` = `E_MODEL_MISMATCH` (term D7.3) and the
    inherited alias travels in `details.legacy_code` — both names in the payload.
    """
    payload = errors.model_mismatch(
        index_models={"modelo-viejo"},
        expected="paraphrase-multilingual-MiniLM-L12-v2",
    )

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert "modelo-viejo" in error["message"]
    assert "paraphrase-multilingual-MiniLM-L12-v2" in error["message"]
    assert error["fix_hint"]  # the exact fix, actionable (D7.3)
    assert list(error["details"]) == ["legacy_code"]
    assert error["details"]["legacy_code"] == "INDEX_STALE_MODEL"


def test_internal_never_leaks_stack_traces() -> None:
    """`INTERNAL` → legacy; the message must not contain a traceback or free text."""
    payload = errors.internal()

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INTERNAL"
    assert "Traceback" not in error["message"]
    assert error["details"] is None


def test_no_embedder_uses_the_e_dialect_shape_with_exact_fix_hint() -> None:
    """`E_NO_EMBEDDER` (T3) → `E_*` dialect `{code,message,fix_hint}`, WITHOUT `details`.

    The `fix_hint` is the exact text of spec-mcp-server §rag_status for the
    `degraded` state (D7.3): the actionable fix, not a raw error.
    """
    payload = errors.no_embedder()

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_NO_EMBEDDER"
    assert isinstance(error["message"], str) and error["message"]
    assert error["fix_hint"] == ("Run `uvx tepochcalli config embedder` and then `index_refresh()`")


# --- beta.26 T04: E_INSUFFICIENT_VRAM (spec-model-lifecycle §Error code) ---------------


def test_insufficient_vram_is_e_dialect_with_verbatim_texts_and_key_order() -> None:
    """`E_INSUFFICIENT_VRAM`: verbatim message/`fix_hint`, key order at both levels."""
    payload = errors.insufficient_vram("out_of_memory", 74, 2450)

    assert list(payload) == ["error"]
    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["message"] == "Insufficient GPU memory to load the configured embedding model."
    assert error["fix_hint"] == (
        "Free GPU memory (close other GPU applications), choose a smaller embedding "
        'model, or set device = "cpu" in .tepochcalli/tepochcalli.toml.'
    )
    assert error["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM
    assert list(error["details"]) == ["cause", "free_mib", "required_mib"]
    assert error["details"] == {"cause": "out_of_memory", "free_mib": 74, "required_mib": 2450}
    assert isinstance(error["details"]["free_mib"], int)
    assert isinstance(error["details"]["required_mib"], int)
    assert json.loads(json.dumps(payload, ensure_ascii=False)) == payload


def test_insufficient_vram_accepts_the_device_unavailable_cause() -> None:
    """`device_unavailable` is the other closed cause of the spec."""
    payload = errors.insufficient_vram("device_unavailable", 0, 1765)

    assert payload["error"]["details"] == {
        "cause": "device_unavailable",
        "free_mib": 0,
        "required_mib": 1765,
    }


def test_insufficient_vram_rejects_an_unknown_cause() -> None:
    """Closed set: an unknown cause is a programmer error (`ValueError`), never fabricated."""
    with pytest.raises(ValueError, match="cause"):
        errors.insufficient_vram("boom", 1, 2)


def test_payloads_are_json_serializable_without_ascii_escaping() -> None:
    """Every payload survives `json.dumps(ensure_ascii=False)` (the contract medium)."""
    for payload in (
        errors.validation_error("query vacía: se exige una consulta no vacía"),
        errors.index_empty(),
        errors.model_mismatch({"miniatura-ñ"}, "modelo-actual-日"),
        errors.internal(),
    ):
        round_trip = json.loads(json.dumps(payload, ensure_ascii=False))
        assert round_trip == payload


# --- add_source legacy payloads (T5) -------------------------------------------------------


def test_source_unreachable_is_legacy_shape_with_the_literal_guide() -> None:
    """`SOURCE_UNREACHABLE` (T5) → legacy; the message carries the LITERAL spec guide.

    spec-markitdown §Fallback chain step 3: «guárdalo manualmente en
    00-resources/ y ejecuta index_refresh» — the agent must be able to report the
    action, not the raw error.
    """
    payload = errors.source_unreachable("https://example.org/x.docx")

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "SOURCE_UNREACHABLE"
    assert "https://example.org/x.docx" in error["message"]
    assert "00-resources/" in error["message"]
    assert "index_refresh" in error["message"]
    assert error["details"] is None


def test_source_unreachable_carries_the_cause_type_in_details() -> None:
    """The cause type travels in `details` (no traceback): actionable and safe."""
    payload = errors.source_unreachable("file:///vault/x.bin", cause="UnsupportedFormatException")

    error = payload["error"]
    assert error["details"] == {"cause": "UnsupportedFormatException"}


def test_source_unreachable_redacts_credentialed_uri() -> None:
    """Review Phase 2 (axis 4): the payload NEVER echoes URI credentials (userinfo)."""
    payload = errors.source_unreachable("https://user:clave-secreta@example.org/x.docx")

    message = payload["error"]["message"]  # type: ignore[index]
    assert "clave-secreta" not in message and "user:" not in message
    assert "//***@" in message
    assert "***@example.org/x.docx" in message, "the redaction only strips userinfo"


def test_engine_locked_is_legacy_shape_with_retry_guide() -> None:
    """`ENGINE_LOCKED` (T5) → legacy with `details` and the guide “retry in seconds”."""
    payload = errors.engine_locked(details={"written_to": "00-resources/_inbox/x.md"})

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "ENGINE_LOCKED"
    assert "seconds" in error["message"]
    assert "index_refresh" in error["message"]
    assert error["details"] == {"written_to": "00-resources/_inbox/x.md"}


# --- T6: the three remaining E_* — the dialect is complete 5/5 -------------------------------


def test_api_auth_uses_the_e_dialect_and_names_only_the_env_variable() -> None:
    """`E_API_AUTH` (T6): `{code,message,fix_hint}`; the message names the ENV VAR, not the key.

    The constructor receives ONLY the `env_name_api_key` name — a bait value cannot
    appear in the payload because it is not even passed to it.
    """
    payload = errors.api_auth("TEPOCHCALLI_EMBED_API_KEY")

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_API_AUTH"
    assert "TEPOCHCALLI_EMBED_API_KEY" in error["message"], "names WHICH key (actionable)"
    assert error["fix_hint"] == errors.FIX_API_AUTH
    assert "sk-" not in json.dumps(payload), "never a key value in the payload"


def test_api_auth_fix_hint_is_the_spec_literal() -> None:
    """`FIX_API_AUTH` is the literal text of spec-mcp-server §Codes (`E_API_AUTH`)."""
    assert errors.FIX_API_AUTH == (
        "Run `uvx tepochcalli config embedder` and re-enter the key; the key is never logged"
    )


def test_model_invalid_uses_the_e_dialect_with_actionable_fix() -> None:
    """`E_MODEL_INVALID` (T6): non-materializable model — actionable fix, no details."""
    payload = errors.model_invalid()

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_MODEL_INVALID"
    assert error["fix_hint"] == errors.FIX_MODEL_INVALID
    assert "index_refresh()" in error["fix_hint"], "the primary remedy is the MCP tool"
    assert "reindex --confirm" not in error["fix_hint"], "no fix_hint orders the bare CLI"


def test_offline_no_cache_uses_the_e_dialect_with_actionable_fix() -> None:
    """`E_OFFLINE_NO_CACHE` (T6): offline with no cache — spec §Edge-case matrix guide."""
    payload = errors.offline_no_cache()

    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_OFFLINE_NO_CACHE"
    assert error["fix_hint"] == errors.FIX_OFFLINE_NO_CACHE
    assert "offline" in error["fix_hint"].lower()


# --- T7: the OCR guide travels without changing the payload shape ------------------------


def test_source_unreachable_accepts_the_ocr_guide_without_changing_the_shape() -> None:
    """T7 AC (g): `guide=` replaces the default guide; the shape remains the legacy one.

    The converter uses it when the document exists and is of the requested type but has
    no text layer (D39: `SOURCE_UNREACHABLE` without inventing a new code).
    """
    payload = errors.source_unreachable("00-resources/escaneado.pdf", guide=errors.GUIDE_OCR)

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "SOURCE_UNREACHABLE"
    assert error["details"] is None
    assert errors.GUIDE_OCR in error["message"]
    assert errors.GUIDE_MANUAL_SAVE not in error["message"], "the default guide is replaced"
    assert "OCR" in error["message"]
