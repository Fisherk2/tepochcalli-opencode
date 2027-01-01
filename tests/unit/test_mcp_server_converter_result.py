"""W-10 (5-axis review): `serialize_budget` ONLY packs success payloads.

ADR-009's frozen shape is the shape of a SUMMARY (5 keys). An error payload
passing through `summary.serialize_budget` would gain a phantom `preview: ""` and
`truncated: true` — keys that do not exist in the error taxonomy.
The `_converter_result` helper of `server.py` separates the two paths;
`json_result` (pattern of `tools/__init__.py`) carries the implicit `is_error`.
"""

from __future__ import annotations

import json

from tepochcalli_mcp import server, summary

_LONG_ERROR: dict[str, object] = {
    "error": {
        "code": "VALIDATION_ERROR",
        "message": "m" * 2000,
        "details": None,
    }
}
"""LEGITIMATE error over 1400 serialized chars: the case adding phantoms."""


def test_error_payload_travels_untouched_without_phantom_keys() -> None:
    """Long error ⇒ exact dialect keys and NEVER foreign `preview`/`truncated`."""
    result = server._converter_result(_LONG_ERROR)

    assert result.is_error is True
    text = result.content[0].text
    assert json.loads(text) == _LONG_ERROR, 'no phantom `preview: ""` nor `truncated`'
    assert "preview" not in text and "truncated" not in text


def test_success_payload_keeps_the_budgetized_shape() -> None:
    """Success ⇒ EXACTLY the previously budgeted summary (zero shape change)."""
    oversized = {
        "written_to": "00-resources/a.md",
        "source_uri": "documentos/a.docx",
        "bytes": 6,
        "chars": 6,
        "preview": "p" * 3000,
    }
    result = server._converter_result(oversized)

    assert result.is_error is False
    assert json.loads(result.content[0].text) == json.loads(summary.serialize_budget(oversized))
