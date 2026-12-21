# ADR-001: Adopt CocoIndex as the vault's RAG engine

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** Official CocoIndex documentation (cocoindex.io/docs), repositories of the evaluated alternatives
* **Informed:** Future maintainers of the indexing flow, installation agent (wizard)
* **Traceability:** docs/BACKLOG.md (user stories), docs/PRD.md, specs/spec-rag-engine.md, ADR-002 (vector store)

## 1. Context and Problem Statement

Tepochcalli needs a RAG engine that watches `00-resources/` of an Obsidian vault, extracts text from Markdown and PDFs, generates local embeddings and stores them in an embedded vector database, meeting: incremental delta indexing in <30s, searches <500ms, and **zero LLM token consumption during indexing** (the user's token-budget criterion). The explicit requirement in BACKLOG.md is to incorporate an engine already built by the community, easy to install and well documented — not to implement a RAG from scratch.

## 2. Decision Drivers

* Real incremental indexing (delta only), support for live-watch of local files.
* No mandatory LLM per indexed chunk or per query (token budget).
* No daemon or exposed port (Obsidian-safe, non-interference criterion).
* PDF extraction on CPU and rich citation metadata (path, heading, character offsets).
* Local embeddings (SentenceTransformers) as the default and external APIs as an option.
* Simple installation (`pip install`) and accessible documentation.
* Compatible embedded store (LanceDB — see ADR-002).

## 3. Considered Options

* **CocoIndex** — Engine of incremental data flows: Rust core + Python SDK (`pip install cocoindex`), Apache-2.0. Declarative flows with `@coco.fn(memo=True)`, `localfs` source with live-watch, chunk transformations, local `SentenceTransformerEmbedder` or LiteLLM (100+ providers), targets to LanceDB/pgvector/Qdrant/ChromaDB/SQLite.
* **LEANN** (StarTrail-org) — Low-storage vector index (~97% less than classic IVF-PQ), includes `leann_mcp` ready for MCP.
* **LightRAG** (HKUDS) — RAG with a knowledge graph; extracts entities/relations with a mandatory LLM per indexed document; requires an external LLM binding and runs as a server on a port.
* **RAG-Anything** (HKUDS) — Complement to LightRAG for multimodal documents; inherits the same restrictions (LLM per indexed chunk, external daemon).
* **PageIndex** (VectifyAI) — "Vectorless" RAG: navigation of document indexes with one LLM call per query; designed for individual long documents.

## 4. Decision Outcome

**Chosen option: CocoIndex**, because it is the only candidate that simultaneously satisfies all the decision drivers: incremental by design (Rust engine with memoization), live-watch of `localfs`, zero LLM in indexing and querying (embeddings are local and search is pure ANN), no daemon or port, extraction with Docling and complete citation metadata, and native support for an embedded LanceDB target (ADR-002).

### 4.1 Candidate comparison

| Criterion | CocoIndex ✅ | LEANN | LightRAG | RAG-Anything | PageIndex |
| --- | --- | --- | --- | --- | --- |
| Known license | Apache-2.0 | OSI | OSI | OSI | OSI |
| Installation | `pip install cocoindex` | pip | pip + service | pip (depends on LightRAG) | pip |
| Incremental indexing (delta) | Yes (Rust engine + memo) | Yes (upsert) | Partial | Partial | N/A (no index) |
| Live-watch of local files | Yes (`localfs` watch) | No (on demand) | No (batch/API) | No (batch/API) | No |
| Mandatory LLM per indexed chunk | **No** | No | **Yes** ❌ | **Yes** ❌ | No |
| Mandatory LLM per query | No | No | Partial | Partial | **Yes** ❌ |
| Search latency on CPU | Low (ANN in LanceDB) | **Risk >500ms** (recompute) ⚠️ | Variable | Variable | High (LLM per query) ❌ |
| Citation metadata (path/heading/offsets) | Rich (origin field per chunk) | **Thin** ⚠️ | Graph entities | Graph entities | Index section |
| No daemon / no port | Yes (embedded) | Yes | No (server) ❌ | No (inherits LightRAG) ❌ | Yes |
| Multi-document scale (10k/1k) | Yes | Yes | Yes | Yes | **Fails >5 docs** ❌ |
| Free local embeddings | Yes (SentenceTransformer) | Yes | Depends on external LLM ❌ | Depends ❌ | N/A |
| MCP ready to reuse | No (`tepochcalli-rag` is built) | Yes (`leann_mcp`) | No | No | No |
| Domain documentation (RAG over a vault) | Good (cocoindex.io/docs) | Medium | Good | Medium | Medium |

### 4.2 Confirmation

* The `@coco.fn(memo=True)` flow over `localfs` + LanceDB is validated in Phase 1 of docs/WORKFLOW.md: delta of a sample vault indexed in <30s (`cocoindex update`).
* Search bench <500ms over a synthetic corpus of 10k notes + 1k PDFs (docs/TRD.md, performance methodology).
* No step of the flow invokes an LLM (verifiable in the flow definition: embedder only).

## 5. Pros and Cons of the Options

### CocoIndex (chosen)

* ✅ **Pros:** First-class incrementalism; per-function memoization; live-watch; embedded with no port; interchangeable targets (migration escape hatch); local embeddings or LiteLLM; Apache-2.0; declarative and readable Python SDK.
* ⚠️ **Cons:** Younger community than LightRAG; brings no MCP server of its own (`tepochcalli-rag` must be written, recorded in docs/TECH_DEBT.md); PDF parsing depends on Docling (CPU cost per large PDF).
* ⚖️ **Neutral:** It adopts a "declarative flows" model that the team must learn.

### LEANN

* ✅ **Pros:** ~97% less storage; reusable `leann_mcp`.
* ⚠️ **Cons:** Recomputation latency on CPU with a risk of exceeding the 500ms criterion; thin citation metadata (compromises criterion 5); no equivalent ingestion/partitioning pipeline (more glue would have to be written).
* ⚖️ **Neutral:** Documented as a future migration option (see §8 Revisit triggers and docs/TECH_DEBT.md).

### LightRAG / RAG-Anything

* ✅ **Pros:** Powerful knowledge graph for multi-hop questions; active research ecosystem.
* ⚠️ **Cons:** Mandatory LLM per indexed chunk (violates the token budget, the main driver); require binding to an external LLM; run as a daemon on a port (violate Obsidian-safe).
* ⚖️ **Neutral:** —

### PageIndex

* ✅ **Pros:** No vector store; excellent on a single long document (manual-type).
* ⚠️ **Cons:** LLM per query (cost and latency); scales poorly to a multi-document corpus (>5 docs), exactly the vault use case.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** The glue to write is limited to the MCP server and the flow definition; the user's token policy is protected by design; migrating vector stores stays cheap (CocoIndex targets).
* ⚠️ **Negatives / Risks:** Debt: authoring of the flow + MCP server (see docs/TECH_DEBT.md); risk of API-breaking changes in early CocoIndex versions → the version is pinned in `.tepochcalli/pyproject.toml` (ADR-004).
* ⚖️ **Neutral:** Indexing is expressed as versioned declarative Python code in `.tepochcalli/flow/`.

## 7. Related Decisions

* ADR-002 — Embedded LanceDB as the flow's vector target.
* ADR-004 — uv + project venv to install `cocoindex[lancedb]`.
* ADR-005 — MCP `tepochcalli-rag` as a ports/adapters layer over this engine.
* ADR-006 — Default embedding model used by the flow.

## 8. Compliance and Review

* **Success metrics:** Δ <30s, search <500ms, 0 LLM tokens per indexing in vaults of 10k notes + 1k PDFs.
* **Next review date:** 2027-04-21
* **Revisit triggers:** (a) CocoIndex abandons incremental/live-watch or changes license; (b) unmanageable search latency on CPU; (c) index storage dominates the user's disk → evaluate migration to LEANN keeping the flow as producer.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** §4 "extraction with Docling" and §5 "PDF parsing depends on Docling (CPU cost per large PDF)" → extraction is **markitdown** ([ADR-011](adr-011-politica-dependencias-dos-librerias.md) D52/D53; evidence: `obsidian-workspace/.tepochcalli/pyproject.toml` `markitdown` pin, `app_chunks.py`).
* **Remains in force:** CocoIndex as the RAG engine, per-function memoization/incrementalism and zero LLM tokens per indexing.

---
