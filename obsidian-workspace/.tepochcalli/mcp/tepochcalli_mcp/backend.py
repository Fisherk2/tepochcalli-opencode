"""Vault read backend: `_VaultSearchBackend` — port adapter (W2/A-02).

INFRASTRUCTURE module of the MCP layer (like `adapters/lancedb_reader` in the
flow and next to `embedder.py`): implements the thin `SearchBackend` port
(`tools/search.py`, T2 decision — the handler depends on the port, not on the engine)
and feeds `rag_status` via its `IndexMeta` DTO (T4). It is the SECOND adapter
of the server and together with the composition root (`server.py`, which builds and injects it)
they are the only MCP-layer modules that touch the engine (`lancedb`, `cocoindex`
— only on the read cut). Read-only.

**Single-model residency (D-7, beta.26):** on a small card there is one local
model at a time — the write path *or* the read model, never both. This backend
owns the read side of that rule: `release_read_model()` drops the reader after
every local write and on idle TTL expiry (`release_if_idle`), so the write
child (T05) gets the whole card; the next `search` rebuilds lazily and that
first query after a release is **cold** (accepted cost, no warmer).
"""

from __future__ import annotations

import asyncio
import contextlib
import gc
import sys
import threading
from collections.abc import AsyncIterator, Callable, Iterator
from pathlib import Path
from time import monotonic
from typing import TYPE_CHECKING, Final, NamedTuple

from tepochcalli_flow import citation
from tepochcalli_flow.config import Config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_flow.ports import ChunkReader, CitedChunk

from tepochcalli_mcp import embedder
from tepochcalli_mcp.tools.rag_status import IndexMeta  # DTO of the rag_status contract (T4)

if TYPE_CHECKING:
    from lancedb.table import AsyncTable


_RELEASE_DRAIN_SECONDS: Final = 30.0
"""Bound of the wait for in-flight searches before clearing the cache (D-7)."""

_models_generation = 0
"""Index version counter: the EXPLICIT invalidation of its cache.

The ONLY writer of the index in this process are the refresh handlers
(`index_refresh`/`add_source`, which in the composition root share
`_refresh_once`); each effective refresh calls `invalidate_models_cache()`. It is
preferred over lancedb 0.40's `mtime` because an internal `rename`/`version` does not
guarantee a reliable mtime and the contract requires seeing the NEW model after a
refresh without restarting the process (`test_mcp_server_backend` test).
"""


def invalidate_models_cache() -> None:
    """Invalidates the cached index state after a refresh (write path)."""
    global _models_generation
    _models_generation += 1


class _IndexState(NamedTuple):
    """Cacheable state of the index derived from ONE table read.

    Only what `search` needs (`rows` + `models`): `indexed_at` does NOT enter
    here — a legacy/partial table without that column must keep serving
    searches (the model gate only looks at `model`).
    """

    rows: int
    models: frozenset[str]


class _VaultSearchBackend:
    """`SearchBackend` over the real vault: Phase 1 reader + index state.

    Implements the thin port `tools/search.py` consumes (T2 decision:
    the handler depends on the port, not on the engine). Read-only. The reader and its
    embedder are built on the FIRST search (not at startup): the
    stdio process does not pay torch and embedder cost until someone searches.
    """

    def __init__(self, vault_root: Path, config: Config) -> None:
        """Prepare the backend over `vault_root` with its resolved config."""
        self._vault_root = vault_root
        self._config = config
        self._reader: ChunkReader | None = None
        self._reader_lock = threading.Lock()
        """Lock of the lazy reader construction (double check in `cited_chunks`)."""
        self._reader_last_used: float | None = None
        """`monotonic()` of the last reader build/use — the idle-TTL clock (D-7)."""
        self._residency = threading.Condition()
        """Gates searches against the write child and tracks in-flight searches (D-7)."""
        # Lock order: `_reader_lock` is a leaf — never acquired while holding `_residency`.
        self._active_searches = 0
        self._active_writes = 0
        """Depth of overlapping `write_residency()` contexts (gate until it reaches 0)."""
        self._state_cache: tuple[int, _IndexState] | None = None
        self._db_size_cache: tuple[int, int] | None = None

    @property
    def config(self) -> Config:
        """Config this backend was built with (R2: `_backend()` compares it)."""
        return self._config

    @property
    def expected_model(self) -> str:
        """Configured model — the SAME id the rows store in `model` (ADR-006)."""
        return citation.model_id(self._config)

    def release_read_model(self) -> None:
        """Drop the read model (D-7 seam) — idempotent, best-effort, never raises.

        Under `_residency`, drop `_reader` and the last-used clock, then wait
        (bounded `_RELEASE_DRAIN_SECONDS`) for in-flight searches to drain.
        `gc.collect()` and `torch.cuda.empty_cache()` run afterwards ALWAYS
        (only if `torch` is already loaded and CUDA initialized, never a hard
        import) so repeated releases still clear the cache. The first query
        after a release is cold: `cited_chunks` rebuilds lazily.
        """
        with self._residency:
            self._reader = None
            self._reader_last_used = None
            deadline = monotonic() + _RELEASE_DRAIN_SECONDS
            while self._active_searches > 0:
                remaining = deadline - monotonic()
                if remaining <= 0:
                    break
                self._residency.wait(remaining)
            # A search that started before the gate may have rebuilt while waiting.
            self._reader = None
            self._reader_last_used = None
        with contextlib.suppress(Exception):
            gc.collect()
        torch_module = sys.modules.get("torch")
        if torch_module is None:
            return
        with contextlib.suppress(Exception):
            cuda = getattr(torch_module, "cuda", None)
            if cuda is not None and cuda.is_initialized():
                cuda.empty_cache()

    def release_if_idle(self) -> None:
        """Release the read model when the idle TTL expired (D-7, no thread).

        No-op when no reader is resident, when `idle_unload_seconds == 0`
        (disabled in config), or when `monotonic() - last_used < ttl`.
        Checked at tool-call entry points only (`cited_chunks`, `index_meta`,
        `_refresh_once`).

        shortcut: an idle process keeps the model until its next tool call
        (no background thread, D-7), upgrade: a watcher thread if field
        evidence demands it
        """
        with self._residency:
            if self._reader is None or self._reader_last_used is None:
                return
            ttl = self._config.embedding.idle_unload_seconds
            if ttl <= 0:
                return
            expired = monotonic() - self._reader_last_used >= ttl
        if expired:
            self.release_read_model()

    @contextlib.contextmanager
    def write_residency(self) -> Iterator[None]:
        """Gate searches and drop the read model for the whole child spawn (D-7)."""
        with self._residency:
            self._active_writes += 1
        try:
            self.release_read_model()
            yield
        finally:
            with self._residency:
                self._active_writes -= 1
                if self._active_writes == 0:
                    self._residency.notify_all()

    def _enter_search(self) -> None:
        """Wait out any write residency, then count this search as in-flight (D-7)."""
        with self._residency:
            # While a write child runs, searches wait here (D-7 single residency).
            while self._active_writes:
                self._residency.wait()
            self._active_searches += 1
            self._reader_last_used = monotonic()  # refreshed on each use (TTL clock)

    async def index_models(self) -> set[str]:
        """Set of `model` of the rows: empty ⇒ nonexistent index (`INDEX_EMPTY`).

        It comes from the state cached by `_index_state`: the row projection
        (O(n) in minimal width) is paid ONCE per effective refresh, not on every
        search. EXISTING but unreadable table ⇒ the `ValueError` RISES (the
        guard turns it `INTERNAL`) — broken no longer feigns empty.
        """
        return set((await self._index_state()).models)

    async def index_meta(self) -> IndexMeta:
        """Index-state DTO for `rag_status` (T4) — derived, no new state.

        `rows`/`models` come from the SAME cached state as `index_models` (one
        read per refresh); `db_size_bytes` = walk of ALL of
        `<vault>/.tepochcalli/db/`, cached by the same generation (the spec says
        `db/`, not only the `.lance`). `last_refresh` is read SEPARATELY with its own
        `indexed_at` projection: `search` cannot depend on that column, so
        a table without it keeps serving searches and only `rag_status`
        escalates (`INTERNAL`) — the pre-wave contract of this DTO.
        """
        await asyncio.to_thread(self.release_if_idle)  # D-7: rag_status entry is a TTL check point
        state = await self._index_state()
        return IndexMeta(
            rows=state.rows,
            models=set(state.models),
            last_refresh=None if state.rows == 0 else await self._last_refresh(),
            db_size_bytes=self._db_size_bytes(),
        )

    @contextlib.asynccontextmanager
    async def _open_table(self) -> AsyncIterator[AsyncTable | None]:
        """Read-only opening of `chunks` — `None` if DB/table ABSENT.

        Phase 2 review: the empty-vs-BROKEN distinction is honest — absent DB
        ∉ connect (`connect_async` would create the directory) and absent table
        is distinguished with `list_tables()`; if the table EXISTS and is
        unreadable (lancedb 0.40 `ValueError`: incompatible schema) the error
        ESCALATES to the caller → `internal_guard` ⇒ `INTERNAL` — never feign
        `INDEX_EMPTY` with a broken index.
        """
        import lancedb  # adapter: together with the composition root, the only engine touched here

        db_uri = self._vault_root / DB_RELPATH
        if not db_uri.exists():
            yield None
            return
        db = await lancedb.connect_async(str(db_uri))
        try:
            names = (await db.list_tables()).tables
            if TABLE_NAME not in names:
                yield None
                return
            yield await db.open_table(TABLE_NAME)
        finally:
            db.close()  # type: ignore[no-untyped-call]  # unannotated close() in lancedb 0.40.0

    async def _index_state(self) -> _IndexState:
        """Index state cached by `_models_generation` (one read per refresh).

        The generation is read BEFORE the `await`: if a refresh increments it
        during the read, the stored value keeps the old one and the next
        call recomputes — a wrong model is never published.
        """
        generation = _models_generation
        cached = self._state_cache
        if cached is not None and cached[0] == generation:
            return cached[1]
        state = await self._read_index_state()
        self._state_cache = (generation, state)
        return state

    async def _read_index_state(self) -> _IndexState:
        """`count_rows()` (O(1)) and, ONLY with rows, ONE `model` projection.

        Empty index ⇒ no projection (before, one row per chunk was materialized on every
        search and `count_rows` was not even used). See `_open_table`
        for the absence/unreadability edge (broken ⇒ escalates).

        shortcut: lancedb 0.40.0 does not expose `execute_sql` (DISTINCT as
        pushdown); the O(n) projection is recomputed per effective refresh, not per
        search.
        """
        async with self._open_table() as table:
            if table is None:  # ABSENT DB or table: nonexistent index (honest empty)
                return _IndexState(0, frozenset())
            total = await table.count_rows()
            if total == 0:
                return _IndexState(0, frozenset())
            rows: list[dict[str, object]] = await table.query().select(["model"]).to_list()
        return _IndexState(total, frozenset(str(row["model"]) for row in rows))

    async def _last_refresh(self) -> str | None:
        """`max(indexed_at)` with its OWN projection — only `rag_status` consumes it.

        Fixed-offset UTC ISO-8601 ⇒ lexicographic order = chronological. Not
        cached: `rag_status` is rare and a table without `indexed_at` escalates to
        `INTERNAL` (pre-wave contract), without touching the `search` path.
        """
        async with self._open_table() as table:
            if table is None:
                return None
            rows: list[dict[str, object]] = await table.query().select(["indexed_at"]).to_list()
        return max((str(row["indexed_at"]) for row in rows), default=None)

    def _db_size_bytes(self) -> int:
        """Walk of `db/` cached by the same generation as the index state.

        The artifact (LanceDB + engine state) only grows with a refresh, which
        already invalidates this cache: repeated `rag_status` does not repeat the `rglob`.
        """
        generation = _models_generation
        cached = self._db_size_cache
        if cached is not None and cached[0] == generation:
            return cached[1]
        db_root = self._vault_root / DB_RELPATH.parent
        size = (
            sum(path.stat().st_size for path in db_root.rglob("*") if path.is_file())
            if db_root.is_dir()
            else 0
        )
        self._db_size_cache = (generation, size)
        return size

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        """Search through the `ChunkReader` port — the adapter vectorizes the query (T2).

        The cut is built with `_read_embedder` (this module, T6/D59 factory):
        in `local` it uses `SentenceTransformerEmbedder` over the **same local
        path** as the write path (if the snapshot is missing, `EmbedderModelError`
        rises to the handler ⇒ `E_MODEL_INVALID` without downloading anything); in `api` it uses
        `_DirectLiteLLMOp` (form 3b, single-shot, §beta.20 amendment).

        **Cold first query (D-7):** after `release_read_model()` (post-write
        or idle TTL) this rebuilds the reader/embedder lazily — that first
        query pays the model load and may exceed the warm 500 ms criterion
        (the benchmark excludes cold start; no warmer is added).
        """
        await asyncio.to_thread(self.release_if_idle)  # D-7: search entry is a TTL check point
        await asyncio.to_thread(self._enter_search)  # blocking wait off the event loop (D-7)
        try:
            reader = self._reader
            if reader is None:
                # Double check under lock: two cold parallel searches must not
                # build two readers (and two ops/models) in a race.
                with self._reader_lock:
                    if self._reader is None:
                        from tepochcalli_flow.adapters.lancedb_reader import LanceDBChunkReader

                        self._config.apply_model_cache_env()
                        self._reader = LanceDBChunkReader(
                            self._vault_root / DB_RELPATH,
                            embed=_read_embedder(self._config),
                        )
                    reader = self._reader
            return await reader.search(query, top_k, path_filter)
        finally:
            with self._residency:
                self._active_searches -= 1
                self._residency.notify_all()


def _local_op(
    path: Path,
    device: str,
    precision: str = "fp32",
    trust_remote_code: bool = False,
) -> embedder.AsyncEmbedder:
    """Local op (lazy imports: stdio startup does not load torch).

    T11b precision seam (single branch, mirroring the flow builder):
    `fp16` + `cuda*` ⇒ the flow's custom FP16 op (dtype at load);
    anything else — the `fp32` default included — keeps the pinned
    CocoIndex op unchanged. `trust_remote_code` mirrors the write path's
    `config.embedding.trust_remote_code` for already-consented snapshots.
    """
    if precision == "fp16" and device.startswith("cuda"):
        from tepochcalli_flow.embedder_op import Fp16SentenceTransformerEmbedder

        return Fp16SentenceTransformerEmbedder(
            str(path), device=device, trust_remote_code=trust_remote_code
        )
    from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder

    return SentenceTransformerEmbedder(
        str(path), device=device, trust_remote_code=trust_remote_code
    )


class _MissingVectorError(RuntimeError):
    """Provider response with no vector (`data` empty or with no `embedding`).

    `status_code = 400` classifies it as `BadRequestError` in the single table
    (`flow.config.provider_cause_token`) ⇒ `bad_request`, same verdict as
    the probe on an unusable response. Never silence.
    """

    status_code = 400


def _first_vector(response: object) -> list[float]:
    """First vector of `response.data` (LiteLLM dict or object, like the probe)."""
    data = response.get("data") if isinstance(response, dict) else getattr(response, "data", None)
    if not isinstance(data, (list, tuple)) or not data:
        raise _MissingVectorError("provider response with no `data`")
    first = data[0]
    embedding = (
        first.get("embedding") if isinstance(first, dict) else getattr(first, "embedding", None)
    )
    if embedding is None:
        raise _MissingVectorError("provider response with no `embedding`")
    return [float(value) for value in embedding]


class _DirectLiteLLMOp:
    """Read-path API op — form 3b: ONE direct call to `litellm.aembedding`.

    SP3 falsified form 3a (`num_retries=0`/`max_retries=0` do not surface the
    429 on the first attempt in litellm 1.110.4/1.113.5): the read cut of
    `search` does not use the cocoindex op (which retries the 429 inside its
    `retry_transient`) but a probe-like single-shot, so the first 429
    emerges and classifies `INTERNAL` + `details.cause="rate_limited"` in seconds,
    without exhausting the 120 s deadline (spec-mcp-server §beta.20 amendment; conscious
    exception to D59, spec-embeddings §D59 exception). The write path keeps
    `LiteLLMEmbedder`.

    `timeout=embedder.EMBED_TIMEOUT` (120 s, D-ATTEMPTS N1b addendum) and
    `max_retries=0` (also the OpenAI SDK retries); `litellm` is
    imported lazily: it does not enter unused with the API provider.
    """

    def __init__(self, model: str, api_key: str, kwargs: dict[str, str]) -> None:
        """`kwargs` = `api_base`/`api_version` already normalized by the flow (F1.2)."""
        self._model = model
        self._api_key = api_key
        self._kwargs = kwargs
        self._timeout = embedder.EMBED_TIMEOUT

    async def embed(self, text: str) -> list[float]:
        """Make a single provider attempt; return the text vector or raise the raw exception."""
        import litellm  # lazy import: `litellm` does not enter unused

        response = await litellm.aembedding(
            model=self._model,
            input=text,
            api_key=self._api_key,
            timeout=self._timeout,
            max_retries=0,
            **self._kwargs,
        )
        return _first_vector(response)


def _api_op(model: str, api_key: str, kwargs: dict[str, str]) -> embedder.AsyncEmbedder:
    """Return the API op of the read cut — form 3b (`_DirectLiteLLMOp`).

    Replaces `cocoindex.ops.litellm.LiteLLMEmbedder` on READ: its retry
    layer (`retry_transient`, backoff within the deadline) swallowed the
    429 until exhausting the 120 s (spec-mcp-server §beta.20 amendment). Error
    classification and the serialized loop live intact in
    `embedder.api_cut`/`build_read_cut`.
    """
    return _DirectLiteLLMOp(model, api_key, kwargs)


def _read_embedder(config: Config) -> Callable[[str], list[float]]:
    """READ cut factory (T6/D59) — a single implementation.

    Builds the op with the snapshot's **stable path**
    (`config.embedding_model_path`) and passes it to `embedder.build_read_cut`
    (which applies the provider strategy and the error dialect). The
    `embedder` module does NOT import `cocoindex` nor `litellm`: the boundary is crossed only in
    this adapter module and in the composition root, as with
    `lancedb`/`markitdown`.

    - `local`: `_local_op(str(path), device=…, precision=…)` — the cocoindex
      op accepts “name **or path**” (installed source:
      `ops/sentence_transformers.py:59-65`); `fp16`+CUDA threads
      `config.embedding.precision` to the flow's custom FP16 op (T11b),
      every other case keeps the pinned op.
    - `api`: `_DirectLiteLLMOp` (form 3b) — a single-shot call to
      `litellm.aembedding` with `timeout=120` and `max_retries=0`; with no
      cocoindex retries, the first 429 emerges (spec-mcp-server §beta.20 amendment).
    """

    def _local_factory(path: Path, device: str) -> embedder.AsyncEmbedder:
        """Thread the configured precision and consent into `_local_op` (T11b seam)."""
        return _local_op(
            path,
            device,
            precision=config.embedding.precision,
            trust_remote_code=config.embedding.trust_remote_code,
        )

    return embedder.build_read_cut(
        config,
        local_op_factory=_local_factory,
        api_op_factory=_api_op,
    )
