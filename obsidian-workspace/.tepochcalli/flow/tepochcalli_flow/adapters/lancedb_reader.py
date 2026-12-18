"""LanceDB adapter of the `ChunkReader` port — hybrid ANN+FTS with frozen citation (T9).

Implements `tepochcalli_flow.ports.ChunkReader` over the `chunks` table that T6
writes to `.tepochcalli/db/tepochcalli.lance` (spec-rag-engine §Target
LanceDB + indexes: ANN over `embedding` + FTS over `text`, both declared
by the flow). It IS infrastructure code: it imports `lancedb` deliberately
— the hexagonal boundary runs against `ports.py`, which stays engine-free
(CP-B architecture test, extended in T9).

**Hybrid search (both indexes, no tuning — Phase 6 will fine-tune).** A single
call to `table.query().nearest_to(vector).nearest_to_text(text)` runs
two legs —ANN (nearest neighbors over `embedding`) and FTS (BM25 over
`text`)— and merges them with `RRFReranker(K=60)`, LanceDB's default reranker
for `query_type="hybrid"` (https://docs.lancedb.com/search/hybrid-search;
the default and the formula are in the installed source
`lancedb==0.40.0/rerankers/rrf.py`). No vector/FTS weight is exposed:
RRF merges by RANK and needs no comparable scales.

**`score` ∈ [0,1]: mapping and its honest meaning.** RRF scores each chunk with

    rrf(chunk) = Σ_{legs where it appears} 1 / (rank_in_leg + K),  K = 60

(Cormack et al. formula, SIGIR 2009 —
https://plg.uwaterloo.ca/~gvcormac/cormacksigir09-rrf.pdf, the same cited by
the `RRFReranker` docstring in the installed source). The theoretical maximum is
`2/(K+1)` (rank 1 in BOTH legs), so the returned `score` is

    score = rrf(chunk) * (K + 1) / 2,   clipped to [0, 1]

and it is NOT a probability nor a calibrated similarity: it is the rank-merge strength
RELATIVE to the theoretical maximum. Read as: 1.0 = first rank in ANN and in
FTS at once; ~0.5 = first rank in a single leg; monotonic in the ranks;
comparable within the result of ONE query, not across queries (the native ANN-leg
distance `_distance` —cosine, `1 - x·y/(‖x‖‖y‖)`
per https://docs.lancedb.com/search/vector-search— is never exposed: in
hybrid mode the two legs have incommensurable scales —cosine distance
vs BM25— and RRF exists precisely to avoid comparing them).

**`path_filter`: vault-relative glob ≡ Phase 2 `LIKE`.** The glob is
translated to SQL with `path_filter_to_like_predicate` — `*` → `%`, `?` → `_`,
`*`/`?` wildcards that DO cross `/` (LIKE semantics, the same one
spec-mcp-server §search documents as `*`→`%`; `**` ≡ `*`, as in the
spec example `00-resources/lit-pediatrics/**/*.pdf`)— and applied as a
`.where(...)` PREFILTER over both legs (by default in LanceDB's async API;
https://docs.lancedb.com/search/hybrid-search §prefilter).

**Lifecycle:** the connection is opened and closed PER CALL. It is a decision,
not an oversight: it is cheap (opening an embedded dataset starts no
process at all — ADR-002), it avoids a live async handle trapping the caller's
`asyncio.run` loop (tests create one loop per test) and lets
Phase 2 add pooling in ITS loop if the bench demands it. Read-only: neither the
constructor nor `search` writes any disk (the T9 verifier snapshots it).
"""

from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator, Callable
from contextlib import asynccontextmanager
from pathlib import Path, PurePosixPath
from typing import Final, cast

import lancedb
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from lancedb.rerankers import RRFReranker

from ..citation import MAX_HEADING_LENGTH, DocKind, offsets_ref_for
from ..config import DEFAULT_TOP_K, load_config
from ..layout import DB_RELPATH, TABLE_NAME
from ..model_store import is_materialized
from ..ports import CitedChunk

VECTOR_COLUMN: Final = "embedding"
"""ANN vector column (ChunkRow.embedding; dims resolved by the embedder)."""

FTS_COLUMN: Final = "text"
"""Column with native FTS index (ChunkRow.text; T6 declares it with declare_fts_index)."""

RRF_K: Final = RRFReranker().K
"""RRF constant K — the `RRFReranker` default (read from lancedb==0.40.0).

It is read from the reranker instead of hardcoded: hybrid search uses the
default `RRFReranker()` of `query_type="hybrid"`, and if a LanceDB
upgrade changed the default, this constant —and with it the normalization— would
follow it without rewriting the formula.
"""

RRF_MAX_SCORE: Final[float] = 2.0 / (RRF_K + 1)
"""Theoretical RRF maximum with two legs: rank 1 in ANN and in FTS (see module)."""

_EscapeChars: Final = {"%": "\\%", "_": "\\_"}
r"""LIKE literals that must be escaped in the pattern (`\` was already normalized to `/`)."""

QUERY_MAX_CHARS: Final = 10_000
"""Cap of `query` characters (contract boundary; §search budget)."""


def _close_connection(db: lancedb.AsyncConnection) -> None:
    """Close the reader connection — SINGLE point where that typeless boundary is crossed.

    `lancedb==0.40.0` publishes `py.typed`, but `AsyncConnection.close` declares
    neither parameters nor return, so `--strict` sees it as an untyped call
    (`no-untyped-call`). The `type: ignore` is bounded to that error code and to
    this line; centralizing it avoids repeating it in every adapter `finally`.
    """
    db.close()  # type: ignore[no-untyped-call]  # unannotated close() in lancedb 0.40.0


def build_reader(vault_root: Path) -> LanceDBChunkReader:
    """Reader composition root: config + stable snapshot + SAME op as the write (T6/D59).

    Resolves `config.embedding_model_path` (`<models>/<slug>@<sha>/`), requires the
    snapshot to exist (without downloading: the read path does not materialize) and builds
    `SentenceTransformerEmbedder(<path>)` — the SAME op as the write path, not
    a separate `SentenceTransformer`. The cut is sync by port contract
    (`embed: Callable[[str], list[float]]`) and `LanceDBChunkReader` runs it in
    a thread; inside, `asyncio.run` gives the op its own loop.
    """
    config = load_config(vault_root)
    config.apply_model_cache_env()
    path = config.embedding_model_path
    if not is_materialized(config):
        raise FileNotFoundError(
            f"snapshot local ausente en {path}; ejecuta `uvx tepochcalli config embedder`"
        )
    op = SentenceTransformerEmbedder(str(path), device=config.embedding.device)

    def embed(text: str) -> list[float]:
        return [float(value) for value in asyncio.run(op.embed(text))]

    return LanceDBChunkReader(vault_root / DB_RELPATH, embed=embed)


def _validated_args(query: str, top_k: int, path_filter: str | None) -> tuple[str, str | None]:
    """Validate the common edge of `search`/`explain_plan`: text and glob to predicate."""
    text = query.strip()
    if not text:
        raise ValueError("query vacía: se exige una consulta no vacía (§search)")
    if len(text) > QUERY_MAX_CHARS:
        raise ValueError(
            f"query de {len(text)} caracteres supera el presupuesto de "
            f"{QUERY_MAX_CHARS} (§search); recórtala a lo esencial de la cita"
        )
    if top_k < 1:
        raise ValueError(f"top_k debe ser >= 1, recibido: {top_k}")
    predicate = path_filter_to_like_predicate(path_filter) if path_filter else None
    return text, predicate


def _prepared_search(
    table: lancedb.table.AsyncTable,
    query_vector: list[float],
    text: str,
    top_k: int,
    predicate: str | None,
) -> lancedb.query.AsyncHybridQuery:
    """Build the hybrid ANN+FTS search with the conditional `.where()` prefilter."""
    search = (
        table.query()
        .nearest_to(query_vector)
        .nearest_to_text(text, columns=[FTS_COLUMN])
        .column(VECTOR_COLUMN)
        .limit(top_k)
    )
    if predicate is not None:
        search = search.where(predicate)
    return search


class LanceDBChunkReader:
    """`ChunkReader` over the `chunks` table of an embedded LanceDB base.

    The query vector is injected by the caller (`embed`: text → vector) — this
    adapter builds no embedders (Phase 2 manages them and their `E_*` errors;
    spec-mcp-server §Errors) — and the rest is read-only over the
    dataset the T6 flow maintains.
    """

    def __init__(
        self,
        db_uri: str | Path,
        embed: Callable[[str], list[float]],
        *,
        table_name: str = TABLE_NAME,
    ) -> None:
        """Prepare the reader over `db_uri` (the vault `*.lance` directory).

        `embed` is a synchronous text→vector callable (e.g. the capture of
        `SentenceTransformer.encode`); the connection to the table is NOT opened here
        but in each `search` (see module docstring).
        """
        self._db_uri = str(db_uri)
        self._embed = embed
        self._table_name = table_name

    @asynccontextmanager
    async def _open_table(self) -> AsyncIterator[lancedb.table.AsyncTable]:
        """Open the connection, yields the `chunks` table and ALWAYS closes it (see module)."""
        db = await lancedb.connect_async(self._db_uri)
        try:
            yield await db.open_table(self._table_name)
        finally:
            _close_connection(db)

    async def search(
        self,
        query: str,
        top_k: int = DEFAULT_TOP_K,
        path_filter: str | None = None,
    ) -> list[CitedChunk]:
        """Return the `top_k` most relevant chunks for `query`, in descending order (§search).

        Runs the hybrid ANN+FTS search with the `path_filter` prefilter (glob
        relative to the vault) and returns the frozen `CitedChunk` shape — the
        seven fields ALWAYS present, `heading` nullable (D13), `offsets_ref`
        citing whether the offsets are of the source file or of the extracted markdown
        (T7). `ValueError` at the edge for an empty query, `top_k < 1`,
        oversized query or invalid glob; a broken schema (table without
        indexes) propagates the LanceDB exception unwrapped: it is an indexing
        error, not a contract one.
        """
        text, predicate = _validated_args(query, top_k, path_filter)

        # `self._embed` is CPU-heavy: out of the loop, on a thread (saturating the
        # event loop would stop the embedded engine of the same run).
        query_vector = await asyncio.to_thread(self._embed, text)
        async with self._open_table() as table:
            search = _prepared_search(table, query_vector, text, top_k, predicate)
            rows = await search.to_list()
        return _to_cited_chunks(rows)

    async def count_rows(self) -> int:
        """Rows of the `chunks` table — diagnostic for the verifier (M4)."""
        async with self._open_table() as table:
            return await table.count_rows()

    async def sample_rows(self, n: int) -> list[CitedChunk]:
        """Return the first `n` rows with their citation — sampling of `--spot-check` (TD-13).

        `head` preserves storage order and vectorizes no
        query: the spot-check measures citation IDENTITY, not relevance, so
        a deterministic sampling is worth more than a random one (the same
        run reproduces the same report). `score` stays at 0.0 — a field with no
        meaning outside a query and which the verifier does not read. The
        citation is mapped with the SAME `_to_cited_chunks` of `search`, so that
        the spot-check asserts exactly what the wire would see.
        """
        async with self._open_table() as table:
            rows = (await table.head(n)).to_pylist()
        return _to_cited_chunks([{**row, "_relevance_score": 0.0} for row in rows])

    async def explain_plan(
        self,
        query: str,
        top_k: int = DEFAULT_TOP_K,
        path_filter: str | None = None,
    ) -> str:
        """Plan of the hybrid search WITHOUT running it (T9 diagnostic: both legs).

        Useful to assert —without depending on the corpus— that the query uses the
        ANN index (`KNNVectorDistance`), the FTS index (`_score`) and the
        RRF fusion (`RRFReranker`).
        """
        text, predicate = _validated_args(query, top_k, path_filter)

        query_vector = await asyncio.to_thread(self._embed, text)
        async with self._open_table() as table:
            search = _prepared_search(table, query_vector, text, top_k, predicate)
            # `AsyncQuery.explain_plan` declares no return in lancedb 0.40.0 (py.typed
            # but unannotated) ⇒ Any; the port contract fixes it at `str`.
            return cast(str, await search.explain_plan())


MAX_PATH_FILTER_LENGTH: Final = 1024
# SAME cap as the MCP edge (`tepochcalli_mcp.paths`, W-08): duplicated on purpose —
# the adapter revalidates its own boundary and never imports the server (architecture test).


def path_filter_to_like_predicate(path_filter: str) -> str:
    r"""Translate the `path_filter` glob to the Phase 2 SQL `LIKE` predicate (§search).

    FROZEN equivalence — the one spec-mcp-server §search anticipates as
    `*`→`%`—, generating `source_path LIKE '<pattern>' ESCAPE '\'`:

    * `*` → `%` (any sequence, INCLUDING `/`: LIKE semantics, not
      shell; that is why `**` ≡ `*`, as in the spec example
      `00-resources/lit-pediatrics/**/*.pdf`);
    * `?` → `_` (a single character, also crossing `/`);
    * the glob's `%` and `_` literals are escaped with `\` (a `_` in a proper
      name —e.g. `with_underscore.md`— must not match any character);
    * the glob's `\` is normalized to `/` BEFORE translating, ONCE at the start —
      the checks (`..`, absolute) run over the NORMALIZED version:
      `sub\..\x` is `sub/../x` and is rejected the same (just like
      `citation.normalize_source_path`, POSIX paths, D9.1);
    * `'` is doubled (`''`): the predicate is an SQL string, never injection.

    The glob is RELATIVE to the vault root —just like the stored
    `source_path`, which is vault-relative (D41) and can therefore start with
    `00-resources/` or with `materials/`—: an absolute path or one with `..` RAISES
    `ValueError` (trust boundary; the Phase 2 caller cannot smuggle in a
    filter that escapes the vault).
    """
    normalized = path_filter.replace("\\", "/")
    if normalized.startswith("/"):
        raise ValueError(
            f"path_filter debe ser un glob relativo al vault, no absoluto: {path_filter!r}"
        )
    if len(normalized) > MAX_PATH_FILTER_LENGTH:
        raise ValueError(
            f"path_filter demasiado largo: {len(normalized)} chars superan el tope "
            f"{MAX_PATH_FILTER_LENGTH}"
        )
    if ".." in PurePosixPath(normalized).parts:
        raise ValueError(
            f"path_filter no puede contener segmentos '..' (escape del vault): {path_filter!r}"
        )
    pattern = "".join(
        "%" if char == "*" else "_" if char == "?" else _EscapeChars.get(char, char)
        for char in normalized
    )
    return f"source_path LIKE '{pattern.replace(chr(39), chr(39) * 2)}' ESCAPE '\\'"


def _to_cited_chunks(rows: list[dict[str, object]]) -> list[CitedChunk]:
    """Map LanceDB rows (with RRF `_relevance_score`) to normalized `CitedChunk`.

    The RRF score is rescaled to the theoretical maximum `2/(K+1)` and clipped to
    [0,1] (see module docstring); arrival order is already descending
    —RRF orders by `_relevance_score`— but it is re-sorted here to GUARANTEE
    the contract even if the store changed (stable: ties keep the
    fuser's order).
    """
    chunks = [
        CitedChunk(
            text=str(row["text"]),
            source_path=str(row["source_path"]),
            # W-09: the heading crosses the wire in every result; it is trimmed to the
            # `citation` cap (a badly indexed row does not inflate the payload).
            heading=None if row["heading"] is None else str(row["heading"])[:MAX_HEADING_LENGTH],
            # `row` is `dict[str, object]` (already-deserialized Arrow row): the casts
            # are schema assertions —BIGINT the first two, DOUBLE the last—,
            # not conversions; the runtime `int()`/`float()` stays
            # intact (it normalizes e.g. `numpy.int64` to `int`).
            char_start=int(cast(int, row["char_start"])),
            char_end=int(cast(int, row["char_end"])),
            score=min(
                1.0,
                max(0.0, float(cast("float | int", row["_relevance_score"])) / RRF_MAX_SCORE),
            ),
            offsets_ref=offsets_ref_for(cast(DocKind, str(row["doc_kind"]))),
        )
        for row in rows
    ]
    chunks.sort(key=lambda chunk: chunk.score, reverse=True)
    return chunks
