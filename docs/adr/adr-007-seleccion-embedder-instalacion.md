# ADR-007: Embedder selection at installation (menu with a preselected default)

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview follow-up), Product Owner (user — approved D7.1-D7.4)
* **Consulted:** SentenceTransformers/HuggingFace catalog; contracts of specs/spec-mcp-server.md; BACKLOG.md hardware requirements
* **Informed:** Author of the wizard (Rust), maintainers of specs/spec-embeddings.md and specs/spec-installer-wizard.md, vault users
* **Traceability:** docs/BACKLOG.md (cognitive debt Q6 — "where do I configure my local models… API key for external embeddings?") + /spec interview follow-up approved by the user on 2026-10-21; **partially replaces ADR-006 §4.1** (the mandatory model download in the wizard); related to ADR-004 (venv where the embedder runs and artifacts live) and ADR-005 (the MCP boundary where `rag_status` lives)

## 1. Context and Problem Statement

ADR-006 chose the default model and, in its §4.1, turned that choice into a behavior of the
wizard: mandatory, unconditional download of `paraphrase-multilingual-MiniLM-L12-v2` in the
model phase. Cognitive debt Q6 of BACKLOG.md asks additionally where the user configures *their*
local models and how to add an external API key. The current wizard has no answer for
either; and a poorly chosen HF model (non-embedding) can be loaded silently by
`sentence-transformers`, degrading search with no symptom at all. Freedom of choice is needed
without sacrificing ready-to-use, an honest no-model mode and silent-failure detection.

## 2. Decision Drivers

* Not restricting the model UX: the user must be able to choose a local preset, a free HuggingFace ID or an external API.
* Preserving the zero-decision happy path: the preselected default keeps ADR-006's "works without configuring anything".
* Reducing maintenance burden of the hardcoded default: the model catalog must be data, not UI.
* Honest no-model mode: installing without an embedder must look like an explicit `degraded` state, never like half-configuration or false success.
* Silent-failure detection: test-embed gate in the wizard + structured error codes + diagnostic tool in the MCP.

## 3. Considered Options

* **Option A:** "Embedding provider" menu with a preselected default — five exits (default, alternative presets, free HF ID with gate, LiteLLM API, configure later).
* **Option B:** Mandatory choice with no default — the wizard forces the user to choose a model before continuing.
* **Option C:** Status quo — unconditional MiniLM download (current behavior, ADR-006 §4.1).
* **Option D:** Live remote catalog — the wizard queries the HuggingFace API at installation and lists models dynamically.

## 4. Decision Outcome

**Chosen option: Option A**, because it simultaneously satisfies the drivers: freedom of choice (Q6),
zero-decision happy path (RECOMMENDED pre-selection), catalog maintenance as data
(`presets.toml`) and an honest `degraded` mode with observability (`rag_status` + `E_*`). The rest of the
document codifies D7.1-D7.4 approved by the user.

### 4.1 D7.1 — Wizard embedder UX = menu with preselected default (not imposed)

The wizard gains an **"Embedding provider"** step with five exits:

1. `paraphrase-multilingual-MiniLM-L12-v2` — RECOMMENDED, pre-selected (preserves ready-to-use).
2. Alternative local presets: `BAAI/bge-m3` (GPU recommended, ~2.3GB), `all-MiniLM-L6-v2` (~90MB, EN-only, limited ES quality) — with estimated weight and GPU detection; warning, not blocking.
3. Free HuggingFace ID → **test-embed** gatekeeper: the wizard downloads and embeds a test sentence (`"tepochcalli embedding check"`), requires a valid response + dims + name, and writes `model + dims` in the index metadata; it rejects models that sentence-transformers would load silently as non-embeddings. Optional `HF_TOKEN` field for gated models.
4. External API via LiteLLM (OpenAI/Cohere/Voyage/Ollama-compatible) + API key in `.tepochcalli/config/tepochcalli.toml` (gitignored, never in logs) → no local download.
5. "Configure later" → the vault is installed COMPLETE (all other wizard phases run), the initial indexing is skipped, RAG stays in `degraded` state, and the wizard shows the final re-entry checklist without writing half-config.

### 4.2 D7.2 — Presets as data, not UI

`presets.toml` is embedded in the wizard's Rust binary (`include_str!`): a table with fields
`{name, hf_id, dims, size_mb, gpu_recommended, recommended_flag}`. Updating models = editing
data + release via cargo-dist (ADR-003); the wizard UI is never touched. Its periodic review
stays tied to the already existing revisit triggers of ADR-006 §8.

### 4.3 D7.3 — Observability of the degraded mode

Fourth MCP tool `rag_status()` in `tepochcalli-rag` (minimal JSON, negligible token cost)

* structured-error dialect in the existing tools, with codes:
`E_NO_EMBEDDER` (no model or API), `E_API_AUTH` (invalid/expired key — detected at the first
embed; provider named, key NEVER logged), `E_MODEL_MISMATCH` (`config.model` ≠ index model —
`search` refuses to cross dims), `E_MODEL_INVALID` (custom HF failed the test-embed or is not
an embedding model), `E_OFFLINE_NO_CACHE` (`--offline` mode with no cached `models/`). Rule of the
vault (`AGENTS.md` of the workspace, referenced in spec-agent-workflow): before any `E_*`, the
agent calls `rag_status` and reports to the user the exact remedy, not the raw error.

### 4.4 D7.4 — Re-entry commands

`tepochcalli config embedder` (opens the D7.1 menu post-installation) and `tepochcalli reindex --confirm`
(model swap = destructive full re-index; requires explicit confirmation; procedure
aligned with specs/spec-embeddings.md §Model swap procedure).

## 5. Pros and Cons of the Options

### Option A — Menu with preselected default (chosen)

* ✅ **Pros:** real freedom of choice (Q6); happy path intact via pre-selection; maintainable catalog as data (`presets.toml`); honest no-model mode with re-entry checklist; silent failure impossible (test-embed gate + `E_*` + `rag_status`).
* ⚠️ **Cons:** extra validation surface in the wizard (gate, keys, GPU); five new error codes to test; two new re-entry CLI commands.
* ⚖️ **Neutral:** ADR-006 remains Accepted as the choice of the default model; this ADR only replaces its §4.1.

### Option B — Mandatory choice

* ✅ **Pros:** forces a conscious decision; zero risk of an inappropriate default.
* ⚠️ **Cons:** breaks ready-to-use; recreates exactly the cognitive debt BACKLOG.md asks to eliminate; unacceptable friction for the "researcher without DevOps" profile.
* ⚖️ **Neutral:** —

### Option C — Status quo (unconditional download)

* ✅ **Pros:** zero changes; guaranteed happy path.
* ⚠️ **Cons:** imposes a model; no answer to Q6's API-key question; `--skip-model` mode leaves a misleading `INDEX_EMPTY` instead of an honest degraded state.
* ⚖️ **Neutral:** —

### Option D — Remote catalog via HuggingFace API

* ✅ **Pros:** always-fresh catalog; access to any model without a wizard release.
* ⚠️ **Cons:** mandatory network in a step that does not require it today; uncurated supply chain (the wizard would install any published ID); no control over displayed weights/requirements.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** user freedom + zero-decision happy path (preselected default) + presets as data: updating the catalog is editing `presets.toml` and publishing via cargo-dist, without touching the wizard UI.
* ⚠️ **Negatives / Risks:** extra validation surface in the wizard (test-embed gate, key verification, GPU detection); five new `E_*` error codes to maintain and test in contract tests; the re-entry commands (`tepochcalli config embedder`, `tepochcalli reindex --confirm`) widen the wizard's CLI surface, which must now be versioned as a contract.
* ⚖️ **Neutral:** ADR-006 stays intact for the choice of the default model (Option A keeps it as pre-selected exit 1); the degraded state is now a supported mode, not an installation error.

## 7. Related Decisions

* ADR-006 — **partially replaced**: its §4.1 (mandatory download in the wizard) is void; the MiniLM default-model choice remains Accepted.
* ADR-004 — the project venv runs sentence-transformers/LiteLLM and houses `models/` where the presets land.
* ADR-005 — `rag_status` and the `E_*` codes live behind the MCP boundary; the harness never queries the engine directly.
* ADR-003 — `presets.toml` travels embedded in the binary published by cargo-dist.

## 8. Compliance and Review

* **Success metrics / confirmation (Phase 5, docs/WORKFLOW.md):**
  * installation choosing exit 5 ("Configure later") → `search` replies `E_NO_EMBEDDER`, `rag_status` reports `health.state = degraded` with an actionable `fix_hint`, and the vault was installed complete with a final checklist (no half-config).
  * installation choosing exit 3 (free ID) with a garbage (non-embedding) model → rejection at the wizard's test-embed gate; no half-written config.
  * contract tests: the five `E_*` codes with their payload `{error:{code,message,fix_hint}}` and the `rag_status` shape (<200 tokens by shape).
* **Next review date:** 2027-04-21 (together with ADR-006).
* **Revisit triggers:** those of ADR-006 §8 apply to the content of `presets.toml` (MTEB shows a gap for ES → promote `BAAI/bge-m3` with GPU detection; LiteLLM makes embeddings cheaper → recommend a visible API). If `presets.toml` needed fields outside its schema, D7.2 is reopened with a new ADR.

## Amendment 2026-12-02 (Accepted, C5.5) — D7.1 without preselection

The preselected exit 1 and the "MiniLM default model remains Accepted" of §7 are a **historical record**: since ADR-020 (Accepted 2026-12-01) and the owner's order of 2026-12-02 **no menu exit preselects a model**; the user types an HF ID or chooses an API, and an incomplete TOML invents no model (⇒ `degraded`/`E_NO_EMBEDDER`).

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** D7.1's preselected exit 1, D7.2's `recommended_flag`/presets and D7.4's wizard re-index `--confirm`, plus §7's "MiniLM default remains Accepted" → [ADR-020](adr-020-catalogo-embedders-sin-default.md) (suggested catalog, **no default or preselection**, sanitized HF ID, `test-embed` gate) and [ADR-023](adr-023-instalacion-por-etapas.md) (re-index is not part of the wizard swap; V-17 warns and `index_refresh` re-indexes).
* **Remains in force:** the user chooses the embedder (local HF ID or API), the `test-embed` gate, the `degraded`/`E_NO_EMBEDDER` mode and the `config embedder` re-entry.

---
