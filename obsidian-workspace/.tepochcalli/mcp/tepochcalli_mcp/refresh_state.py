"""Parent-side last-refresh cause (Phase 6.15 S1): the `rag_status` device signal.

A tiny session state, written by the composition root (`server.py`) when a
refresh is refused or a rebuild fails all-fail, cleared at the start of every
refresh attempt (the state reflects the latest attempt only), and read by
`rag_status` through an injected seam — never a live `torch` probe on the
status path (spec-mcp-server §Amendment 2026-12-29).

Why a dedicated module: the owners of the neighbouring homes are other
concerns — `errors.py` is the pure `E_*` constructors, `embedder.py` the
provider factory boundary, `diagnostics.py` the config-environment diagnosis.
This state is refresh-session state, like `_last_refresh_roots_state` in
`server.py`, but it must be readable without importing `server` (the handler
must not import the composition root), so it lives here with no domain
imports beyond the closed cause vocabulary (`VRAM_CAUSES`, flow config).
"""

from __future__ import annotations

import threading

from tepochcalli_flow.config import VRAM_CAUSES, Config

_lock = threading.Lock()
"""Guards `_last_refresh_cause` (handler threads + `asyncio.to_thread` refresh)."""

_last_refresh_cause: tuple[str, str | None] | None = None
"""Closed cause plus embedder-config stamp of the last attempt; `None` until one classifies."""


def config_stamp(config: Config) -> str:
    """Embedder identity a recorded refusal cause belongs to (EV-03)."""
    return (
        f"{config.embedding.provider}|{config.embedding.model or ''}|"
        f"{config.embedding.device or ''}"
    )


def record_refresh_cause(cause: str, *, stamp: str | None = None) -> None:
    """Record the refused cause (`out_of_memory` | `device_unavailable`).

    Closed vocabulary: an unknown token is a programmer error (`ValueError`),
    mirroring `errors.insufficient_vram` — causes are never invented here.
    `stamp` names the embedder config the cause belongs to (optional).
    """
    if cause not in VRAM_CAUSES:
        raise ValueError(f"unknown refresh cause: {cause!r}")
    global _last_refresh_cause
    with _lock:
        _last_refresh_cause = (cause, stamp)


def clear_refresh_cause() -> None:
    """Forget the recorded cause — called at the START of every refresh attempt."""
    global _last_refresh_cause
    with _lock:
        _last_refresh_cause = None


def last_refresh_cause(*, stamp: str | None = None) -> str | None:
    """Return the last attempt's recorded cause, or `None` if none was classified.

    With a non-`None` `stamp`, a cause recorded under a different non-`None`
    stamp is stale (the user fixed the config) and returns `None`.
    """
    with _lock:
        recorded = _last_refresh_cause
    if recorded is None:
        return None
    cause, recorded_stamp = recorded
    if stamp is not None and recorded_stamp is not None and recorded_stamp != stamp:
        return None
    return cause
