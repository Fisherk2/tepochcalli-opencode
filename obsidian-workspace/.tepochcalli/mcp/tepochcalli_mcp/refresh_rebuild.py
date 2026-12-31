"""Rebuild-on-mismatch flow (ADR-034): extracted from `server.py` (beta.26 review).

The composition root keeps WHEN and the patch seams; this module owns the
mismatch → fresh child → postcheck sequence.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import os
from collections.abc import Callable
from contextlib import AbstractContextManager
from pathlib import Path
from typing import Protocol

from tepochcalli_flow.config import Config
from tepochcalli_flow.layout import DB_RELPATH

from tepochcalli_mcp import embedder, refresh_state
from tepochcalli_mcp.backend import invalidate_models_cache
from tepochcalli_mcp.refresh_child import (
    child_cause_token,
    clean_file_entries,
    log_json_event,
)

logger = logging.getLogger("tepochcalli_mcp")
"""Same channel as `server.py` (stderr + rotating `.tepochcalli/logs/tepochcalli-rag.log`)."""


def _record_failure_cause(embed_failed_line: object, config: Config) -> None:
    """Record the all-fail/postcheck cause when it classifies (2026-12-29).

    The first `embed_failed` line is the only carrier available here; an
    unclassifiable line records nothing — no cause token is invented
    (spec-model-lifecycle closed-token discipline). With no record, an
    honestly-empty index after an all-fail rebuild simply stays `ok`.
    Stamped with the embedder config so a config change cancels the cause.
    """
    if isinstance(embed_failed_line, str):
        token = child_cause_token(embed_failed_line)
        if token is not None:
            refresh_state.record_refresh_cause(token, stamp=refresh_state.config_stamp(config))


class ReadBackend(Protocol):
    """Backend operations the rebuild needs (D-7 release + postcheck read)."""

    def release_read_model(self) -> None:
        """Drop the read model before the child spawn (D-7)."""
        ...

    def write_residency(self) -> AbstractContextManager[None]:
        """Gate searches and drop the read model for the whole child spawn (D-7)."""
        ...

    async def index_models(self) -> set[str]:
        """Return the model ids of the rows for the postcheck."""
        ...


def rebuild_on_mismatch(
    vault_root: Path,
    config: Config,
    index_models: set[str],
    expected_model: str,
    *,
    run_fresh: Callable[..., dict[str, object]],
    index_mismatch: Callable[[], tuple[set[str], str] | None],
    read_backend: Callable[[], ReadBackend],
) -> tuple[dict[str, object], tuple[str, ...] | None]:
    """Rebuild on mismatch (beta.23 + beta.24 postcheck): fresh child + receipt.

    If the rows belong to ANOTHER model than the configured one, the Δ in this
    process would write with the hot lifespan's embedder (old) — it rebuilds in
    a fresh subprocess (`_run_fresh_refresh_subprocess`), synthesizes the report
    (child `files[]` passes through when present) and RECHECKS the mismatch
    after invalidating the models cache: the child isolates per-file failures
    and can exit 0 with a partial reseal (Obs.6), so only a cleared postcheck
    may update the sidecar/roots — otherwise typed `EmbedderMismatchError` with
    the fresh models. Beta.26 T04: a VRAM preflight refusal on this path
    travels typed (`EmbedderInsufficientVramError` ⇒ `E_INSUFFICIENT_VRAM`);
    unknown child tokens keep the behaviours above.
    """
    log_json_event(
        logging.WARNING,
        {
            "event": "mismatch_detected",
            "index_models": sorted(index_models),
            "expected_model": expected_model,
        },
    )
    # D-7/D-5: gate searches and release the read model BEFORE spawning the
    # write child (single-model residency: the child's VRAM budget is the whole card).
    with read_backend().write_residency():
        try:
            fresh = run_fresh(vault_root, index_models=index_models, expected_model=expected_model)
        except embedder.EmbedderInsufficientVramError:
            # beta.26 T04: the typed VRAM refusal travels as-is to the handlers
            # (`E_INSUFFICIENT_VRAM`); never re-labelled as a model mismatch.
            raise
        except Exception:
            raise embedder.EmbedderMismatchError(index_models, expected_model) from None
    # The fresh CLI indexes the CONFIGURED roots (with no argument): the
    # report declares them as such, even if `directories` asked for others.
    fresh_roots = tuple(str(root) for root in config.indexer_roots)
    fresh_report: dict[str, object] = {
        "scanned": fresh["scanned"],
        "indexed": fresh["indexed"],
        "skipped": fresh["skipped"],
        "elapsed_ms": fresh["elapsed_ms"],
        "locked": bool(fresh.get("locked", False)),
        "roots": list(fresh_roots),
    }
    # beta.24: child `files` (binaries/problems) passthrough, cleaned like
    # the normal path and omitted when empty (additive, after `roots`).
    raw_fresh_files = fresh.get("files")
    if isinstance(raw_fresh_files, (list, tuple)) and raw_fresh_files:
        cleaned_files = clean_file_entries(raw_fresh_files)
        if cleaned_files:
            fresh_report["files"] = cleaned_files
    counts: dict[str, object] = {
        key: fresh_report[key] for key in ("scanned", "indexed", "skipped", "elapsed_ms", "locked")
    }
    # beta.24 postcheck (Obs.6): the child isolates per-file failures and
    # exits 0 with a PARTIAL reseal (mixed index). Re-seal is only proven
    # when a fresh `_index_mismatch()` — after invalidating the cached
    # index state — no longer sees foreign models. On failure: typed
    # mismatch with the FRESH models, and neither sidecar nor roots move.
    invalidate_models_cache()
    postcheck = index_mismatch()
    # ADR-034 observability extras (log-only): first embed_failed cause
    # and the child error-file summary ride the internal fresh result.
    log_extra: dict[str, object] = {}
    fresh_cause = fresh.get("embed_failed_cause")
    if isinstance(fresh_cause, str):
        log_extra["embed_failed_cause"] = fresh_cause
    fresh_error_files = fresh.get("error_files")
    if isinstance(fresh_error_files, int) and fresh_error_files:
        log_extra["error_files"] = fresh_error_files
        fresh_reasons = fresh.get("error_reasons")
        if isinstance(fresh_reasons, list):
            log_extra["error_reasons"] = fresh_reasons
    if postcheck is not None:
        fresh_models, fresh_expected = postcheck
        log_json_event(
            logging.WARNING,
            {
                "event": "postcheck_failed",
                "models_before": sorted(index_models),
                "models_after": sorted(fresh_models),
                "expected_model": fresh_expected,
                "counts": counts,
                "sidecar_updated": False,
                **log_extra,
            },
        )
        _record_failure_cause(fresh_cause, config)
        raise embedder.EmbedderMismatchError(fresh_models, fresh_expected) from None
    # ADR-034 anti-vacío guard: an all-fail rebuild leaves an honestly
    # EMPTY index (no mismatch to see) — that is NOT a pass. Zero indexed
    # over a non-empty scan ⇒ typed mismatch naming the pre-wipe models;
    # sidecar and `_last_refresh_roots_state` stay untouched. Partial
    # success (`indexed > 0`, some `files[]` errors) passes above/below.
    scanned_count = fresh["scanned"]
    indexed_count = fresh["indexed"]
    if (
        isinstance(scanned_count, int)
        and isinstance(indexed_count, int)
        and scanned_count > 0
        and indexed_count == 0
    ):
        log_json_event(
            logging.WARNING,
            {
                "event": "postcheck_failed",
                "zero_indexed": True,
                "models_before": sorted(index_models),
                "models_after": [],
                "expected_model": expected_model,
                "counts": counts,
                "sidecar_updated": False,
                "error_files": fresh_error_files if isinstance(fresh_error_files, int) else 0,
                **log_extra,
            },
        )
        _record_failure_cause(fresh_cause, config)
        raise embedder.EmbedderMismatchError(index_models, expected_model) from None
    sidecar_updated = False
    if not fresh_report["locked"]:
        sidecar_updated = _update_sidecar_after_rebuild(vault_root, config)
    # Fresh models from the SAME source as the postcheck above
    # (`backend.index_models`, generation-cached after the invalidate);
    # the old hard-coded [] hid the resealed model (beta.26 T02).
    fresh_models_after = sorted(asyncio.run(read_backend().index_models()))
    log_json_event(
        logging.INFO,
        {
            "event": "postcheck_passed",
            "models_before": sorted(index_models),
            "models_after": fresh_models_after,
            "expected_model": expected_model,
            "counts": counts,
            "sidecar_updated": sidecar_updated,
        },
    )
    return fresh_report, (fresh_roots if not fresh_report["locked"] else None)


def _update_sidecar_after_rebuild(vault_root: Path, config: Config) -> bool:
    """Atomically rewrite the sidecar (if present); missing is not invented (I5 mark)."""
    sidecar = vault_root / DB_RELPATH.parent / "index-meta.json"
    if not sidecar.is_file():
        return False
    body = (
        json.dumps(
            {
                "model": config.embedding.model or None,
                "dims": None,
                "revision": config.embedding.revision or None,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        )
        + "\n"
    )
    tmp = sidecar.parent / (sidecar.name + ".tmp")
    try:
        tmp.write_text(body, encoding="utf-8")
        with contextlib.suppress(OSError):
            tmp.chmod(0o600)
        os.replace(tmp, sidecar)
    except OSError:
        logger.warning("could not update the index sidecar after the rebuild")
        with contextlib.suppress(OSError):
            tmp.unlink(missing_ok=True)
        return False
    return True
