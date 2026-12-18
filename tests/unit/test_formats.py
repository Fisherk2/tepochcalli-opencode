"""T7 (D55/D39): the format catalog is pure DATA — no `markitdown`.

Sources of truth:

* tasks/todo.md T7 AC (e) — 13 verified extensions and the “no OCR” note.
* specs/spec-markitdown.md §Catalog — verified against `markitdown==0.1.9` with
extras `[pdf,docx,pptx,xlsx,xls]`: no `.doc`/`.ppt` (no legacy converter),
no `.zip`/`.epub`/`.ipynb`/`.xml`/`.jpg`/`.msg` in v1.
* tasks/plan.md §5.5 — the wire catalog, in that order.

The module does NOT import `markitdown`: the architecture test forbids the
server domain from reaching the converter; the catalog is tied to a real
conversion in the integration test (T11).
"""

from __future__ import annotations

import pytest
from tepochcalli_mcp import formats

EXPECTED = (
    ".pdf",
    ".docx",
    ".pptx",
    ".xlsx",
    ".xls",
    ".html",
    ".htm",
    ".csv",
    ".txt",
    ".md",
    ".markdown",
    ".json",
    ".jsonl",
)
"""The 13 of §5.5's contract, in that order (the wire publishes them so)."""


def test_catalog_has_the_thirteen_verified_extensions() -> None:
    """Exact catalog: not one extension more nor fewer."""
    assert formats.SUPPORTED_FORMATS == EXPECTED
    assert len(formats.SUPPORTED_FORMATS) == 13


@pytest.mark.parametrize("suffix", EXPECTED)
def test_every_catalog_extension_is_supported(suffix: str) -> None:
    """Each catalog extension recognizes itself."""
    assert formats.is_supported(suffix)


@pytest.mark.parametrize("suffix", [".doc", ".ppt", ".zip", ".epub", ".msg", ".ipynb", ".jpg"])
def test_extensions_outside_the_catalog_are_rejected(suffix: str) -> None:
    """What markitdown 0.1.9 does not convert (or v1 does not admit) stays out."""
    assert not formats.is_supported(suffix)


def test_suffix_matching_is_case_insensitive_and_tolerates_a_missing_dot() -> None:
    """The agent writes `PDF`, `pdf` or `.PDF`: the edge normalizes, the catalog does not grow."""
    assert formats.is_supported("PDF")
    assert formats.is_supported(".PDF")
    assert formats.is_supported("pdf")
    assert not formats.is_supported("")


def test_notes_state_that_there_is_no_ocr() -> None:
    """The wire note explicitly states a scanned file is not converted (H1)."""
    assert "OCR" in formats.NOTES
    assert "escaneado" in formats.NOTES
