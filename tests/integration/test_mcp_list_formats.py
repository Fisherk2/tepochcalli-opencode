"""T11 integration (AC d): each published extension reaches a REAL conversion.

Sources of truth:

* tasks/todo.md T11 AC (d) — the test iterates `list_formats`' catalog and
converts one fixture per extension; whatever has no fixture stays declared
in `BEST_EFFORT`, never silently omitted.
* specs/spec-markitdown.md §Catalog — 13 extensions against `markitdown==0.1.9`;
§Risks demands tying the catalog to the installation (if the package stops
converting an extension, this test turns red).

Fixtures are generated in the test: `.docx` with `zipfile` (stdlib), `.xlsx` with
`openpyxl` and `.pptx` with `python-pptx` (already-installed markitdown extras), the
rest is plain text and the PDF is the repo fixture. No new binaries.

**`.xls` is declared best-effort:** generating a real BIFF needs `xlwt`, which is not
installed (nor in the stdlib); declared here, not silently skipped.
"""

from __future__ import annotations

import json
import shutil
import zipfile
from collections.abc import Callable
from pathlib import Path

from openpyxl import Workbook
from pptx import Presentation
from pptx.util import Inches
from tepochcalli_mcp import formats
from tepochcalli_mcp.convert import convert_local
from tepochcalli_mcp.tools import list_formats as list_formats_handler

FIXTURE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "articulo_t7.pdf"
"""Real 1-page PDF, with extractable text (fixture shared with T3)."""

MARKER = "MarcaUnicaT11"
"""Text the fixture contributes and the converted Markdown must contain."""

BEST_EFFORT = {".xls": "sin generador de BIFF en la stdlib ni extra instalado (xlwt)"}
"""Published extensions with no fixture: declared, counted and never omitted."""


def _pdf(path: Path) -> str:
    """Copy the repo's PDF fixture; markitdown extracts its title."""
    shutil.copy(FIXTURE_PDF, path)
    return "Tepochcalli Fixture Document"


def _docx(path: Path) -> str:
    """Real `.docx` with `zipfile`: markitdown's extra only reads, does not write."""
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
        f"<w:body><w:p><w:r><w:t>{MARKER}</w:t></w:r></w:p></w:body></w:document>"
    )
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("[Content_Types].xml", content_types)
        archive.writestr("_rels/.rels", rels)
        archive.writestr("word/document.xml", document)
    return MARKER


def _pptx(path: Path) -> str:
    """Real `.pptx` with `python-pptx` (one slide with a text box)."""
    presentation = Presentation()
    slide = presentation.slides.add_slide(presentation.slide_layouts[6])  # blank
    slide.shapes.add_textbox(Inches(1), Inches(1), Inches(4), Inches(1)).text_frame.text = MARKER
    presentation.save(path)
    return MARKER


def _xlsx(path: Path) -> str:
    """Real `.xlsx` with `openpyxl` (one cell with the marker)."""
    workbook = Workbook()
    sheet = workbook.active
    assert sheet is not None
    sheet.append([MARKER])
    workbook.save(path)
    return MARKER


def _text(markup: str) -> Callable[[Path], str]:
    """Plain-text fixture: `markup` is what is written, with `{marker}` substituted."""

    def write(path: Path) -> str:
        path.write_text(markup.replace("{marker}", MARKER), encoding="utf-8")
        return MARKER

    return write


_BUILDERS: dict[str, Callable[[Path], str]] = {
    ".pdf": _pdf,
    ".docx": _docx,
    ".pptx": _pptx,
    ".xlsx": _xlsx,
    ".html": _text("<html><body><h1>{marker}</h1></body></html>"),
    ".htm": _text("<html><body><h1>{marker}</h1></body></html>"),
    ".csv": _text("nombre,valor\n{marker},42\n"),
    ".txt": _text("{marker}\n"),
    ".md": _text("# {marker}\n"),
    ".markdown": _text("# {marker}\n"),
    ".json": _text(json.dumps({"clave": "{marker}"})),
    ".jsonl": _text(json.dumps({"clave": "{marker}"}) + "\n"),
}
"""Fixture per published extension; `.xls` lives in `BEST_EFFORT` with its reason."""


def test_every_published_extension_reaches_a_real_conversion(tmp_path: Path) -> None:
    """Iterates what the tool PUBLISHES: each extension produces Markdown with its marker (AC d)."""
    published = list_formats_handler.list_formats()["formats"]
    assert isinstance(published, list) and published == list(formats.SUPPORTED_FORMATS)

    converted: set[str] = set()
    for extension in published:
        build = _BUILDERS.get(extension)
        if build is None:
            assert extension in BEST_EFFORT, f"{extension} with no fixture, undeclared best-effort"
            continue
        source = tmp_path / f"fixture{extension}"
        marker = build(source)
        markdown = convert_local(source, source_uri=f"staging/fixture{extension}")
        assert marker in markdown, f"markitdown does not convert {extension}: {markdown[:120]!r}"
        converted.add(extension)

    assert sorted(set(published) - converted) == sorted(BEST_EFFORT), (
        "whatever was not converted must be exactly the declared best-effort"
    )
