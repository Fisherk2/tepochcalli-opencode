# Spec: Embeddings strategy (no default, cache and providers)

* **Status:** Approved 2026-10-23 (FTR Phase 0→1, docs/WORKFLOW.md §4) · **Amendment 2026-11-18 — target flow (Accepted 2026-11-19)** (§Amendment 2026-11-18) · **Amendment 2026-12-01 — no-default catalog and agnostic download (Accepted 2026-12-01)** (§Amendment 2026-12-01) · **Amendment 2026-12-02 (Accepted) — user ID and `id`+SHA concessions** (§Amendment 2026-12-02) · **Amendment 2026-12-02 C5.5 (Accepted) — no model fallback** (§Amendment 2026-12-02) · **Amendment 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR`, accumulation and CLI download** (§Amendment 2026-12-07) · **Amendment 2026-12-11 (documentation, no contract change): ADR-020/027/028 duplicated prose contracted to pointers** · **Amendment beta.17 — contract freeze 2026-12-14** (§Amendment beta.17 — contract freeze) · **Amendment beta.20 — pin refresh, conditional on ADR-029 Accepted** (§Amendment beta.20 — pin refresh) · **Amendment 2026-12-22 — model swap wipes and rebuilds (ADR-034)** (§Amendment 2026-12-22) · **Amendment 2026-12-29 — installed-snapshot selection in V-11 (Phase 6.15 S3)** (§Amendment 2026-12-29)
* **Date:** 2026-10-23 (original: 2026-10-21)
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md (cognitive debt 6), ADR-006 (default model), ADR-007 (provider selection at installation, D7), ADR-008 (hardware transparency and atomic swap, D8), specs/spec-rag-engine.md, specs/spec-installer-wizard.md, specs/spec-mcp-server.md (`rag_status`, `E_*` codes)

## Summary

Defines how Tepochcalli generates embeddings: **with no default or preselected model**, the user chooses a local HF ID or an API provider; model cache in `MODEL_DIR` (default `.tepochcalli/models/`), provider/model configurable via `.tepochcalli/tepochcalli.toml` with LiteLLM support for external embedders (100+ providers), minimum hardware requirements and the procedure (and its cost) for changing models.

## Problem / Motivation

The user wants local embeddings "where they configure their models" and, at the same time, the option of external API keys — open BACKLOG.md questions. Also, changing models must not silently degrade search: an index with two vector families is worse than an old index.

> As a researcher with a laptop without a GPU, I want decent semantic search in Spanish and English without paying for APIs or sending my PDFs to third parties.

## Goals and Non-Goals

### Goals

* No default model: the wizard offers the menu and downloads only the ID the user chooses; no model ⇒ `degraded`.
* Documented local vs external matrix (cost, privacy, latency, requirements).
* Deterministic cache in `MODEL_DIR` (default `.tepochcalli/models/`) via `SENTENCE_TRANSFORMERS_HOME`/`HF_HOME`; snapshot accumulation with no auto-GC (§Amendment 2026-12-07).
* Explicit hardware floor (8GB RAM, 4-core CPU) and a clear signal if unmet.
* Model-swap procedure with explicit full re-indexing (consequence recorded in TECH_DEBT).

### Non-Goals

* Fine-tuning or training custom models.
* Continuous comparison against leaderboards (semiannual review, not at runtime).
* Simultaneous multi-model (several embedders indexing the same vault): **not** supported — one index, one model.

## Proposed Solution

The flow reads `[embedding]` from `tepochcalli.toml`: `provider = "local"` or `provider = "litellm"` with `model` and `env_name_api_key` —or `provider = "none"`, with no default value—. For `local`, CocoIndex uses `SentenceTransformerEmbedder` with the user-chosen ID, materialized at `<models>/<slug>@<revision>/`, and the venv/vault environment points `SENTENCE_TRANSFORMERS_HOME=$VAULT/.tepochcalli/models` — the download happens once (wizard, model phase) and never travels over the network again. For external, LiteLLM resolves the rest.

## Detailed Design

### Chosen-model sheet (D4/ADR-020; no default)

| Property | Value |
| --- | --- |
| Model | the HF ID the user chooses (catalog row or free text); no default |
| Dimensions | those of the chosen embedder (384, 768, 1024…) |
| Weight | that of the chosen ID, computed with `hf download --dry-run` (pinned-CLI subprocess; §Amendment 2026-12-07) |
| Inference | Local with the torch variant of the chosen device+vendor (extra `cpu` → wheel `+cpu`; NVIDIA with probed CC 5.0 ≤ CC <7.5 → extra `cu126` → wheel `+cu126`; rest of NVIDIA → extra `cu130` → wheel `+cu130`; AMD (Linux) → extra `rocm714` → wheel `+rocm7.14`, ADR-026/027/028) or remote via API |
| Target languages | per the chosen model |
| Use in system | `00-resources/` chunks + `search` query |

### Local vs external matrix

| Criterion | Local (chosen ID, no default) | Local bge-m3 (GPU option) | External via LiteLLM |
| --- | --- | --- | --- |
| Cost per query | $0 | $0 | $ (embedder tokens) |
| Privacy | material does not leave the host | does not leave | goes to the provider |
| Min RAM | 8GB | 16GB + recommended GPU | light host |
| Query latency | tens of ms (budgeted in spec-mcp-server) | hundreds of ms on CPU | network + provider |
| Setup | choose an ID in the wizard | choose ID + reindex | API key + choose model + reindex |
| ES/EN quality | per the chosen model | very high | high (per provider) |

### Upgrade path (config, not code)

* `BAAI/bge-m3` (1024 dims, recommended GPU): change `model` in `[embedding]` → run full re-index → refresh. Documented for hardware-equipped users.
* External API (OpenAI/Voyage/Cohere/etc. via LiteLLM): `provider = "litellm"`, `model = "openai/text-embedding-3-small"` (example). The key has two sources, resolved in a single place (`EmbeddingConfig.resolve_api_key()`, flow and MCP share the rule): the environment variable named by `env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"` — referencable from opencode.json with `{env:TEPOCHCALLI_EMBED_API_KEY}` — or the literal key `api_key = "sk-…"` the wizard writes to `tepochcalli.toml` (gitignored). **Precedence: the env var wins**; the file is the fallback. One points, the other contains: `env_name_api_key` stores only the **name** (the secret lives in the environment of the process launching OpenCode/MCP) and `api_key` is the literal **value** — trap: an old key still exported in the environment will shadow the literal just written to the toml. Cost: indexing consumes API tokens — visible warning in docs and in the wizard if enabled.

### Provider selection at installation (D7 — ADR-007)

The wizard includes an **"Embedding provider"** step (location and rollback in specs/spec-installer-wizard.md §Phases) with five exits. The choice feeds `[embedding]` of `tepochcalli.toml`; no exit writes half-config.

| # | Menu exit | provider/model in config | Download | Behavior |
| --- | --- | --- | --- | --- |
| 1 | Catalog row, no preselection (e.g. `paraphrase-multilingual-MiniLM-L12-v2`) | `local` / chosen ID | ~470MB in the example | The user chooses; F7 records the embedder in `index-meta.json`; the index is built by `index_refresh` in the harness (ADR-020) |
| 2 | Alternative local preset: `BAAI/bge-m3` or `all-MiniLM-L6-v2` | `local` / preset id | ~2.3GB / ~90MB | Estimated weight + GPU detection in the UI; warning (not blocking) if no GPU for `BAAI/bge-m3`; `all-MiniLM-L6-v2` warns EN-only, limited ES quality |
| 3 | Free HuggingFace ID | `local` / user-typed id | variable | Passes the **test-embed gate** (§below); optional `HF_TOKEN` field for gated models |
| 4 | External API via LiteLLM (OpenAI/Cohere/Voyage/Ollama-compatible) | `litellm` / provider model | none | Key in `.tepochcalli/tepochcalli.toml` (per-file gitignored, never in logs); no local download; per-token cost warned |
| 5 | "Set up later" | none — `mode: none` | none | the vault is installed COMPLETE (all other wizard phases run), F7 does not write `index-meta.json`, RAG stays `degraded`, and the wizard shows the final re-entry checklist without writing half-config |

#### test-embed gate and footprint test (local exits — D7.1 + D8.1)

1. For exits 1-3 (every local path, presets and custom HF alike) the wizard downloads the model and runs the embedding test: it embeds the test sentence `"tepochcalli embedding check"` with sentence-transformers **while sampling the process's peak RSS** — the measured footprint (`medido`) is shown in the menu row; for exit 3 the test also acts as validity gatekeeper.
2. The wizard downloads the proposed HuggingFace ID (with optional `HF_TOKEN` if the model is gated — the HF API's `gated` field announces it before download, D8.1).
3. It requires: valid vector response (dims > 0, finite floats) and reading the model's real name from its config.
4. It writes `model + dims` to the index metadata (`.tepochcalli/db/`); `search` will later use them to reject dimension crossings (`E_MODEL_MISMATCH`, spec-mcp-server).
5. Candidate-identity failure (non-embedding tags, exit 3) → `E_MODEL_INVALID`: the candidate is rejected —including models sentence-transformers would silently load as non-embeddings— and the wizard returns to the menu without writing config. Load/device failure at the gate —including `E_DEVICE_UNSUPPORTED` (the installed CUDA wheel does not compile the GPU's architecture; ADR-027 §6 precheck)— **on Install**: with CUDA `device` it asks whether to retry the gate on CPU (no re-download; accepting persists `device = "cpu"` and completes); declining/Esc or a second failure is fatal (V-18 rollback, exit 45, snapshot kept). **On Change (C2)** a gate failure aborts without applying changes (config intact, snapshot accumulated in `MODEL_DIR`), no prompt — retry is Install-only.

#### `presets.toml` — the catalog as data (D7.2)

Embedded in the wizard's Rust binary via `include_str!`. Updating models = editing data + cargo-dist release; the wizard UI is never touched. Periodic review tied to ADR-006's revisit triggers.

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | Label shown in the menu |
| `hf_id` | string | ID on HuggingFace (e.g. `BAAI/bge-m3`) |
| `revision` | string | (T6/D59) SHA of the HF commit being materialized; it is what is written to `[embedding].revision` and what pins the `<slug>@<sha>` path |
| `dims` | integer | Vector dimensions (384, 1024…) |
| `size_mb` | integer | Estimated download weight (HF blob) |
| `gpu_recommended` | boolean | Shows a recommended-GPU warning (does not block) |
| `recommended_flag` | boolean | **Retired from the contract** (ADR-020): it neither marks RECOMMENDED nor preselects a row |
| `disk_mb` | integer | (D8.1, presets.toml v2) Disk occupied in `models/` after download |
| `min_ram_gb` | float | (D8.1) Minimum RAM for the model to run on CPU |
| `rec_ram_gb` | float | (D8.1) Comfortable (roomy) RAM — denominator of the D8.2 badge ratio |

```toml
# presets.toml (embedded) — v2 hardware (D8.1/ADR-008), no default (ADR-020). BGE-M3 row (same values as the §presets table): hf_id="BAAI/bge-m3", dims=1024, size_mb=disk_mb=2300, min_ram_gb=2.4, rec_ram_gb=2.9, gpu_recommended=true, recommended_flag=false
[[preset]]
name = "Multilingual MiniLM"
hf_id = "paraphrase-multilingual-MiniLM-L12-v2"
revision = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"   # T6/D59
dims = 384
size_mb = 470
disk_mb = 500
min_ram_gb = 0.7
rec_ram_gb = 1.0
gpu_recommended = false
# no recommended_flag (ADR-020): no row is preselected
```

#### Three sources of truth for requirements (D8.1/ADR-008)

Each row shows `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status` BEFORE selection
(presets and free IDs); **every number is labeled** (`medido`/`estimado`/`declarado`) — never an
estimate as a promise (zero-surprises NFR).

| Source | Certainty | How obtained | When it applies |
| --- | --- | --- | --- |
| **Medido** | ground truth | peak-RSS sampling during the test-embed embedding test (exits 1-3, presets and custom HF alike) | after exercising the model on the real host |
| **Estimado (HF API)** | formula over metadata | query to the public HF API before download (§table below) | any HF id, pre-choice |
| **Declarado (presets.toml v2)** | curated by maintainers | `disk_mb`, `min_ram_gb`, `rec_ram_gb`, `gpu_recommended` fields | presets; fallback with no network or probing |

#### Requirement extraction via the public HuggingFace API (D8.1)

For ANY HF id (preset or free), the wizard queries the public API BEFORE downloading:

| HF API field | Use in the menu |
| --- | --- |
| `safetensors.parameters.total` | parameter count → estimated RAM with the canonical formula `params × 4 bytes × 1.3 overhead factor` (fp32, CPU resident); GPU-mode VRAM: the same weight size + activation margin |
| `model.safetensors` blob sizes | exact disk requirement (`disk_mb` estimated) |
| `gated` | if `true` → the `HF_TOKEN` requirement is surfaced early, before attempting download |
| `pipeline_tag` + tags | cheap pre-filter before the gate: valid tags = `sentence-similarity` / `feature-extraction` / `sentence-transformers`; a model with none of the three is rejected as "not an embedding model" with `E_MODEL_INVALID` semantics (no disk touched) |

* Live verification (2026-10-21): `sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2` reports `safetensors.parameters.total` = 117.6M → estimated RAM ≈ 117.6M × 4 B × 1.3 ≈ 0.61 GB, consistent with the example badge row (4 GB host: `recommended`).
* Host without network or unreachable API: the estimated number degrades to `declarado` (presets) or to "no data" (free id); installation never fails because of this (same fallback rule as D8.2 in specs/spec-installer-wizard.md).

#### HF_TOKEN

Exits 2-3 accept optional `HF_TOKEN` for gated models: it is used only during the wizard run
(download-process env) and **never** logged or persisted unless the user
explicitly asks. The exit-4 API key is persisted, only in
`.tepochcalli/tepochcalli.toml` (per-file gitignored) under `[embedding].api_key`, and the engine
resolves it with env-var > file precedence (§Upgrade path); flow and MCP share that rule.

#### Edge-case matrix (D7)

| Case | Engine-MCP behavior (code) | Wizard behavior (code/flag) | Recovery (command) |
| --- | --- | --- | --- |
| No model + no key (exit 5 or empty config) | `search`/`index_refresh` → `E_NO_EMBEDDER`; `rag_status` → `health.state = degraded` with `fix_hint` | installs the COMPLETE vault, skips initial indexing, shows the final re-entry checklist | `uvx tepochcalli config embedder` |
| Invalid/expired API key (exit 4) | detected at the first embed → `E_API_AUTH` (provider named, key NEVER logged) | validates the key with a test-embed in the step; retry without continuing | `uvx tepochcalli config embedder` (re-enter key) |
| Invalid HF model (not an embedding model, exit 3) | does not reach the engine if the gate works; corrupt index → `E_MODEL_INVALID` | rejection at the test-embed gate; writes no config (implicit flag: back to the menu) | `uvx tepochcalli config embedder` |
| Gated model without `HF_TOKEN` (exit 3) | n/a (download happens in the wizard, not the engine) | download 401 → asks for optional `HF_TOKEN`; does not block other exits | `uvx tepochcalli config embedder` with `HF_TOKEN` |
| Config vs index mismatch (`config.model` ≠ index model) | `search` refuses to cross dims → `E_MODEL_MISMATCH`; `index_refresh()` rebuilds via a fresh flow subprocess | warns on re-install/re-entry; never re-indexes on its own | `index_refresh()`; if the rebuild cannot complete, `uvx tepochcalli config embedder` and retry |
| Insufficient GPU for `BAAI/bge-m3` (exit 2) | no code: works but exceeds latency budgets (slow) | GPU detection → warning, not blocking (shown weight ~2.3GB) | `uvx tepochcalli config embedder` (choose a CPU default/preset) |
| `--offline` with no cached `models/` | offline mode with no cache → `E_OFFLINE_NO_CACHE` | `--offline` valid only with cached `models/` or API config present; otherwise clean failure | remove `--offline` or `uvx tepochcalli config embedder` |

Observability of all these states lives in the `rag_status()` tool and the `E_*` dialect of
specs/spec-mcp-server.md §Structured error codes (ADR-007 §4.3).

### Structure of `tepochcalli.toml` (`.tepochcalli/` root)

```toml
# .tepochcalli/tepochcalli.toml — NEVER committed (per-file gitignore, 600)
[embedding]
provider = "local"            # local | litellm | none (no default value; D15)
model = "<chosen-hf-id>"      # the user chooses the ID; no invented model if missing
revision = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"   # model HF SHA (T6/D59); the stable path derives from model+revision
device = "cpu"                # explicit device for SentenceTransformerEmbedder(..., device=...); user-overridable (ADR-008)
# provider = "litellm"
# model = "openai/text-embedding-3-small"
# env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"
# api_key = "sk-..."          # LITERAL alternative to env_name_api_key (gitignored); the env var wins if present
# provider = "none"           # D15: no embedder — RAG in degraded mode (E_NO_EMBEDDER) until `uvx tepochcalli config embedder`

[chunking]
max_chunk_size = 1536         # unit: BYTES, not chars (the splitter measures bytes) — see F4, spec-rag-engine.md §Chunking
overlap = 192                 # 12.5% of max_chunk_size (same ratio as the original 128/1024 in chars)

[extraction]
max_file_bytes = 104857600    # bytes per file (F5); range [1048576, 1073741824]
max_total_chars = 20000000    # PDF glyphs (double pass ⇒ ≈half the output); range [1000000, 200000000]
max_output_chars = 10000000   # PDF output chars; range [1000000, 100000000]
```

The `[extraction]` section is **additive** (like `[chunking]`, no ADR: it touches no D1-D8): with no key the engine default rules; any value that is not a positive `int` within its range (`bool`/`float`/`str`/zero/negative/out-of-range) ⇒ **warning + that field's default** and the loader does not throw (valid siblings are respected). `max_chars_per_page = 100000` is pin-internal and **not** configurable. The same range figures live in the loader (`config.py`), this spec and the `tepochcalli.toml.example` comment. In `[embedding]`, `device` only admits exact-lowercase `cpu` | `cuda` | `cuda:N` (integer N ≥0) | `mps` | `auto` (ADR-015): invalid ⇒ warning with the value + `device = "cpu"`, **without degrading** provider/model (peripheral field: `cpu` keeps the RAG useful, unlike `api_base`); `env_name_api_key` only admits the environment-name pattern `^[A-Za-z_][A-Za-z0-9_]*$`: invalid ⇒ warning + `TEPOCHCALLI_EMBED_API_KEY`, without touching `api_key` (whose value is never logged). `[chunking]` is bounded the same way: `max_chunk_size` ∈ [256, 32768] bytes, `overlap` ∈ [0, 32767] bytes and effective pair `overlap < max_chunk_size` (otherwise both defaults 1536/192; detail in [spec-rag-engine](spec-rag-engine.md) §Chunking F4). Rename in this version: the previous name-only TOML key is no longer recognized (unknown-key warning + `TEPOCHCALLI_EMBED_API_KEY` default); with the default name behavior does not change. The wizard migrates the old key on Update (textual rename in U2; [ADR-031](../docs/adr/adr-031-migracion-toml-en-update.md)) and the loader still has no alias.

`top_k`, `INDEXER_DIR` and `MODEL_DIR` are **not** toml keys: they are harness environment variables
(`opencode.json` → `mcp.servers.tepochcalli-rag.environment`; contract and validation in
[spec-mcp-server](spec-mcp-server.md) §Configuration loading). The models' location lives
**only** there — `MODEL_DIR`, default `.tepochcalli/models` —: `[embedding]` has no path key
(§Amendment 2026-12-07). The `[search]` section is
**retired**: an old toml carrying it only gets the unknown-section notice and the value
is ignored (the loader never throws).

### Model cache (`MODEL_DIR`; default `.tepochcalli/models/`)

* **One snapshot, two paths (T6/D59).** The model materializes at `<MODEL_DIR>/<slug>@<revision>/` (`slug` = id with `/`→`__`) and **both** paths load that directory with `cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`: the write path materializes it (pinned download + `save` + atomic rename) and the read path **requires** it without downloading — if missing, `E_MODEL_INVALID` with `uvx tepochcalli config embedder` guidance. Consequence: there is no longer an "index with main and query with SHA"; `[embedding].revision` is the single pin and `embedding.model` remains the id shown in `rag_status`.
* `SENTENCE_TRANSFORMERS_HOME` and `HF_HOME` are exported pointing at `MODEL_DIR` (venv env via the venv's internal `.env` file or entrypoint wrapper — Phase 1 decision). The wizard's download is a **subprocess** `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha> --exclude <globs> --local-dir <MODEL_DIR>/<slug>@<sha>` from `state_dir()` (§Amendment 2026-12-07; it replaces ADR-020 §4.6's "in-process" — the `[cli]` extra does not exist in 1.33.0: `click` is a core dependency, 2026-12-07 erratum). With `--local-dir` the global cache is untouched and a `.cache/huggingface/` bookkeeping stays **inside** each snapshot: **it is kept** — it enables the offline no-op re-download of the pinned commit (`file_download.py:1342-1360`). The stable `<slug>@<revision>/` directory is the one loaded.
* **Accumulation with no auto-GC (D-015/ADR-023):** several `<slug>@<sha>/` coexist in `MODEL_DIR`; deletion only via `Delete model` (V-09) or `Remove` (V-16); Update never touches `MODEL_DIR`.
* The wizard validates the model's presence post-download (chosen-ID weight via `hf download --dry-run`) and offers retry; menu exit 5 of D7.1 (or `--skip-model`) skips it: the vault installs COMPLETE (all other wizard phases run), initial indexing is skipped, RAG stays `degraded`, and the wizard shows the final re-entry checklist without writing half-config — `search` will answer `E_NO_EMBEDDER` until `uvx tepochcalli config embedder`.
* `models/` is deletable at any time: it regenerates (HuggingFace provenance documented in docs/SECURITY.md).

### Minimum requirements (TRD §hardware, answer to BACKLOG.md §3 / Q-006)

* Modern 4-core CPU; 8GB RAM; 3-4GB free for the complete `.tepochcalli/` (1-2GB venv + chosen-model weight + initial LanceDB); SSD disk recommended.
* No mandatory GPU for a local CPU model. If RAM <8GB: the wizard aborts with a message and requirements (it does not install "half").

### Model-swap procedure

Recommended path (D8.4/ADR-008): `uvx tepochcalli config embedder` executes the atomic swap without reinstalling — the old index stays servable during the re-index and the old model is deleted only after success (`--keep-previous` disables GC). **SUPERSEDED 2026-12-07 (§Amendment 2026-12-07, ADR-023/D-019): auto-GC and `--keep-previous` stop being needed — models accumulate in `MODEL_DIR`; the change ends at the TOML write, the re-index notice travels to V-17 ("index stale until `index_refresh`") and `E_MODEL_MISMATCH` (current, now name+SHA) protects the crossing until that refresh.** The same paragraph's "the old index stays servable during the re-index" claim is likewise superseded on 2026-12-22 ([ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md)): a mismatch rebuild wipes before rebuilding (step 3), so after the wipe the old index is gone by design. The state sequence and invariants live in specs/spec-installer-wizard.md §Atomic model swap; they are not duplicated here. The equivalent manual procedure:

1. Edit `[embedding]` in `tepochcalli.toml`.
2. The next `index_refresh` detects the mismatch (row `model` field vs config) and rebuilds; until then `search` refuses to cross dims (`E_MODEL_MISMATCH`, legacy alias `INDEX_STALE_MODEL`, spec-mcp-server §errors).
3. The rebuild runs in a fresh flow subprocess (`python -m tepochcalli_flow refresh --rebuild` via the MCP seam; internal flag only the mismatch subprocess passes) because a hot process's lifespan is not re-provided after the swap. **"The table is not emptied by hand" is superseded (2026-12-22, [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md)):** after the process lock is held and the latency gate passed, the child preflights the embedder (build + one control embed) before deleting anything — preflight failure leaves the old index intact — then wipes exactly the two derived artifacts (the LanceDB dataset dir and the CocoIndex engine-state dir, `$COCOINDEX_DB` precedence as in code; never the process-lock file, never the `index-meta.json` sidecar) and rebuilds the whole vault with the embed breaker not armed, so every file gets a genuine attempt and `files[]` stays truthful. Partial success (`indexed > 0` with `files[]` problem entries) returns the refresh report — no foreign rows can exist by construction; all-fail responds with typed `E_MODEL_MISMATCH` naming the pre-wipe models, the index honestly empty, sidecar/roots untouched and the first `embed_failed` cause logged server-side only (never on the wire). If the rebuild cannot complete (missing snapshot, incompatible device, dims), the remedy is `uvx tepochcalli config embedder` and retry. No `fix_hint` orders an impossible bare CLI after installing via `uvx`.
4. Recorded consequence: docs/TECH_DEBT.md TD-3 (re-index = CPU time proportional to the corpus; with no external model, no $ cost).

## Alternatives Considered

* **Hardcoding a model with no config** and **runtime GPU autoselection:** *rejected* — the first does not answer BACKLOG.md's cognitive debt (configurable models + external API key); the second breaks determinism ("one index, one model": the vector space cannot depend on hardware).
* **Sharing the global cache (`~/.cache/huggingface`):** *rejected:* the vault must be self-contained (portability) and `models/` under `.tepochcalli/` is part of D2.

## Trade-offs

* ✅ **Pros:** offline-after-first-run; $0 cost; privacy; improvement with no engine fork. ⚠️ **Cons:** model weight + re-index on change; quality per the chosen ID. ⚖️ **Neutral:** a new `tepochcalli.toml` surface the wizard validates/merges without trampling the user.

## Testing Strategy

* Unit ( `tepochcalli.toml` parser: no invented model if keys are missing ⇒ `degraded`); integration (model-change fixture: `INDEX_STALE_MODEL` and success after re-index); perf (query-embed latency on reference CPU → spec-mcp-server budget, ≤120ms).

## Security Considerations

* API keys: only `tepochcalli.toml` (gitignored) or an environment variable; never in a committed opencode.json — `{env:VAR}` substitution (docs/SECURITY.md).
* The default download is from HuggingFace (`sentence-transformers` org): the model-revision pin is documented in SECURITY §provenance — concretely: `tepochcalli_flow.config.MODEL_REVISION` = `e8f8c211226b894fcb81acc59f3b34ba3efd5f42` (2026-10-23), **`[embedding].revision` default** and applied alike to the write and read paths since T6/D59 (both load the same `<models>/<slug>@<sha>/` directory).

## Rollback / Monitoring

* Returning to the default = restore the `[embedding]` key + re-index; the old `models/` may be purged to free disk.
* Monitoring signal: `models/` size and index dims (`search` debug reports current/model).

## Open Questions

* Expose inference batch-size/threads in v1 config? (proposed: no, engine heuristic)

## Amendment 2026-11-18 — target flow (Accepted 2026-11-19)

**Status: Accepted 2026-11-19** (owner's FTR; governed Phase 6.5, BACKLOG §H9; [ADR-015](../docs/adr/adr-015-dispositivo-inferencia-wizard.md)). *Contracted in beta.18: the body incorporates the result; the invariant is kept.* `device` is an **elective** key (`cpu`|`cuda`|`cuda:N`; no hardware autoselection), preserved on re-entry and shared by indexing and search. The torch variant by CC/`device` and the gate with `--device`/`E_DEVICE_UNSUPPORTED` belong to ADR-026/027/028 (§Model sheet, §test-embed gate).

* Drift then documented: `local_config()`/`picked_config_body()` hardcoded `device = "cpu"` (to fix in a future implementation). Runtime autoselection **REJECTED** (index non-determinism): with no GPU detected, the button is disabled with the reason; if forced, a notice with the `medido` figure, never blocking —the failure would occur at load, not at configuration—.

### ACTIVE local catalog (clarification of `all-MiniLM-L6-v2`)

* **ACTIVE catalog = `presets.toml`** (`crates/tepochcalli/src/config/presets.toml`), **with no preselection or recommendation mark** (2026-12-02 correction, ADR-020); examples `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) and `BAAI/bge-m3` (~2300MB); `all-MiniLM-L6-v2` is only an example of the `test-embed` guard. Current free HF ID: download to `.tepochcalli/models/`, **test-embed** gatekeeper, optional `HF_TOKEN`. Provenance/badges: §Three sources of truth and spec-installer-wizard §D8.2.

### No `endpoint` field + anti-exfiltration guard (documentation LAG, behavior ALREADY implemented)

* `[embedding]` **has NO `endpoint` field**: LiteLLM derives provider/endpoint from the `model` prefix (`openai/` → `https://api.openai.com/v1`); the external key uses the provider's preset endpoint (neither wizard nor TOML writes it); `env_name_api_key` wins over the literal (§Upgrade path).
* Anti-exfiltration guard (already-implemented behavior, here a contract): the loader **rejects `://`, `http` or `@` inside `model`** with `provider = "litellm"` —without it, LiteLLM would send the user's text to THAT URL by config—. Custom endpoint (Ollama/vLLM/proxy): LiteLLM environment variable in `opencode.json`, LiteLLM contract. (Beta.17 specifies the construction with `api_base`; §Amendment beta.17.)

## Amendment 2026-11-20 — cancellable, no-network embedder download (ADR-016, H9)

**Status: Accepted 2026-11-20** (Fisherk2's order; BACKLOG §2/US-H9, §4/D-009; [ADR-016](../docs/adr/adr-016-resiliencia-offline-y-rollback.md)). Refines ADR-007/008/015 and §Amendment 2026-11-18; scope: only the local-model download (H6/H9, H7 if it downloads); the API branch downloads nothing and runtime degradation **does not change**. *Contracted in beta.18.*

* **Preflight before the first write:** minimal connectivity per operation (HF for snapshot; LiteLLM if API) before creating `<models>/<slug>@<revision>/` or the temp cache. No network ⇒ cancel with rollback before writing `[embedding]`: typed error with corrective action; `models/`/`db/` intact and previous index servable; no degraded or partial installation for lack of network.
* `--offline` (D7.3) keeps its rule: valid snapshot ⇒ no preflight; no cache, `E_OFFLINE_NO_CACHE`.

### In-progress cancellation and partial cleanup

* **Cancel** and `Ctrl+C` share cooperative cancellation (spec-installer-historial §Amendment 2026-11-20, today atomic staging ADR-022): they stop the stream, discard the file and the staging, cancel the complete installation. The snapshot is published only by **atomic rename** after the `test-embed` gate (T6/D59); cancelled ⇒ partial deleted, nothing half-done in `models/`. "No remnants" verification (neither partial, marker nor new `[embedding]`) for presets and free IDs alike.

### Boundary with degraded mode and with `sin dato` (R-offline-4)

* `degraded` (`rag_status`, exit 5/`--skip-model`/`provider = "none"` → `E_NO_EMBEDDER`) is a **runtime** state current with no changes; it is not the exit of an installation cancelled by network. "`sin dato`" (US-H9/ADR-015 §4.2) regulates only the **prior estimate** (§Requirement extraction): if the estimation API fails ⇒ `sin dato` and the flow continues; if the network fails on the **real download** ⇒ cancellation with rollback. `sin dato` never authorizes partial installation or degrades the RAG.
* Swap D8.4: old index servable during the process and old model deleted only after success; on cancellation, old config/index/model intact. (D8.4 as of 2026-11-20; the servable/retention half is superseded by [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md), 2026-12-22 — a preflight failure still leaves the old index intact, a swap whose wipe has started does not.)
* **Required verification:** no network ⇒ typed cancellation without touching `models/` or writing `[embedding]`; cancellation (button/Ctrl+C) mid-way ⇒ zero partials + "no remnants"; no regression in `degraded`/`E_NO_EMBEDDER` and `sin dato` only in estimation. `declarado` evidence until implementation (ADR-016 §6).

## References

* ADR-006; CocoIndex embedders docs (SentenceTransformerEmbedder, LiteLLM); <https://www.sbert.net/docs/pretrained_models.html>; HF: `BAAI/bge-m3`

## Amendment 2026-12-01 — no-default catalog and agnostic model download (ADR-020)

**Status: Accepted 2026-12-01** — owner's decision D-012 (docs/backlog/decisiones.md §4) formalized
in [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md); **the FTR was granted by the
owner on 2026-12-01**. **Replaces the preselected default** of ADR-006 §4 and ADR-007's D7.1 (here,
§Provider selection at installation) and corrects §Model cache's cache semantics. It does not reopen
the rejection of hardware autoselection (§Alternatives Considered, reaffirmed in ADR-015) or the
D8.4 swap procedure. The file path changes with
[ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md).

### What changes relative to the current text

The comparative table was contracted on 2026-12-11: the resulting contract is already in this spec's body (§Summary/Goals, §Provider selection, §`presets.toml`, §Three sources of truth, §Model cache, §Structure of `tepochcalli.toml`, §Minimum requirements and §ACTIVE local catalog). Points that governed it: no default or preselection, `recommended_flag` retired, canonical `dry_run` figures, retryable cache (no cross-process resumption) and config in `.tepochcalli/tepochcalli.toml` (600, gitignored). Historical table and evidence: [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) and [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md).

### New download-contract rules

* `revision` **ALWAYS a 40-hex commit SHA**: with an already-cached SHA the library skips all network
  (`_snapshot_download.py:262-279`); with a branch/tag the repo is mutable (Mistral moved the same
  2026-12-01) and the materialized snapshot may not be the pinned one.
* `allow_patterns` **derived from the repo listing** (weights + `config.json` + tokenizer; out:
  duplicated `onnx/`, `openvino/`, `tf/`, `pytorch/`) — MiniLM's complete repo is 4.62 GB versus
  the preset's 470 MB.
* The % denominator comes from `dry_run` (`file_size`, `will_download`, `is_cached`); if
  `Content-Encoding ≠ identity` there is no total (`file_download.py:317-321`) and **state is shown, not %**.
* API mode: the ID is the provider's (OpenCode Go `…/v1/embeddings`, `Bearer $OPENCODE_API_KEY`) — HF tag
  validation does **not** apply there; the anti-exfiltration guard (`://`, `http`, `@`) remains.
* `custom_code` / `trust_remote_code` — **decided by the owner on 2026-12-01**: deny by default.
  If the repo carries the `custom_code` tag **or** an `auto_map` in `config.json`, the wizard (a) lists the
  `.py` about to be executed, (b) requires explicit confirmation with a visible warning, (c) forces pinning
  by 40-hex SHA, (d) records it in `.tepochcalli/tepochcalli.toml` (`trust_remote_code = true`),
  which re-entry and `rag_status` report. Motivating case: `mistralai/Mistral-Multimodal-Embed-1B` (`model_type: mistral_contrastive`, `auto_map` to `configuration_mistral_contrastive.py`, `modeling_mistral_contrastive.py`, `image_processing_mistral_contrastive.py` and `processing_mistral_contrastive.py`); with no concession it **does not load** — absolute denial would leave it out of the catalog. The tag filter is **not** a security guard: `embeddings` ✓ ≠ trust.
* **`--non-interactive` (CI, re-installation): block and typed-fail** (owner 2026-12-01). With no TTY there is
  nobody to confirm to: a candidate requiring `trust_remote_code` **is neither downloaded nor materialized**
  and fails with the rejected-candidate typed error (wizard band 43-45, no new exit code)
  plus the explicit corrective action (`uvx tepochcalli config embedder` in an interactive run). A record
  written in a prior interactive run **is not silently inherited** to enable a new download
  without re-warning; the only thing authorized without re-asking is **loading the already
  materialized `<slug>@<sha>/` snapshot** — so the MCP's headless runtime (`search`, `index_refresh`) does not break.

### Measurable acceptance criteria

* `just test-engine`/`test-mcp-tools` green with `model_store.py` rewritten to "retryable": zero resumption promises in code, docs or TUI (`grep -rniE "reanud|resume" flow mcp crates/tepochcalli/src` with no hits over the download).
* `test-embed` gate and progress bar over a free ID **not listed** in the catalog: the % has a real denominator or no % is printed (fallback to state).
* Non-SHA `revision` rejected before touching the network; two runs of the same id+SHA do not repeat a finished download.
* Dims change (384 → 4096): `search` answers `E_MODEL_MISMATCH`/`INDEX_STALE_MODEL` without crossing dims and `index_refresh()` rebuilds via a fresh subprocess (no vector mixing); if the rebuild fails, typed `E_MODEL_MISMATCH`, never `INTERNAL`.
* Fixture with `auto_map` served by a local mirror, both modes run: in `--non-interactive` it typed-fails (band 43-45) with zero writes to `models/` and zero network outside loopback; interactively, after listing the `.py` and confirming, it materializes and leaves `[embedding].trust_remote_code = true` visible on re-entry and in `rag_status`. (Previous inventory → destination: ADR-020 §Impact.)

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — owner's decisions closed in C4.5 and recorded in `CHANGELOG.md`; **prevails** over §Amendment 2026-12-01 at the points corrected here, without deleting its text.

* **Canonical ID in V-10…V-13:** the **ID the user types**; concrete names are only parenthetical examples, with no default or mandatory row.
* **Mistral/Qwen:** **prompt examples, never `presets.toml` rows**; the `test-embed` gate decides over the user's ID. Declared limit: **the ~2.48 GB were not downloaded** to measure `mistral_contrastive`, and **no example ID is promoted to the catalog**.
* **`trust_remote_code`:** **record by `id`+SHA** (e.g. `[embedding.concesiones]`), not a single boolean, so the concession **is not inherited between models** in a swap with `--keep-previous`. Default-deny and blocking under `--non-interactive` intact; the exact error variant in band 43-45 is pinned by S6's implementation with `just rust-test`.
* `huggingface_hub` 1.33.0 was **authorized by the owner on 2026-12-01** (ADR-020 Accepted): it is not "subject to approval".
* **C5.5 (owner's order 2026-12-02), fallback retired:** there is no default or preselected model; if `[embedding].model`/`revision` are missing **no ID is invented** ⇒ RAG `degraded` (`provider none`, `E_NO_EMBEDDER`). Previous examples remain as historical, not as current recommendation.
* `ibm-granite/granite-embedding-748m-vision-r2` is **not suggested**: multi-vector, requires `custom_code`/`trust_remote_code` and produces variable-length vectors, incompatible with the single-vector column; it remains **REJECTED** in the README, with no catalog row or tiers table.

## Amendment 2026-12-07 — `MODEL_DIR`, accumulation and `hf` CLI download (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (owner's FTR granted on 2026-12-07) — D-015/D-016/D-019 (docs/backlog/wizard-etapas-instalacion.md §6),
formalized in [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md), which **replaces ADR-020 §4.6's "in-process" download** (the wizard's model phase becomes subprocess
`uvx --from "huggingface_hub==1.33.0" hf download …` from `state_dir()`, ADR-017: it uses the host's `uvx`
and can run before the venv exists) and **annuls the D8.4 §5/ADR-008 swap auto-GC** (`--keep-previous` stops being needed). It does not reopen D5/D7: no default, `test-embed` gate,
40-hex SHA pinning, `trust_remote_code`, `onnx`/`openvino`/`tf`/
`pytorch` exclusions and total from `--dry-run` stay intact. The models' location **does not live in the
TOML**: only `opencode.json` → `environment.MODEL_DIR` (default `.tepochcalli/models`;
spec-mcp-server §Configuration loading). `model_store.ensure_local_model` still exists as
the flow's re-entry verifier/materializer; the wizard no longer uses it to download.

### Acceptance criteria (2026-12-07)

* Two runs of the same id+SHA with the snapshot already in `MODEL_DIR`: the second is a no-op even offline (`.cache/huggingface/` bookkeeping kept) and no foreign `<slug>@<sha>/` disappears.
* `grep`: no model-path key in `tepochcalli.toml`/`.example`; `MODEL_DIR` only in the harness `environment`.
* A model change ends at the TOML: zero automatic deletion of the old model; V-17 shows
  "index stale until `index_refresh`" and until then `search` answers `E_MODEL_MISMATCH`.

## Amendment beta.17 — contract freeze

**Status: freeze 2026-12-14** — decisions closed by the owner on 2026-12-14 after the
beta.16 field report ([../docs/diagnosis/fix07-beta16-field-report.md](../docs/diagnosis/fix07-beta16-field-report.md)
§3/§6/§7; its official citations are reused with no new external ones added). It freezes contract
before code; **no new ADR**: it replaces no D1-D8 decision (embeddings with no default,
selection at installation and boundaries intact) — it only adds the additive `api_base` field, the
single construction and the manual probe. The wizard is detailed in
[spec-installer-wizard](spec-installer-wizard.md) §Amendment beta.17 and the wire errors in
[spec-mcp-server](spec-mcp-server.md) §Amendment beta.17.

### `api_base` in `[embedding]` (F1.1): free base URL, no presets

* The wizard's API exit (V-12) asks for **three free fields**: optional base URL, exact model
  ID and key. **No** selectable **presets** or preselection (consistent with ADR-020 for the
  local catalog). **Text examples** on screen that help fill in and do not
  prefill anything are allowed: ID `qwen3-embedding-8b` and, for OpenCode Go, base
  `https://opencode.ai/inference/go/openai/v1` (Go endpoint with OpenAI-style embeddings and that
  model, per the report's §3 citations:
  <https://opencode.ai/docs/console/go#embedding-models>).
* `[embedding]` gains the **additive optional** `api_base` field (commented example in the
  template: `# api_base = "https://opencode.ai/inference/go/openai/v1"`). The saved `model` is
  the ID **exactly as the endpoint expects it**: with no URL and no user-supplied `openai/` prefix.
  A TOML with no `api_base` remains valid and behaves as today.
* `api_base` validation (wizard: blocking and correctable on screen; loader: never throws,
  invalid value degrades with a notice and no op is built with that base):
  mandatory `https`, except `http` on **loopback** (`localhost`, `127.0.0.1`, `::1`); no
  userinfo (`usuario:clave@`), no query (`?…`) and no fragment (`#…`); **no `/embeddings` suffix** — the base ends at the API level (e.g. `…/v1`) and the suffix is added by the
  call. The key (plaintext `api_key` `600` or `env_name_api_key`) keeps its current precedence
  (env > file) and **never travels via argv** (subprocess env or `600` file).

### Single write/read construction (F1.2)

* There is **a single** construction of the API op, used alike by the write path (flow when indexing)
  and the read path (MCP when embedding the query) — the report §1-R5 execution divergence is closed. Rule:
  * **With `api_base`:** effective LiteLLM model = `openai/<id>`, unless the id already starts with
    `openai/` (anti-double `openai/openai/…`), plus the `api_base` kwarg. It is the documented requirement
    for OpenAI-compatible endpoints ("Add `openai/` prefix to the model name… Requires api_base
    parameter", report §3: <https://docs.litellm.ai/docs/providers/openai_compatible> and
    <https://docs.litellm.ai/docs/embedding/supported_embedding>); the installed op passes its kwargs
    to each `litellm.aembedding` (`api_key`, `api_base`). The **body carries the id without the inner `openai/`
    segment** (for Go: POST `…/v1/embeddings` with `qwen3-embedding-8b`).
  * **Without `api_base`:** the id passes **as-is** to LiteLLM, with no prefix added or removed — native
    provider-prefixed paths (e.g. `mistral/mistral-embed`) stay intact.
* Normalization lives **only in the construction**: the TOML stores the user's id without
  rewriting it. Already-written configurations with `model = "openai/…"` and no base still hold
  via the second branch.

### V-20-style manual probe (F1.3-probe)

* On the API screen the user may select "Test model" (*Test model*) and **only
  then** is **exactly 1 real call** made to the endpoint with `(api_base, id, key)`. There is
  no automatic gate or hidden retries: replaced here the report's F1.4 plan (§6) mandatory "live gate"
  by this owner's decision.
* Success ⇒ **dimensions and latency** of the response are shown. If executed and **failed** ⇒
  classified cause with no key leaked (same wire table:
  [spec-mcp-server](spec-mcp-server.md) §Amendment beta.17) and **no configuration is written**. If
  the user **skips it** ⇒ saving is allowed with a visible "untested" notice.
* The key reaches the probe via env or `600` file, **never via argv**.
* **beta.19:** the canonical text is `test` — manual probe: 1 real call; beta.19 gate: up to 3 threshold-bounded attempts — [spec-mcp-server](spec-mcp-server.md) §Amendment beta.19 (D-GATE2).

### Azure exception (confirmed 2026-12-14)

* **Explicit, not silent, exception:** on Azure the "ID" is a **deployment name** and the
  API version is additionally needed; that value does **not** pass through the generic base+ID path above without
  more. No screen or construction treats it as any `openai/<id>`.
* **Confirmed mechanism (owner, 2026-12-14):** additive optional `api_version` field
  in `[embedding]`, consumed **only** by the Azure path (absent on any other path; the
  generic wizard neither asks for nor writes it). Exact kwarg `api_version`; loader validation:
  non-empty string with no spaces (invalid ⇒ degrades to `none` with a notice, never throws).

### Acceptance criteria of this freeze

* With no `api_base`, every previous API config behaves byte for byte as before (second branch).
* With `api_base`, an op fake asserts on write **and** read `(effective model, api_base)` with
  the body without the `openai/` segment; an id already carrying the prefix is not duplicated.
* Probe: 0 calls if skipped (and saves with a notice), 1 if requested; failure ⇒ zero config writes
  and cause with no key; success ⇒ visible dims+latency.

## Amendment beta.20 — Python pin refresh (conditional on ADR-029 Accepted)

**Status: conditional** — with no ADR-029 *Accepted* (CP-B20-2) none of the pins below is touched.
Versions verified on 2026-12-16 against PyPI/crates.io/PyTorch indexes
([beta.19 diagnosis](../docs/diagnosis/fix10-beta19-field-report.md) §D; SP3/SP4/SP5). **Prevails**
over §Model cache's and §Amendment 2026-12-07's `huggingface_hub==1.33.0` pin, and over ADR-018/027/028's
version ranges only in what the table pins; the rest of this spec (no
default, `test-embed` gate, `MODEL_DIR`) stays intact.

| Surface (Python) | Current (beta.19) | Destination beta.20 | Condition / source |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | 1.4.0 | SP4: private imports `cocoindex._internal.deadline.DeadlineExceededError` (`app.py:62`) and `default_env_loop` (`app.py:63`) **intact at the same path** in 1.4.0, **no shim**; forced effect `watchdog 6→7.1.1`; RAISE WITH TARGETED TEST (PyPI, §D). Relock transitives (`lancedb`/`pyarrow`) rise with the fully inspected `uv.lock` diff |
| `markitdown` | 0.1.9 | 0.1.10 | Only with `just test-converter` green (PyPI, §D) |
| `litellm` (payload constraint) | `>=1.110.4,<1.111` | `>=1.113.5,<1.114` | Requires **ADR-029 *Accepted*** (ADR-018 revisit); SP3 measured that even with 1.113.5 the 429 does not emerge on the first attempt via retries ⇒ **3b** shape in [spec-mcp-server](spec-mcp-server.md) §Amendment beta.20 (PyPI, §D) |
| `torch` — extra `cpu` | 2.14.1 | **2.15.0** | PyTorch `cpu` index (SP5); `requires_python>=3.11` in 2.15 with no impact (payload on cp312) |
| `torch` — extra `rocm714` | 2.14.1, meta `rocm 7.14.*` | **2.15.0**, meta `rocm 7.14.*` intact → resolves `7.14.1` | PyTorch `rocm7.14` index; rocm branch with `triton-rocm ~=3.9`; `requires_python>=3.11` with no impact on cp312 |
| `torch` — extras `cu126`/`cu130` | 2.14.1 | 2.14.1 (**unchanged**) | **No 2.15.0 exists** in the `cu126`/`cu130` indexes (SP5, §D) ⇒ **per-extra divergence**; ADR-027 CC ranges intact (5.0 ≤ CC <7.5 → `cu126`; rest of CUDA → `cu130`) |
| `sentence-transformers` / `transformers` | via extra `cocoindex[sentence-transformers]`, no direct pin / transitive | 6.3.0 / 5.27.1 | PyPI (§D); `transformers` 5.27.1 forces `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 (venv + `HF_PIN` in `hf_cli.rs:30`) | **2.7.0, aligned venv + `HF_PIN`** | SP4: `cocoindex` 1.4.0 **alone do-not** forces hub 2.x; `transformers` 5.27.1 forces it via `sentence-transformers` 6.3.0 in T12 — aligning `HF_PIN` is part of this amendment; re-verify `snapshot_download`/CLI against the 2.x docs (PyPI, §D) |
| `constraint-dependencies` floors | `filelock>=4.2.1`, `pillow>=13.0.0`, `soupsieve>=4.0.0`, `opentelemetry-api>=1.45.2` | `filelock`/`soupsieve`/`opentelemetry-api` floor to the last verified 2026-12-16; `pillow` 13.0.0 already latest, unchanged | PyPI (§D; the diagnosis pins no new number for these floors) |
| `mypy` (dev) | 1.20.2 | 2.4.1 | Major with `--strict` **intact** (`just python-typecheck`, no overrides); if it breaks: fix annotations **or revert the pin with a record in ADR-029** — never relax the gate (PyPI, §D) |
| `ruff` | 0.17.1 **dual pin** (`pyproject.toml` dev + `uvx ruff@0.17.1` in `Justfile`) | 0.17.7 in **both** at once | Move both pins in the same commit; a single pin, forbidden (PyPI, §D) |
| `pytest` / `coverage` / `pytest-xdist` (dev) | no pin / floors | Latest verified 2026-12-16 | PyPI (§D; no number pinned in the diagnosis) |

**Rust/maturin/uv cross-reference (not normed here):** it lives in ADR-029/FZ-4 —
`maturin 1.16.0` ×3 sites, `signal-hook 0.4`/`sha2 0.11`/`sysinfo 0.40`/`ureq 3.6` RAISE WITH
targeted TEST (SIGINT path, SHA-256 verification of `uv`, `just rust-smoke`) and `uv 0.13.16` in a
separate commit (crates.io/PyPI/GitHub Releases, §D).

**D59 exception — `search` 3b shape:** it refers to [spec-mcp-server](spec-mcp-server.md)
§Amendment beta.20. Consequence declared here: reading goes **without the shared op** when
it classifies a 429 (direct probe-like call) and knowingly loses its transient resilience
only on that path.

### Declared gaps

* Gfx compiled in `torch 2.15.0`+`rocm 7.14.*` unverified on real AMD hardware (SP5's G1); CUDA/ROCm coverage **not measurable on this machine** — only the `cpu` extra is locally verifiable.
* OSV/CVE audit of the relocked tree **pending in S-pins** (diagnosis §D declares the gap and that no audit recipe exists).
* Batch-API gateway risk **not verified** (SP1 is run only by the owner, with their key; it does not block FZ-2's batch-32 start).

## Amendment 2026-12-22 — model swap wipes and rebuilds (ADR-034)

**Status: Accepted 2026-12-22** (owner's order, beta.24 field evidence) — [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md). Replaces at its point §Model-swap procedure step 3 ("the table is not emptied by hand", superseded) and the same paragraph's "old index stays servable" clause: on `E_MODEL_MISMATCH`, `index_refresh` runs a fresh `refresh --rebuild` child that preflights the embedder under lock + latency gate, wipes only the LanceDB dataset dir and the CocoIndex engine-state dir (never the lock file or `index-meta.json`), and rebuilds with the breaker unarmed; the server postcheck passes iff no mismatch and not (`scanned > 0` and `indexed == 0`). Wire, codes and wizard unchanged; wire semantics in [spec-mcp-server](spec-mcp-server.md) §Amendment 2026-12-22, decision in ADR-034 §4.

## Amendment 2026-12-29 — installed-snapshot selection in V-11 (Phase 6.15 S3)

**Status: contract text (owner seals 2026-12-29; implemented in Phase 6.15 S3b/S3c)** — [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) / [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) Amendment 2026-12-29; no default/preselection, the `test-embed` gate for a typed ID and `MODEL_DIR` accumulation intact. Wizard stages: [spec-installer-wizard](spec-installer-wizard.md) §Amendment 2026-12-29.

* **Installed pick:** V-11 lists installed materialized snapshots (`<hf-id> @ <sha7> (<weight>) [(active)]` + "Type a new HuggingFace ID" + "Cancel"); a picked row reuses the materialized sha verbatim with no download and no network, a typed ID keeps the HEAD-pin path, and `NO_DEFAULT` stays (no row preselected). The `[embedding].revision` written for a pick is that row's sha.
* **`[embedding]` preservation and display:** C3 preserves unknown `[embedding]` keys (`precision`, an existing `trust_remote_code`) verbatim; a displayed snapshot weight is the ADR-036 preferred-format weight labelled "Weights" (never the raw directory sum), a persisted `cuda*` with no NVIDIA GPU detected is annotated unavailable (display only), and `gpu_probe` distinguishes "tool absent" from "probe failed".
* **Post-close review (2026-12-29) — managed keys and display honesty:** the "unknown keys" preserved verbatim are the keys the wizard does not manage; the one base managed list is `provider`, `model`, `revision`, `device`, `api_key`, `api_base`, `last_probe_dims`, `last_probe_latency_ms`, plus per-destination keys — an API destination also drops `env_name_api_key`, `api_version`, `trust_remote_code` (same-provider API→API Change included, so a stale `env_name_api_key` can no longer shadow the fresh `api_key`), a local destination also drops `api_version`, `env_name_api_key` and `trust_remote_code` only with fresh consent (preserved otherwise); cross-provider drops stay as before. The `cuda*` unavailable note is emitted only when no probed GPU backs the device — a probed NVIDIA GPU (CUDA) or AMD GPU (ROCm, which persists `device = "cuda"`, ADR-028) yields no note; with no GPU probed, `ToolAbsent` keeps "unavailable: no NVIDIA GPU detected" and `Failed` reports the GPU-probe-failed text of the hardware block, never "no NVIDIA GPU detected"; display only, nothing persisted.

| Contract | Location |
| --- | --- |
| Model lifecycle, VRAM preflight and `E_INSUFFICIENT_VRAM` (beta.26) | [spec-model-lifecycle](spec-model-lifecycle.md) · [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) (Accepted 2026-12-23) |
