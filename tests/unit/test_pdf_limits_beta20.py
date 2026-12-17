"""Regresión beta.20: `PdfLimits` explícito frente al default de markitdown 0.1.10.

`markitdown==0.1.10` (pin e1e0631) añadió `PdfLimits` con
`max_total_chars=2_000_000` contando glifos en dos pasadas ⇒ ~1M chars de
salida; los libros de 952/1313 págs. fallaban como «corrupto». El payload
configura `PdfLimits(max_total_chars=20_000_000)` en `parsers` y en los tres
sitios de `convert` (specs/spec-rag-engine.md §Ruta de documentos).

Unit barato: un fake de `MarkItDown` captura los kwargs del constructor en
AMBOS módulos, sin red. La extracción real >1M glifos vive en
`tests/integration/test_documents.py`.
"""

from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

import pytest
from markitdown import ResourceLimitExceeded
from tepochcalli_flow import parsers
from tepochcalli_mcp import convert

_CAPTURED: list[dict[str, object]] = []
"""Kwargs de construcción capturados por el fake (uno por sitio ejercido)."""


class _FakeMarkItDown:
    """Sustituto de `MarkItDown`: anota kwargs y devuelve markdown fijo."""

    def __init__(self, **kwargs: object) -> None:
        _CAPTURED.append(kwargs)

    def convert(self, *args: object, **kwargs: object) -> SimpleNamespace:
        """Devuelve un resultado con `.markdown` no vacío (o el fallo configurado)."""
        if _FakeMarkItDown.fail_with is not None:
            raise _FakeMarkItDown.fail_with
        return SimpleNamespace(markdown="texto extraido de prueba")

    fail_with: Exception | None = None


@pytest.fixture(autouse=True)
def _fake_markitdown(monkeypatch: pytest.MonkeyPatch) -> None:
    """Sustituye `MarkItDown` en ambos módulos payload y reinicia la captura."""
    _CAPTURED.clear()
    _FakeMarkItDown.fail_with = None
    monkeypatch.setattr(parsers, "MarkItDown", _FakeMarkItDown)
    monkeypatch.setattr(convert, "MarkItDown", _FakeMarkItDown)


def _assert_pdf_limits_captured() -> None:
    """Exige `pdf_limits` no None con `max_total_chars >= 20_000_000`."""
    assert _CAPTURED, "no se instanció MarkItDown"
    limits = _CAPTURED[-1].get("pdf_limits")
    assert limits is not None, "MarkItDown sin pdf_limits= hereda el default 2M de 0.1.10"
    assert limits.max_total_chars >= 20_000_000  # type: ignore[attr-defined]


def test_parsers_extract_text_passes_raised_pdf_limits(tmp_path: Path) -> None:
    """`parsers.extract_text` (ruta pdf) pasa el cupo elevado a MarkItDown."""
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    assert parsers.extract_text(pdf) == "texto extraido de prueba"
    _assert_pdf_limits_captured()


def test_parsers_resource_limit_is_reported_honestly_not_as_corrupt(tmp_path: Path) -> None:
    """`ResourceLimitExceeded` ⇒ «límite de extracción PDF superado», no «corrupto»."""
    _FakeMarkItDown.fail_with = ResourceLimitExceeded("PDF total character limit exceeded")
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    with pytest.raises(parsers.ExtractionError, match="límite de extracción PDF superado"):
        parsers.extract_text(pdf)


def test_convert_source_passes_raised_pdf_limits() -> None:
    """`convert.convert_source` (scheme no-http) pasa el cupo elevado."""
    markdown = convert.convert_source("file:///vault/00-resources/libro.pdf")

    assert "texto extraido de prueba" in markdown
    _assert_pdf_limits_captured()


def test_convert_local_passes_raised_pdf_limits(tmp_path: Path) -> None:
    """`convert.convert_local` pasa el cupo elevado."""
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    assert (
        convert.convert_local(pdf, source_uri="00-resources/libro.pdf")
        == "texto extraido de prueba"
    )
    _assert_pdf_limits_captured()


def test_convert_bytes_passes_raised_pdf_limits() -> None:
    """`convert.convert_bytes` pasa el cupo elevado."""
    assert (
        convert.convert_bytes(
            b"%PDF-1.4 contenido irrelevante para el fake",
            filename="libro.pdf",
            extension=".pdf",
            source_uri="libro.pdf",
        )
        == "texto extraido de prueba"
    )
    _assert_pdf_limits_captured()
