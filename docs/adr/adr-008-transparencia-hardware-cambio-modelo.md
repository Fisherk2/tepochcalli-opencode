# ADR-008: Hardware transparency and model change without reinstalling

* **Status:** Accepted
* **Date:** 2026-10-21
* **Decision Makers:** Architect (/spec interview follow-up), Product Owner (user — approved the four "Recommended" options of the D8 layer via the question tool, 2026-10-21)
* **Consulted:** Public HuggingFace API (verified live 2026-10-21 against `sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2`); `sysinfo` crate; ADR-006 §6 (re-index consequence)
* **Informed:** Author of the wizard (Rust), maintainers of specs/spec-embeddings.md and specs/spec-installer-wizard.md, vault users
* **Traceability:** user request 2026-10-21 (hardware "zero surprises" NFR + "I changed my mind / I chose wrong" UX); **refines (does not replace) ADR-007** D7.1 ("Embedding provider" menu) and D7.4 (re-entry commands `tepochcalli config embedder` / `tepochcalli reindex --confirm`); rests on ADR-006 §6 (LanceDB cannot mix dims → full re-index) and ADR-004 (venv where the embedder runs); docs/BACKLOG.md (requirements, not edited without the owner's authorization); [CHANGELOG.md](../../CHANGELOG.md) (change log + ADR/amendment if it is a decision)

## 1. Context and Problem Statement

ADR-007 gave the freedom to choose an embedder, but the menu does not answer the question that is
most expensive to get wrong: **will this model fit on MY machine?** (disk, RAM, GPU). Today the user only finds out
after the download or facing a slow/failing index. Moreover, correcting a wrong choice has
no atomic round-trip path: `tepochcalli config embedder` warns about `E_MODEL_MISMATCH`
but the practical swap implied reinstall or a blind destructive re-index (the old index is
emptied before knowing whether the new one works). Layer D8 is born: requirements visible BEFORE choosing
and an atomic swap without reinstalling the workspace.

## 2. Decision Drivers

* Zero-surprises NFR: hardware requirements (💾 disk · 🧠 RAM · 🎮 GPU) must be seen before selection, for presets and for free HuggingFace IDs.
* Honest detection with no promises: every displayed number carries its provenance (`medido`/`estimado`/`declarado`); an estimate is never presented as a guarantee.
* No reinstalling for a wrong choice: "I changed my mind / I chose wrong" must be resolved with an atomic model swap, with rollback and without touching the rest of the vault.
* Bounded maintenance of defaults: curated hardware data lives in `presets.toml` (declared layer), not in the UI — ADR-007 D7.2 rule intact.
* Stable MCP surface: the D8 layer touches only installation (wizard + spec-embeddings); the MCP contract (`rag_status`, `E_*` codes) does not change in this wave.

## 3. Considered Options

Decision axes (each with its chosen option):

* **Axis 1 — uncomfortable badge:** **Option A: hard-block** (the wizard prevents choosing a model that does not fit) vs **Option B: warn** (`no recomendado` badge, free selection). *Chosen: B.*
* **Axis 2 — provenance of requirements:** **Option A: declare-requirements-without-detection** (only `presets.toml`, host ignored) vs **Option B: autodetection+badges** (layers declared → estimated → measured with host profiling). *Chosen: B, in its two layers (declared always; autodetection opt-in, confirmed scope).*
* **Axis 3 — swap path:** **Option A: re-download-without-rollback** (empty the index, regenerate, pray) vs **Option B: atomic flow** (old index servable during the re-index; old model deleted only after success; any failure = zero rollback). *Chosen: B.*

## 4. Decision Outcome

**Chosen option: the three Bs**, because they turn hardware uncertainty into
pre-choice actionable information without taking freedom away from the user (consistent with ADR-007 D7.1: warn, do not
impose) and make the model swap a reversible operation up to the final atomic switch.
The codified layer is D8.1-D8.4, approved by the user on 2026-10-21.

### 4.1 D8.1 — Hardware requirements visible BEFORE selecting

Each menu row shows, pre-choice: `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status`,
for presets and for free HuggingFace IDs alike. Three sources of truth in decreasing
order of certainty, each number labeled with its provenance:

1. **Medido** (ground truth): the test-embed gate of ADR-007 D7.1 is extended to sample peak RSS during the embedding test for ALL local paths (presets and custom HF alike); the wizard shows the measured footprint once the model has been exercised.
2. **Estimado (HF API)**: for any HF id, the wizard queries the public API BEFORE downloading: `safetensors.parameters.total` (parameter count), blob sizes of model.safetensors (exact disk), `gated` field (→ early visible `HF_TOKEN` requirement) and `pipeline_tag` + tags (`sentence-similarity`/`feature-extraction`/`sentence-transformers`) as a cheap pre-filter of the gate (a model with none of the three is rejected as "not an embedding model" with `E_MODEL_INVALID` semantics). Canonical RAM formula: `params × 4 bytes × 1.3 overhead factor` (fp32, CPU resident). VRAM for GPU mode: the same weight size + activation margin.
3. **Declarado (presets.toml v2)**: curated hardware fields in the already existing schema: `disk_mb` (int), `min_ram_gb` (float), `rec_ram_gb` (float, roomy), `gpu_recommended` (bool, already existed — kept). `presets.toml` stays embedded via `include_str!` in the Rust binary; the UI never hardcodes model data.

NFR rule: every displayed number is labeled with its provenance (`medido`/`estimado`/`declarado`)
— never present an estimate as a promise.

### 4.2 D8.2 — Host autodetection + badges (opt-in scope CONFIRMED)

At the "Embedding provider" step the wizard probes: total RAM and free disk via the `sysinfo` crate;
GPU presence via an optional probe of `nvidia-smi`/`rocm-smi` in PATH (silent absence = no
GPU, not an error). Badge per option computed by ratio (`rec_ram_gb` / available RAM):
`recommended` (fits with ≥50% margin), `viable` (fits, low margin), `no recomendado` (the
estimated requirement exceeds the available RAM, or `gpu_recommended` && no GPU detected). If the
probe fails (unreadable `/proc`, exotic platform): fallback to declared values, WITHOUT a verdict
badge, and installation continues normally — never a crash. Example (4 GB RAM host): MiniLM row
with `recommended` badge (≈0.5 GB disk, ~0.9 GB est. RAM); `BAAI/bge-m3` row with `no recomendado` badge
(≈2.3 GB disk, ~2.9 GB est. RAM).

### 4.3 D8.3 — Warn, never block (locked)

A `no recomendado` badge is a warning; selection remains possible (quantization,
"I know what I'm doing", tomorrow's bigger machine). Consistent with the already existing row of the
edge-case matrix in specs/spec-embeddings.md ("Insufficient GPU for `BAAI/bge-m3` →
warning, not blocking") — referenced, not re-regulated.

### 4.4 D8.4 — Atomic model swap without reinstalling the workspace

Extends `tepochcalli config embedder` (D7.4) into a complete swap flow — the
user-facing answer to "I changed my mind / I chose wrong":

1. Shows the current state: model, dims, index rows, db size (local reading with `rag_status` shape).
2. The user chooses the new embedder (same D7.1 menu + D8.1 transparency + D8.2 badges).
3. Explicit re-index warning: full re-index required (LanceDB cannot mix dimensions — ADR-006 §6 consequence), estimated time from the current index size; requires `--confirm` (evokes the D7.4 command contract: `tepochcalli reindex --confirm`).
4. Download of the new model → test-embed gate (measured RSS recorded) → re-index with the new embedder. THE OLD INDEX REMAINS INTACT AND SERVABLE THROUGHOUT THE PROCESS (the CocoIndex managed target builds new rows; the old table is not deleted until success).
5. Success → atomic switch of `config.model` + metadata; THEN the old model's cache is deleted from `models/` (auto-GC). The `--keep-previous` flag disables deletion.
6. Failure at ANY step → rollback: config, old index and old model intact; the vault never ends up in a half-state. Throughout the flow, `search` availability only degrades for indexing new files, never for reads of the existing index.

Optional hygiene surface (nice-to-have, marked P2): `tepochcalli models list` /
`tepochcalli models prune`.

## 5. Pros and Cons of the Options

### Option B — warn (Axis 1, chosen)

* ✅ **Pros:** freedom intact (same D7.1 philosophy); the user with quantization or atypical hardware is not excluded; zero blocking code.
* ⚠️ **Cons:** someone will choose the large model and suffer — mitigated by badge + warning + cheap D8.4 swap.
* ⚖️ **Neutral:** consistent with the existing "warning, not blocking" rule of the D7 matrix.

### Option A — autodetection+badges (Axis 2, chosen in two layers)

* ✅ **Pros:** requirement verified against the real host (not generic); `medido` gives ground truth without overpromising; `estimado` covers free IDs without touching disk.
* ⚠️ **Cons:** new detection surface (OS probes that may fail → mandatory fallback); dependence on the HF API for custom ids on hosts without network (degrades to `declarado`).
* ⚖️ **Neutral:** the declared layer (`presets.toml` v2) remains the curated source; the new fields are additive.

### Option B — atomic flow (Axis 3, chosen)

* ✅ **Pros:** the swap no longer requires reinstall or faith; clear invariants (old index servable during the re-index; old model deleted only post-success); failure = zero state change.
* ⚠️ **Cons:** the flow must hold two row bodies (old/new) simultaneously — more transient disk; the atomic switch and auto-GC are new wizard logic; deleting the old model is irreversible (mitigated by `--keep-previous`).
* ⚖️ **Neutral:** takes advantage of the CocoIndex managed target (already rewrites rows by hash); the MCP contract does not change — `E_MODEL_MISMATCH` remains the mismatch signal while the swap is pending.

### Rejected options (A of Axis 1, A of Axis 2, A of Axis 3)

* ❌ Hard-block: violates ADR-007's freedom philosophy and punishes atypical hardware.
* ❌ Declared-only: ignores the real host; "8GB RAM" in the doc does not answer "on MY 4GB laptop?".
* ❌ Re-download-without-rollback: turns "I chose wrong" into a loss of search service throughout the re-index — unacceptable as an answer to the zero-surprises driver.

## 6. Consequences

* ✅ **Positives:** pre-choice transparency with honest provenance of the number; "I chose wrong" is resolved without reinstalling with a zero half-state invariant; curated defaults remain data (`presets.toml` v2) — the wizard UI is never touched (ADR-007 D7.2 intact); the MCP contract stays stable in this wave.
* ⚠️ **Negatives / Risks:** RSS measurement adds seconds to installation (paid once per model); dependence on the HF API to validate custom ids fails offline → fallback to `declarado` (never crash); deletion of the old model post-success is irreversible → mitigated by `--keep-previous`; two row bodies during the re-index raise the transient disk peak; badge thresholds are a heuristic (rec_ram_gb / RAM) that may mislabel on exotic hardware → verdict-free fallback bounds it.
* ⚖️ **Neutral:** the wizard's CLI surface grows (swap flags + optional P2 `tepochcalli models list` / `tepochcalli models prune`); the D8.4 swap substitutes in practice the manual procedure of spec-embeddings as the recommended path, without deprecating it.

## 7. Related Decisions

* ADR-007 — **refined, not replaced**: ADR-007 remains Accepted; D8 adds the transparency layer (D8.1-D8.3) on its D7.1 menu and the atomic semantics on its D7.4 commands (`tepochcalli config embedder`, `tepochcalli reindex --confirm`, `presets.toml`, `E_*` codes untouched).
* ADR-006 §6 — the consequence "fixed store dimension → full re-index on model change" is the reason for step 3 (warning) and for the swap's re-index.
* ADR-004 — RSS is measured inside the uv-managed venv; the model cache that the swap GCs lives in `.tepochcalli/models/`.
* ADR-005 — during the swap the old index keeps being served by the same MCP contracts; `E_MODEL_MISMATCH` marks the pre-switch state.

## 8. Compliance and Review

* **Success metrics / confirmation (Phase 5, docs/WORKFLOW.md):**
  * 4 GB RAM host fixture → the `BAAI/bge-m3` row shows a `no recomendado` badge and is still selectable; the MiniLM row shows `recommended`; every number carries a provenance label (`medido`/`estimado`/`declarado`).
  * swap on a vault fixture: during the re-index the old index stays **queryable** (a test `search` resolves against old rows) and after success the old model is **not** in `models/` (auto-GC); with `--keep-previous` it is.
  * download interrupted halfway through the swap → ZERO state change: config, old index and old model byte-for-byte identical to pre-swap.
  * test-embed gate: for presets AND custom HF, peak RSS is measured and shown as `medido`; an id with no embedding `pipeline_tag`/tags is rejected pre-download with `E_MODEL_INVALID` semantics.
* **Next review date:** 2027-04-21 (together with ADR-006/ADR-007).
* **Revisit triggers:** if the measured-vs-estimated divergence systematically exceeds ~2× on presets → recalibrate the 1.3 factor of the formula; if the HF API changes fields (`safetensors.parameters.total`/`gated`) → revalidate the D8.1 extraction and bump the wizard release; if `presets.toml` needed fields outside the schema → D7.2 is reopened (trigger inherited from ADR-007 §8); if badges generated excessive support ("you told me viable and it crashed") → review thresholds with telemetry-free local log data.

## Amendment 2026-12-02 (Accepted, C5.5) — badge is not a model recommendation

The `recommended` badge of the MiniLM row on the §8 host fixture is a **computed result** of measured weight and hardware, not a model recommended by the system nor a preselection. Since ADR-020 (Accepted 2026-12-01) and the owner's order of 2026-12-02, **there is no default or preselected model**; the Accepted text of this ADR is kept as a historical record.

## Replacement amendment (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — owner FTR granted on 2026-12-07 (record D-019 in
`docs/backlog/wizard-etapas-instalacion.md`). Prevails over **§4.4 (D8.4) step 5**: the **auto-GC**
of the old model after swap success and the `--keep-previous` flag **disappear** — models
**accumulate** in `MODEL_DIR` and the only deletion paths are `Delete model` and `Remove`; the re-index
stops being part of the wizard swap (it ends at the TOML writing; V-17 warns about the stale index
until `index_refresh`; `E_MODEL_MISMATCH` remains in force). D8.1–D8.3 (hardware transparency,
badges with provenance, warn without blocking) stay **intact**. Substantive decision:
[ADR-023](adr-023-instalacion-por-etapas.md) §4.5. This Accepted text is not re-edited.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** D8.4 step 5 (auto-GC of the old model + `--keep-previous`), the §8 auto-GC success metric and step 4 (wizard re-index after swap) → [ADR-023](adr-023-instalacion-por-etapas.md): models **accumulate** in `MODEL_DIR` with no auto-GC (only `Delete model`/`Remove` delete), and the swap ends at the TOML write (V-17 warns; `index_refresh` re-indexes).
* **Remains in force:** D8.1–D8.3 — hardware transparency, badges with provenance and warn-without-blocking.

---
