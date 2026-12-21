# ADR-015: Explicit inference-device choice and embedder catalog in the wizard

* **Status:** Accepted 2026-11-19
* **Date:** 2026-11-18
* **Decision Makers:** Fisherk2 (repo owner; FTR approval 2026-11-19, target-flow requirement H9, docs/BACKLOG.md §2 / US-H9); Architect (drafting)
* **Consulted:** [ADR-007](adr-007-seleccion-embedder-instalacion.md) (D7.1/D7.4), [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) (D8.1-D8.3), [spec-embeddings](../../specs/spec-embeddings.md):231 (rejected autoselection); current wizard and flow code (`presets.rs`, `embedder_config.rs`, `swap.rs`, `config.py`)
* **Informed:** Author of the wizard (Rust), maintainers of specs/spec-embeddings.md and specs/spec-installer-wizard.md, vault users
* **Traceability:** docs/BACKLOG.md §2 / US-H9 — "Change Embedder"; docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)» ("not implemented nor approved here"); [spec-embeddings](../../specs/spec-embeddings.md); [spec-installer-wizard](../../specs/spec-installer-wizard.md)

> **Scope note:** this ADR **was born Proposed** on 2026-11-18 and becomes **Accepted** with the owner's FTR
> of **2026-11-19** (docs/BACKLOG.md §2 «Wizard de instalación: flujo destino
> (2026-11-18)»), after going through what AGENTS.md §Delegation Patterns `:204-205` requires — "Decisions
> D1-D6: NOT re-litigated in code — they require a new user-approved ADR", applicable to
> D1-D8. **REFINES** ADR-007 and ADR-008 — it does not replace them as a whole, does not delete them, does not
> re-edit them (they are *Accepted*; precedent of this wording: ADR-008's own Traceability `:8`,
> "refines (does not replace) ADR-007"). The code drifts detected (§1) are materialized in
> Phase 6.5: this ADR touches no `.rs`/`.py`.

## 1. Context and Problem Statement

Requirement H9 of the target flow (docs/BACKLOG.md §2 / US-H9) orders that the wizard ask
**explicitly** for the inference device of local models — `cpu` preselected;
`cuda`/`cuda:N` only when the probe detects a GPU (docs/BACKLOG.md §2 / US-H9) —, offer the local catalog
(MiniLM recommended and preselected, `BAAI/bge-m3` with recommended GPU, plus a free
HuggingFace ID with the `test-embed` gate and optional `HF_TOKEN` — docs/BACKLOG.md §2 / US-H9) and clarify the
external-API branch (LiteLLM derives the endpoint from the `model` prefix; **there is no endpoint
field** — docs/BACKLOG.md §2 / US-H9). The current wizard contract does not cover it: the `Preset` catalog
has no `device` field (`crates/tepochcalli/src/config/presets.rs:10-33`), the generated config
hardcodes `device = "cpu"` (`crates/tepochcalli/src/application/embedder_config.rs:42`) and the
`config embedder` re-entry rewrites it via `picked_config_body()`
(`crates/tepochcalli/src/application/swap.rs:422`), stomping on the user's manual choice.

## 2. Decision Drivers

* **Index determinism:** "one index, one model" — runtime device autoselection is REJECTED in
  [spec-embeddings](../../specs/spec-embeddings.md):231 (one same vault
  would change vector space depending on hardware).
* **Zero-surprises NFR (D8.1-D8.3):** each figure with its provenance and each badge as a
  WARNING, never a block (ADR-008 §4.1-4.3, docs/BACKLOG.md §2 / US-H9).
* **Non-destructiveness of re-entry:** `tepochcalli config embedder` must preserve the
  existing choice as preselection (docs/BACKLOG.md §2 / US-H9), today it overwrites it to `cpu`.
* **Catalog as data, not UI (D7.2, ADR-007 §4.2 `:52-57`):** what is added to the contract
  travels in `presets.toml`, not hardcoded in the UI.
* **Freedom with truth:** the user may force GPU with no detection, but must see it off
  with the reason before deciding (docs/BACKLOG.md §2 / US-H9).

## 3. Considered Options

* **Option A:** EXPLICIT choice of the device in the wizard + `device` field in the catalog
  and in `tepochcalli.toml`, preserved on re-entry. Chosen (refines ADR-007/008).
* **Option B:** runtime device autoselection according to detected hardware — REJECTED
  (already so in spec-embeddings.md:231 and ADR-008; this ADR reaffirms it, does not reopen it).
* **Option C:** status quo — fixed `cpu`, no question and no `Preset` field: it does not meet H9 and
  leaves `BAAI/bge-m3`-GPU users with no documented path.

## 4. Decision Outcome

**Chosen option: Option A.** It ADDS to the installation contract (refining ADR-007 D7.1/D7.4
and ADR-008 D8.x, without replacing them as a whole):

* **(a) `device` field in the wizard's `Preset` catalog.** Today `Preset`
  (`crates/tepochcalli/src/config/presets.rs:10-33`) lacks it —the fields are `name`,
  `hf_id`, `revision`, `dims`, `size_mb`, `disk_mb`, `min_ram_gb`, `rec_ram_gb`,
  `gpu_recommended`, `recommended_flag`— and `embedder_config.rs:42` hardcodes
  `device = "cpu"`. The catalog (`presets.toml`, D7.2) gains the field as data.
* **(b) `device` is written to `[embedding].device` of `tepochcalli.toml`** and applies **to both
  indexing and searches**, which share the same embedder (docs/BACKLOG.md §2 / US-H9). The
  flow already consumes the key: `config.py:121` (`device: str = DEFAULT_EMBEDDING_DEVICE`, E1/D11)
  — the gap is only on the wizard side.
* **(c) The `tepochcalli config embedder` re-entry PRESERVES the existing value as
  preselection** (docs/BACKLOG.md §2 / US-H9) so as not to overwrite a manual choice. Today
  `swap.rs:422` `picked_config_body()` rebuilds the complete body and stomps `device` to `cpu`;
  it is **drift to be corrected in a future implementation, NOT in this ADR**.

### 4.1 Reaffirmed (NOT reopened)

* **Runtime device autoselection remains REJECTED** for index non-determinism
  ([spec-embeddings](../../specs/spec-embeddings.md):231; ADR-008 §2-4, declared→estimated→
  measured layers). GPU is **NOT auto-chosen**: with no detection by the probe (`nvidia-smi`/`rocm-smi`,
  ADR-008 §4.2 `:58-60`), the GPU option is shown as a **disabled button with the
  `GPU not detected` reason** (docs/BACKLOG.md §2 / US-H9).
* If the user **forces** the device and it is unavailable, they are **warned with `medido`
  provenance, never blocked** (docs/BACKLOG.md §2 / US-H9; consistent with D8.3 "Warn, never
  block (locked)", ADR-008 §4.3 `:68-70`); the effective failure would occur when loading the
  model, not when configuring.

### 4.2 Provenance of the figures (inherits D8.1, ADR-008 §4.1 `:43-54`)

Each displayed number carries its label: **`declarado`** (curated `presets.toml` fields) ·
**`estimado`** (public HuggingFace API for free IDs: resident RAM = parameters × 4
bytes × 1.3, fp32 — docs/BACKLOG.md §2 / US-H9; if the API does not answer, `sin dato` without failing) · **`medido`**
(peak RAM sampled by the `test-embed` gatekeeper when exercising the model — docs/BACKLOG.md §2 / US-H9).
The `recomendado` / `viable` / `no recomendado` badges (docs/BACKLOG.md §2 / US-H9) are **WARNING, not
blocking** (D8.1-D8.3). MiniLM `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) stays
recommended and preselected; `BAAI/bge-m3` (~2300MB) appears with recommended GPU
(docs/BACKLOG.md §2 / US-H9); the free HuggingFace ID goes through the `test-embed` gate with optional `HF_TOKEN`
for gated models (ADR-007 D7.1 exit 3, `:48`; docs/BACKLOG.md §2 / US-H9).

### 4.3 External API endpoint — CURRENT behavior documentation (reference, not new design)

**There is NO `endpoint` field in `[embedding]`**: LiteLLM derives provider and default endpoint
from the **`model` prefix** (e.g. `openai/` → `https://api.openai.com/v1`) (docs/BACKLOG.md §2 / US-H9 and
`:281`). `api_key_env` is the **NAME** of the environment variable and wins over literal `api_key`.
The flow loader **BLOCKS URLs inside `model`** (`://`, `http` or `@` with
provider `litellm` → falls to the default model with a warning), because a `model` with an endpoint
component would make LiteLLM embed the user's text toward THAT URL — **exfiltration by
config**. This behavior is **ALREADY implemented** and this ADR only documents it (documentation
lag, not new design):
`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:357-369` (guard) with the
rationale comment at `:360-362`. A custom endpoint (Ollama/vLLM/proxy) is declared as a
LiteLLM environment variable in `opencode.json`, outside the TOML and the wizard (docs/BACKLOG.md §2 / US-H9).

### 4.4 Confirmation

* With a GPU-less probe, the menu shows `cuda` disabled with the reason visible; choosing it is
  impossible except by explicit force with a `medido` warning.
* `install` with chosen `cuda:0` (detected GPU) leaves `device = "cuda:0"` in
  `[embedding].device` of `tepochcalli.toml`; a later `config embedder` re-entry
  preselects that value and does not stomp it.
* Loader test: `model = "https://evil.example/x"` with provider `litellm` → fallback to the
  default with a warning (guard implemented in `config.py:357-369`; **covered by test since
  Phase 6.5, T6 — TD-50 closed 2026-11-19**).
* **Evidence state: `medido` since Phase 6.5 (2026-11-19)** for (a)/(b)/(c) — the
  `device` field in `Preset`, the writing of `[embedding].device` and its preservation on re-entry
  are implemented and tested (T4: `int_presets`, `int_embedder_menu`, `e2e_swap`). Before
  that date the evidence was `declarado`; the state change does not alter any decision of this
  ADR. Detail in `docs/WORKFLOW.md` §Phase 6.5.

## 5. Pros and Cons of the Options

### Option A — explicit choice + `device` field + preservation (chosen)

* ✅ **Pros:** meets H9 literally; determinism intact (the device is part of the
  index config, not a runtime surprise); D7.2 respected (the catalog remains
  data); re-entry stops being destructive of the manual choice.
* ⚠️ **Cons:** it widens the `Preset`/`presets.toml` contract and the config body written by
  `local_config()` and `picked_config_body()` — drift into Rust implementation tasks + tests
  (outside this ADR); a manually chosen wrong `device` postpones the failure to model loading
  (mitigated: `medido` warning, docs/BACKLOG.md §2 / US-H9).
* ⚖️ **Neutral:** requires an amendment of [spec-embeddings](../../specs/spec-embeddings.md) (H9 itself
  declares it, docs/BACKLOG.md §2 / US-H9) — sister documentation task.

### Option B — runtime autoselection

* ✅ **Pros:** zero question to the user; "it just works" on a GPU host.
* ⚠️ **Cons:** non-deterministic index (same vault, different vector space depending on hardware)
  — REJECTED in spec-embeddings.md:231 and not reopened here; silent toward the user.

### Option C — status quo (fixed `cpu`)

* ✅ **Pros:** zero work; current MiniLM-CPU path unchanged.
* ⚠️ **Cons:** does not meet H9; `BAAI/bge-m3`-GPU has no path; re-entry keeps stomping
  any hand-written `device` in the TOML (violation of the do-not-overwrite-the-user NFR,
  spec-embeddings §Trade-offs).

## 6. Consequences

* ✅ **Positives:** the wizard contract is aligned with H9 without reopening D7/D8: the *Accepted*
  ADRs keep their text and this ADR adds the three letters (a)-(c) as a bounded refinement;
  the endpoint documentation closes a real lag (the guard already lives in
  `config.py:357-369` with no spec reflection).
* ⚠️ **Negatives / Risks:** the three drifts of the current code are recorded as **implementation debt**
  (`Preset` with no field, hardcoded `embedder_config.rs:42`, stomping `swap.rs:422`);
  until materialized, the wizard keeps writing `cpu` — this ADR does not change that. Reading risk:
  confusing the target flow with the current one; bounded by the
  approval date (2026-11-19) and the scope note, which separates the approved from the implemented.
* ⚖️ **Paradigm shifts / Dependencies:** the disabled-button-with-reason UX requires the
  **full-screen TUI** replacing the current line-based `dialoguer` (D23; docs/BACKLOG.md §4 / D-006,
  "e.g. `ratatui`") — **fixed as `ratatui` + `crossterm` by owner approval on
  2026-11-19** (R1 / [SPEC.md](../../SPEC.md):97 met); **its UX specification lives in
  [spec-installer-wizard](../../specs/spec-installer-wizard.md)** (Accepted sister amendment) and is not
  fixed here.

## 7. Related Decisions

* [ADR-007](adr-007-seleccion-embedder-instalacion.md) — **refined** (D7.1 "Embedding
  provider" menu gains the `device` question; D7.4 re-entry preserves). Not replaced.
* [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) — **refined** (D8.1-D8.3 apply
  to the `device` row: badge by detected GPU, warning never blocking). Not replaced; its
  wording precedent "refines (does not replace)" (`:8`) is the one this ADR copies.
* [spec-embeddings](../../specs/spec-embeddings.md):231 — the rejected autoselection stays reaffirmed;
  amendment required by docs/BACKLOG.md §2 / US-H9 to formalize elective `[embedding].device`.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) — sibling of the same batch (target flow
  2026-11-18); independent in its decision (channel vs device).

## 8. Compliance and Review

* **Success metrics:** after the authorized implementation, a user with a GPU can choose
  `cuda:0` in `install`, see it persisted in `tepochcalli.toml`, and recover it preselected
  in `config embedder`; a user without a GPU never sees `cuda` enabled without a warning.
* **Next review date:** 2027-05-18
* **Revisit triggers:** torch backends other than `cpu`/`cuda` relevant to the
  researcher's profile (ROCm/MPS/CUDA experiment) → widen the menu with the same contract; change of the
  estimation formula in the HuggingFace API → revalidate `params × 4 × 1.3`; TD opened by
  the §1 drifts closed → update §4.4 from `declarado` to `medido`.

## References

* docs/BACKLOG.md §2 / US-H9 — H9 "🟣 Change Embedder" (source of the requirement)
* docs/BACKLOG.md §4 / D-006 — full-screen TUI dependency (`ratatui` e.g.) over `dialoguer` (D23)
* [spec-embeddings](../../specs/spec-embeddings.md):231 — "Automatic GPU detection and runtime model selection: rejected"
* [ADR-007](adr-007-seleccion-embedder-instalacion.md) D7.1/D7.2/D7.4 · [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) D8.1-D8.4
* Cited current code: `crates/tepochcalli/src/config/presets.rs:10-33` · `crates/tepochcalli/src/application/embedder_config.rs:34-44` · `crates/tepochcalli/src/application/swap.rs:164,422` · `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:105-121,357-369`

## Amendment 2026-12-02 (Accepted, C5.5) — model preselection retired

The mentions of MiniLM as "recommended and preselected" in §1/§4 are **historical**: since ADR-020 (Accepted 2026-12-01) and the owner's order of 2026-12-02 **there is no default or preselected model** and none is invented if the TOML is incomplete. The explicit `device` and its keeping on re-entry do not imply model preselection; the Accepted text of this ADR remains intact.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** (a) `device` carried in the Preset catalog, §4.2's MiniLM "recommended" and §4.3's "`api_key_env` wins" → [ADR-020](adr-020-catalogo-embedders-sin-default.md) (no preset default) and [ADR-031](adr-031-migracion-toml-en-update.md) (`api_key_env` → `env_name_api_key` migration in Update; `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py`).
* **Remains in force:** the explicit `device` choice (`cpu`/`cuda`/`cuda:N`), its preservation on re-entry and the rejection of auto-selection.

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
