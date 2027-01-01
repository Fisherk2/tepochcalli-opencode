r"""Typed contracts of the flow: LanceDB `chunks` row and Δ refresh report (Phase 1, T6/T8).

Serves specs/spec-rag-engine.md §Target LanceDB + indexes: the row
`{id, source_path, doc_kind, heading, char_start, char_end, text, embedding,
model, indexed_at}` that T9 (read port) and Phase 2 (`search` contract)
freeze as a read. And §Embeddings: the vector dims are resolved from the
embedder via `Annotated[NDArray[Any], EMBEDDER]` — never from a `384` literal —
so that if the model changes, the schema follows the embedder (ADR-006).

T8 adds the module's second contract: `RefreshReport`, the typed return of
`app.refresh_blocking()` that Phase 2 serializes **as-is** in the
`index_refresh` tool (spec-mcp-server §Tool `index_refresh`) — its accounting of
`{scanned, indexed, skipped}` is documented in the class and CANNOT lie
(finding #5 of CP-B).

**D13:** `heading` is nullable — its value is `None` when the document has no
parent heading— while `source_path`, `char_start`, `char_end` and
`doc_kind` are non-null; `TableSchema.from_class` translates that annotation to the
per-column nullability of LanceDB (citation is structural, ADR-005).

Infrastructure code (target adapter, hexagonal: the dependency
points toward the engine): imports `cocoindex` deliberately — the row IS the
contract with LanceDB; `citation.py`/`config.py`/`parsers.py` keep not touching it.
The `ContextKey` keys live HERE —and not in `app.py`— because the vector
annotation must resolve in this module with no circular imports: `app.py` imports
imports them from here.

Mapping notes (installed source `cocoindex==1.0.25`, `connectors/lancedb/_target.py`):

* `doc_kind` is annotated `str`, not `DocKind`: a `Literal` would fall into the
  JSON-encoder mapping and store `"\"md\""`. The runtime value stays
  restricted to the `citation.DocKind` set by `parsers.chunk_document`.
* `indexed_at` is ISO-8601 UTC (`str`) for the same clean mapping: a `datetime`
  would also go through the JSON encoder.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Annotated, Any, Literal

import cocoindex as coco
from cocoindex.connectors.lancedb import LanceAsyncConnection
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from numpy.typing import NDArray

LANCE_DB = coco.ContextKey[LanceAsyncConnection]("tepochcalli_db")
"""Async connection to the vault LanceDB base (spec-rag-engine §Target)."""

EMBEDDER = coco.ContextKey[SentenceTransformerEmbedder]("embedder", detect_change=True)
"""Flow embedder with change detection: another model ⇒ re-embedding (ADR-006)."""

ROOT_KEY: coco.ContextKey[Path] = coco.ContextKey[Path]("tepochcalli_root")
"""STABLE base of each walk `FilePath` (D62, ADR-010 §4.7).

Verified in `cocoindex==1.0.25` (`connectors/localfs/_common.py`): a bare
`Path` resolves against the process **CWD**, so the memo key
would depend on where the server was launched. With explicit `base_dir=ROOT_KEY`, the
`__coco_memo_key__()` of `FilePath` is `(key, vault-relative path)` and
moving the tree does not invalidate the index. The value is provided by the lifespan with
today's vault root; the identity does not change with that path.
"""


@dataclass(frozen=True)
class ChunkRow:
    """One row of the `chunks` table per cited chunk (spec-rag-engine §Target)."""

    id: int
    """Stable id derived from the chunk text — `IdGenerator.next_id` (F2 3/3)."""

    source_path: str
    """Vault-relative POSIX citation with nesting intact (non-null; D41/D13)."""

    doc_kind: str
    """`md|markdown|txt|pdf|docx|pptx|xlsx|xls` (non-null, `citation.DocKind` domain; D13/D43)."""

    heading: str | None
    """Last previous ATX heading; `None` with no parent (present nullable; D13)."""

    char_start: int
    """Start character offset within the extracted text (non-null; F1 identity)."""

    char_end: int
    """Exclusive end character offset (non-null): the slice reproduces `text` (F1)."""

    text: str
    """Exact chunk content, identical to the range its offsets cite (F1)."""

    embedding: Annotated[NDArray[Any], EMBEDDER]
    """Normalized 384-d vector (F6); dims and model resolved from the embedder.

    The dtype is left as `Any` on purpose: it is resolved by the context embedder's
    `VectorSchema` (`EMBEDDER`), which is who fixes dims and precision
    (ADR-006). A literal here (e.g. `np.float32`) adds nothing to the schema and
    would lie if the embedder changes; `NDArray[Any]` is the only thing mypy
    accepts — the numpy alias requires a type argument.
    """

    model: str
    """Embedder that vectorized the chunk — mixed-index detection (ADR-006)."""

    indexed_at: str
    """ISO-8601 UTC instant the row was written (§Rollback / Monitoring)."""


@dataclass(frozen=True)
class FileDetail:
    """Detail per RELEVANT file of a pass (F4.2 beta.17, additive ×2).

    Only binaries extracted via markitdown and files with a problem (owner
    decision 2026-12-14): normally indexed or unchanged text never arrives
    here. `path` is the vault-relative POSIX citation; `status` the result in the
    pass; `ms` its measured duration (0 in classification discards and in the
    memo: core extraction + chunking + embed and sealing, or up to the
    failure in error — D-FILE2 beta.19); `reason` the stable token of the reason
    (never free text of OS/file) only in `skipped`/`error`;
    `cause` the closed provider token, only present in `error` when
    serializing (here `None` if it does not classify).
    """

    path: str
    """Vault-relative POSIX citation (D41)."""

    status: Literal["indexed", "skipped", "error"]
    """Result of the file in this pass."""

    ms: int
    """Core + sealing duration in monotonic ms (0 if not processed)."""

    reason: str | None = None
    """Stable reason token (`oversized`, `extraction_failed`…); `None` if indexed."""

    cause: str | None = None
    """Closed provider token (`auth|not_found|bad_request|rate_limited|
    timeout|network`); `None` if it does not classify. Only travels in `error` entries."""

    size_bytes: int | None = None
    """Real file size when applicable (additive): in `oversized` and in
    `extraction_failed` by PDF limit; `None` otherwise."""

    limit_bytes: int | None = None
    """Effective `max_file_bytes` only in `oversized`; in a PDF extraction
    limit it is `None` (it is not a file-size discard)."""

    limit_kind: str | None = None
    """PDF quota that bound (`pdf_total_chars|pdf_output_chars|
    pdf_per_page_chars|pdf_input_bytes`); only in `extraction_failed` by limit."""

    limit_chars: int | None = None
    """Effective value of the limit that bound (in `pdf_input_bytes`, that value is
    in bytes); only together with `limit_kind`."""


@dataclass(frozen=True)
class RefreshReport:
    """Report of a Δ cycle of `index_refresh` (spec-mcp-server §Tool `index_refresh`).

    It is the contract Phase 2 serializes as-is (`dataclasses.asdict`), so
    its accounting cannot lie — finding #5 of CP-B proved that
    two cases fell outside `skipped`. The identity holds BY
    CONSTRUCTION in every pass:

        scanned == indexed + skipped

    * `scanned`: path entries VISITED by the pass: the candidates the
      connector walk delivers (indexable ones and those `classify_file`
      discards with `SkipReason`) plus those the connector silently swallows and
      `source.unvisited_skips` recovers — broken symlink and unreadable directory
      (the latter counted as ONE entry: its inner files are
      unenumerable and are not invented).
    * `indexed`: files whose chunks were (re)written in this pass —
      data plane of the `index_file` component (`num_adds + num_reprocesses`),
      never the pass total: `build_flow`'s traversal reports
      `reprocess=1` by design (E2), reading it would lie about idempotence.
      Deletions do NOT count: a deleted file is not a visit; its purge
      is observed in the LanceDB rows (F2).
    * `skipped`: `scanned - indexed` — every visited entry that did not rewrite
      the index: excluded by classification, memoized (`unchanged`), FAILED
      (non-UTF-8 or classify→read TOCTOU, isolated by the lifespan exception
      handler) or unreadable directory. Failures are thus COUNTED in the
      contract instead of being lost in a log.
    * `elapsed_ms`: pass duration measured with `time.monotonic()` —
      immune to system clock adjustments (may be 0 in a refresh
      blocked by a lock, which runs no update at all).
    * `locked`: `True` ⇔ another process held the lock: NO
      `update` ran and the report is zero in the three counts (no writes).
    * `roots`: the roots of the pass, as requested (additive, ADR-010
      §4.1). With no argument it is `("00-resources",)`; roots live only in the
      invocation and do not survive the process (D32).
    * `files`: additive detail (F4.2 beta.17) — only binaries and files with
      a problem, never normal text nor unchanged text (owner
      decision 2026-12-14); empty if the pass had none.
    """

    scanned: int
    """Path entries visited by the pass (indexable + discards + silent ones)."""

    indexed: int
    """Files whose chunks were (re)written — `index_file` data plane."""

    skipped: int
    """`scanned - indexed`: visited without rewrite — excluded, memoized or failed."""

    elapsed_ms: int
    """Pass duration in milliseconds with a MONOTONIC clock (`time.monotonic`)."""

    locked: bool
    """`True` if another process held the lock and the invocation ran NO update."""

    roots: tuple[str, ...]
    """Roots requested in this pass, vault-relative (ADR-010 §4.1; additive)."""

    files: tuple[FileDetail, ...] = ()
    """Relevant detail of the pass (F4.2 beta.17): only binaries and problems.

    Additive and optional by construction (`()` by default): the 6 frozen
    counts do not change and the MCP serialization omits the key if empty.
    """
