"""T11: `list_formats` handler — the real catalog, with no engine nor converter (unit).

Sources of truth:

* tasks/todo.md T11 AC (a)-(c) — `{formats, count, notes}` of the catalog, < 200
tokens with `budget`'s estimator, and the note says there is NO OCR.
* specs/spec-markitdown.md §Catalog — 13 extensions verified against
`markitdown==0.1.9`; `.doc`/`.ppt` out because the package carries no legacy
converter (promising them would be a late failure, at conversion time).
* specs/spec-mcp-server.md §Budget — `list_formats` is cheap by
construction: curated data, no I/O.

The handler does NOT import `markitdown` (architecture test): it reads `formats.py`.
Each extension's real conversion is tied in
`tests/integration/test_mcp_list_formats.py` (AC d).
"""

from __future__ import annotations

import json

from tepochcalli_mcp import budget, formats
from tepochcalli_mcp.tools import list_formats as handler


def test_payload_is_exactly_formats_count_and_notes_in_that_order() -> None:
    """Three keys, in that order: the agent receives nothing else (AC a)."""
    payload = handler.list_formats()

    assert list(payload) == ["formats", "count", "notes"]
    published = payload["formats"]
    assert isinstance(published, list)
    assert published == list(formats.SUPPORTED_FORMATS)
    assert payload["count"] == len(published) == 13
    assert payload["notes"] == formats.NOTES


def test_notes_explain_the_two_limits_the_agent_must_not_promise() -> None:
    """No OCR and no legacy `.doc`/`.ppt`, with the exact reason (AC c)."""
    notes = str(handler.list_formats()["notes"])

    assert "OCR" in notes
    assert ".doc" in notes and ".ppt" in notes
    assert "markitdown 0.1.9" in notes
    assert "legacy" in notes


def test_response_fits_the_two_hundred_token_budget() -> None:
    """The `budget`'s `chars/4 + 25` < 200: the catalog does not inflate the conversation (AC b)."""
    text = json.dumps(handler.list_formats(), ensure_ascii=False)

    assert budget.estimate_tokens(text) < 200
