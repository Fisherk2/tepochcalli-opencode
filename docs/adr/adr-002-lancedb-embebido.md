# ADR-002: Use embedded LanceDB as the vector store

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** Official support for CocoIndex targets
* **Informed:** End user (researcher), author of the installation wizard
* **Traceability:** docs/BACKLOG.md, specs/spec-rag-engine.md, specs/spec-vault-structure.md, ADR-001

## 1. Context and Problem Statement

The RAG flow needs to persist ~100k vectors of 384 dimensions with ANN + FTS search inside an Obsidian vault that the user opens, moves and syncs (git/Dropbox/OneDrive). Any database with a server, a port or a daemon clashes with the non-interference rule (criterion 1 of BACKLOG.md) and with the premise that the workspace is a self-contained folder.

## 2. Decision Drivers

* **Embedded, file-based:** no daemon, no port, no credentials; the index is just one more directory (`.tepochcalli/db/`).
* Native compatibility as a CocoIndex target (ADR-001).
* Support for a vector index (ANN) + a full-text index in the same store.
* Sufficient performance for 10k notes + 1k PDFs with search <500ms on CPU.
* Portability: the vault folder must be copyable/deletable without uninstalling anything.
* Low RAM consumption (8GB floor, D4/TECH_DEBT of the CPU environment).

## 3. Considered Options

* **LanceDB** — embedded library (Python/Rust) over the Lance columnar format; file-based; ANN (IVF_PQ/HNSW-ish) + FTS; supported by CocoIndex.
* **pgvector** — PostgreSQL extension; excellent, but requires a local PostgreSQL server with a port and service management.
* **Qdrant** — dedicated vector server (process/container on a port).
* **ChromaDB** — embedded mode available; supported by CocoIndex; less mature in hybrid FTS and compaction.
* **SQLite (sqlite-vec)** — embedded and ubiquitous; more limited hybrid ANN/FTS capability for the target volume.

## 4. Decision Outcome

**Chosen option: embedded LanceDB**, because it is the only one that combines zero infrastructure (files under `.tepochcalli/db/`), official support as a CocoIndex target, hybrid vector + FTS indexes, and comfortable handling of the target volume (10k notes + 1k PDFs ≈ ~150MB of vectors at 384 dims) with no resident process that could interfere with Obsidian.

### 4.1 Confirmation

* After `cocoindex setup`, `.tepochcalli/db/` contains only Lance files (verifiable with `ls`); no process listens on new ports (`ss -ltn` unchanged).
* ANN+FTS search over the synthetic 10k/1k corpus in <500ms p95 (Phase 5 bench, docs/WORKFLOW.md).

## 5. Pros and Cons of the Options

### LanceDB (chosen)

* ✅ **Pros:** No server or port; portable file-based; hybrid ANN + FTS; target supported by CocoIndex; Python-first; good enough for tens of thousands of vectors on a laptop.
* ⚠️ **Cons:** Younger ecosystem than PostgreSQL; less suitable if centralized multi-user search were wanted tomorrow (out of scope); platform-dependent binaries → justifies the isolated venv (ADR-004).
* ⚖️ **Neutral:** The index travels with the vault; it is ignored in git (specs/spec-vault-structure.md).

### pgvector

* ✅ **Pros:** Standard, robust, full SQL.
* ⚠️ **Cons:** Requires an installed and running PostgreSQL server → violates "no daemon/no port" and aggravates installation friction.
* ⚖️ **Neutral:** Stays documented as a migration option (CocoIndex supports it).

### Qdrant

* ✅ **Pros:** High performance, powerful filters.
* ⚠️ **Cons:** Dedicated server process; the same interference conflict as pgvector.
* ⚖️ **Neutral:** Migration option supported by CocoIndex.

### ChromaDB

* ✅ **Pros:** Embeddable, simple API.
* ⚠️ **Cons:** Less capable hybrid ANN+FTS; weak concurrency/compaction for the target volume.
* ⚖️ **Neutral:** Migration option supported by CocoIndex.

### SQLite + sqlite-vec

* ✅ **Pros:** Zero external dependencies, portable.
* ⚠️ **Cons:** No hybrid FTS with re-ranking comparable to LanceDB's vector+text case; degraded ANN performance at >50k rows.
* ⚖️ **Neutral:** Minor migration if "a single file" is ever requested.

## 6. Consequences

* ✅ **Positives:** The vault stays a folder; the wizard only creates `.tepochcalli/db/`; deleting the index is `rm -rf` with no side effects.
* ⚠️ **Negatives / Risks:** Disk growth with the corpus (budgeted in docs/TRD.md); two Obsidian/OpenCode instances over the same vault concurrently could write the index at the same time → mitigation: the delta is triggered only by `index_refresh()` (single write window, ADR-005).
* ⚖️ **Neutral:** gitignore strategy for `db/` defined in specs/spec-vault-structure.md.

## 7. Related Decisions

* ADR-001 — CocoIndex writes to this target.
* ADR-004 — isolated venv that pins the lancedb wheel.
* ADR-005 — `tepochcalli-rag` reads the index via the flow's public API.

## 8. Compliance and Review

* **Success metrics:** 0 ports listened on attributable to the vault; index <2GB on a 10k/1k corpus; search <500ms.
* **Next review date:** 2027-04-21
* **Revisit triggers:** Need for multi-user sharing → reevaluate pgvector/Qdrant; real write-concurrency pain → serialize refresh or migrate target.

---
