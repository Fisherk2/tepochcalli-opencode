"""CLI verifier: vault-relative `source_path` resolution and F1 identity (T2).

The verifier only READS: `_source_slice_ok` resolves `vault_root / source_path`
(never assumes `00-resources/`) and distinguishes “does not apply” (binary extract)
from “not reproducible” (missing original or broken slice). `_live_identity` (TD-13)
never raises: a broken read or extraction is `BROKEN`, not a crash.
"""

from __future__ import annotations

from dataclasses import replace
from pathlib import Path

import pytest
from tepochcalli_flow import verify
from tepochcalli_flow.parsers import extract_text
from tepochcalli_flow.ports import CitedChunk

GOLDEN_VAULT = Path(__file__).parents[1] / "fixtures" / "golden_vault"
GOLDEN_PDF = "00-resources/articulo_dorado.pdf"


def _chunk(source_path: str, text: str, document: str) -> CitedChunk:
    """Build a citation whose slice reproduces `text` inside `document`."""
    start = document.index(text)
    return CitedChunk(
        text=text,
        source_path=source_path,
        heading=None,
        char_start=start,
        char_end=start + len(text),
        score=0.5,
    )


def test_source_slice_resolves_vault_relative_and_detects_missing_or_extract(
    tmp_path: Path,
) -> None:
    """`vault/materiales/a.md` resolves against the vault; missing ⇒ False; extract ⇒ None."""
    document = "# A\n\ncuerpo citado.\n"
    path = tmp_path / "materiales" / "a.md"
    path.parent.mkdir(parents=True)
    path.write_text(document, encoding="utf-8")
    chunk = _chunk("materiales/a.md", "cuerpo citado.", document)

    assert verify._source_slice_ok(tmp_path, chunk) is True
    assert (
        verify._source_slice_ok(tmp_path, replace(chunk, source_path="materiales/otra.md")) is False
    )
    assert verify._source_slice_ok(tmp_path, replace(chunk, offsets_ref="extract")) is None


def test_live_identity_distinguishes_source_from_extract() -> None:
    """`extract` re-extracts the PDF (D50); the same range labelled `source` does not reproduce."""
    extracted = extract_text(GOLDEN_VAULT / GOLDEN_PDF)
    chunk = CitedChunk(
        text=extracted[100:300],
        source_path=GOLDEN_PDF,
        heading=None,
        char_start=100,
        char_end=300,
        score=0.5,
        offsets_ref="extract",
    )

    # Today's extracted text reproduces the slice: the citation is live.
    assert verify._live_identity(GOLDEN_VAULT, chunk) is None
    # The same offsets against the binary as if `source` are NOT a citation.
    assert verify._live_identity(GOLDEN_VAULT, replace(chunk, offsets_ref="source")) == "BROKEN"
    # Missing file ⇒ own severity, never an exception.
    assert verify._live_identity(
        GOLDEN_VAULT, replace(chunk, source_path="00-resources/x.pdf")
    ) == ("MISSING")


def test_live_identity_returns_broken_on_a_non_utf8_source_without_raising(
    tmp_path: Path,
) -> None:
    """Non-UTF-8 bytes ⇒ `BROKEN` with no raise: `_live_identity`'s `except` branch (TD-13).

    Neighbouring tests reach `BROKEN` via slice mismatch or `MISSING`; this
    covers the read exception no other test triggers.
    """
    path = tmp_path / "00-resources" / "nota-rota.md"
    path.parent.mkdir(parents=True)
    path.write_bytes(b"# \xff\xfe\nesto no es UTF-8\n")
    chunk = CitedChunk(
        text="cita inexistente",
        source_path="00-resources/nota-rota.md",
        heading=None,
        char_start=0,
        char_end=16,
        score=0.5,
    )

    # The fixture MUST provoke the exception the `except` branch absorbs: if the
    # read did not fail, this test would cover the mismatch and not the branch (false green).
    with pytest.raises(UnicodeDecodeError):
        path.read_text(encoding="utf-8")

    assert verify._live_identity(tmp_path, chunk) == "BROKEN"
