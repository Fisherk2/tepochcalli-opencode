"""Limit feedback in `files[]`: oversized with size/limit and PDF cap with kind/chars.

No full engine: `_indexable_items` (real tmp walk) for the `oversized`
skip and `index_file` (sealed, as in `test_app_toctou`) for the extraction
limit error; wire serialization only lets through applicable fields.
Zero network, zero model.
"""

from __future__ import annotations

import asyncio
from pathlib import Path

import pytest
from tepochcalli_flow import app, source
from tepochcalli_flow.config import Config, ExtractionConfig


def test_oversized_skip_carries_effective_size_and_limit(tmp_path: Path) -> None:
    """`classify_file`: oversized ⇒ real observed `SkippedSource.size_bytes`."""
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    big = resources / "grande.pdf"
    big.write_bytes(b"x" * 20)

    item = source.classify_file(vault, big, max_file_bytes=10)

    assert isinstance(item, source.SkippedSource)
    assert item.reason is source.SkipReason.OVERSIZED
    assert item.size_bytes == 20


def test_indexable_items_oversized_file_detail_has_size_and_limit(tmp_path: Path) -> None:
    """Walk builder: `oversized` ⇒ effective `FileDetail(size_bytes, limit_bytes)`."""
    vault = tmp_path / "vault"
    resources = vault / "00-resources"
    resources.mkdir(parents=True)
    (resources / "grande.pdf").write_bytes(b"x" * 20)
    extraction = ExtractionConfig(max_file_bytes=10)

    _items, _scanned, _candidates, skips = asyncio.run(
        app._indexable_items(vault, ("00-resources",), extraction=extraction)
    )

    (detail,) = skips
    assert detail.reason == "oversized"
    assert detail.size_bytes == 20
    assert detail.limit_bytes == 10
    assert detail.size_bytes is not None and detail.limit_bytes is not None
    assert detail.size_bytes > detail.limit_bytes


def test_index_file_limit_failure_carries_kind_and_walk_size(tmp_path: Path) -> None:
    """Sealed: limit `extraction_failed` ⇒ kind/chars + walk size, with no limit_bytes."""
    nota = tmp_path / "libro.pdf"
    nota.write_bytes(b"%PDF-1.4 contenido")
    app._clear_pass_outcomes()
    work = app._SealWork(
        file=app._FileWork(
            relative_path="00-resources/libro.pdf",
            content_hash="hash-irrelevante",
            absolute_path=str(nota),
            size_bytes=nota.stat().st_size,
        ),
        payloads=None,
        failure_reason="extraction_failed",
        limit_kind="pdf_total_chars",
        limit_chars=20_000_000,
    )
    config = Config(models_dir=tmp_path)

    with pytest.raises(RuntimeError, match="extraction_failed"):
        asyncio.run(app.index_file(work, table=None, config=config))  # type: ignore[arg-type]

    (outcome,) = app._pass_outcomes_snapshot()
    assert outcome.status == "error"
    assert outcome.reason == "extraction_failed"
    assert outcome.limit_kind == "pdf_total_chars"
    assert outcome.limit_chars == 20_000_000
    assert outcome.size_bytes == nota.stat().st_size
    assert outcome.limit_bytes is None  # it is not a size discard: documented


def test_wire_serialization_only_includes_applicable_limit_fields(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`_refresh_once`: limits only when applicable; indexed with no new noise."""
    from tepochcalli_flow import app as flow_app
    from tepochcalli_flow.models import FileDetail, RefreshReport
    from tepochcalli_mcp import server as mcp_server

    def fake_refresh(_directories: object = None, *, latency_gate: bool = True) -> object:
        return RefreshReport(
            scanned=2,
            indexed=1,
            skipped=1,
            elapsed_ms=5,
            locked=False,
            roots=("00-resources",),
            files=(
                FileDetail(path="00-resources/informe.docx", status="indexed", ms=42),
                FileDetail(
                    path="00-resources/grande.pdf",
                    status="skipped",
                    ms=0,
                    reason="oversized",
                    size_bytes=20,
                    limit_bytes=10,
                ),
            ),
        )

    monkeypatch.setattr(flow_app, "refresh_blocking", fake_refresh)
    report = mcp_server._refresh_once(("00-resources",))

    entries = {entry["path"]: entry for entry in report["files"]}  # type: ignore[union-attr]
    assert entries["00-resources/informe.docx"] == {
        "path": "00-resources/informe.docx",
        "status": "indexed",
        "ms": 42,
    }
    assert entries["00-resources/grande.pdf"] == {
        "path": "00-resources/grande.pdf",
        "status": "skipped",
        "ms": 0,
        "reason": "oversized",
        "size_bytes": 20,
        "limit_bytes": 10,
    }


def test_index_file_embed_failure_carries_no_limit_feedback(tmp_path: Path) -> None:
    """`embed_failed`: no limit fields (size only travels in extraction-limit feedback)."""
    nota = tmp_path / "nota.md"
    nota.write_text("contenido", encoding="utf-8")
    app._clear_pass_outcomes()
    work = app._SealWork(
        file=app._FileWork(
            relative_path="00-resources/nota.md",
            content_hash="hash-irrelevante",
            absolute_path=str(nota),
            size_bytes=nota.stat().st_size,
        ),
        payloads=None,
        failure_reason="embed_failed",
        cause="rate_limited",
    )

    with pytest.raises(RuntimeError, match="embed_failed"):
        asyncio.run(
            app.index_file(work, table=None, config=Config(models_dir=tmp_path))  # type: ignore[arg-type]
        )

    (outcome,) = app._pass_outcomes_snapshot()
    assert outcome.limit_kind is None
    assert outcome.limit_chars is None
    assert outcome.size_bytes is None
    assert outcome.limit_bytes is None
