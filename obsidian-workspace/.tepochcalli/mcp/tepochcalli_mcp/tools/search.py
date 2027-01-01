"""`search` handler: from the question to the cited chunks within budget (T2).

The product's hot path (tasks/plan.md §6 T2). Depends on the PORT, not on
the engine (ADR-005; plan §8): receives a `SearchBackend` injected by the
composition root (`server.py`, the ONLY module of the server that knows SDK, flow
with engine and config — architecture test extended in T2).

Handler flow, in precedence order (the D7.3 chain of T6):

1. validates args at the edge — `top_k` ∈ [1,20] (`budget`) and relative glob
   (`paths`) → `VALIDATION_ERROR` WITHOUT touching the index;
2. **R1: `embedder_available` seam** → `E_NO_EMBEDDER` BEFORE building
   anything or looking at the index (`E_NO_EMBEDDER > INDEX_EMPTY >
   E_MODEL_MISMATCH > E_API_AUTH`);
3. **backend startup** — the injected FACTORY (`_backend()` of the composition
   root: resolve vault + config) is invoked HERE, under the guard (G1);
4. index state — empty → `INDEX_EMPTY`; row model ≠ config →
   `E_MODEL_MISMATCH` (legacy alias, WITHOUT crossing dims: the query embed is not even
   attempted) — both BEFORE searching. 2026-10-27 review: an EXISTING but
   UNREADABLE table is no longer feigned empty — the backend `ValueError`
   escalates ⇒ `INTERNAL`; only absence (DB or table) yields `INDEX_EMPTY`;
5. search through the `ChunkReader` port (the ADAPTER validates the query and VECTORIZES
   it: `took_ms` includes the embed by construction); failures of the
   layer are translated HERE: `EmbedderAuthError` → `E_API_AUTH`,
   `EmbedderOfflineError` → `E_OFFLINE_NO_CACHE`, `EmbedderModelError` →
   `E_MODEL_INVALID`, `EmbedderUnavailableError` → `E_NO_EMBEDDER`;
6. budget — deterministic cut at the 1600 ceiling (`truncated`), and `took_ms`
   closes when payload assembly finishes, just before serializing.

Adapter `ValueError` (query/path_filter) → `VALIDATION_ERROR`; the
rest —startup, index state or search— is caught by
`@errors.internal_guard` (G1): canonical `INTERNAL` with the traceback in the
stderr log, never free text to the client (uncovered API failures arrive
as ALREADY-SCRUBBED `EmbedderApiError`: the key never reaches the log).
"""

from __future__ import annotations

import asyncio
import logging
import time
from collections.abc import Callable
from dataclasses import asdict
from typing import Protocol

from tepochcalli_flow.ports import CitedChunk

from tepochcalli_mcp import budget, embedder, errors, paths

logger = logging.getLogger(__name__)


class SearchBackend(Protocol):
    """Thin port the composition root injects into the handler (T2 decision).

    * `expected_model`: configured model — compared with `index_models` WITHOUT
      crossing dims (spec-mcp-server §E_MODEL_MISMATCH).
    * `index_models`: set of `model` of the index rows; empty ⇒ the
      index does not exist yet (`INDEX_EMPTY`).
    * `cited_chunks`: search through the Phase 1 `ChunkReader` port —
      includes the query embed (spec-mcp-server §Latency budgets).
    """

    @property
    def expected_model(self) -> str:
        """Embedding model of the vault config."""
        ...

    async def index_models(self) -> set[str]:
        """Set of `model` of the index rows (read-only)."""
        ...

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        """Return the `top_k` most relevant chunks, in descending score order (Phase 1 port)."""
        ...


@errors.internal_guard
async def search(
    query: str,
    top_k: int = budget.TOP_K_DEFAULT,
    path_filter: str | None = None,
    *,
    backend_factory: Callable[[], SearchBackend],
    embedder_available: Callable[[], bool],
) -> dict[str, object]:
    """`{query, took_ms, truncated, results}` — the frozen shape of §search (plan §5).

    Each result carries the 7 fields in their frozen order; errors use the
    `errors` taxonomy (payloads with an `error` key → the packager marks
    `is_error` in the `CallToolResult`).

    `backend_factory` instead of the instance (G1 decision): backend startup
    —`resolve_vault_root()` + `load_config()` in `server._backend()`—
    happens INSIDE the handler, under `@errors.internal_guard`. If the composition
    root built the backend before calling, a failure there escapes to the SDK with
    free text; with the factory there is no such blind spot.

    `embedder_available` (R1/T6 seam, REQUIRED so precedence is
    visible in the signature): `False` ⇒ `E_NO_EMBEDDER` without building the backend
    nor looking at the index — the D7.3 chain starts here.
    """
    started = time.perf_counter()
    try:
        effective_top_k = budget.effective_top_k(top_k)
        paths.validate_path_filter(path_filter)
    except ValueError as exc:
        return errors.validation_error(str(exc))
    if not embedder_available():
        return errors.no_embedder()  # R1: precedes INDEX_EMPTY and everything else
    # W-12: factory startup (resolve vault + config: toml on disk)
    # does I/O — goes OUTSIDE the event loop, just like T3's refresh.
    backend = await asyncio.to_thread(backend_factory)
    index_models = await backend.index_models()
    # Phase 2 review: an EXISTING but unreadable table is NO LONGER feigned empty —
    # the backend `ValueError` ESCALATES and the guard turns it into `INTERNAL`
    # (broken ≠ nonexistent; `INDEX_EMPTY` only with `model`s == ∅). The
    # `ValueError`s that DO stay down here are from the ADAPTER edge
    # (`cited_chunks`: path_filter/query), where they are user validation.
    if not index_models:
        return errors.index_empty()
    if index_models != {backend.expected_model}:
        return errors.model_mismatch(index_models, backend.expected_model)
    try:
        chunks = await backend.cited_chunks(query, effective_top_k, path_filter)
    except ValueError as exc:
        return errors.validation_error(str(exc))
    except embedder.EmbedderAuthError as exc:
        # str = ONLY the env var name; `cause` only on a real 401/403 (F1.5).
        return errors.api_auth(str(exc), cause=exc.cause)
    except embedder.EmbedderOfflineError:
        return errors.offline_no_cache()
    except embedder.EmbedderInsufficientVramError as exc:
        return errors.insufficient_vram(exc.cause, exc.free_mib, exc.required_mib)
    except embedder.EmbedderModelError as exc:
        return errors.model_invalid(cause=exc.cause)
    except embedder.EmbedderApiError as exc:
        # F1.5: provider down ⇒ INTERNAL with `details.cause`; the already-scrubbed
        # detail stays in the log (stderr), never the raw body nor the key.
        logger.error("provider embed failed (cause=%s): %s", exc.cause, exc)
        return errors.internal(cause=exc.cause)
    except embedder.EmbedderUnavailableError:
        return errors.no_embedder()
    # The rest (port errors, anything else) is caught by the
    # decorator: canonical INTERNAL + traceback to the log (G1).
    kept, truncated = budget.apply_budget(chunks)
    # `asdict` copies the 7 fields IN their frozen ORDER (same pattern as
    # `_refresh_once` in `server.py`): the port dataclass IS the payload
    # shape, without recomputing them by hand — where the order could start lying.
    results: list[dict[str, object]] = [asdict(chunk) for chunk in kept]
    # took_ms closes when payload assembly finishes: from handler ENTRY
    # (t0) until serializing, embed included (spec §Budgets).
    elapsed_ms = round((time.perf_counter() - started) * 1000)
    return {
        "query": query,
        "took_ms": elapsed_ms,
        "truncated": truncated,
        "results": results,
    }
