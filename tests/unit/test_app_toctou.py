"""TOCTOU re-check of `app.index_file`: a file growing after classify fails isolated."""

from __future__ import annotations

import asyncio
from pathlib import Path

import pytest
from tepochcalli_flow import app, source


def test_index_file_raises_when_file_grows_after_classify(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The post-classify re-check detects the growth and fails the per-file component."""
    nota = tmp_path / "nota.md"
    nota.write_text("1234567890", encoding="utf-8")  # >2 bytes
    monkeypatch.setattr(source, "DEFAULT_MAX_FILE_BYTES", 2)
    work = app._SealWork(
        file=app._FileWork(
            relative_path="nota.md", content_hash="hash-irrelevante", absolute_path=str(nota)
        ),
        payloads=(),
        failure_reason=None,
    )

    with pytest.raises(ValueError, match="changed during the pass"):
        asyncio.run(
            app.index_file(
                work,
                table=None,  # type: ignore[arg-type]  # never reached on this branch
                config=None,  # type: ignore[arg-type]
            )
        )
