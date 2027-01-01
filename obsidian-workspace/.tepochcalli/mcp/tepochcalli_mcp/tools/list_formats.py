"""`list_formats` handler: publishes the REAL catalog of the converter (T11).

The agent does not guess extensions or promise formats that would fail: the tool reads
the catalog of `formats.py` (pure data) and returns `{formats, count, notes}`.
`count` is DERIVED from the tuple —never written by hand: a catalog that grows
without updating the counter would be a silent lie— and `notes` declares the
two limits the agent must respect: there is no OCR and `.doc`/`.ppt` stay
out because `markitdown 0.1.9` ships no legacy converter (spec-markitdown
§Catalog; promising them would fail at conversion time, not in `list_formats`).

No seams and no `markitdown` (architecture test): it is curated data, not a
call to the extractor. The response stays < 200 tokens with the `budget`
estimator (`chars/4 + 25`); if the note grew, shorten the note — never the
catalog.
"""

from __future__ import annotations

from tepochcalli_mcp import formats


def list_formats() -> dict[str, object]:
    """Publish `{formats, count, notes}` in that order: the catalog as published (AC a)."""
    return {
        "formats": list(formats.SUPPORTED_FORMATS),
        "count": len(formats.SUPPORTED_FORMATS),
        "notes": formats.NOTES,
    }
