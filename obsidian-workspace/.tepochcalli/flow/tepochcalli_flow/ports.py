"""`ChunkReader` read port: cited-search contract with no engine (T9).

Defines the hexagonal READ boundary behind which the engine lives
CocoIndex/LanceDB (ADR-005: “precise citation is structural, not optional”).
Phase 2 consumes THIS module —the `tepochcalli-rag` MCP server never touches
the engine again— and its contract is the one frozen in specs/spec-mcp-server.md §search:

* `search(query, top_k, path_filter?)` returns chunks with
  `{text, source_path, heading, char_start, char_end, score}` — the six
  fields ALWAYS present (Hyrum: future extensions additive only).
* `heading` is nullable (D13): `None` when the chunk has no parent heading;
  the field always exists, it is never omitted.
* `score` ∈ [0,1] with guaranteed descending order (exact semantics
  documented in the adapter, which is the one that knows the formula).
* `path_filter` is a GLOB relative to the vault root with the
  `*`/`?` semantics — the same one Phase 2 will express as `*`→`%` in `LIKE`
  (spec-mcp-server §search; the exact translation lives and is frozen in
  `tepochcalli_flow.adapters.lancedb_reader.path_filter_to_like_predicate`).

Domain code (hexagonal: the dependency points inward): no I/O,
no network and WITHOUT importing the indexing engine (`cocoindex`) nor the vector
indexer (`lancedb`) — the architecture test (CP-B, extended in T9) verifies it
transitively over this module just as over `citation` and
`config`. An alternative reader (pgvector, LEANN — §Escape hatch) implements
this same protocol without Phase 2 noticing.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Protocol, runtime_checkable

from .config import DEFAULT_TOP_K


@dataclass(frozen=True)
class CitedChunk:
    """A chunk returned by search — the FROZEN shape of §search.

    The fields are exactly those of the `search` contract of
    specs/spec-mcp-server.md §search, in that order; none is optional and the
    dataclass is immutable: citation is structural (ADR-005).
    """

    text: str
    """Exact chunk content — identical to the range its offsets cite (F1)."""

    source_path: str
    """Vault-relative POSIX citation (`00-resources/note.md`, `materials/a.pdf`; D41)."""

    heading: str | None
    """Last previous ATX heading; `None` with no parent — ALWAYS present (nullable, D13)."""

    char_start: int
    """Start character offset within the extracted text (non-null; F1 identity)."""

    char_end: int
    """Exclusive end character offset (non-null): the slice reproduces `text` (F1)."""

    score: float
    """Hybrid relevance normalized to [0,1], descending order (§search)."""

    offsets_ref: str = "source"
    """Coordinate space of the offsets (D50, frozen): `"source"`
    when the slice of the ORIGINAL file reproduces `text` (md/markdown/txt) and
    `"extract"` when they cite the text markitdown extracted from the binary
    document (pdf/docx/pptx/xlsx/xls; the binary is never a citation space).
    ADDITIVE field (Hyrum, §search): future extensions only add fields."""


@runtime_checkable
class ChunkReader(Protocol):
    """Cited-chunk read port behind which the engine lives (ADR-005).

    Implemented by `tepochcalli_flow.adapters.lancedb_reader.LanceDBChunkReader`
    (Phase 1) and consumed by the `tepochcalli-rag` MCP server (Phase 2). A
    protocol —not a base class— because the contract is the SIGNATURE and the
    shape of the result; the indexing engine is an adapter detail
    (spec-rag-engine §Escape hatch: LEANN/pgvector implement this same thing).
    """

    async def search(
        self,
        query: str,
        top_k: int = DEFAULT_TOP_K,
        path_filter: str | None = None,
    ) -> list[CitedChunk]:
        """Return the `top_k` most relevant chunks for `query`, descending.

        `query` is free text (it is vectorized and searched lexically: hybrid
        ANN+FTS). `path_filter` is a glob relative to the vault root
        (`00-resources/sub/**/*.md`, `materials/**`); `None` searches the whole
        index. Raises `ValueError` at the edge (empty query, `top_k < 1`,
        absolute glob or with `..`) — never returns a partial shape: the six
        fields of each chunk are always present (ADR-005).
        """
        ...
