# ADR-006: Paraphrase-multilingual-MiniLM-L12-v2 as the default embedding model

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview), Product Owner (user)
* **Consulted:** SentenceTransformers catalog (HuggingFace org `sentence-transformers`); BACKLOG.md hardware requirements
* **Informed:** End user, author of the wizard (model download), spec-embeddings maintainers
* **Traceability:** docs/BACKLOG.md (cognitive debt 6), specs/spec-embeddings.md, specs/spec-installer-wizard.md, ADR-001/004

## 1. Context and Problem Statement

The indexing pipeline needs an embedding model that runs **locally, on CPU, with 8GB of RAM**, over predominantly bilingual Spanish-English content (Spanish-speaking research notes + English academic literature), with a one-time download in the wizard and $0 cost per query. The open question in BACKLOG.md: where do users configure their local models and what are the minimum requirements?

## 2. Decision Drivers

* Real multilingualism (ES+EN as a floor) — the vault is used in Spanish.
* Small query-embedding latency on CPU (contributes to ADR-005's <500ms budget).
* Footprint: model weight downloadable once and cacheable in `.tepochcalli/models/`.
* No per-use cost nor data leakage to external providers by default.
* Declared upgrade path with no re-architecture (change the model name in config).

## 3. Considered Options

* **paraphrase-multilingual-MiniLM-L12-v2** — 384 dims, ~470MB, distilled MiniLM family, 50+ languages via sentencepiece, de facto standard for bilingual ES/EN on CPU.
* **all-MiniLM-L6-v2** — 384 dims, ~90MB, very fast, but trained almost exclusively in English.
* **BAAI/bge-m3** — 1024 dims, dense+sparse+multi-vector mask, ~2.3GB, multilingual leader on MTEB; designed for GPU or latency-tolerant CPU.
* **External embedding API (via LiteLLM: OpenAI, Voyage, etc.)** — high quality, zero hardware load, but per-token cost, API key and data leave the machine.
* **multilingual-e5-small/base** — competitive multilingual alternatives with "query:/passage:" instruction prefixes that add friction to correct use.

## 4. Decision Outcome

**Chosen option: paraphrase-multilingual-MiniLM-L12-v2**, because it is the only candidate that simultaneously meets: verifiable ES+EN multilingualism, ~470MB downloadable once by the wizard, query inference in tens of ms on CPU (compatible with the 500ms budget) and zero cost. The upgrade path is documented, not improvised: `BAAI/bge-m3` for GPU users (higher recall/1024 dims) or an API via LiteLLM with a key in `.tepochcalli/config/tepochcalli.toml` / environment variable. The known consequence — changing model implies complete re-indexing — is recorded in docs/TECH_DEBT.md and in the procedure of specs/spec-embeddings.md.

### 4.1 Confirmation

* The wizard downloads the model to `.tepochcalli/models/` via `SENTENCE_TRANSFORMERS_HOME`/`HF_HOME` and the initial indexing then runs with no network (`--offline` flag on reinstallations).
* Phase 5 benchmark: query embedding + ANN search <500ms p95 over a 10k/1k corpus on an 8GB CPU.

## 5. Pros and Cons of the Options

### paraphrase-multilingual-MiniLM-L12-v2 (chosen)

* ✅ **Pros:** Solid ES/EN multilingualism; 384 dims ≈ 150MB of vectors per 100k chunks (LanceDB budget); fast on CPU; first-class support from CocoIndex's `SentenceTransformerEmbedder`; a single 470MB artifact.
* ⚠️ **Cons:** Recall inferior to modern giants on dense literature; sentencepiece tokenization is slower than pure WordPiece; no native sparse/hybrid support (FTS is provided by LanceDB).
* ⚖️ **Neutral:** Fixed store dimension → full re-index on model change.

### all-MiniLM-L6-v2

* ✅ **Pros:** Minimum weight and maximum speed.
* ⚠️ **Cons:** Poor performance in Spanish — the vault is bilingual by design; it would falsify the retrieval-quality criterion.
* ⚖️ **Neutral:** —

### BAAI/bge-m3

* ✅ **Pros:** Best multilingual retrieval; dense+sparse hybrid.
* ⚠️ **Cons:** ~2.3GB and latency of several seconds per batch on unoptimized CPU; exceeds the declared hardware floor.
* ⚖️ **Neutral:** Documented as the official upgrade (recommended GPU) in spec-embeddings.

### External API (LiteLLM)

* ✅ **Pros:** Best quality with frontier models; zero hardware.
* ⚠️ **Cons:** Continuous per-token cost, key management, privacy (research material leaves the host), network dependency at indexing.
* ⚖️ **Neutral:** Supported as a configuration option, not the default (BACKLOG.md: minimize token consumption).

### multilingual-e5-*

* ✅ **Pros:** strong in multilingual MTEB.
* ⚠️ **Cons:** requires consistent instruction prefixes in index and query; silent misuse hard to audit from CocoIndex.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** Deterministic "works without configuring anything" experience; known marginal hardware cost; the cache in `.tepochcalli/models/` makes reinstallations offline.
* ⚠️ **Negatives / Risks:** If the user changes model without re-indexing, results silently degrade → the flow must version the model name in the index metadata and `search` must refuse to mix dimensions; 470MB extra in the wizard download (first time requires internet).
* ⚖️ **Neutral:** The local vs external matrix and the swap procedure are documented in specs/spec-embeddings.md.

## 7. Related Decisions

* ADR-001 — CocoIndex consumes the model via `SentenceTransformerEmbedder` or LiteLLM.
* ADR-002 — LanceDB stores 384-dim vectors with this model.
* ADR-004 — the sentence-transformers wheel lives pinned in the venv.

## 8. Compliance and Review

* **Success metrics:** acceptable p50 search quality (subjective nDCG verified on golden ES/EN fixtures); 0 complaints of "I needed a GPU for the default".
* **Next review date:** 2027-04-21
* **Revisit triggers:** Multilingual MTEB shows a large practical gap for ES → promote bge-m3 to default with GPU detection; LiteLLM makes embeddings cheaper → offer the API as a de facto default only if the user chooses it.

## Amendment 2026-12-02 (Accepted, C5.5) — historical default

The choice of `paraphrase-multilingual-MiniLM-L12-v2` documented here is **historical**: since ADR-020 (Accepted 2026-12-01) and the owner's order of 2026-12-02 **there is no default or preselected model** and none is invented if configuration is missing. The Accepted text and its triggers are kept as a record; they confer no default rank on the model.

---
