"""Result packaging: canonical payload dict → `CallToolResult` (T2).

This module IS the SDK boundary: here `mcp.types` is imported (T2 decision
documented in `tests/unit/test_architecture.py`). `errors.py` returns pure dicts
— the handler serializes and THIS module wraps them in the
explicit `CallToolResult` anchored by the T1 spike: `ToolError` puts free text in
and would leave `structured_content = None` (plan §3 “major omen”, finding H4), which
would break the `content[0].text` contract = canonical JSON (spec-mcp-server
§Error handling: “never free text”).
"""

from __future__ import annotations

import json

from mcp.types import CallToolResult, TextContent


def json_result(payload: dict[str, object]) -> CallToolResult:
    """Canonical JSON in `content[0].text`; a payload with an `error` key travels with `is_error`.

    `ensure_ascii=False` preserves ES/EN/multibyte text as-is (CJK quotes and
    chunks without escapes); the dict key order —that of the contract— is
    preserved in the dumps (Python 3.7+). The Python field is `is_error` and travels
    on the wire as `isError` (alias of `mcp_types`, T1 spike).
    """
    return json_text_result(json.dumps(payload, ensure_ascii=False), is_error="error" in payload)


def json_text_result(text: str, *, is_error: bool = False) -> CallToolResult:
    """Package an ALREADY serialized JSON (budget applied) into `content[0].text`.

    Used by the converter: `summary.serialize_budget` decides the trimming of the
    `preview` on the final text, and re-serializing here could change
    the measured size (ADR-009 D36/M3).
    """
    return CallToolResult(content=[TextContent(type="text", text=text)], is_error=is_error)
