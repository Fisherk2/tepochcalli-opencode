"""Document route with markitdown (T3): PDF without headings and citations over the extract.

Sources of truth:

* specs/spec-rag-engine.md §Document route — `markitdown==0.1.9` extracts the
text of `pdf/docx/pptx/xlsx/xls`; offsets cite the EXTRACTED text
(`offsets_ref="extract"`), never the binary.
* docs/adr/adr-011-politica-dependencias-dos-librerias.md §4.3 (D53/D54):
Docling out and **the PDF loses the heading hierarchy** ⇒ null `heading`.
* tasks/todo.md → T3 AC (d): the PDF produces `heading is None`; not disguised
with the file title.
* tasks/todo.md → T3 AC (e): a failing extractor does not abort the pass; the
text-layerless document stays out without producing an empty row.

The PDF fixture is written by hand (`tests/fixtures/pdf/articulo_t7.pdf`); its
text keeps the “Docling” words from when it was generated, but the
extractor under test is markitdown. No time assertions (anti-flake rule:
measurement lives in `tests/benchmarks/`).
"""

from __future__ import annotations

import shutil
from pathlib import Path

import pytest
from tepochcalli_flow import citation, parsers, source

FIXTURE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "articulo_t7.pdf"
"""Real 1-page PDF (title + sections in plain text)."""

TITLE = "Tepochcalli Fixture Document"
"""Document title — text present in markitdown's extract."""

SECTIONS = {"Metodo de prueba", "Resultados", "Implicaciones"}
"""Fixture sections — present as text, WITH NO heading hierarchy (D54)."""

CORRUPT_BYTES = bytes(range(256)) * 4
"""Binary no markitdown converter can decode."""


def _skips(items: list[source.WalkItem]) -> list[source.SkippedSource]:
    """Filter the discarded elements of a walk pass."""
    return [item for item in items if isinstance(item, source.SkippedSource)]


def _entries(items: list[source.WalkItem]) -> list[source.SourceEntry]:
    """Filter the indexable elements of a walk pass."""
    return [item for item in items if isinstance(item, source.SourceEntry)]


# --- extract_text: markitdown with no hierarchy ------------------------------------


def test_extract_text_reads_a_pdf_with_markitdown_and_without_headings() -> None:
    """The PDF is extracted as plain text: title/sections present, zero ATX (D54)."""
    markdown = parsers.extract_text(FIXTURE_PDF)

    assert TITLE in markdown
    assert SECTIONS <= set(markdown.splitlines())
    assert not any(line.lstrip().startswith("#") for line in markdown.splitlines()), (
        "markitdown emits no heading hierarchy for the PDF (D54)"
    )
    assert "%PDF" not in markdown  # never the raw binary


def test_extract_text_pdf_is_deterministic_and_strictly_unicode() -> None:
    """Same string in two runs, with no U+FFFD (F1 offsets are measured over it)."""
    first = parsers.extract_text(FIXTURE_PDF)
    second = parsers.extract_text(FIXTURE_PDF)

    assert first == second
    assert "\ufffd" not in first
    assert first.encode("utf-8").decode("utf-8") == first


# --- chunk_document: cited chunks of a PDF -----------------------------------


def test_chunk_document_yields_pdf_chunks_with_null_heading_and_f1_identity() -> None:
    """`doc_kind="pdf"`, `heading is None` (D54) and F1 identity over the extract."""
    markdown = parsers.extract_text(FIXTURE_PDF)

    chunks = parsers.chunk_document(markdown, "00-resources/articulo.pdf")

    assert len(chunks) >= 2  # the fixture exceeds the 1536-byte budget
    for chunk in chunks:
        assert chunk.doc_kind == "pdf"
        assert chunk.source_path == "00-resources/articulo.pdf"
        assert chunk.heading is None, "D54: the PDF loses the heading hierarchy"
        assert citation.verify_slice_identity(
            markdown, chunk.char_start, chunk.char_end, chunk.text
        ), f"F1 identity broken in [{chunk.char_start}, {chunk.char_end})"
        assert chunk.char_end <= len(markdown)  # over the extract, not over the binary


# --- walk/classify: the PDF is one more indexable --------------------------------


def test_walk_sources_indexes_a_real_pdf(tmp_path: Path) -> None:
    """A real PDF is a `SourceEntry` like any other whitelist file."""
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    shutil.copy(FIXTURE_PDF, recursos / "articulo.pdf")
    (recursos / "notas.md").write_text("# Notas\n\nprosa.\n", encoding="utf-8")

    items = source.walk_sources(tmp_path)

    assert _skips(items) == []
    assert [(entry.source_path, entry.doc_kind) for entry in _entries(items)] == [
        ("00-resources/articulo.pdf", "pdf"),
        ("00-resources/notas.md", "md"),
    ]


def test_walk_extract_chunk_end_to_end_over_a_real_pdf(tmp_path: Path) -> None:
    """Vertical path #3: the walk's PDF is extracted, chunked and cited unbroken."""
    recursos = tmp_path / citation.RESOURCES_DIR
    papers = recursos / "sub" / "papers"
    papers.mkdir(parents=True)
    shutil.copy(FIXTURE_PDF, papers / "articulo.pdf")

    entries = _entries(source.walk_sources(tmp_path))
    assert [entry.source_path for entry in entries] == [
        "00-resources/sub/papers/articulo.pdf"
    ]  # free nesting preserved (D9.1)

    markdown = parsers.extract_text(entries[0].path)
    chunks = parsers.chunk_document(markdown, entries[0].source_path)

    assert chunks
    assert all(chunk.doc_kind == "pdf" for chunk in chunks)
    assert all(chunk.heading is None for chunk in chunks)
    assert all(
        citation.verify_slice_identity(markdown, chunk.char_start, chunk.char_end, chunk.text)
        for chunk in chunks
    )


def test_oversized_pdf_is_skipped_with_reason_and_the_pass_completes(
    tmp_path: Path,
) -> None:
    """PDF over the threshold → `skipped(oversized)` with a reason and the delta is NOT.

    aborted (F5).
    """
    recursos = tmp_path / citation.RESOURCES_DIR
    recursos.mkdir(parents=True)
    shutil.copy(FIXTURE_PDF, recursos / "grande.pdf")
    (recursos / "sana.md").write_text("# Sana\n\nprosa.\n", encoding="utf-8")

    items = source.walk_sources(tmp_path, max_file_bytes=FIXTURE_PDF.stat().st_size - 1)

    skips = _skips(items)
    assert [(skip.source_path, skip.reason) for skip in skips] == [
        ("00-resources/grande.pdf", source.SkipReason.OVERSIZED),
    ]
    assert skips[0].detail  # the reason carries an explanation, not just the enum
    assert [entry.source_path for entry in _entries(items)] == ["00-resources/sana.md"]


def test_corrupt_document_is_reported_as_extraction_failed_and_never_raw_binary(
    tmp_path: Path,
) -> None:
    """A corrupt binary raises `ExtractionError`: the binary is never returned as text."""
    corrupto = tmp_path / "corrupto.pdf"
    corrupto.write_bytes(CORRUPT_BYTES)

    with pytest.raises(parsers.ExtractionError, match="extraction_failed: corrupt"):
        parsers.extract_text(corrupto)
