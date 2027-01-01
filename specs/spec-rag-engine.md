# Spec: RAG engine — multi-root CocoIndex flow over the vault

* **Status:** Approved 2026-10-23 (FTR Phase 0→1, docs/WORKFLOW.md §4); Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · **Amendment 2026-12-07 (Accepted 2026-12-07) — wizard stages I4/I5 and `MODEL_DIR`** (§Amendment 2026-12-07) · **Amendment beta.17 — contract freeze 2026-12-14 (bench-first headings note)** (§Amendment beta.17 — contract freeze) · **Note beta.18 — latency gate after the lock** (§Incremental Δ semantics) · **Amendment beta.19 — D-GATE2/D-FILE2** (§Amendment beta.19) · **Addendum beta.19 D-ATTEMPTS 2026-12-15** (§Amendment beta.19 (addendum D-ATTEMPTS)) · **Amendment beta.20 — embedding batch on write (FZ-2)** (§Amendment beta.20)
* **Date:** 2026-10-23 (original: 2026-10-21)
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md (RAG Engine layer), ADR-001 (engine), ADR-002 (store), ADR-006 (embeddings), ADR-009 (converter separate from the index), ADR-010 (multi-root and vault-relative citation), ADR-011 (dependency diet and single embedder), docs/ARCHITECTURE.md, docs/WORKFLOW.md Phase 1

## Summary

Defines the declarative CocoIndex indexing flow that lives in `.tepochcalli/flow/`: it receives the **set of roots the user declares** (`INDEXER_DIR`) each time the agent calls `index_refresh()`, extracts text with markitdown from eight formats (plain text and office formats; Docling no longer participates), partitions with `RecursiveSplitter`, generates embeddings with the model the user chooses (no default) and materializes an embedded LanceDB index in `.tepochcalli/db/` with vector (ANN) and full-text indexes. `00-resources/` is the default value of that variable, not an imposition (D32, ADR-010). It is the system's Processing Layer and guarantees the incremental "delta-only" semantics required by BACKLOG.md.

## Problem / Motivation

A researcher deposits PDFs and notes with their own arbitrary organization: by convention in `00-resources/`, but also in their own folders (`materiales/`, `documentos/`) they do not want to duplicate or move. The system must index what it is asked for, with no LLM per chunk (token budget) and no daemons interfering with Obsidian.

> As a researcher, I want what I put in my folders to be indexed and searchable in seconds, with no configuration and no moving files, so I can ask OpenCode and get cited answers.

## Goals and Non-Goals

### Goals

* Incremental flow over **N vault roots**, recursive to any depth (ADR-010).
* Text delta (≤~50 typical md/txt files) indexed in **<30s** when `index_refresh()` is invoked (criterion 2); binary documents are measured separately (D51).
* Extraction with `markitdown` of `md/markdown/txt/pdf/docx/pptx/xlsx/xls`; per-chunk citation metadata.
* LanceDB index with ANN (384 dims) + FTS for hybrid search <500ms (criteria 3 and 6).
* Documented scale budget for 10k notes + 1k PDFs.

### Non-Goals

* Indexing outside the **vault** (B′ boundary, D16/D47): the roots are user configuration, the trust boundary is not.
* OCR of scanned PDFs or images (out of v1 scope).
* One index/table per root (option D discarded in ADR-010: it breaks the single ranking).
* Multi-user search or a central server.
* Model training/fine-tuning.

## Proposed Solution

A declarative Python module `tepochcalli_flow` (in `.tepochcalli/flow/`) that receives the pass's root set — the one `INDEXER_DIR` declares — mounts a `localfs` source per root with a stable memo key, memoized transformations with `@coco.fn(memo=True)` and a `LanceDB` target. Incrementality is structural: CocoIndex signs the content of each stage and recomputes only what changed; the child chunks of an immutable document are reused by memoization.

**Pinned version (verified spike 2026-10-21):** `cocoindex==1.0.25` — extras `cocoindex[lancedb,sentence-transformers]`; resolved environment `lancedb==0.40.0`, `sentence-transformers==6.2.0`, `torch==2.14.1`, CPython 3.12.14. The v1 CLI **has no `setup` step**: subcommands `drop, init, ls, show, update`, with engine state in `COCOINDEX_DB`. Idempotency is asserted over the data-plane statistics (`process_file: unchanged=N, adds=0, deletes=0, reprocess=0`), because the `app_main` traversal components report `reprocess=1` by design (E2).

```python
# .tepochcalli/flow/tepochcalli_flow/app.py (skeleton; cocoindex==1.0.25)
import os
from collections.abc import AsyncIterator
from pathlib import Path

import cocoindex as coco
from cocoindex.connectors import lancedb, localfs
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from cocoindex.ops.text import RecursiveSplitter
from cocoindex.resources.file import PatternFilePathMatcher
from markitdown import MarkItDown

# D59: the model is referenced by materialized LOCAL PATH, never by name ("main").
MODEL_PATH = ".tepochcalli/models/<chosen-id>@<sha>"
DEVICE = "cpu"  # [embedding] device in tepochcalli.toml (default "cpu", E1)
DB_PATH = ".tepochcalli/db/tepochcalli.lance"
# D43: 8-extension whitelist in a single place; DocKind mirrors the same closed set.
WHITELIST_PATTERNS = (
    "**/*.md",
    "**/*.markdown",
    "**/*.txt",
    "**/*.pdf",
    "**/*.docx",
    "**/*.pptx",
    "**/*.xlsx",
    "**/*.xls",
)
EXCLUDED_PATTERNS = ("**/.*", "**/.git/**")  # the connector PRUNES the subtree (ADR-010 §4.9)

SPLITTER = RecursiveSplitter()
LANCE_DB = coco.ContextKey[lancedb.LanceAsyncConnection]("tepochcalli_db")
EMBEDDER = coco.ContextKey[SentenceTransformerEmbedder]("embedder", detect_change=True)
# One ContextKey[Path] per root position, created ONCE (the key registry is
# process-wide): its value is the pass's root and its key is STABLE ⇒ moving the vault does not
# invalidate the index; a bare Path would resolve against the CWD (D62).
ROOT_KEYS: tuple[coco.ContextKey[Path], ...] = ...


@coco.lifespan
async def provide(builder) -> AsyncIterator[None]:
    builder.provide(LANCE_DB, await lancedb.connect_async(DB_PATH))
    builder.provide(EMBEDDER, SentenceTransformerEmbedder(MODEL_PATH, device=DEVICE))  # D59
    # ROOT_KEYS are provided with the pass's values (build_flow), not here: the key
    # survives the vault move, the value is today's path (D62).
    yield


@coco.fn.as_async
def _markitdown_extract(path: Path) -> str:
    """Extractor for everything that is not plain text (D48/D53); as_async does not block the loop (D60)."""
    return MarkItDown().convert(path).markdown


@coco.fn
async def extract_text(file: localfs.File, kind: DocKind) -> tuple[str, str]:
    """Returns (text, offsets_ref). `@coco.fn` with no memo: editing the parser invalidates the memo (D58)."""
    if kind in ("md", "markdown", "txt"):
        return await file.read_text(), "source"  # strict UTF-8; offsets of the ORIGINAL
    return await _markitdown_extract(Path(file.file_path)), "extract"  # offsets of the extract


@coco.fn
def chunk_document(text: str, source_path: str, offsets_ref: str) -> list[DocumentChunk]:
    """Chunking 1536/192 + citation metadata; `source_path` is ALREADY vault-relative (D41)."""
    ...


@coco.fn(memo=True)
async def index_file(file: localfs.File, table: lancedb.TableTarget[ChunkRow], key) -> None:
    path = Path(os.fspath(file.file_path))  # absolute path delivered by the walk
    text, offsets_ref = extract_text(file, doc_kind_for(path))
    source_path = normalize_source_path(path.relative_to(VAULT_ROOT))  # D41: relative to the VAULT
    chunks = chunk_document(text, source_path, offsets_ref)
    await coco.map(write_chunk, chunks, IdGenerator(), table)


async def build_flow(roots: list[str]) -> _ScanTally:
    table = await lancedb.mount_table_target(LANCE_DB, "chunks", table_schema=...)
    for position, root in enumerate(dedup_roots(roots)):  # D46: overlapping roots are deduplicated
        key = ROOT_KEYS[position]
        if is_file_root(root):
            # File root: own entry, NEVER walk_dir (ValueError if not a dir, _source.py:109).
            await coco.mount(index_file, single_file_entry(root, key), table, key)
            continue
        walker = localfs.walk_dir(
            key,  # ContextKey: stable base_dir (D62), not a bare Path
            recursive=True,
            path_matcher=PatternFilePathMatcher(
                included_patterns=list(WHITELIST_PATTERNS),
                excluded_patterns=list(EXCLUDED_PATTERNS),
            ),
        )
        async for _, file in walker.items():
            await coco.mount(index_file, file, table, key)
    table.declare_vector_index(column="embedding")
    table.declare_fts_index(column="text")
```

## Detailed Design

### Sources

* **N roots, declared by the user:** `index_refresh()` takes no arguments; the set comes from `INDEXER_DIR` (harness env, comma multi-value; fallback `00-resources`). The roots live **only** in the process environment: there is no `index.roots` in `tepochcalli.toml`, they do not touch the wizard, they do not survive the process and the MCP cannot add or remove them — changing them means editing the variable and restarting the MCP (ADR-010 §4.1, D32/D42). Recursion, the file root and dedup apply to **that** set.
* **Validation at the MCP edge, before touching disk:** each root of the declared set is validated in `paths.py` (exists, is a directory or a file with a supported extension, inside the vault, no `..`) and a failure returns `VALIDATION_ERROR` with `details.suggestions` (D64, ADR-010 §4.8). Verified reason: `localfs.walk_dir` throws `ValueError("Path is not a directory: …")` (`connectors/localfs/_source.py:109-110`) and the `internal_guard` would turn it into a false "internal failure" for a mistyped folder.
* **Recursion to any depth:** `localfs.walk_dir(..., recursive=True)` with `**/*` already offers it; multi-root adds no limit. Nesting within a root is free.
* **File root (D46):** a root may be a **single file**. The engine does NOT pass it to `walk_dir` (which requires a directory) but delivers it as a single entry, already validated at the edge (existence + extension in the whitelist).
* **Dedup of overlapping roots (D46):** a root inside another — or repeated — is deduplicated before walking; without dedup the same file would count twice and `scanned == indexed + skipped` would lie.
* **Whitelist extended to 8 (D43):** `md`, `markdown`, `txt`, `pdf`, `docx`, `pptx`, `xlsx`, `xls` in a single place (`WHITELIST_PATTERNS`); `DocKind` mirrors the same closed set. No OCR and no audio/video: the catalog is curated data, not the lock's extras list (ADR-011).
* **Symlink boundary = the VAULT, not the root (D47):** `classify_file` rejects the link whose **resolved** target leaves the vault. With one root both limits coincided; with N, a link from `documentos/` to `materiales/x.pdf` is legitimate (both inside the vault and both indexable).
* **Global exclusions with pruning:** `PatternFilePathMatcher` with `**/.*` + `**/.git/**`. The connector checks `is_dir_included` **before enqueueing** the subdirectory (`_source.py:136-138`): what is excluded is not traversed ⇒ indexing the vault root does not descend into `.tepochcalli/venv/` (2.4 GB), `.obsidian/` or `.trash/`. No new patterns are needed (ADR-010 §4.9).
* **F3 (verified trap):** `included_patterns=["**/*.md"]` on its own **does NOT exclude dot-directories** — Rust's globset makes `*` match leading `.` segments (check: `.oculto/ignorar.md` stays INCLUDED). The exclusion requires explicit `excluded_patterns=["**/.*"]`; globs are relative to the walk root and use forward slashes.
* **F5 (our rule, not the connector's):** `walk_dir` offers no size limit or error hook; a broken symlink is silently skipped and so is an unreadable directory (`except PermissionError: continue`). The rule "> effective `max_file_bytes` (default 100 MiB, `[extraction]`) / broken / unreadable → `skipped` with reason, without aborting the delta" is implemented in `source.py` with a typed `SkipReason`, and its count enters `scanned` (ADR-010 §4.9: what is missing is **counting**, not traversing). The TOCTOU classify→read re-check uses the same effective cap.
* **`source_path` is vault-relative**, not relative to the requested root (§Target, D41): with two roots, the root-relative one collides.

### Chunking

* `RecursiveSplitter` with separators in order: Markdown heading (`#`), paragraph (`\n\n`), sentence (`.`), word.
* **F4 — the splitter measures in BYTES, not chars** (empirically verified with `chunk_size=200`: CJK text cut at 65 chars / **195 bytes**; Spanish with `ñ` at 167 chars / **195 bytes** — byte length follows `chunk_size`, char length does not). Budget rewritten in bytes, user decision 2026-10-21: **`chunk_size=1536`, `chunk_overlap=192`** — it preserves the original intent of ~1024 characters of Spanish prose (1536 bytes with slack for the UTF-8 expansion of accents and `ñ`) and the declared overlap ratio (192/1536 = 128/1024 = **12.5%**; ~14% extra chunks). The overlap covers sentences cut between chunks without inflating the index. Source: [ops/text.md](https://cocoindex.io/docs/ops/text.md). **Loader ranges** `[chunking]` (same pattern as `[extraction]`: type + range, warning+default per field, never throws): `max_chunk_size` ∈ [256, 32768] bytes, `overlap` ∈ [0, 32767] bytes, with an effective-pair guard `overlap < max_chunk_size` — if unmet, warning and restoration of BOTH defaults (1536/192), no intermediate values (identical figures in `config.py` and `tepochcalli.toml.example`).
* Per chunk, citation metadata is derived: `source_path` (POSIX, **vault-relative**, D41),
  `heading` (last parent ATX heading; `null` in extracted documents), `char_start`/`char_end`
  (offsets in the space declared by `offsets_ref`), `doc_kind` (`md|markdown|txt|pdf|docx|pptx|xlsx|xls`)
  and `model` (embedder name, for mixed-index detection — ADR-006). `offsets_ref`
  (`source|extract`) is **not persisted**: it is derived from `doc_kind` on read (§Target).
* **F1 — exact citable offsets:** `Chunk` (`from cocoindex.resources.chunk import Chunk`) is a frozen dataclass with `text: str` and `start`/`end: TextPosition` (`byte_offset`, `char_offset`, `line` 1-based, `column` 1-based). The citation is taken from `chunk.start.char_offset` / `chunk.end.char_offset`, over which `text[chunk.start.char_offset : chunk.end.char_offset] == chunk.text` holds exactly when indexing over the §Document path extractor's output (verified 51/51 rows over md). **`heading` is NOT a field of `Chunk`** — it is derived by scanning the lines before `char_start` for plain text (in an extracted document there is no hierarchy to derive; see §Document path). Source: [ops/text.md](https://cocoindex.io/docs/ops/text.md), [common_resources/data_types.md](https://cocoindex.io/docs/common_resources/data_types.md).

### Document path (extractor: markitdown)

`markitdown` is the extractor for **everything that is not plain text** (D48/D53); Docling is out
of the venv and the flow (ADR-011 §4.3). `parse_document` dispatches by `doc_kind`:

| `doc_kind` | Extractor | `offsets_ref` | `heading` |
| --- | --- | --- | --- |
| `md` · `markdown` · `txt` | strict UTF-8 read of the original | `source` | derived from the text itself (F1) |
| `pdf` · `docx` · `pptx` · `xlsx` · `xls` | `MarkItDown().convert(Path).markdown` | `extract` | `null` |

* **Plain text** → `FileLike.read_text()` in strict UTF-8 (a non-UTF-8 file fails in isolation and
  counts as `skipped`, without aborting the delta). Offsets cite the **original**:
  `original[char_start:char_end] == text`.
* **Binaries** → in-process markitdown. Offsets cite the **extracted text**
  (`offsets_ref="extract"`): the binary is not citation space because it is not text. The extract's
  slice reproduces `text`; the binary's does not.
* **PDF loses the heading hierarchy (D54).** The markitdown extract is plain text ⇒
  `heading` `null` in PDF citations, without disguising it with the title (an invented heading is a false
  citation): criterion 5 rests on `source_path` + `doc_kind` + offsets and the persisted `text`
  makes the citation **reproducible**. Recovering it requires reversing ADR-011 (225 MB, 2.0 GB peak RSS).
* **The extracted text is persisted in the row (`text`)** ⇒ the citation survives a markitdown
  update: what is cited is the indexed text, not what the extractor would produce today.
* **Binary documents outside the 30 s Δ (D51):** markitdown takes seconds per document
  (a 200-page `.docx` does not fit the 50 md/txt budget): text **Δ** (30 s contract) and **documents** Δ
  are published separately.
* **No OCR:** scanned PDF ⇒ typed skip with reason (the converter responds `SOURCE_UNREACHABLE`, ADR-009); never an empty row.
* **Extraction is synchronous:** `MarkItDown().convert` goes behind `@coco.fn.as_async` (or a thread), not directly on the event loop (D60).
* **Memoization:** parsing an immutable document is not repeated; the signature includes the parser's **logic** via `@coco.fn` (§Incremental semantics, D58).

### Embeddings

* No default: `SentenceTransformerEmbedder` with the local ID chosen by the user (or LiteLLM for
  API) — ADR-020. The cache lives in `.tepochcalli/models/`.
* **D59 — a single embedder for write and read.** Both use the **same** implementation
  (`cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`) by **local path**
  `<models>/<slug>@<sha>/` (the op accepts "name **or path**" ⇒ the path is the pin, no invented
  API): it closes write (with no `revision` ⇒ "main") and read (`revision=MODEL_REVISION`) indexing
  with different files if upstream moves `main`. Missing snapshot ⇒ `E_MODEL_INVALID`; **never**
  silent download of another model.
* **D60 — `as_async` + batching:** embeddings are computed with `@coco.fn.as_async` and grouped
  into batches per the op. The server event loop is not blocked during the refresh, and batching is
  the backend's, not our code (no manual thread hops).
* **D61 — no per-chunk embedding memo:** ~6 KB/vector ⇒ ~600 MB per 100k chunks to cover
  rare reruns, when the per-file memo already covers the stable case. The chunk is re-embedded when
  the file changes; cheaper than maintaining a coherent cache.
* **E1 — explicit `device` (user decision 2026-10-21):** the flow reads the `device` key of `[embedding]` in `tepochcalli.toml`, **default `"cpu"`**, and passes it to `SentenceTransformerEmbedder(..., device=...)`. This host's local GPU (GTX 1050, `sm_61`) has no kernels in the resolved `torch 2.14.1+cu130`; the CPU default is consistent with ADR-006 (local-first) and ADR-008 (hardware transparent and user-overridable).
* **F6 — doc-drift correction (installed source wins over the docs page):** at `cocoindex==1.0.25`, `SentenceTransformerEmbedder.__init__` only accepts `model_name_or_path`, `device` and `trust_remote_code`; `normalize_embeddings` is a parameter of `embed()` (default `True`), not of the constructor — the docs page snippet would throw `TypeError`. Source: [ops/sentence_transformers.md](https://cocoindex.io/docs/ops/sentence_transformers.md).
* Optional: `LiteLLMEmbedder` (cocoindex op, 100+ providers) configurable in `.tepochcalli/config/tepochcalli.toml`; the flow reads provider/model from there, never hardcodes (spec-embeddings, ADR-011 §4.6).
* Model change ⇒ full re-index: the flow versions the model in the data; mismatch ⇒ `search` degrades with a typed error (ADR-006 §Consequences).

### LanceDB target + indexes

* Base: `.tepochcalli/db/tepochcalli.lance`, `chunks` table (a single table for all roots:
  the hybrid ranking is unique — ADR-010 §5, option D discarded).
* Vector index: ANN over 384 dims (IVF_PQ by default in LanceDB; for corpora <200k chunks brute-force already meets <500ms — ANN is configured when the bench demands it).
* FTS index: over the `text` field (LanceDB's default tokenizer) for the lexical part of hybrid search; ideal for exact technical terms.
* **`source_path` is VAULT-relative (D41):** `materiales/a.pdf`, `documentos/a.pdf`,
  `00-resources/nota.md`. With N roots, two different roots may contain the same relative path;
  storing the root-relative one would collapse both rows into `a.pdf` and the citation would locate
  nothing. `normalize_source_path` stops prefixing `00-resources/`. It is a **breaking** change to
  `search` assumed by the owner: `path_filter` is now interpreted against the vault.
* **`doc_kind` gains `docx/pptx/xlsx/xls`** as a text column (additive, no schema migration
  or database enum); `DocKind` is the closed set shared with the whitelist.
* **`offsets_ref_for` (D50):** `{md, markdown, txt} → "source"`; the rest (`pdf/docx/pptx/xlsx/xls`)
  → `"extract"`. **It is not a row column**: it is derived from `doc_kind` on read (in
  `ports.CitedChunk` and in `adapters/lancedb_reader.py`), so `search` always says against what
  the offsets are cited without persisting redundant data.
* Per-row schema: `{id, source_path, doc_kind, heading, char_start, char_end, text, vector[384], model, indexed_at}`. **Nullability (D13):** `heading` is **nullable** — its value is `null` when the document has no parent heading (plain `.txt`, loose note, **any extracted document**) but the field is **always present** (ADR-005: the citation is structural, not optional); `source_path`, `char_start`, `char_end` and `doc_kind` are **non-null**. `offsets_ref` **is not in the schema**: it is derived on read (D50).
* Example row of the `ChunkReader` port (the 6 frozen keys, D41 + F1):

```json
{
  "text": "The aridity of the altiplano conditions the agricultural calendar…",
  "source_path": "materiales/1-geografia/clima.pdf",
  "heading": null,
  "char_start": 120,
  "char_end": 1450,
  "score": 0.83
}
```

`offsets_ref` **is derived on read** from `doc_kind` (not a column; **additive** field alongside
the six keys, Hyrum): only the vault-relative `source_path` locates the PDF unambiguously across roots.

### Incremental Δ semantics (criterion 2)

```mermaid
flowchart LR
    W["index_refresh()"] --> D{"content signature changed?"}
    D -- no --> S["skipped (memo)"]
    D -- yes, new/modified --> P["parse -> chunk -> embed (only this doc)"]
    D -- yes, deleted --> R["purge the doc's chunks from LanceDB"]
    P --> U["upsert to LanceDB"]
    S --> OK["delta completed"]
    R --> OK
    U --> OK
```

* Trigger: the MCP tool `index_refresh()` (not a cron or a resident vault watcher; Obsidian-safe) runs a CocoIndex update cycle in the style of `cocoindex update` over the accumulated delta.
* Acceptance budget: delta of ≤50 small files (md/txt) in <30s measured from `index_refresh()` start to commit in LanceDB. **Binary documents are measured separately** (D51, §Document path): they do not enter that figure.
* **D58 — `@coco.fn` on the parse and citation helpers:** `extract_text`, `chunk_document` and the citation helpers are decorated with `@coco.fn` (no `memo=True`). Without the decorator, a helper is **invisible** to the fingerprint: changing the parser does **not invalidate** the file's memo and the index silently goes stale. With the decorator, our logic enters the memo identity.
* **D62 — memo identity per root:** each root is materialized as a `ContextKey[Path]` with a **stable** key, and every `FilePath` of that root is built with `base_dir=` that key — **never** with a bare `Path`. Verified on pin `1.0.25`: `to_file_path` resolves a `Path` against the **process CWD** (`connectors/localfs/_common.py:69-75`), so the memo key would depend on where the server was launched. With the explicit key, **moving the vault does not invalidate the index**.
* **Each pass declares the complete root set** — the one `INDEXER_DIR` fixes: CocoIndex's target reconciles the declared state, so a pass declaring a subset would purge the rest's rows. Hence there is no per-call override: the agent cannot widen or narrow the scope, and the report gains `roots` (additive) with `rag_status` publishing `last_refresh_roots`/`available_roots` so it sees what is indexed instead of guessing (ADR-010 §4.1).
* Concurrency: a single-process lockfile in `.tepochcalli/flow/`; a second invocation returns `{scanned:0, indexed:0, skipped:0}` with a `locked` note instead of running two writes (risk assumed in ADR-002 §6).
* **Gate beta.19 (D-GATE2, API only; replaces beta.18's 1-call gate):** after the lock and before the walk, only provider `litellm`: up to 3 sequential attempts of timed `embed("test")`, each bounded to the threshold (`LATENCY_GATE_THRESHOLD_MS = 10_000`); first attempt `<=10000` ⇒ continue, 3 slow ⇒ abort without touching the index (`E_PROVIDER_LATENCY`, spec-mcp-server §Amendment beta.19). Local/`none`: skip, zero extra calls. The "each attempt bounded to the threshold" bound is corrected by §Amendment beta.20 (pin-measured bound + hard `wait_for`).

### Scale budget (criterion 6)

| Concept | Estimate 10k notes + 1k PDFs |
| --- | --- |
| Total chunks | ~100k (notes ≈6, PDFs ≈40 average) |
| Vectors | 100k × 384 × 4B ≈ **154MB** (+ LanceDB overhead ≈300MB total) |
| ANN search RAM | <1GB (mapped index, no server) |
| Target latency | <500ms p95 CPU, no reported degradation up to 200k chunks |
| FTS+ANN rebuild indexes | amortized in incremental refresh |

### Engine-migration escape hatch

* All engine↔vault coupling is in `tepochcalli_flow/`; the `search/index_refresh` contract (ADR-005) does not mention CocoIndex.
* Documented options if the engine changes: LEANN (ADR-001 §revisit; leverages `leann_mcp`) or a target change (pgvector/Qdrant/ChromaDB/SQLite — all supported by CocoIndex, ADR-002).
* Re-evaluation trigger: CocoIndex API instability between pins, or dominant on-disk storage.

## Alternatives Considered

* **Alternative A:** LEANN as engine — *Reason for rejection:* CPU recomputation latency with >500ms risk and thin citation metadata (ADR-001).
* **Alternative B:** LightRAG/RAG-Anything — *Reason for rejection:* mandatory LLM per indexed chunk (violates the token budget) + daemon on a port.
* **Alternative C:** PageIndex — *Reason for rejection:* LLM per query and multi-document scale failure.
* **Alternative D:** Custom RAG with LangChain/LlamaIndex — *Reason for rejection:* BACKLOG.md explicitly asks to incorporate a community engine, not build one.
* **Alternative E:** Docling as PDF extractor (keep the previous stack) — *Reason for rejection:*
  it costs **≈225 MB** (`opencv` 153, `docling_parse` 33, `rapidocr` 32) and **≈2.0 GB of peak RSS** in the
  Δ cycle (measured in ADR-011 §4.3) for a heading hierarchy that criterion 5 **does not require**; and
  it leaves two parse paths producing different text for the same file.
* **Alternative F:** one index (LanceDB table) per root — *Reason for rejection:* it multiplies the search
  cost (N ANN + N FTS + cross-table fusion), breaks the single ANN+FTS ranking behind
  <500 ms, and the table list becomes state to maintain (ADR-010 §5, option D).

## Trade-offs

* ✅ **Pros:** Real incrementality over any vault folder, zero LLM, zero ports, interchangeable targets, versioned declarative flow; office formats enter with no prior conversion step.
* ⚠️ **Cons / Risks:** **PDF loses the heading hierarchy** (D54): the citation rests on `source_path` + offsets, not the heading. **Binary documents stay outside the 30 s Δ** (D51): a vault full of `.docx` will have slow, visible refreshes, measured separately. **The root set is declared by the user** in `INDEXER_DIR`: the agent cannot widen or narrow it per call, and changing folders requires editing the variable and restarting the MCP (if the user does not declare it, `00-resources/` is indexed). Vault-relative `source_path` is a breaking change for `path_filter` and prompts. Early CocoIndex version dependencies (pin `pyproject.toml`).
* ⚖️ **Neutral:** A "flows" mental model for whoever maintains the pipeline; the root goes from a product constant to user configuration data.

## Testing Strategy

* Unit: pure transformations (vault-relative path normalizer, `doc_kind_for` over the 8
  extensions, `offsets_ref_for`, `heading` derivation) with no network or models.
* Integration — recursion to **2 levels**: roots `materiales/` and `documentos/` with
  `materiales/1-geografia/x.pdf` and `documentos/pdf/y.pdf` ⇒ two rows with
  `source_path == "materiales/1-geografia/x.pdf"` and `"documentos/pdf/y.pdf"`.
* Integration — **file root**: with `INDEXER_DIR=notas/suelta.md` exactly one
  entry is indexed and the engine does not pass it through `walk_dir`.
* Integration — **overlapping-root dedup**: `INDEXER_DIR="00-resources,00-resources/sub"` ⇒
  `scanned == indexed + skipped` and no duplicate entry; also `"x,x"`.
* Integration — **report identity**: `scanned == indexed + skipped` in 100 % of the
  suite's refreshes (includes oversized, broken symlink, unreadable directory).
* Golden-vault: 1 md + 1 PDF + 1 docx. For the md, `original[char_start:char_end] == text` of the
  row; for the docx, `doc_kind == "docx"`, `offsets_ref == "extract"` and `heading` derived from the
  scanner over the extract (F3.1: `None` in the ATX-less docx; populated where the extract carries ATX).
* **PDF without headings, asserted**: a `.pdf` with visible titles produces rows with
  `heading is None` because its extract carries no ATX — the test pins D54's real scope (F3.1) instead
  of hiding it: with no ATX in the extract there is no heading to derive.
* **Pruning**: an `.md` inside `.tepochcalli/` and another in `.obsidian/` produce neither rows nor skips when
  indexing the vault root, and the pass time does not scale with those trees' size.
* **Parser change invalidates the memo (D58):** edit `parsers.extract_text`, repeat the refresh ⇒
  the file is re-indexed (`indexed > 0`).
* **Single embedder (D59):** write and read resolve **the same** model path (`Path.resolve()`).
* Performance: text-delta bench <30s (M1) and TRD §methodology 10k/1k stress; the documents Δ
  is published as a separate measure (D51), not added to the text one.

## Security Considerations

* External LLMs are never invoked in the default flow (ADR-006 local first); if the user configures LiteLLM, the key lives in `config/tepochcalli.toml` (gitignored) or an env var (docs/SECURITY.md).
* Source files are treated as data, not instructions: parsing executes nothing from the content. The `pdf/docx/pptx/xlsx/xls` extractors (markitdown and its dependencies) are untrusted-input decoders and therefore the **whitelist is curated data**: each admitted format is declared attack surface (ADR-011 §4.3/§5).
* The containment boundary remains the **vault** (D16/D47): no root, symlink or `file:` can make the index ingest outside material.

## Rollback / Monitoring

* The index is derived: deleting `.tepochcalli/db/` and re-running the initial indexing rebuilds it entirely (no source-data loss). A mismatch-triggered rebuild ([ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md), 2026-12-22) automates exactly that wipe inside the flow child — embedder preflight under the held process lock and passed latency gate before any deletion, wiping only the LanceDB dataset dir and the CocoIndex engine-state dir (never the lock file or `index-meta.json`) — and is the only path that wipes automatically; the normal delta never does.
* Per-refresh metrics: `scanned/indexed/skipped/elapsed` (contractual in MCP, spec-mcp-server) + additive `roots` with the pass's roots; per-file error log without aborting the delta. The text Δ and the documents Δ are reported as separate measures (D51).

## Open Questions

* Should hybrid re-ranking thresholds (vector vs FTS weight) be exposed in `tepochcalli.toml` or stay fixed in v1? (proposed: fixed, tune in Phase 6)
* Is the documents Δ published as a report field or only in the bench? (proposed: bench only in v1; the report does not grow without need)

## References

* CocoIndex docs — <https://cocoindex.io/docs/>
* markitdown — <https://github.com/microsoft/markitdown>
* LanceDB — <https://lancedb.github.io/lancedb/>
* ADR-001 / ADR-002 / ADR-004 / ADR-006 / ADR-009 / ADR-010 / ADR-011 (docs/adr/)

## Annex A — External alternatives consulted (2026-10-28)

> Informational annex, not normative — it does not alter the previous sections or the Approved status. Origin: external analysis 2026-10-28. Records verdicts already taken so the research is not repeated; any future adoption requires a new ADR (never re-edit an Accepted ADR).

### A) opendataloader-pdf — <https://github.com/opendataloader-project/opendataloader-pdf>

* **What it is + verdict WATCH — do not adopt:** PDF→Markdown/JSON/HTML parser (local Java, XY-Cut++ order, bounding boxes) + `hybrid` mode with a backend **literally Docling** (`docling-fast`; OCR EasyOCR/Tesseract/RapidOCR via that backend, not locally). Since ADR-011 PDF already goes through markitdown: its heading advantage (0.824 vs 0.821) would be real, but it requires **Java 11+ on the host** (violates ADR-003/004: the researcher installs nothing) and a **server on port 5002** (violates ADR-002/005), for a hierarchy criterion 5 does not require.
* **Trigger/cost:** revisit if criterion 5 requires headings in PDFs or OCR v1 activates (with a replicated benchmark); cost = new ADR + change to §Document path + full reindex (F1 offsets change) + revalidation of M1/M2 benches and golden-vault.

### B) PixelRAG — <https://github.com/StarTrail-org/PixelRAG>

* **What it is + verdict DISCARD (watch only visual capture):** **visual RAG** framework (PixelRAG, SkyLab — same org as LEANN): renders pages/PDFs to **JPEG tiles** (headless Chromium) and retrieves with VLM embedding `Qwen3-VL-2B` (FAISS/Qdrant + FastAPI on a port). **It produces no markdown** and its JPEG is not indexable by CocoIndex + text embedder: a second RAG stack clashing with ADR-001/002, ADR-005 and ADR-006. Gap it exposes: **JS rendering** (markitdown executes no JS) — via a focused capture→markdown tool ADR, not PixelRAG.
* **Revisit trigger:** use case "a table/chart the markdown loses" or a heavy problematic SPA → new punctual-capture ADR.

### C) book-to-skill — <https://github.com/virgiliojr94/book-to-skill>

* **What it is + verdict DO NOT INSTALL:** installable skill (`~/.agents/skills/`) that distills books → skill (`SKILL.md` + `chapters/`) with Docling extraction (out of our stack since ADR-011) + LLM synthesis (~$1/book), philosophy *"extract structure, never raw text"* with no vector index or offset-level citations. Gate: `obsidian-workspace/.opencode/` frozen until Phase 4 (spec-payload-vault); redundant (a `markitdown/` skill and `add_source` already exist); clashes with criterion 5 (synthesis without verifiable citations).
* **Revisit trigger:** if the user asks for a "book distillation into reusable syntheses" workflow → Phase 4 blueprint decision, not a casual install.

### D) Cross-reference — opendraft

`opendraft` (<https://github.com/federicodeponte/opendraft>) was consulted for its workflow (not its engine): its findings already live in specs/spec-payload-vault.md / specs/spec-agent-workflow.md (§Origin of the amendments 2026-10-28) and docs/TECH_DEBT.md TD-13…TD-16 — see those documents, do not duplicate them here.

## Amendment 2026-12-07 — model materialization by wizard stages (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (owner's FTR) — D-014/D-016 (docs/backlog/wizard-etapas-instalacion.md §6/§7),
formalized in [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md). A **minimal** amendment: the
flow is not rewritten; Δ<30 s, documents Δ separate (D51) and M1 benches intact.

* The wizard's **F5/F7 references** (venv → materialization/`index-meta.json`) are
  **re-labeled I4/I5** (spec-installer-wizard §Amendment 2026-12-07, ADR-023); **this spec's F1–F6**
  are spike findings, not phases: they are not re-labeled.
* The snapshot is read from `<MODEL_DIR>/<slug>@<sha>/` (harness env, default
  `.tepochcalli/models`; spec-mcp-server §Configuration loading); the `MODEL_PATH` literal
  of §Proposed Solution remains as **the default** of that path.
* `model_store.ensure_local_model` remains as a **re-entry verifier/materializer**
  (manual path, README §Manual RAG setup); the wizard no longer downloads with it: the download is the
  subprocess `uvx --from "huggingface_hub==1.33.0" hf download … --local-dir` of I2 (D-016/ADR-023), before the venv.
* The `test-embed` gate of I5 runs in **cache-hit mode** over `MODEL_DIR`: it loads the pinned
  snapshot, **does not re-download** (cached 40-hex SHA ⇒ zero network, `_snapshot_download.py:262-279`).
* `db/index-meta.json` gains the `revision` field; mismatch matching becomes **name + SHA**
  (spec-mcp-server §Amendment 2026-12-07).

## Amendment beta.17 — contract freeze

**Status: decision note 2026-12-14** (report [beta16](../docs/diagnosis/fix07-beta16-field-report.md) §4/§6-F3/§7.5) — **minimal and with no new contract**: no layout dependency is decided without the published `just python-bench-pdf-heading --phase report` bench (heading fraction + cost); only with that figure is it reopened, and a new dependency would require an ADR against ADR-011. This note's "D54 intact" is replaced by S9 below.

## Amendment S9 (beta.17) — F3.1/F5.3 implementation

**Status: owner's decision 2026-12-14** with the bench already done (report §4: PDF 0/47 chunks with
heading even lifting D54; synthetic docx 3/4 with heading if lifted). No new dependency.

### F3.1 — D54 bounded per format

* `heading` is derived with the real `HeadingScanner` over the extract for **all**
  extracted `doc_kind`s (`pdf/docx/pptx/xlsx/xls` besides `md/markdown/txt`): there is a heading **only
  where the extract emits ATX** (Office emits `#`); the PDF extract carries none (0 measured) ⇒
  honest `null`. Inventing headings by line heuristic is forbidden (the numbered sample were footnotes: a false citation). `offsets_ref` and the F1 identity do not change. This replaces,
  at that point, the previous minimal note's "D54 intact".

### F5.3 — Content memo with path re-sealing

* The expensive part (extraction + chunking + embed) is memoized by **content** —streaming sha256
  of the file— plus the relevant config; the path does **not** form part of that core's key. The
  core returns a payload **without path** and a thin per-file layer re-seals the **current** path at
  upsert (a renamed file's citations carry the new path, never the old one).
* Same bytes with another path = core hit (no re-parse or re-embed; only re-sealing);
  different content with the same path reindexes. Cost per pass: reading each file once to
  hash (streaming), not to parse it.
* **Single reindex per key change:** the first pass after updating materializes the
  new key (a full reindex) and subsequent ones already hit; it is not disguised. Hits are bounded to
  identical bytes+config — a one-byte change is a new miss, as content mandates.

## Amendment beta.19 — per-attempt bounded gate and core classification (D-GATE2/D-FILE2)

**Status: documentation freeze 2026-12-15** — beta.18 field ([beta18](../docs/diagnosis/fix09-beta18-field-report.md) §3/§4). Replaces beta.18's mechanism of §Incremental Δ semantics; full contract in [spec-mcp-server](spec-mcp-server.md) §Amendment beta.19.

* **Gate pipeline:** after the lock and before the walk, only `litellm`. The gate op is built **once per refresh** and reused over up to 3 sequential attempts of `embed("test")` with `perf_counter` around, with no own waits; its construction `timeout` = threshold (10000 ms; expiring it, incl. `DeadlineExceededError`, counts as slow and bounds the op's internal retries): one attempt = one bounded call, not a 600 s pass. First `<=10000` ⇒ continue; 3 slow ⇒ `E_PROVIDER_LATENCY` without touching the index; non-deadline failure ⇒ current classification, never `E_PROVIDER_LATENCY`. No memo per attempt: real call (declared residual if the pin does not allow otherwise). Write/read: 120 s deadline (D-ATTEMPTS addendum below).
* **Core and `ms`:** extraction (markitdown/UTF-8) → chunking → embed → path sealing. `extraction_failed` only if extraction fails; **`embed_failed`** if the embedder fails in the core (a rate-limit is no longer disguised). `files[].ms` = core + sealing (on error, up to the failure) and `cause` only on `error` entries, from the `provider_cause_token` vocabulary (spec-mcp-server §Amendment beta.19). No new backoff or OCR (no layer ⇒ `extraction_failed`); `max_inflight_requests` outside beta.19.

## Amendment beta.19 (addendum D-ATTEMPTS) — where the breaker and the write op's deadline live

**Status: freeze addendum 2026-12-15 (owner's decision)** — observable contract in [spec-mcp-server](spec-mcp-server.md) §Amendment beta.19 (addendum D-ATTEMPTS); field evidence in [beta.18 diagnosis](../docs/diagnosis/fix09-beta18-field-report.md) §8.3. Editorial contraction to stay <500 lines: only manual line breaks were removed from §Incremental Δ semantics and the previous §Amendment beta.19 (full text, except the corrected deadline); no current norm is lost. The pin (`cocoindex 1.0.25` / `litellm 1.110.4`) exposes no attempt cap or cross-cancellation: the op deadline is the only per-call bound (120 s = max. 8 layer attempts; detail in the MCP spec).

* **Write op deadline (N1):** the write lifespan builds the `litellm` op with `timeout=EMBED_TIMEOUT_SECONDS` (120, existing constant, no other created); the local branch receives no `timeout`. The gate op is another construction, with its `timeout` = threshold (10000 ms) intact; write and read share the value 120 (the read one lives in the MCP layer, N1b).
* **Breaker state (per pass, in memory):** at the start of each refresh pass a consecutive counter, latch flag and last `cause` are created; it does not persist across passes. It arms after passing the gate (no network at start ⇒ gate abort at 30 s, zero files, breaker never armed) and applies to any provider, also to `add_source`'s internal pass (`latency_gate=False`).
* **Counting in `_load_core` (N3):** when a core (unique content) finishes, `_load_core` records the result **in completion order**: `embed_failed` increments the consecutives and stores its `cause` as last; a successful core resets them to 0. At the 3rd consecutive the breaker fires and stays **latched** for the rest of the pass: a later in-flight success does **not** re-arm it (the reset only clears consecutives, never the latch).
* **Pre-extraction check in the MISS core body:** before extracting, the body consults the state; if fired it aborts **without extraction** throwing the embed failure with the last stored `cause`, which `_load_core` publishes as `embed_failed` with that `cause` and `ms` ≈ 0 (sealing only). Memo hits do not execute the body (no check, immune) and re-seal via the usual path.
* **In flight and pass close:** already-started cores are **not cancelled** (no cross token in the pin) and run to their 120 s deadline in parallel; their successes stay indexed without re-arming the breaker. The pass closes with its normal report (`scanned/indexed/skipped/elapsed_ms/locked/roots` + `files[]`), no new exception: fired pending items count in `skipped` like the rest of the errors.
* **`cause` (no table change):** `DeadlineExceededError` inherits from `TimeoutError` ⇒ `provider_cause_token` (`config.py:395`) already classifies every deadline death as `timeout` — the original 429 is lost on cutting — and `rate_limited` only appears if the 429 itself emerges. A failed embed batch still declares its file `embed_failed` (N2, unchanged).

## Amendment beta.20 — embeddings batch on write over the op's internal batcher (FZ-2)

**Status: amendment beta.20 (T07/FZ-2)** — beta.19 field ([beta19](../docs/diagnosis/fix10-beta19-field-report.md) §B); prior editorial contraction: only manual line breaks joined in §Sources and §Incremental Δ semantics (full text, no current norm lost).

* **Batch on write:** `_extract_and_embed` launches the document's `embed()` calls **without immediate await** and harvests the results **in chunk order**, over the pinned op's internal batcher. Measured SP4 fact: in `cocoindex 1.4.0` batching is internal and fixed (`@coco.fn.as_async(batching=True, max_batch_size=64)` in `ops/litellm.py:530`; the public constructor **does not expose** `max_batch_size`) ⇒ the effective batch size is the op's (**64**) **with no new parameter** in our code; on a provider rejection the op splits the batch (behavior already present in the pin). Per-document serialization (owner's decision) is preserved by launching in windows of the op's batch size (64): one in-flight batch per document.
* **SP1 evidence (context):** the field OpenCode GO gateway accepts batches of 64 and 128 via `curl` with UA `httpx` (200, dims 1536); the batched `litellm` path is covered by `test-engine` with fakes in the implementation, not by more live probes. OpenRouter free remains as a per-requests/day quota case the batch reduces ~64×.
* **Invariants intact:** breaker check **before extraction**, incremental per-chunk digest **in order**, `_EmbedPhaseError` ⇒ `embed_failed` with `cause`, `max_inflight=4` across files **unchanged**; the local path also goes through `embed_texts` (windows over its internal batcher) with result invariants intact and invariant cost/tokens (same embedded text).
* **Per-batch breaker:** the W=3 breaker counts **consecutive batch failures** (a failed batch = 1 breaker failure), not per chunk; pending items still exit `embed_failed` with no new work.
* **Corrected gate bound:** it replaces §Amendment beta.19's "one attempt = one call bounded to the threshold" claim — the current bound is the **pin-measured execution bound (SP2) + hard `wait_for` in the gate**—; the 18276 ms field anomaly, not reproduced in doubles, stays **declared, not disguised**.
* **Acceptance:** sequential-vs-batched golden (identical order, digest and payloads), inputs per request ≤64, maximum concurrency 1 (serialized) and transport requests measured over the real op: the 1.4.0 batcher runs the first `embed` of each window inline and groups the rest (`[1,63]` per window; 150 chunks ⇒ 6 requests `[1,63,1,63,1,21]`; source: pin's `BatchingOptions` — inline first call — and test `tests/unit/test_batch_embed_beta20.py`) — it corrects the previous `ceil(n/64)` expectation; field target requests ≤~160 with invariant tokens.
* **Chunking cocoindex 1.4.0 (beta.20 note):** 1.4.0's `RecursiveSplitter` makes each chunk start at the ATX line (official doc <https://cocoindex.io/docs/ops/text/>, 2026-12-16); `heading` derivation includes the ATX opening `char_start` (`HeadingScanner.heading_for_chunk`) and the rest of `heading_before` stays intact.
* Chunking changes with respect to 1.0.25 (heading cuts and overlap only within prose) ⇒ **full reindex required on upgrade**.
* **Configurable extraction quotas (`[extraction]`, beta.20 note + limits front):** the pin imposes `max_total_chars=2_000_000` glyphs by default (~1M output for the double pdfplumber+pdfminer pass); the payload builds `PdfLimits(max_input_bytes=max_file_bytes, max_total_chars, max_output_chars)` from `[extraction]` in `parsers.py` and at the three `convert.py` sites (engine defaults 104857600 / 20000000 / 10000000 intact with no TOML; internal `max_chars_per_page=100000` not configurable; ranges and warning+default sanitization in [spec-embeddings](spec-embeddings.md) §Structure of `tepochcalli.toml`). `ResourceLimitExceeded` is reported as a limit —closed token of the quota that bound and its effective value— in `files[]` and in the converter, never as corruption; `max_input_bytes` follows `max_file_bytes` so the library guard (128 MiB) does not bind below a user-raised cap.

## Amendment beta.27 — local-CUDA embed window and OOM down-shift (Phase 6.15 S2a/S2b)

**Status: amendment (owner seals 2026-12-29; implemented in Phase 6.15)** — supersedes only the "windows of 64 / `max_inflight=4` unchanged" reading of FZ-2 above for `provider=local` on `cuda*`; API and CPU keep the beta.20 text verbatim.

* **Window and concurrency:** `embed_window_size` (`flow/embed_batch.py`) gives 8 on local-CUDA and 64 elsewhere; `max_inflight_for` gives 1 on local-CUDA (a scan-level semaphore around extraction+embedding, so extraction serializes too) and 4 elsewhere.
* **OOM down-shift:** on an `out_of_memory` failure inside a window (closed token via `provider_cause_token`; `cublas_status_alloc_failed` added to `OOM_MESSAGE_TOKENS`) the CUDA cache is released and the same chunks retried at half window (8→4→2→1); leaf 1 raises. Explicit `downshift` flag from `is_local_cuda`; API/CPU never down-shift.
* **Op batcher:** the op's 64-batcher groups only concurrent calls (FZ-2 `[1,63]`), so a window of 8 yields `[1,7]` per 8 chunks and `max_inflight=1` removes cross-document coalescing. Accepted as the OOM lever.
* **Residual (S2c):** the window-8 vs 16 measurement on the 2 GiB GTX 1050 (per-file outcome, elapsed/document, peak VRAM) is deferred by the owner; the down-shift is the standing guarantee.

| Contract | Location |
| --- | --- |
| Model lifecycle, VRAM preflight and `E_INSUFFICIENT_VRAM` (beta.26) | [spec-model-lifecycle](spec-model-lifecycle.md) · [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) (Accepted 2026-12-23) |
