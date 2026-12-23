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

Beta.26 (W1): every line also carries `pid=`/`phase=` so interleaved
parent/child logs stay attributable; logging still never touches stdout.
`preflight` is everything before the pass proper (lock, latency gate,
rebuild preflight); `pass` is the indexing pass itself.
"""

from __future__ import annotations

import logging
import os
from collections.abc import Sequence
from typing import TYPE_CHECKING, Final, Literal

if TYPE_CHECKING:  # annotation only: this module must not import the engine at runtime
    from .models import RefreshReport

logger = logging.getLogger(__name__)

BINARY_DOC_KINDS: Final = frozenset({"pdf", "docx", "pptx", "xlsx", "xls"})
"""Extensions extracted with markitdown — the only ones with a cost of seconds."""

type RefreshPhase = Literal["preflight", "pass"]
"""Refresh phase of a progress line (beta.26): `preflight` | `pass`."""


def _pid_phase(phase: RefreshPhase) -> str:
    """Stable `pid=... phase=...` suffix for every refresh line (beta.26)."""
    return f"pid={os.getpid()} phase={phase}"


def is_binary(document: str) -> bool:
    """Indicate whether the document goes through markitdown and deserves a trace line.

    `document` is the vault-relative path; the extension decides, not the content.

    Example:
        >>> is_binary("books/example.pdf"), is_binary("note.md")
        (True, False)

    """
    return document.rsplit(".", 1)[-1].lower() in BINARY_DOC_KINDS


def extraction_started(document: str, phase: RefreshPhase = "pass") -> None:
    """Announces the binary whose extraction starts: the line that breaks the silence."""
    if is_binary(document):
        logger.info("document %s: extracting %s", document, _pid_phase(phase))


def extraction_finished(document: str, elapsed_ms: int, phase: RefreshPhase = "pass") -> None:
    """Close the binary trace with the REAL extraction time, not an estimate."""
    if is_binary(document):
        logger.info("document %s: extracted in %d ms %s", document, elapsed_ms, _pid_phase(phase))


def refresh_started(roots: Sequence[str], phase: RefreshPhase = "preflight") -> None:
    """Open the Δ cycle trace naming the roots about to be walked."""
    logger.info("refresh: started (roots: %s) %s", ", ".join(roots), _pid_phase(phase))


def refresh_latency_gate_attempt(
    attempt: int, latency_ms: int, phase: RefreshPhase = "preflight"
) -> None:
    """Gate beta.19 (D-GATE2): line per probe attempt, numbers only."""
    logger.info(
        "[refresh] latency gate: probe attempt %d: %d ms %s",
        attempt,
        latency_ms,
        _pid_phase(phase),
    )


def refresh_latency_gate_aborted(
    latency_ms: int,
    threshold_ms: int,
    attempts_ms: Sequence[int] = (),
    phase: RefreshPhase = "preflight",
) -> None:
    """Gate beta.19 (D-GATE2): the bounded attempts exceeded the threshold.

    Numbers only (never the key nor provider text): the line reaches the
    persistent log `.tepochcalli/logs/tepochcalli-rag.log` through the MCP root
    handlers.
    """
    logger.info(
        "[refresh] latency gate: probe %dms > %dms in %d attempts (%s) "
        "— aborted before indexing %s",
        latency_ms,
        threshold_ms,
        len(attempts_ms),
        ", ".join(str(ms) for ms in attempts_ms),
        _pid_phase(phase),
    )


def refresh_locked(phase: RefreshPhase = "preflight") -> None:
    """Lock held by another process: there is no update, and the trace does not feign progress."""
    logger.info("refresh: lock held by another process — no update %s", _pid_phase(phase))


def refresh_finished(report: RefreshReport, phase: RefreshPhase = "pass") -> None:
    """Close the trace with the SAME counts as the report (the stdout JSON is untouched)."""
    logger.info(
        "refresh: fin scanned=%d indexed=%d skipped=%d elapsed_ms=%d %s",
        report.scanned,
        report.indexed,
        report.skipped,
        report.elapsed_ms,
        _pid_phase(phase),
    )
