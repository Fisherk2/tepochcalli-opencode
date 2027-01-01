"""T10: `convert_base64` handler — type hint → bytes → disk → summary (unit).

Sources of truth:

* tasks/todo.md T10 AC (b)-(i) — `format` or `filename` with a known extension
(no hint ⇒ `VALIDATION_ERROR` naming `list_formats`, D38); invalid base64
⇒ `VALIDATION_ERROR` (never `INTERNAL`); `output_path` with the
B′ boundary; `source_uri` = `filename` or `base64:<sha256-8>`; the same
5-key summary and T9's idempotency (D66).
* docs/adr/adr-009-conversor-resumen-sin-cuerpo.md §D37/D38, §D39, §D66.
* specs/spec-markitdown.md §Contract, §Destination/idempotency.

FAKE seams (T9 pattern): the real conversion lives in
`tests/integration/test_mcp_convert_base64.py`.
"""

from __future__ import annotations

import asyncio
import base64
import hashlib
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
from tepochcalli_mcp import formats, paths, summary
from tepochcalli_mcp.tools import convert_base64 as handler

DATA = b"docx sintetico"
"""Document bytes: the happy case needs no real `.docx` (that is integration)."""

ENCODED = base64.b64encode(DATA).decode("ascii")
"""The same content in base64, exactly as the agent sends it."""

CONTENT = "# Informe\n\ncuerpo convertido\n"
"""Markdown the fake seam returns on the happy path."""


def _returning(markdown: str) -> Callable[..., Awaitable[str]]:
    """Async fake seam always returning `markdown` (F2.3: async seam)."""

    async def _convert(*_args: object, **_kwargs: object) -> str:
        return markdown

    return _convert


DIGEST8 = hashlib.sha256(DATA).hexdigest()[:8]
"""The first 8 hex of the sha256: the identity of `source_uri` with no `filename` (D38)."""


def _vault(tmp_path: Path) -> Path:
    """Minimal vault with `00-resources/` (default destination)."""
    vault = tmp_path / "vault"
    (vault / "00-resources").mkdir(parents=True)
    return vault


def _run(
    data: str = ENCODED,
    output_path: str | None = None,
    format: str | None = None,
    filename: str | None = None,
    *,
    vault: Path,
    convert: Callable[..., Awaitable[str]] | None = None,
) -> tuple[dict[str, object], list[dict[str, object]]]:
    """Run the handler with fake seams; returns `(payload, convert calls)`."""
    calls: list[dict[str, object]] = []

    async def fake_convert(
        raw: bytes, *, filename: str | None, extension: str, source_uri: str
    ) -> str:
        calls.append(
            {"data": raw, "filename": filename, "extension": extension, "source_uri": source_uri}
        )
        return CONTENT

    payload = asyncio.run(
        handler.convert_base64(
            data,
            output_path,
            format,
            filename,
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


def _catalog(payload: dict[str, object]) -> dict[str, object]:
    """`details` of the catalog error: the `list_formats` list (D39)."""
    error = payload["error"]
    assert isinstance(error, dict)
    details = error["details"]
    assert isinstance(details, dict)
    return details


# --- happy path: type hint, decoding and summary -------------------------


def test_filename_gives_the_source_uri_and_the_default_destination(tmp_path: Path) -> None:
    """`filename` ⇒ `source_uri` = filename (D38); destination `00-resources/<slug>.md`."""
    vault = _vault(tmp_path)

    payload, calls = _run(filename="informe.docx", vault=vault)

    assert list(payload) == ["written_to", "source_uri", "bytes", "chars", "preview"]
    assert "ok" not in payload, "D36: success is the absence of error"
    assert payload["written_to"] == "00-resources/informe.md"
    assert payload["source_uri"] == "informe.docx"
    assert calls == [
        {
            "data": DATA,
            "filename": "informe.docx",
            "extension": ".docx",
            "source_uri": "informe.docx",
        }
    ]
    written = vault / "00-resources" / "informe.md"
    assert written.read_text(encoding="utf-8") == CONTENT
    assert payload == summary.build_summary(written, source_uri="informe.docx", vault_root=vault)


def test_without_filename_the_source_uri_is_the_base64_sha_prefix(tmp_path: Path) -> None:
    """With no `filename`: `base64:<sha256-8>` and a destination derived from that same identity."""
    vault = _vault(tmp_path)

    payload, calls = _run(format="docx", vault=vault)

    assert payload["source_uri"] == f"base64:{DIGEST8}"
    assert payload["written_to"] == f"00-resources/base64-{DIGEST8}.docx"
    assert calls[0]["source_uri"] == f"base64:{DIGEST8}"
    assert calls[0]["extension"] == ".docx"
    assert calls[0]["filename"] is None


def test_explicit_output_path_and_format_are_respected(tmp_path: Path) -> None:
    """Explicit `output_path` + `format` forcing the extension (D37)."""
    vault = _vault(tmp_path)
    (vault / "00-resources" / "fuentes").mkdir()

    payload, _calls = _run(
        output_path="00-resources/fuentes/x.md", format="pdf", filename="informe.docx", vault=vault
    )

    assert payload["written_to"] == "00-resources/fuentes/x.pdf"
    assert (vault / "00-resources" / "fuentes" / "x.pdf").is_file()


# --- mandatory type hint (D38) ----------------------------------------------


@pytest.mark.parametrize("filename", [None, "informe"])
def test_no_type_hint_is_validation_error_naming_list_formats(
    tmp_path: Path, filename: str | None
) -> None:
    """With neither `format` nor a known extension ⇒ `VALIDATION_ERROR` naming `list_formats`."""
    vault = _vault(tmp_path)

    payload, calls = _run(filename=filename, vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert "list_formats" in payload["error"]["message"]
    assert _catalog(payload) == {"formats": list(formats.SUPPORTED_FORMATS)}
    assert calls == [], "with no type hint the extractor is not guessed (D38)"


def test_an_unknown_hint_is_validation_error_with_the_catalog(tmp_path: Path) -> None:
    """Hint present but outside the catalog ⇒ `VALIDATION_ERROR` with the list."""
    vault = _vault(tmp_path)

    payload, calls = _run(format="bin", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert _catalog(payload) == {"formats": list(formats.SUPPORTED_FORMATS)}
    assert calls == []


# --- invalid base64: VALIDATION_ERROR, never INTERNAL (AC (d)) --------------------


@pytest.mark.parametrize("data", ["no-es-base64!!", "####", "abc"])
def test_invalid_base64_is_validation_error_and_never_reaches_the_seam(
    tmp_path: Path, data: str
) -> None:
    """`b64decode(validate=True)` fails ⇒ `VALIDATION_ERROR` with no conversion nor writing."""
    vault = _vault(tmp_path)

    payload, calls = _run(data=data, filename="informe.docx", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert payload["error"]["details"] == {"field": "data"}
    assert calls == []
    assert list((vault / "00-resources").iterdir()) == []


# --- B′ boundary of the destination (D31) ------------------------------------------------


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

    payload, calls = _run(output_path=output_path, filename="informe.docx", vault=vault)

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert calls == [], "the destination boundary is validated BEFORE converting (D31)"
    assert not outside.exists()
    assert not external.exists()


def test_missing_parent_of_the_output_path_is_validation_error(tmp_path: Path) -> None:
    """The destination's parent must exist as a directory inside the vault (D64)."""
    vault = _vault(tmp_path)

    payload, _calls = _run(
        output_path="00-resources/fuentes/x.md", filename="informe.docx", vault=vault
    )

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert payload["error"]["details"]["exists"] is False


# --- no text layer: SOURCE_UNREACHABLE with OCR guide, no partials ------------


@pytest.mark.parametrize("markdown", ["", "   \n\t\n"])
def test_empty_markdown_is_source_unreachable_with_the_ocr_guide(
    tmp_path: Path, markdown: str
) -> None:
    """Scanned with no text ⇒ `SOURCE_UNREACHABLE` (OCR guide) and ZERO partials on disk."""
    vault = _vault(tmp_path)

    payload, _calls = _run(filename="informe.docx", vault=vault, convert=_returning(markdown))

    assert _error_code(payload) == "SOURCE_UNREACHABLE"
    assert "OCR" in payload["error"]["message"]
    assert not (vault / "00-resources" / "informe.md").exists(), "no partials"


def test_unexpected_conversion_failure_is_source_unreachable(tmp_path: Path) -> None:
    """A broken converter ⇒ `SOURCE_UNREACHABLE` with the typed cause; nothing written."""

    async def broken(*_args: object, **_kwargs: object) -> str:
        raise RuntimeError("corrupto")

    vault = _vault(tmp_path)

    payload, _calls = _run(filename="informe.docx", vault=vault, convert=broken)

    assert _error_code(payload) == "SOURCE_UNREACHABLE"
    assert payload["error"]["details"] == {"cause": "RuntimeError"}
    assert not (vault / "00-resources" / "informe.md").exists()


# --- idempotency (D66) -----------------------------------------------------------


def test_identical_conversions_are_idempotent_and_do_not_touch_the_file(tmp_path: Path) -> None:
    """Two identical calls ⇒ same success answer and intact mtime."""
    vault = _vault(tmp_path)
    first, _calls = _run(filename="informe.docx", vault=vault)
    written = vault / "00-resources" / "informe.md"
    stamp = written.stat().st_mtime_ns

    second, _calls = _run(filename="informe.docx", vault=vault)

    assert second == first
    assert written.stat().st_mtime_ns == stamp


def test_different_content_on_an_existing_destination_is_validation_error(
    tmp_path: Path,
) -> None:
    """D66: different content ⇒ `VALIDATION_ERROR` with an alternative; original intact."""
    vault = _vault(tmp_path)
    _run(filename="informe.docx", vault=vault)
    original = (vault / "00-resources" / "informe.md").read_text(encoding="utf-8")

    payload, _calls = _run(
        filename="informe.docx",
        vault=vault,
        convert=_returning("# Otro\n\ncontenido distinto\n"),
    )

    assert _error_code(payload) == "VALIDATION_ERROR"
    assert "output_path" in payload["error"]["message"]
    assert payload["error"]["details"]["suggested"] == "informe-2.md"
    assert (vault / "00-resources" / "informe.md").read_text(encoding="utf-8") == original


# --- W-08 (5-axis review): `data` size cap --------------------------------------


def test_decode_rejects_base64_beyond_the_size_cap() -> None:
    """W-08: >140M base64 chars (~100MB decoded) ⇒ `VaultPathError` with the cap.

    The bytes travel IN the agent's CONTEXT: uncapped, decoding would be
    a memory DoS in the vault process.
    """
    with pytest.raises(paths.VaultPathError, match="140000000"):
        handler._decode("A" * (140_000_000 + 1))


def test_decode_accepts_exactly_the_size_cap() -> None:
    """W-08, exact limit: `len(data) == 140_000_000` does NOT trip the cut (it will use `>`)."""
    decoded = handler._decode("A" * 140_000_000)
    assert len(decoded) == 105_000_000, "4 base64 chars → 3 decoded bytes"
