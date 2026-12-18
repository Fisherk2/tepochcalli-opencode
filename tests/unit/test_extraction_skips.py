"""T3: markitdown extraction and typed skips (D48/D54/OM-11).

Sources of truth: `specs/spec-rag-engine.md` §Document route (an extractor
failure does not abort the pass; a textless document never produces an empty
row) and `docs/adr/adr-011-*.md` §4.3.

No new dependencies: the blank PDF is a minimal synthetic PDF and the
corrupt one is bytes no markitdown converter can decode.
"""

from __future__ import annotations

import asyncio
from pathlib import Path

import pytest
from tepochcalli_flow import citation, parsers, source

BLANK_PDF = (
    b"%PDF-1.4\n"
    b"1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n"
    b"2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n"
    b"3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>endobj\n"
    b"xref\n"
    b"0 4\n"
    b"0000000000 65535 f\x20\n"
    b"0000000009 00000 n\x20\n"
    b"0000000052 00000 n\x20\n"
    b"0000000101 00000 n\x20\n"
    b"trailer<</Size 4/Root 1 0 R>>\n"
    b"startxref\n"
    b"160\n"
    b"%%EOF\n"
)
"""Synthetic PDF with one page WITHOUT a text layer (markitdown returns '')."""

CORRUPT_BYTES = bytes(range(256)) * 4
"""Binary no markitdown converter can decode."""


def _entries(items: list[source.WalkItem]) -> list[source.SourceEntry]:
    """Filter the pass's indexable entries."""
    return [item for item in items if isinstance(item, source.SourceEntry)]


def _skips(items: list[source.WalkItem]) -> list[source.SkippedSource]:
    """Filter the pass's reasoned discards."""
    return [item for item in items if isinstance(item, source.SkippedSource)]


def test_extract_text_rejects_a_document_without_text_layer(tmp_path: Path) -> None:
    """OM-11: a textless PDF raises `ExtractionError` (never indexed empty)."""
    blank = tmp_path / "escaneado.pdf"
    blank.write_bytes(BLANK_PDF)

    with pytest.raises(parsers.ExtractionError, match="sin capa de texto"):
        parsers.extract_text(blank)


def test_extract_text_reports_a_corrupt_document_as_extraction_error(tmp_path: Path) -> None:
    """A binary markitdown cannot decode raises the typed error."""
    corrupto = tmp_path / "corrupto.pdf"
    corrupto.write_bytes(CORRUPT_BYTES)

    with pytest.raises(parsers.ExtractionError, match="corrupto"):
        parsers.extract_text(corrupto)


def test_walk_sources_skips_extraction_failures_with_the_typed_reason(tmp_path: Path) -> None:
    """The pass emits `SkippedSource(EXTRACTION_FAILED)` and the rest keeps indexing."""
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")
    (recursos / "escaneado.pdf").write_bytes(BLANK_PDF)
    (recursos / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    items = source.walk_sources(vault)

    assert [entry.source_path for entry in _entries(items)] == ["00-resources/sana.md"]
    skips = {skip.source_path: skip for skip in _skips(items)}
    assert set(skips) == {"00-resources/corrupto.pdf", "00-resources/escaneado.pdf"}
    assert all(skip.reason is source.SkipReason.EXTRACTION_FAILED for skip in skips.values())
    assert "sin capa de texto" in skips["00-resources/escaneado.pdf"].detail
    assert "corrupto" in skips["00-resources/corrupto.pdf"].detail


def test_scan_items_does_not_extract_unless_probing_is_requested(tmp_path: Path) -> None:
    """The engine walks without extracting (extraction lives in `index_file`): no double parse."""
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    (recursos / "corrupto.pdf").write_bytes(CORRUPT_BYTES)

    items, scanned = asyncio.run(source.scan_items(vault))

    assert scanned == 1
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/corrupto.pdf"]


def test_classify_file_only_probes_extraction_when_asked(tmp_path: Path) -> None:
    """`probe_extraction=True` classifies the failure; by default it does not touch content."""
    vault = tmp_path / "vault"
    recursos = vault / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    blank = recursos / "escaneado.pdf"
    blank.write_bytes(BLANK_PDF)

    sin_probe = source.classify_file(vault, blank, max_file_bytes=source.DEFAULT_MAX_FILE_BYTES)
    con_probe = source.classify_file(
        vault, blank, max_file_bytes=source.DEFAULT_MAX_FILE_BYTES, probe_extraction=True
    )

    assert isinstance(sin_probe, source.SourceEntry)
    assert isinstance(con_probe, source.SkippedSource)
    assert con_probe.reason is source.SkipReason.EXTRACTION_FAILED
