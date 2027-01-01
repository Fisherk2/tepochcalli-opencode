"""Progress trace: only binaries are traced (TD-2 option B).

The rule pinned here is the NO-noise one: a vault of 10 000 notes cannot
produce 10 000 log lines. The rest of the behaviour (one line per PDF
on stderr, intact JSON, clean stdout) is proven end-to-end in
`tests/integration/test_mcp_refresh_progress.py`.
"""

from __future__ import annotations

import logging

import pytest
from tepochcalli_flow import progress


def test_is_binary_covers_exactly_the_markitdown_formats() -> None:
    """The 5 markitdown extensions are binary; the rest are not."""
    assert all(
        progress.is_binary(f"libros/x.{kind}") for kind in ("pdf", "docx", "pptx", "xlsx", "xls")
    )
    assert not progress.is_binary("nota.md")
    assert not progress.is_binary("sub/datos.txt")
    assert not progress.is_binary("carpeta/sin-extension")


def test_extension_match_ignores_case() -> None:
    """`EJEMPLO.PDF` is the same document as `ejemplo.pdf`."""
    assert progress.is_binary("LIBRO.PDF")


def test_markdown_documents_emit_no_trace(caplog: pytest.LogCaptureFixture) -> None:
    """Neither at start nor at end: `.md` files generate no line."""
    with caplog.at_level(logging.INFO, logger=progress.__name__):
        progress.extraction_started("nota.md")
        progress.extraction_finished("nota.md", 3)
    assert caplog.records == []
