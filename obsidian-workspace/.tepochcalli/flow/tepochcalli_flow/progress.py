"""Refresh progress trace: which document is extracted and how long it takes (TD-2 option B).

The MCP contract **does not change** (ADR-005, `spec-mcp-server` §`index_refresh`): the
response stays the 6-key summary. What changes is that the refresh
stops being an opaque box: a 335-page book takes 50.6 s just to
extract (108.5 s with indexing) according to `docs/diagnosis/phase6-documents.md`
§6, and whoever called it saw silence.

Everything goes through `logging`, which `python -m tepochcalli_mcp` configures to
**stderr** (`__main__.main`). stdout is the MCP JSON-RPC channel: a single
log line there corrupts the protocol — that is why this module prints nothing.

`.md`/`.txt` files are NOT traced one by one: they are read in microseconds and a vault of
10,000 notes would produce 10,000 lines of noise. Only binaries (markitdown)
cost seconds, and those are exactly the ones the user needs to see.
"""

from __future__ import annotations

import logging
from collections.abc import Sequence
from typing import TYPE_CHECKING, Final

if TYPE_CHECKING:  # annotation only: this module must not import the engine at runtime
    from .models import RefreshReport

logger = logging.getLogger(__name__)

BINARY_DOC_KINDS: Final = frozenset({"pdf", "docx", "pptx", "xlsx", "xls"})
"""Extensions extracted with markitdown — the only ones with a cost of seconds."""


def is_binary(document: str) -> bool:
    """Indicate whether the document goes through markitdown and deserves a trace line.

    `document` is the vault-relative path; the extension decides, not the content.

    Example:
        >>> is_binary("books/example.pdf"), is_binary("note.md")
        (True, False)

    """
    return document.rsplit(".", 1)[-1].lower() in BINARY_DOC_KINDS


def extraction_started(document: str) -> None:
    """Announces the binary whose extraction starts: the line that breaks the silence."""
    if is_binary(document):
        logger.info("documento %s: extrayendo", document)


def extraction_finished(document: str, elapsed_ms: int) -> None:
    """Close the binary trace with the REAL extraction time, not an estimate."""
    if is_binary(document):
        logger.info("documento %s: extraído en %d ms", document, elapsed_ms)


def refresh_started(roots: Sequence[str]) -> None:
    """Open the Δ cycle trace naming the roots about to be walked."""
    logger.info("refresh: inicio (raíces: %s)", ", ".join(roots))


def refresh_latency_gate_attempt(attempt: int, latency_ms: int) -> None:
    """Gate beta.19 (D-GATE2): line per probe attempt, numbers only."""
    logger.info("[refresh] latency gate: probe intento %d: %d ms", attempt, latency_ms)


def refresh_latency_gate_aborted(
    latency_ms: int, threshold_ms: int, attempts_ms: Sequence[int] = ()
) -> None:
    """Gate beta.19 (D-GATE2): the bounded attempts exceeded the threshold.

    Numbers only (never the key nor provider text): the line reaches the
    persistent log `.tepochcalli/logs/tepochcalli-rag.log` through the MCP root
    handlers.
    """
    logger.info(
        "[refresh] latency gate: probe %dms > %dms en %d intentos (%s) — aborted before indexing",
        latency_ms,
        threshold_ms,
        len(attempts_ms),
        ", ".join(str(ms) for ms in attempts_ms),
    )


def refresh_locked() -> None:
    """Lock held by another process: there is no update, and the trace does not feign progress."""
    logger.info("refresh: candado retenido por otro proceso — sin update")


def refresh_finished(report: RefreshReport) -> None:
    """Close the trace with the SAME counts as the report (the stdout JSON is untouched)."""
    logger.info(
        "refresh: fin scanned=%d indexed=%d skipped=%d elapsed_ms=%d",
        report.scanned,
        report.indexed,
        report.skipped,
        report.elapsed_ms,
    )
