"""T7 (D31/D66): the atomic, idempotent writer — the SAME function `add_source` uses.

Sources of truth:

* tasks/todo.md T7 AC (f), (k) — `writer.write_atomic` rises from
`tools/add_source.py` (not duplicated); destination with identical bytes ⇒ not
written and the same path is returned; with different bytes ⇒ typed error
(«elige otro `output_path`») and NEVER overwritten.
* ADR-009 D66 — idempotency is the only semantics that makes retrying safe
with no `overwrite` parameter.
* ADR-011 D63 — `write_atomic` is ours (cocoindex's `declare_file` is the index's
*target state*, not a disk write).

The two rename-failure tests live here since T7: they tested
`handler._write_atomic`, which no longer exists — the function is a single one.
"""

from __future__ import annotations

import asyncio
from pathlib import Path

import pytest
from tepochcalli_mcp import writer
from tepochcalli_mcp.tools import add_source

CONTENT = "# Nota\n\ncuerpo único\n"

REPORT = {"scanned": 1, "indexed": 1, "skipped": 0, "elapsed_ms": 5, "locked": False}
"""Δ report with the `asdict(RefreshReport)` shape (the one the handler expects)."""


def _target(tmp_path: Path) -> Path:
    """Destination inside a real `00-resources/` (the temporary one goes to the SAME directory)."""
    directory = tmp_path / "00-resources"
    directory.mkdir(parents=True, exist_ok=True)
    return directory / "informe.md"


def test_writes_the_file_and_returns_its_path(tmp_path: Path) -> None:
    """Happy path: UTF-8 content at the destination, no orphan temporaries."""
    target = _target(tmp_path)

    written = writer.write_atomic(target, CONTENT)

    assert written == target
    assert target.read_text(encoding="utf-8") == CONTENT
    assert sorted(p.name for p in target.parent.iterdir()) == ["informe.md"]


def test_temporary_is_cleaned_up_and_the_error_reraised(tmp_path: Path) -> None:
    """Failure BEFORE the rename ⇒ the `.tmp` is cleaned (otherwise the walk would index it)."""
    target = _target(tmp_path)

    def _broken_replace(_src: object, _dst: object) -> None:
        raise OSError("cross-device link")

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(writer.os, "replace", _broken_replace)
        with pytest.raises(OSError, match="cross-device"):
            writer.write_atomic(target, CONTENT)

    assert not target.exists(), "the destination does not exist: the rename never ran"
    assert list(target.parent.iterdir()) == [], "the temporary is cleaned on the failure branch"


def test_refuses_to_overwrite_a_target_with_different_bytes(tmp_path: Path) -> None:
    """D66: different content ⇒ error with an alternative name; the original intact."""
    target = _target(tmp_path)
    target.write_text("previa editada a mano\n", encoding="utf-8")

    with pytest.raises(writer.paths.VaultPathError) as excinfo:
        writer.write_atomic(target, CONTENT)

    assert "output_path" in str(excinfo.value)
    assert excinfo.value.details is not None
    assert excinfo.value.details["requested"] == "informe.md"
    assert excinfo.value.details["exists"] is True
    assert excinfo.value.details["suggested"] == "informe-2.md"
    assert target.read_text(encoding="utf-8") == "previa editada a mano\n"


def test_a_directory_at_the_destination_is_a_validation_error(tmp_path: Path) -> None:
    """A directory where a file is expected ⇒ correctable error, not `IsADirectoryError` ⇒.

    INTERNAL.
    """
    target = _target(tmp_path)
    target.mkdir()

    with pytest.raises(writer.paths.VaultPathError) as excinfo:
        writer.write_atomic(target, CONTENT)

    assert excinfo.value.details is not None
    assert excinfo.value.details["expected"] == "file"
    assert excinfo.value.details["found"] == "directory"


# --- idempotency (D66) ----------------------------------------------------------


def test_identical_bytes_are_not_rewritten(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Same bytes ⇒ returns the same path WITHOUT touching the disk (nor the mtime)."""
    target = _target(tmp_path)
    first = writer.write_atomic(target, CONTENT)
    stamp = target.stat().st_mtime_ns

    def _bomb(*_args: object) -> None:
        raise AssertionError("no debe reescribirse un destino idéntico")

    monkeypatch.setattr(writer.os, "replace", _bomb)
    second = writer.write_atomic(target, CONTENT)

    assert second == first
    assert target.stat().st_mtime_ns == stamp
    assert target.read_text(encoding="utf-8") == CONTENT


# --- a single implementation (the writer is shared with `add_source`) --------


def test_add_source_uses_the_shared_writer(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`add_source` has NO copy: it calls `writer.write_atomic` (AC (f))."""
    calls: list[Path] = []
    real = writer.write_atomic

    def _spy(target: Path, content: str) -> Path:
        calls.append(target)
        return real(target, content)

    monkeypatch.setattr(writer, "write_atomic", _spy)

    source = tmp_path / "staging" / "notas.md"
    source.parent.mkdir(parents=True)
    source.write_text("# Nota\n\nfuente real dentro del vault\n", encoding="utf-8")

    async def _convert(_uri: str) -> str:
        return CONTENT

    payload = asyncio.run(
        add_source.add_source(
            source.as_uri(),
            None,
            vault_root=lambda: tmp_path,
            convert=_convert,
            refresh=lambda: dict(REPORT),
            embedder_available=lambda: True,
            allowed_roots=lambda: ("00-resources",),
        )
    )

    assert payload["ok"] is True
    assert calls == [(tmp_path / "00-resources" / "_inbox" / "notas.md").resolve()]
    assert not hasattr(add_source, "_write_atomic"), "the implementation moved, it was not copied"


# --- W-11 (5-axis review): the proposed alternative must be USABLE ---------------------


def test_alternative_with_a_non_md_suffix_suggests_a_free_name(tmp_path: Path) -> None:
    """W-11: existing `x.pdf` destination ⇒ `suggested` ≠ `x.pdf` and truly free.

    Before, `paths.available_name` checked collisions with the `.md` suffix
    and the later `.with_suffix(target.suffix)` did NOT revalidate: an existing `x.pdf`
    returned `x.pdf` itself as the “alternative”.
    """
    target = tmp_path / "x.pdf"
    target.write_bytes(b"previo")
    another_pdf = tmp_path / "x-2.pdf"
    another_pdf.write_bytes(b"otro")

    first = writer._alternative(target)
    assert first == "x-3.pdf", "the -2 is taken too: skip to the next free one"
    assert not (tmp_path / first).exists(), f"the suggested {first!r} is truly free"

    target2 = tmp_path / "y.pdf"
    target2.write_bytes(b"x")
    second = writer._alternative(target2)
    assert second == "y-2.pdf", "with no collision: the first free one with the FINAL SUFFIX"
