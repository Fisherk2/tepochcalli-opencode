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

import asyncio
import logging
from pathlib import Path
from types import SimpleNamespace

import pytest
from markitdown import ResourceLimitExceeded
from tepochcalli_flow import parsers, source
from tepochcalli_flow.config import ExtractionConfig
from tepochcalli_mcp import convert, errors
from tepochcalli_mcp.convert_worker import _worker_error
from tepochcalli_mcp.tools._convert_tail import write_converted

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


# --- [extraction] efectiva: defaults del motor y override vía TOML ----------------------


def _captured_limits() -> object:
    """Último `pdf_limits` capturado por el fake (exige construcción)."""
    assert _CAPTURED, "no se instanció MarkItDown"
    limits = _CAPTURED[-1].get("pdf_limits")
    assert limits is not None
    return limits


def test_parsers_default_limits_follow_engine_defaults(tmp_path: Path) -> None:
    """Sin config: `PdfLimits` = defaults del motor, entrada incluida (no 128 MiB del pin)."""
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    parsers.extract_text(pdf)

    limits = _captured_limits()
    assert limits.max_input_bytes == 104_857_600  # type: ignore[attr-defined]
    assert limits.max_total_chars == 20_000_000  # type: ignore[attr-defined]
    assert limits.max_output_chars == 10_000_000  # type: ignore[attr-defined]
    assert limits.max_chars_per_page == 100_000  # type: ignore[attr-defined]


def test_parsers_effective_limits_override(tmp_path: Path) -> None:
    """`ExtractionConfig` explícita manda, y `max_input_bytes` sigue a `max_file_bytes`."""
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")
    extraction = ExtractionConfig(
        max_file_bytes=209_715_200, max_total_chars=30_000_000, max_output_chars=15_000_000
    )

    parsers.extract_text(pdf, extraction=extraction)

    limits = _captured_limits()
    assert limits.max_input_bytes == 209_715_200  # type: ignore[attr-defined]
    assert limits.max_total_chars == 30_000_000  # type: ignore[attr-defined]
    assert limits.max_output_chars == 15_000_000  # type: ignore[attr-defined]


def test_convert_local_effective_limits_from_vault_toml(tmp_path: Path) -> None:
    """`convert_local(vault_root=…)` lee `[extraction]` del TOML del vault (nunca lanza)."""
    vault = tmp_path / "vault"
    config_dir = vault / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(
        "[extraction]\nmax_file_bytes = 209715200\nmax_total_chars = 30000000\n"
        "max_output_chars = 15000000\n",
        encoding="utf-8",
    )
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    convert.convert_local(pdf, source_uri="00-resources/libro.pdf", vault_root=vault)

    limits = _captured_limits()
    assert limits.max_input_bytes == 209_715_200  # type: ignore[attr-defined]
    assert limits.max_total_chars == 30_000_000  # type: ignore[attr-defined]
    assert limits.max_output_chars == 15_000_000  # type: ignore[attr-defined]


@pytest.mark.parametrize(
    "message,kind,chars",
    [
        ("PDF total character limit exceeded", "pdf_total_chars", 30_000_000),
        ("PDF output character limit exceeded", "pdf_output_chars", 15_000_000),
        ("PDF per-page character limit exceeded", "pdf_per_page_chars", 100_000),
        ("PDF input byte limit exceeded", "pdf_input_bytes", 209_715_200),
    ],
)
def test_parsers_limit_kind_and_chars_from_pin_message(
    tmp_path: Path, message: str, kind: str, chars: int
) -> None:
    """Cada literal real del pin ⇒ `ExtractionError.limit_kind/limit_chars` efectivos."""
    _FakeMarkItDown.fail_with = ResourceLimitExceeded(message)
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")
    extraction = ExtractionConfig(
        max_file_bytes=209_715_200, max_total_chars=30_000_000, max_output_chars=15_000_000
    )

    with pytest.raises(parsers.ExtractionError) as excinfo:
        parsers.extract_text(pdf, extraction=extraction)

    assert excinfo.value.limit_kind == kind
    assert excinfo.value.limit_chars == chars


def test_classify_probe_carries_limit_feedback(tmp_path: Path) -> None:
    """Probe del walk: el límite liga ⇒ `SkippedSource` con size + limit_kind/chars."""
    _FakeMarkItDown.fail_with = ResourceLimitExceeded("PDF total character limit exceeded")
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    pdf = resources / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    item = source.classify_file(
        vault,
        pdf,
        max_file_bytes=source.DEFAULT_MAX_FILE_BYTES,
        probe_extraction=True,
        extraction=ExtractionConfig(max_total_chars=30_000_000),
    )

    assert isinstance(item, source.SkippedSource)
    assert item.reason is source.SkipReason.EXTRACTION_FAILED
    assert item.size_bytes == pdf.stat().st_size
    assert item.limit_kind == "pdf_total_chars"
    assert item.limit_chars == 30_000_000


def test_convert_limit_is_typed_not_source_unreachable(tmp_path: Path) -> None:
    """`convert_local` ante límite ⇒ `ExtractionLimitError` con kind/valor tipados."""
    _FakeMarkItDown.fail_with = ResourceLimitExceeded("PDF total character limit exceeded")
    pdf = tmp_path / "libro.pdf"
    pdf.write_bytes(b"%PDF-1.4 contenido irrelevante para el fake")

    with pytest.raises(convert.ExtractionLimitError) as excinfo:
        convert.convert_local(pdf, source_uri="00-resources/libro.pdf")

    assert excinfo.value.limit_kind == "pdf_total_chars"
    assert excinfo.value.limit_chars == 20_000_000
    payload = errors.extraction_limit_from(excinfo.value)
    assert payload is not None
    assert payload["error"]["code"] == "VALIDATION_ERROR"  # type: ignore[index]
    assert payload["error"]["details"] == {  # type: ignore[index]
        "limit_kind": "pdf_total_chars",
        "limit_chars": 20_000_000,
    }


def test_convert_handler_answers_honestly_on_limit(tmp_path: Path) -> None:
    """La cola del conversor: límite ⇒ `VALIDATION_ERROR` honesto, nunca `SOURCE_UNREACHABLE`."""

    async def _run() -> str:
        raise convert.ExtractionLimitError("pdf_total_chars", 20_000_000)

    result = asyncio.run(
        write_converted(
            run_convert=_run,
            target=tmp_path / "salida.md",
            source_uri="00-resources/libro.pdf",
            vault_root=tmp_path,
            tool="convert_document",
            logger=logging.getLogger("test_pdf_limits"),
        )
    )

    error = result["error"]  # type: ignore[assignment]
    assert error["code"] == "VALIDATION_ERROR"  # type: ignore[index]
    assert error["code"] != "SOURCE_UNREACHABLE"  # type: ignore[index]
    assert "límite de procesamiento" in error["message"]  # type: ignore[index]
    assert error["details"] == {  # type: ignore[index]
        "limit_kind": "pdf_total_chars",
        "limit_chars": 20_000_000,
    }


def test_worker_protocol_carries_limit() -> None:
    """El hijo escribe `LIMIT:<kind>:<chars>`; el padre lo reconstruye tipado."""
    worker_error = _worker_error("LIMIT:pdf_output_chars:10000000\n", 5)

    assert worker_error.kind == "ExtractionLimitError"
    assert worker_error.limit_kind == "pdf_output_chars"
    assert worker_error.limit_chars == 10_000_000
