"""T9: `convert_document` handler — B′ edge → seam → writing → summary (unit).

Sources of truth:

* tasks/todo.md T9 AC (a)-(l) — nonexistent `path` or directory ⇒
`VALIDATION_ERROR` (never `INTERNAL`/`SOURCE_UNREACHABLE`); omitted `output_path`
⇒ `00-resources/<slug>.md`; `format` forces the extension; outside the
catalog ⇒ `VALIDATION_ERROR` with the list; empty markdown ⇒
`SOURCE_UNREACHABLE` with the OCR guide and **no** partials; D66
idempotency; the answer is EXACTLY the 5-key summary.
* docs/adr/adr-009-conversor-resumen-sin-cuerpo.md §4 (D31/D36/D37/D39/D64/D66).
* specs/spec-markitdown.md §Contract, §Catalog, §Destination/idempotency.

Exercised with FAKE seams (T5 pattern): `vault_root` and `convert` are
injected by the composition root in production; here the domain is tested with no
markitdown. The REAL conversion lives in `tests/integration/test_mcp_convert_document.py`
and the body's absence from the wire (OM-1) is graded there, over stdio.
"""

from __future__ import annotations

import asyncio
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
from tepochcalli_mcp import formats, summary
from tepochcalli_mcp.tools import convert_document as handler

CONTENT = "# Informe\n\ncuerpo convertido\n"
"""Short markdown the fake seam returns on the happy path."""


def _returning(markdown: str) -> Callable[..., Awaitable[str]]:
    """Async fake seam always returning `markdown` (F2.3: async seam)."""

    async def _convert(*_args: object, **_kwargs: object) -> str:
        return markdown

    return _convert


def _vault(tmp_path: Path) -> Path:
    """Minimal vault: `00-resources/` (default destination) and an input document."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    (vault / "documentos").mkdir()
    (vault / "documentos" / "informe.docx").write_bytes(b"docx sintetico")
    (vault / "documentos" / "datos.bin").write_bytes(b"binario sin converter")
    return vault


def _run(
    path: str,
    output_path: str | None = None,
    format: str | None = None,
    *,
    vault: Path,
    convert: Callable[..., Awaitable[str]] | None = None,
) -> tuple[dict[str, object], list[tuple[Path, str]]]:
    """Run the handler with fake seams; returns `(payload, convert calls)`."""
    calls: list[tuple[Path, str]] = []

    async def fake_convert(
        source: Path, *, source_uri: str, extension_hint: str | None = None
    ) -> str:
        calls.append((source, source_uri))
        return CONTENT

    payload = asyncio.run(
        handler.convert_document(
            path,
            output_path,
            format,
            vault_root=lambda: vault,
            convert=convert or fake_convert,
        )
    )
    return payload, calls


def _error_code(payload: dict[str, object]) -> object:
    """Code of the error payload (the success path has no `error` key)."""
    error = payload.get("error")
    assert isinstance(error, dict)
    return error["code"]


# --- happy path: 5-key summary --------------------------------------------


def test_success_writes_the_file_and_returns_exactly_the_five_key_summary(
    tmp_path: Path,
) -> None:
    """Omitted `output_path` ⇒ `00-resources/<slug>.md`; answer = `build_summary`."""
    vault = _vault(tmp_path)

    payload, calls = _run("documentos/informe.docx", vault=vault)

    assert list(payload) == ["written_to", "source_uri", "bytes", "chars", "preview"]
    assert "ok" not in payload, "D36: success is the absence of error"
    assert payload["written_to"] == "00-resources/informe.md"
    assert payload["source_uri"] == "documentos/informe.docx"
    assert calls == [(vault / "documentos" / "informe.docx", "documentos/informe.docx")]
    written = vault / "00-resources" / "informe.md"
    assert written.read_text(encoding="utf-8") == CONTENT
    assert payload == summary.build_summary(
        written, source_uri="documentos/informe.docx", vault_root=vault
    )


def test_the_written_markdown_has_no_frontmatter_or_converted_at(tmp_path: Path) -> None:
    """D36: the frontmatter (`converted_at`) is exclusive to `add_source` — here it would.

    break D66.
    """
    vault = _vault(tmp_path)

    _run("documentos/informe.docx", vault=vault)

    text = (vault / "00-resources" / "informe.md").read_text(encoding="utf-8")
    assert text == CONTENT
    assert not text.startswith("---")
    assert "converted_at" not in text


def test_explicit_output_path_is_respected(tmp_path: Path) -> None:
    """Explicit `output_path` inside the vault (existing subfolder) is used as-is."""
    vault = _vault(tmp_path)
    (vault / "00-resources" / "fuentes").mkdir()

    payload, _calls = _run(
        "documentos/informe.docx", "00-resources/fuentes/informe.md", vault=vault
    )

    assert payload["written_to"] == "00-resources/fuentes/informe.md"
    assert (vault / "00-resources" / "fuentes" / "informe.md").is_file()


def test_format_forces_the_destination_extension(tmp_path: Path) -> None:
    """`format` is a type hint AND forces the destination extension (AC (e))."""
    vault = _vault(tmp_path)

    defaulted, _calls = _run("documentos/datos.bin", format="docx", vault=vault)
    explicit, _calls = _run("documentos/datos.bin", "00-resources/x.md", "pdf", vault=vault)

    assert defaulted["written_to"] == "00-resources/datos.docx"
    assert explicit["written_to"] == "00-resources/x.pdf"


def test_format_is_also_the_conversion_hint_for_a_suffixless_file(tmp_path: Path) -> None:
    """W-06 (owner's order): `format` forces the destination suffix AND is the hint.

    Extensionless `informe` + `format=".txt"` ⇒ it converts (`StreamInfo.
    extension` arrives via the seam): today the converter sees no hint at all and
    answers a misleading `UnsupportedFormatException`.
    """
    vault = _vault(tmp_path)
    plain = vault / "documentos" / "informe"
    plain.write_text("cuerpo plano\n", encoding="utf-8")
    hints: list[str | None] = []

    async def convert(source: Path, *, source_uri: str, extension_hint: str | None) -> str:
        hints.append(extension_hint)
        assert source_uri == "documentos/informe"
        return CONTENT

    payload, _calls = _run("documentos/informe", format=".txt", vault=vault, convert=convert)

    assert "error" not in payload
    assert hints == [".txt"], "the conversion hint arrives via the seam"
    assert payload["written_to"] == "00-resources/informe.txt"
    assert (vault / "00-resources" / "informe.txt").read_text(encoding="utf-8") == CONTENT


# --- B′ boundary and existence/type (D31/D64) --------------------------------------


def test_missing_path_is_validation_error_without_converting(tmp_path: Path) -> None:
    """Nonexistent `path` ⇒ `VALIDATION_ERROR` with `details.suggestions`, no seam."""
    vault = _vault(tmp_path)

    payload, calls = _run("Documentos/informe.docx", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert calls == [], "decided at the edge, BEFORE touching markitdown (D64)"
    details = payload["error"]["details"]
    assert details["exists"] is False
    assert details["suggestions"] == ["documentos"]


def test_a_directory_as_path_is_validation_error_not_internal(tmp_path: Path) -> None:
    """A `path` that is a directory ⇒ `VALIDATION_ERROR` with `{expected, found}`."""
    vault = _vault(tmp_path)

    payload, calls = _run("documentos", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert calls == []
    assert payload["error"]["details"] == {
        "requested": "documentos",
        "exists": True,
        "expected": "file",
        "found": "directory",
    }


@pytest.mark.parametrize(
    "output_path", ["../fuera.md", "/etc/fuera.md", "00-resources/../fuera.md"]
)
def test_output_path_outside_the_vault_is_rejected_and_nothing_is_written(
    tmp_path: Path, output_path: str
) -> None:
    """B′: `..` or external absolute ⇒ `VALIDATION_ERROR`; the external file is NOT created."""
    vault = _vault(tmp_path)
    outside = tmp_path / "fuera.md"
    external = Path("/etc/fuera.md")

    payload, calls = _run("documentos/informe.docx", output_path, vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert calls == [], "the destination boundary is validated BEFORE converting (D31)"
    assert not outside.exists()
    assert not external.exists()


def test_missing_parent_of_the_output_path_is_validation_error(tmp_path: Path) -> None:
    """The destination's parent must exist as a directory inside the vault (D64)."""
    vault = _vault(tmp_path)

    payload, _calls = _run("documentos/informe.docx", "00-resources/fuentes/x.md", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert payload["error"]["details"]["exists"] is False


# --- format catalog (D39) ---------------------------------------------------


def test_extension_outside_the_catalog_is_validation_error_with_the_list(
    tmp_path: Path,
) -> None:
    """Extension outside the catalog ⇒ `VALIDATION_ERROR` with the list; no conversion."""
    vault = _vault(tmp_path)

    payload, calls = _run("documentos/datos.bin", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert calls == []
    assert payload["error"]["details"] == {"formats": list(formats.SUPPORTED_FORMATS)}


def test_unsupported_format_from_the_seam_maps_to_validation_error(tmp_path: Path) -> None:
    """Seam `UnsupportedFormatError` ⇒ `VALIDATION_ERROR` with the list (D39)."""

    async def unsupported(
        _source: Path, *, source_uri: str, extension_hint: str | None = None
    ) -> str:
        raise formats.UnsupportedFormatError(f"sin convertidor para {source_uri}")

    vault = _vault(tmp_path)

    payload, _calls = _run("documentos/informe.docx", vault=vault, convert=unsupported)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert payload["error"]["details"] == {"formats": list(formats.SUPPORTED_FORMATS)}


# --- no text layer: SOURCE_UNREACHABLE with OCR guide, no partials ------------


@pytest.mark.parametrize("markdown", ["", "   \n\t\n"])
def test_empty_markdown_is_source_unreachable_with_the_ocr_guide(
    tmp_path: Path, markdown: str
) -> None:
    """Scanned with no text ⇒ `SOURCE_UNREACHABLE` (OCR guide) and ZERO partials on disk."""
    vault = _vault(tmp_path)

    payload, _calls = _run("documentos/informe.docx", vault=vault, convert=_returning(markdown))

    assert _error_code(payload) == "SOURCE_UNREACHABLE"
    assert "OCR" in payload["error"]["message"]
    assert not (vault / "00-resources" / "informe.md").exists(), "no partials"


# --- idempotency (D66) -----------------------------------------------------------


def test_identical_conversions_are_idempotent_and_do_not_touch_the_file(
    tmp_path: Path,
) -> None:
    """Two identical calls ⇒ same success answer and intact mtime."""
    vault = _vault(tmp_path)
    first, _calls = _run("documentos/informe.docx", vault=vault)
    written = vault / "00-resources" / "informe.md"
    stamp = written.stat().st_mtime_ns

    second, _calls = _run("documentos/informe.docx", vault=vault)

    assert second == first
    assert written.stat().st_mtime_ns == stamp


def test_different_content_on_an_existing_destination_is_validation_error(
    tmp_path: Path,
) -> None:
    """D66: different content ⇒ `VALIDATION_ERROR` with an alternative; original intact."""
    vault = _vault(tmp_path)
    _run("documentos/informe.docx", vault=vault)
    original = (vault / "00-resources" / "informe.md").read_text(encoding="utf-8")

    payload, _calls = _run(
        "documentos/informe.docx",
        vault=vault,
        convert=_returning("# Otro\n\ncontenido distinto\n"),
    )

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert "output_path" in payload["error"]["message"]
    assert payload["error"]["details"]["suggested"] == "informe-2.md"
    assert (vault / "00-resources" / "informe.md").read_text(encoding="utf-8") == original


def test_unexpected_conversion_failure_is_source_unreachable(tmp_path: Path) -> None:
    """A broken converter ⇒ `SOURCE_UNREACHABLE` with the typed cause; nothing written."""

    async def broken(_source: Path, *, source_uri: str, extension_hint: str | None = None) -> str:
        raise RuntimeError("corrupto")

    vault = _vault(tmp_path)

    payload, _calls = _run("documentos/informe.docx", vault=vault, convert=broken)

    assert _error_code(payload) == "SOURCE_UNREACHABLE"
    assert payload["error"]["details"] == {"cause": "RuntimeError"}
    assert not (vault / "00-resources" / "informe.md").exists()


# --- W-05 (5-axis review): `_convert_tail`'s log does not leak the URI -------------------


def test_conversion_failure_log_redacts_and_truncates_the_uri(
    caplog: pytest.LogCaptureFixture,
) -> None:
    """W-05: `logger.exception` redacts credentials (`redact_uri`) and truncates to 300 chars.

    The URI leaked as it entered the stderr log (axis-4 review W-05): the
    credential in the query (`pwd=…`) cannot escape via the log-forge dimension.
    """
    import logging

    from tepochcalli_mcp.tools._convert_tail import write_converted

    tail_uri = "https://api.com/i" + "p" * 900 + ".pdf?pwd=secret123"

    async def raising() -> str:
        msg = "corrupto"
        raise ValueError(msg)

    with caplog.at_level(logging.ERROR, logger="test.convert.log"):
        payload = asyncio.run(
            write_converted(
                run_convert=raising,
                target=Path("/tmp/irrelevante.md"),
                source_uri=tail_uri,
                vault_root=Path("/tmp"),
                tool="convert_document",
                logger=logging.getLogger("test.convert.log"),
            )
        )

    assert _error_code(payload) == "SOURCE_UNREACHABLE"
    record = next(r for r in caplog.records if r.message.startswith("convert_document:"))
    massage = record.getMessage()
    assert "secret123" not in massage, "the secret query does NOT reach the log in clear text"
    assert len(massage) < 400, "truncated to ~300 chars (the path was 900)"
