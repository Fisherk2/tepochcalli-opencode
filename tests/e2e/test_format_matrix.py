"""T8: criterion 7 as an executable contract — 9-format matrix and its GAPs.

Sources of truth:

* docs/BACKLOG.md §1 / C7: «Pueda procesar distintos formatos
de texto, si no, utilizar el convertidor Markdown para que pueda manipularse
adecuadamente».
* specs/spec-rag-engine.md §Sources — the index whitelist is **8**
extensions (md/markdown/txt/pdf/docx/pptx/xlsx/xls); an `.html` is not indexed.
* specs/spec-markitdown.md §Catalog + §Fallback chain — the converter covers 13
extensions; `.doc`/`.ppt` have NO converter in `markitdown==0.1.9`; with no OCR,
a scanned PDF is `SOURCE_UNREACHABLE` with `GUIDE_OCR`.
* docs/adr/adr-009-*.md (D28/D36) — the converter returns ONLY the 5-key
summary: the written `.md` is an on-disk artefact, **not** a citation.
* docs/adr/adr-010-*.md (D41/D49) — the ORIGINALS are indexed: `convert_*` does not
index; a binary's citation points to the binary with `offsets_ref="extract"`.
* tasks/plan.md §Task T8 — the 9-entry matrix, per cell: result,
`doc_kind`, `offsets_ref`, indexability and resulting `source_path`.

What is measured and why this way:

* **One single matrix, executed**: per-cell values are read from the real index
(LanceDB `doc_kind` column) and from the wire (`search` over stdio: `source_path`,
`offsets_ref`, `heading`). Expectations live in `CELLS`, derived from
`citation.DocKind`/`offsets_ref_for` — not from memory.
* **`html` enters via the converter** and its original `.html` is NEVER citable (it is not
in the index whitelist): the `.md` artefact is, **after**
`index_refresh` — conversion alone does not index (D49), and that is executed
here (search before and after the refresh).
* **`url` is a declared GAP**: the suite host runs with the `nonet`
canary (zero network) and `paths._deny_internal_host` rejects loopback/private by design
(SSRF, W-02) — a local HTTP server cannot serve the happy path. What IS
executable is run: the edge rejects an `http://127.0.0.1` with
`VALIDATION_ERROR` before connecting or writing. Not marked PASS.
* **GAP is not simulated**: `.doc`, `.ppt` and the scanned PDF are declared with their
real wire message (catalog or `GUIDE_OCR`), executed, not invented.
* **No new dependencies** (R1): fixtures are generated with the stdlib
(`zipfile`, `struct`) and with markitdown's ALREADY-installed extras
(`openpyxl`, `python-pptx`). The `.xls` is a minimal BIFF2 written with `struct`
(`xlwt` is not installed: nothing is added).
* **No latency** (anti-flake rule): only format and citation are asserted here.

The table published in `docs/TRD.md` §6.3 is PRINTED by this module (same source):
`test_published_matrix_matches_docs_trd` fails if doc and measurement
diverge, so the table is not written by hand.
"""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import struct
import zipfile
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Final

import pytest
from mcp import ClientSession
from openpyxl import Workbook
from pptx import Presentation
from pptx.util import Inches
from support.mcp_server import index_vault, running_server, server_env, wire_payload
from tepochcalli_flow import citation
from tepochcalli_mcp.tools import list_formats as list_formats_handler

FIXTURE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "articulo_t7.pdf"
"""Real 1-page PDF with extractable text (the SAME fixture as T3/T11)."""

TRD = Path(__file__).parents[2] / "docs" / "TRD.md"
"""Document whose §6.3 must literally match this test's output."""

EVIDENCE_ENV = "TEPOCHCALLI_FORMAT_MATRIX_EVIDENCE"
"""Path of the evidence JSON; absent ⇒ the test only asserts (writes nothing)."""

BLANK_PDF: Final = (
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
"""Synthetic one-page PDF WITHOUT a text layer: the “scanned without OCR” case."""

HEADER: Final = (
    "formato",
    "entrada",
    "resultado",
    "doc_kind",
    "offsets_ref",
    "indexable",
    "source_path",
    "nota",
)


@dataclass(frozen=True)
class Cell:
    """One matrix row: format, entry edge and what the spec promises."""

    format: str
    entry: str
    """Edge it enters through: `index` (flow whitelist) or `converter` (3 tools)."""
    resultado: str
    doc_kind: str
    offsets_ref: str
    indexable: str
    source_path: str
    nota: str


CELLS: Final[tuple[Cell, ...]] = (
    Cell("md", "índice", "PASS", "md", "source", "sí", "00-resources/nota.md", "—"),
    Cell("txt", "índice", "PASS", "txt", "source", "sí", "00-resources/prosa.txt", "—"),
    Cell(
        "pdf",
        "índice",
        "PASS",
        "pdf",
        "extract",
        "sí",
        "00-resources/articulo.pdf",
        "heading nulo (D54)",
    ),
    Cell(
        "docx",
        "índice",
        "PASS",
        "docx",
        "extract",
        "sí",
        "00-resources/informe.docx",
        "heading nulo pese al `#` del original (D54)",
    ),
    Cell(
        "pptx",
        "índice",
        "PASS",
        "pptx",
        "extract",
        "sí",
        "00-resources/diapositivas.pptx",
        "heading nulo (D54)",
    ),
    Cell(
        "xlsx",
        "índice",
        "PASS",
        "xlsx",
        "extract",
        "sí",
        "00-resources/hoja.xlsx",
        "heading nulo (D54)",
    ),
    Cell(
        "xls",
        "índice",
        "PASS",
        "xls",
        "extract",
        "sí",
        "00-resources/legado.xls",
        "BIFF2 mínimo generado con `struct` (sin `xlwt`)",
    ),
    Cell(
        "html",
        "conversor",
        "PASS",
        "md",
        "source",
        "sí, tras index_refresh",
        "00-resources/pagina.md",
        "el `.html` original no está en la whitelist: nunca es citable",
    ),
    Cell(
        "url",
        "conversor",
        "GAP",
        "—",
        "—",
        "no verificado",
        "—",
        "sin egress (`nonet`) y el guard SSRF rechaza loopback; exige host con red "
        "o allowlist (ADR)",
    ),
)
"""The 9 AC cells, with the value the spec promises and the test checks."""

GAPS: Final[tuple[Cell, ...]] = (
    Cell(
        ".doc",
        "índice/conversor",
        "GAP",
        "—",
        "—",
        "no",
        "—",
        "sin convertidor legacy en markitdown 0.1.9: `VALIDATION_ERROR` + catálogo; "
        "guarda como `.docx` o pasa el texto a `.md`",
    ),
    Cell(
        ".ppt",
        "índice/conversor",
        "GAP",
        "—",
        "—",
        "no",
        "—",
        "sin convertidor legacy en markitdown 0.1.9: `VALIDATION_ERROR` + catálogo; "
        "guarda como `.pptx` o pasa el texto a `.md`",
    ),
    Cell(
        "pdf escaneado",
        "índice/conversor",
        "GAP",
        "—",
        "—",
        "no",
        "—",
        "sin capa de texto y sin OCR: `skipped` al indexar y `SOURCE_UNREACHABLE` + "
        "`GUIDE_OCR` al convertir (OCR manual y reintenta)",
    ),
)
"""What the system CANNOT process, with the message the wire really gives."""

MARKERS: Final[dict[str, str]] = {
    "md": "marcamdalfa",
    "txt": "marcatxtbeta",
    "pdf": "Tepochcalli Fixture Document",
    "docx": "marcadocxgamma",
    "pptx": "marcapptxdelta",
    "xlsx": "marcaxlsxepsilon",
    "xls": "marcaxlszeta",
    "html": "marcahtmlomega",
}
"""Unique text per fixture: the query used to check what is citable."""

SOURCES: Final[dict[str, str]] = {
    "md": "00-resources/nota.md",
    "txt": "00-resources/prosa.txt",
    "pdf": "00-resources/articulo.pdf",
    "docx": "00-resources/informe.docx",
    "pptx": "00-resources/diapositivas.pptx",
    "xlsx": "00-resources/hoja.xlsx",
    "xls": "00-resources/legado.xls",
}
"""Expected `source_path` of each index cell — the original, not a derivative."""

HTML_ARTIFACT: Final = "00-resources/pagina.md"
"""Default destination of `convert_document` (`00-resources/<slug>.md`, D37)."""


def _write_docx(path: Path, marker: str) -> None:
    """Real `.docx` with `zipfile` (markitdown's extra only reads, does not write)."""
    content_types = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/'
        'vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/'
        'vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        "</Types>"
    )
    rels = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/'
        '2006/relationships/officeDocument" Target="word/document.xml"/>'
        "</Relationships>"
    )
    document = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
        '<w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>'
        "<w:r><w:t>Titulo Docx</w:t></w:r></w:p>"
        f"<w:p><w:r><w:t>{marker} con texto citable.</w:t></w:r></w:p></w:body></w:document>"
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)


def _write_pptx(path: Path, marker: str) -> None:
    """Real `.pptx` with `python-pptx` (one slide with a text box)."""
    presentation = Presentation()
    slide = presentation.slides.add_slide(presentation.slide_layouts[6])  # blank
    slide.shapes.add_textbox(Inches(1), Inches(1), Inches(4), Inches(1)).text_frame.text = marker
    presentation.save(path)


def _write_xlsx(path: Path, marker: str) -> None:
    """Real `.xlsx` with `openpyxl` (one cell with the marker)."""
    workbook = Workbook()
    sheet = workbook.active
    assert sheet is not None
    sheet.append([marker])
    workbook.save(path)


def _write_xls(path: Path, marker: str) -> None:
    """Minimal BIFF2 `.xls` written with `struct` (`xlwt` is not installed, R1).

    Layout: sheet BOF (0x0009: version 0x0002, stream 0x0010), LABEL_B2
    (0x0004: row, column, 3 attribute bytes, 1-byte length, text) and
    EOF. `xlrd` 2.0.2 —the `XlsConverter` engine— reads BIFF2 with no OLE2 container.
    """

    def record(code: int, data: bytes) -> bytes:
        return struct.pack("<HH", code, len(data)) + data

    def label(row: int, col: int, text: str) -> bytes:
        payload = text.encode("latin-1")
        return record(
            0x0004,
            struct.pack("<HH", row, col) + b"\x00\x00\x00" + bytes([len(payload)]) + payload,
        )

    path.write_bytes(
        record(0x0009, struct.pack("<HH", 0x0002, 0x0010))
        + label(0, 0, marker)
        + label(1, 0, "Valor legado")
        + record(0x000A, b"")
    )


def _build_vault(tmp_path: Path) -> Path:
    """Vault with the 7 indexable fixtures, the scanned one and the converter sources."""
    vault = tmp_path / "vault"
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    staging = vault / "staging"
    staging.mkdir()
    (resources / "nota.md").write_text(
        f"# Nota de matriz\n\n{MARKERS['md']} de prosa markdown citable.\n", encoding="utf-8"
    )
    (resources / "prosa.txt").write_text(f"{MARKERS['txt']} en texto plano.\n", encoding="utf-8")
    shutil.copy(FIXTURE_PDF, resources / "articulo.pdf")
    (resources / "escaneado.pdf").write_bytes(BLANK_PDF)
    _write_docx(resources / "informe.docx", MARKERS["docx"])
    _write_pptx(resources / "diapositivas.pptx", MARKERS["pptx"])
    _write_xlsx(resources / "hoja.xlsx", MARKERS["xlsx"])
    _write_xls(resources / "legado.xls", MARKERS["xls"])
    (staging / "pagina.html").write_text(
        f"<html><body><h1>{MARKERS['html']}</h1></body></html>", encoding="utf-8"
    )
    (staging / "legado.doc").write_bytes(b"\xd0\xcf\x11\xe0 binario legacy sin convertidor")
    (staging / "anticuado.ppt").write_bytes(b"\xd0\xcf\x11\xe0 binario legacy sin convertidor")
    return vault


def _rows_by_source(vault: Path) -> dict[str, list[dict[str, object]]]:
    """`chunks` rows grouped by `source_path` (read-only, T3/T7 pattern)."""
    import lancedb
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

    async def _go() -> list[dict[str, object]]:
        connection = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await connection.open_table(TABLE_NAME)
            return (await table.to_arrow()).to_pylist()
        finally:
            connection.close()

    grouped: dict[str, list[dict[str, object]]] = {}
    for row in asyncio.run(_go()):
        grouped.setdefault(str(row["source_path"]), []).append(row)
    return grouped


def _hit(results: list[dict[str, object]], source_path: str) -> dict[str, object]:
    """Return the first top-k result citing `source_path` (fail if it does not appear)."""
    hits = [r for r in results if r["source_path"] == source_path]
    assert hits, (
        f"{source_path} is not in the top-k; returned: {[r['source_path'] for r in results]}"
    )
    return hits[0]


def _paths(results: list[dict[str, object]]) -> list[str]:
    """Return the cited `source_path`s of a `search` answer (in order)."""
    return [str(result["source_path"]) for result in results]


async def _search(session: ClientSession, marker: str) -> list[dict[str, object]]:
    """`search(marker)` over stdio: the wire results (not the adapter's)."""
    result = await session.call_tool("search", {"query": marker, "top_k": 5})
    payload = wire_payload(result)
    assert not result.is_error, payload
    return list(payload["results"])


async def _convert(session: ClientSession, path: str) -> dict[str, object]:
    """`convert_document(path)` over stdio: 5-key summary or error payload."""
    return wire_payload(await session.call_tool("convert_document", {"path": path}))


@dataclass(frozen=True)
class Measurement:
    """What was measured: wire citations, artefacts, executed GAPs, refresh and rows."""

    rows: dict[str, list[dict[str, object]]]
    cited: dict[str, dict[str, object]]
    converted: dict[str, dict[str, object]]
    gaps: dict[str, dict[str, object]]
    docx_after_search: list[dict[str, object]]
    html_before_refresh: list[dict[str, object]]
    refresh: dict[str, object]


def _measure(vault: Path, models: Path) -> Measurement:
    """One single run: index → wire → conversions → GAPs → refresh → citations."""

    async def journey() -> Measurement:
        cited: dict[str, dict[str, object]] = {}
        async with running_server(server_env(vault, models)) as session:
            for name, source in SOURCES.items():
                cited[name] = _hit(await _search(session, MARKERS[name]), source)
            converted = {
                "docx": await _convert(session, SOURCES["docx"]),
                "html": await _convert(session, "staging/pagina.html"),
            }
            # D49: conversion does NOT index ⇒ the just-written `.md` is not a citation yet.
            docx_after = await _search(session, MARKERS["docx"])
            html_before = await _search(session, MARKERS["html"])
            # The refresh is the documented step to cite the `.md` artefact (ADR-010).
            refresh = wire_payload(await session.call_tool("index_refresh", {}))
            cited["html"] = _hit(await _search(session, MARKERS["html"]), HTML_ARTIFACT)
            gaps = {
                ".doc": await _convert(session, "staging/legado.doc"),
                ".ppt": await _convert(session, "staging/anticuado.ppt"),
                "pdf escaneado": await _convert(session, "00-resources/escaneado.pdf"),
                "url": wire_payload(
                    await session.call_tool("add_source", {"uri": "http://127.0.0.1:9/pag.html"})
                ),
            }
        return Measurement(
            rows={},
            cited=cited,
            converted=converted,
            gaps=gaps,
            docx_after_search=docx_after,
            html_before_refresh=html_before,
            refresh=refresh,
        )

    measured = asyncio.run(journey())
    return replace(measured, rows=_rows_by_source(vault))


@pytest.fixture(scope="module")
def matrix(tmp_path_factory: pytest.TempPathFactory) -> Measurement:
    """Build the vault, indexes it and measures the matrix once per module."""
    vault = _build_vault(tmp_path_factory.mktemp("vault-t8-matrix"))
    return _measure(vault, index_vault(vault))


def _measured(measured: Measurement, name: str) -> dict[str, str]:
    """Return the measured cell: result, `doc_kind`, `offsets_ref`, indexability and path."""
    if name == "url":
        assert "error" in measured.gaps["url"], measured.gaps["url"]
        return {
            "resultado": "GAP",
            "doc_kind": "—",
            "offsets_ref": "—",
            "indexable": "no verificado",
            "source_path": "—",
        }
    if name == "html":
        cited = measured.cited["html"]
        return {
            "resultado": "PASS",
            "doc_kind": str(measured.rows[HTML_ARTIFACT][0]["doc_kind"]),
            "offsets_ref": str(cited["offsets_ref"]),
            "indexable": "sí, tras index_refresh",
            "source_path": str(cited["source_path"]),
        }
    rows = measured.rows.get(SOURCES[name], [])
    if not rows:
        return {
            "resultado": "GAP",
            "doc_kind": "—",
            "offsets_ref": "—",
            "indexable": "no",
            "source_path": "—",
        }
    cited = measured.cited[name]
    return {
        "resultado": "PASS",
        "doc_kind": str(rows[0]["doc_kind"]),
        "offsets_ref": str(cited["offsets_ref"]),
        "indexable": "sí",
        "source_path": str(cited["source_path"]),
    }


def _cell_values(cell: Cell) -> dict[str, str]:
    """Return what the spec promises for the cell, with the same keys as `_measured`."""
    return {
        "resultado": cell.resultado,
        "doc_kind": cell.doc_kind,
        "offsets_ref": cell.offsets_ref,
        "indexable": cell.indexable,
        "source_path": cell.source_path,
    }


@pytest.mark.parametrize("cell", CELLS, ids=[cell.format for cell in CELLS])
def test_each_cell_matches_the_spec(matrix: Measurement, cell: Cell) -> None:
    """Each cell: what was measured (index + wire) == what the spec promises."""
    assert _measured(matrix, cell.format) == _cell_values(cell)


def test_the_original_is_the_citation_and_the_converted_md_is_not(
    matrix: Measurement,
) -> None:
    """D28/D49: `written_to` is an artefact; a binary's citation is the ORIGINAL."""
    payload = matrix.converted["docx"]
    assert "error" not in payload, payload
    assert payload["written_to"] == "00-resources/informe.md"
    assert payload["source_uri"] == SOURCES["docx"]
    assert "00-resources/informe.md" not in _paths(matrix.docx_after_search), (
        "convert_document does not index (D49): the artefact cannot be the docx citation"
    )
    assert matrix.cited["docx"]["source_path"] == SOURCES["docx"]
    assert matrix.cited["docx"]["offsets_ref"] == "extract"


def test_html_is_citable_only_after_refresh_and_never_as_html(matrix: Measurement) -> None:
    """The `.html` is not in the whitelist: the citable thing is the `.md`, and only after.

    refreshing.
    """
    payload = matrix.converted["html"]
    assert "error" not in payload, payload
    assert payload["written_to"] == HTML_ARTIFACT
    assert HTML_ARTIFACT not in _paths(matrix.html_before_refresh), (
        "convert_document does not index (D49): the artefact cannot be cited before the refresh"
    )
    assert matrix.cited["html"]["source_path"] == HTML_ARTIFACT
    assert matrix.cited["html"]["offsets_ref"] == "source"
    assert not any(path.endswith((".html", ".htm")) for path in matrix.rows)


@pytest.mark.parametrize("cell", GAPS, ids=[cell.format for cell in GAPS])
def test_unsupported_inputs_are_declared_gaps_with_the_real_message(
    matrix: Measurement, cell: Cell
) -> None:
    """`.doc`, `.ppt` and scanned: what runs gives the actionable message, not a PASS."""
    payload = matrix.gaps[cell.format]
    assert "error" in payload, f"{cell.format} must not be converted: {payload}"
    error = payload["error"]
    assert isinstance(error, dict)
    if cell.format == "pdf escaneado":
        assert error["code"] == "SOURCE_UNREACHABLE"
        assert "OCR" in str(error["message"]), error
        assert not matrix.rows.get("00-resources/escaneado.pdf"), (
            "a scanned file never indexes an empty row (OM-11)"
        )
    else:
        assert error["code"] == "VALIDATION_ERROR"
        details = error["details"]
        assert isinstance(details, dict)
        assert details["formats"] == list_formats_handler.list_formats()["formats"]
        assert not any(path.endswith(cell.format) for path in matrix.rows)


def test_url_is_a_declared_gap_rejected_before_any_fetch(matrix: Measurement) -> None:
    """`url`: no egress and loopback denied by the SSRF guard ⇒ GAP, never PASS."""
    error = matrix.gaps["url"]["error"]
    assert isinstance(error, dict)
    assert error["code"] == "VALIDATION_ERROR"
    assert "red interna" in str(error["message"]) or "userinfo" in str(error["message"])
    assert not any("pag.html" in path for path in matrix.rows), (
        f"the SSRF guard rejects before converting and writing: {sorted(matrix.rows)}"
    )


def _render(rows: tuple[Cell, ...]) -> str:
    """Markdown table of the matrix — the SAME one published in `docs/TRD.md`."""
    lines = [
        "| " + " | ".join(HEADER) + " |",
        "| " + " | ".join("---" for _ in HEADER) + " |",
    ]
    for cell in rows:
        lines.append(
            "| "
            + " | ".join(
                (
                    cell.format,
                    cell.entry,
                    cell.resultado,
                    cell.doc_kind,
                    cell.offsets_ref,
                    cell.indexable,
                    cell.source_path,
                    cell.nota,
                )
            )
            + " |"
        )
    return "\n".join(lines)


def test_published_matrix_matches_docs_trd(matrix: Measurement) -> None:
    """The table of `docs/TRD.md` §6.3 comes from this test: diverging ⇒ red."""
    for cell in CELLS:
        assert _measured(matrix, cell.format) == _cell_values(cell), cell.format
    rendered = _render(CELLS)
    gaps = _render(GAPS)
    _write_evidence(matrix, rendered, gaps)
    document = TRD.read_text(encoding="utf-8")
    assert rendered in document, (
        "docs/TRD.md §6.3 no coincide con la salida del test; pega esta tabla:\n" + rendered
    )
    assert gaps in document, "docs/TRD.md §6.3 no declara los GAP medidos:\n" + gaps


def _write_evidence(matrix: Measurement, rendered: str, gaps: str) -> None:
    """Dump the measured matrix to the evidence JSON if the env requests it (T8 AC)."""
    target = os.environ.get(EVIDENCE_ENV)
    if not target:
        return
    path = Path(target)
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "command": f'{EVIDENCE_ENV}="{path}" just python-test-file format_matrix',
        "vault": "temporal: 7 fixtures indexables + escaneado + fuentes del conversor",
        "indexed_sources": sorted(matrix.rows),
        "cells": {cell.format: _measured(matrix, cell.format) for cell in CELLS},
        "gaps": {
            cell.format: {
                "code": matrix.gaps[cell.format]["error"]["code"],
                "message": matrix.gaps[cell.format]["error"]["message"],
            }
            for cell in GAPS
        },
        "refresh_after_conversions": matrix.refresh,
        "url_cell": {
            "result": "GAP",
            "executed": matrix.gaps["url"]["error"]["code"],
            "reason": "sin egress (canario nonet) y el guard SSRF rechaza loopback por diseño",
        },
        "table_markdown": rendered,
        "gaps_markdown": gaps,
    }
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
