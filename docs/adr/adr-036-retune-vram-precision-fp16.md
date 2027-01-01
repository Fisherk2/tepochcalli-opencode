# ADR-036: Retune the VRAM preflight weights rule and adopt FP16 dtype-at-load precision

* **Status:** Accepted
* **Date:** 2026-12-23
* **Decision Makers:** Fisherk2 (owner, CP-B26-6)
* **Consulted:** [ADR-035](adr-035-model-lifecycle-vram-y-modelo.md) (model lifecycle
  and VRAM preflight; item-5 arms deferred to CP-B26-6) ·
  [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md) (§VRAM
  estimate, §Precision — post-T11b text) ·
  [docs/diagnosis/beta25-field-observations.md](../diagnosis/beta25-field-observations.md)
  §T10 (GPU measurements) and §T11 (item-5 arms), 2026-12-23 ·
  [ADR-034](adr-034-model-swap-wipe-rebuild.md) (preflight before wipe, intact) ·
  [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (explicit device)
* **Informed:** maintainers of the flow (`tepochcalli_flow`), the MCP server
  (`tepochcalli-rag`) and the Rust wizard; users on small local-GPU cards
* **Traceability:** owner decision at CP-B26-6 (2026-12-23): adopt (1) retune O2
  and (2) FP16 A4b precision; defer A5 `max_seq_length`; reject A2 granite-FP32,
  A6 `expandable_segments`, A7 GPU-subprocess and O3 landed policy. This ADR
  refines [ADR-035](adr-035-model-lifecycle-vram-y-modelo.md) — ADR-035 itself
  is untouched. Normative contract:
  [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md)

## 1. Context and Problem Statement

ADR-035 landed a VRAM preflight whose estimate summed **every file** under the
model snapshot plus reserves of 384+512 MiB. The T10 field measurements
(GTX 1050, 2048 MiB, `provider=local`, `device=cuda`) falsify that estimate:

* **All-files weights make both field snapshots unloadable.** Field MPNet
  required **11245 MiB** and field granite **4801 MiB**, because the field
  directories carry duplicate formats (onnx/openvino/tf copies of the same
  weights) that `transformers` never loads — although beta.25 loaded both
  models on this card (preflight did not exist).
* **Even a minimal snapshot is refused by a hair.** Minimal MPNet required
  **1971 MiB** and was refused by **35 MiB** at free **1936 MiB** on a clean
  card — although raw F32 loads at peak alloc **1102 MiB** (T11 arm A3).

T11 supplies the measured basis for a retune (n=1 per arm; GTX 1050):

* Consumed-before-check is **58 / 98 / 138 MiB** (in-process probe, T10 child,
  flow child) — the 98 MiB mechanism is UNVERIFIED in T10; 192 MiB covers all
  three measured values with margin.
* Granite activation delta (embed peak alloc − resident weights) is **+532
  MiB** on long documents, so the 512 MiB activation headroom must stay.
* MPNet FP16 at load (`torch_dtype`, arm A4b): load alloc **545 MiB vs 1069
  MiB** for F32, mean cosine vs F32 **1.0 at 6 dp** on an **8-text proxy**.
  The n=8 limit is plain: this is a small-corpus proxy, not a field-recall
  proof (see §6).

## 2. Decision Drivers

* **Both field-proven models must load exactly once on a 2 GiB card**
  (single-model residency, ADR-035): the estimate must describe what
  `transformers` actually loads, not every byte on disk.
* **Retention refusal must be preserved:** with a read model resident in the
  parent, a second helper must still refuse typed (`E_INSUFFICIENT_VRAM`),
  never reload into in-pass OOM (ADR-034 preflight-before-wipe intact).
* **Reserves are measured, not padded:** context reserve covers the measured
  consumed-before-check (58/98/138 MiB); activation headroom covers the
  measured granite delta (+532 MiB).
* **Precision is opt-in, CUDA-only, config-only:** default `fp32` keeps the
  beta.25 behaviour byte-identical for every existing vault; `fp16` applies
  at load (dtype-at-load), never via an in-memory `half()` transient.
* **No Rust/wizard change, no new dependency, no wire change** beyond
  ADR-035's already-landed code: the wizard and `embed-check` surfaces are
  unchanged and measure fp32.
* **Deferred arms stay deferred:** A5 needs a leak-free recall corpus first;
  A2/A6/A7 are rejected on their T11 evidence (below).

## 3. Considered Options

* **Chosen (a) — Retune O2:** preferred-format weights rule + reserves
  **192+512** (see §4).
* **Chosen (b) — FP16 A4b:** `[embedding] precision = "fp16"` loaded via
  `torch_dtype` at load on CUDA, write and read paths (§4).
* **O3 — Keep the landed policy** (all-files sum + 384+512).
* **O1pref-only — Preferred-format weights at the current 384+512 reserves.**
* **O1sum — Sum of all safetensors/bin/pt formats** (double-format counting).
* **Reserves (192, 256)** — preferred weights with a halved activation headroom.
* **FP16 via `half()`** (arm A4) — load F32, then cast the resident model.
* **FP16-saved snapshot** — materialize an fp16 snapshot on disk so the
  disk-based estimate shrinks automatically.
* **Defer-all** — adopt neither the retune nor precision; revisit later.
* **A5 `max_seq_length` 512** — raise MPNet truncation from 128 (deferred).
* **A2/A6/A7** — granite forced FP32; `expandable_segments`; GPU-in-subprocess
  (all rejected, §5/§6).

## 4. Decision Outcome

**Chosen option:** retune O2 + FP16 A4b precision, by owner decision at
CP-B26-6, 2026-12-23. The normative detail lives in
[specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md)
§VRAM estimate and §Precision; this ADR records why, and refines the
weights-rule/reserves paragraphs of
[ADR-035](adr-035-model-lifecycle-vram-y-modelo.md) without touching it.

1. **Weights rule = preferred loaded format.** `weights_mib` is the size of
   the preferred loaded format read from disk under `MODEL_DIR`, in this
   precedence: (1) unique shards named in `model.safetensors.index.json`
   `weight_map` (a missing shard makes the snapshot unreadable ⇒ the check
   is skipped, as before), (2) `model.safetensors`, (3) `pytorch_model.bin`,
   (4) root `model-*.safetensors` shards, (5) fallback: recursive
   weight-format files (`*.safetensors`/`*.bin`/`*.pt`/`*.pth`,
   `optimizer.pt` excluded). Duplicate formats elsewhere (onnx/openvino/tf/h5
   dirs, a second copy in another format) **never count**.
2. **Reserves 192+512.** `CONTEXT_RESERVE_MIB = 192` (measured
   consumed-before-check 58/98/138 MiB — covers all three with margin) and
   `ACTIVATION_HEADROOM_MIB = 512` (granite long-doc activation delta
   measured +532 MiB, so the headroom stays). Result on a clean card:
   MPNet required **1764 MiB**, granite **1298 MiB** — both fit free 1936
   MiB and the child-strict 1856 MiB.
3. **`[embedding] precision`** (`.tepochcalli/tepochcalli.toml`, ADR-021
   location): `fp32` (default, key absent) | `fp16`, exact lowercase only.
   An invalid value or type (incl. `bool`) ⇒ loader warning naming the key +
   default `fp32`, valid siblings intact, never an exception, provider never
   degraded for this key alone.
4. **Applied at load (dtype-at-load), CUDA only.** `fp16` applies only when
   `device` starts with `cuda`, on both the flow write path (incl. the
   rebuild preflight builder) and the MCP read path; on non-CUDA the `fp32`
   path runs unchanged. The VRAM preflight estimate is **unchanged by
   precision** (still disk weights + reserves — conservative).
5. **Wizard surfaces unchanged.** The wizard and `embed-check` (and
   `probe-custom-code`) are untouched and measure fp32; no Rust change.
6. **A5 deferred; A2/A6/A7 and O3 rejected** (§5, §6) — adoption of any of
   them would need new evidence and a new ADR.

### 4.1 Confirmation

* Both field-proven models load exactly once on the 2 GiB card (clean-card
  required 1764/1298 MiB vs free 1936 MiB), under single-model residency.
* With a read model resident (retention free 1250 MiB), both models still
  refuse typed; the granite margin is only **48 MiB** (1298 vs 1250) —
  flagged, owner's call (§6).
* Duplicate-format snapshots count only the preferred format (field MPNet
  no longer requires 11245 MiB); a missing index shard skips the check.
* Default vaults (no `precision` key) build the existing CocoIndex op
  unchanged; `fp16` on CPU is ignored; an invalid value warns and falls
  back to `fp32` without degrading the provider.
* `rag_status` shape/ceiling and the wire are unchanged beyond ADR-035's
  landed code; the wizard's no-argument `refresh` still works.

## 5. Pros and Cons of the Options

### Retune O2 — preferred weights + reserves 192+512 (chosen)

* ✅ **Pros:** the estimate describes the loaded format, so the all-files
  double-count disappears (field MPNet 11245 → 1764 MiB); 192 covers the
  measured consumed-before-check (58/98/138 MiB); 512 keeps the measured
  granite activation delta (+532 MiB) inside the estimate.
* ⚠️ **Cons:** the context reserve is thinner than the landed 384 — a
  future child that consumes more before the check could narrow the margin
  (values are named constants in code, reported in the log).
* ⚖️ **Neutral:** constant values are a code change, not a spec amendment;
  the rule (preferred disk weights + two named reserves) is contractual.

### FP16 A4b — `[embedding] precision = "fp16"` via `torch_dtype` (chosen)

* ✅ **Pros:** load alloc 545 vs 1069 MiB for MPNet with no transient;
  dtype-at-load is the documented sentence-transformers route
  (`model_kwargs={"torch_dtype": ...}` at initialization); write and read
  paths share one builder seam; default `fp32` is unchanged behaviour.
* ⚠️ **Cons:** quality evidence is an 8-text cosine proxy (1.0 at 6 dp,
  n=8) — a small-corpus proxy, not a field-recall proof (§6).
* ⚖️ **Neutral:** the preflight estimate does not shrink with precision
  (conservative by design), so the benefit is actual load allocation, not
  a smaller `required_mib`.

### O3 — Keep the landed policy (all-files + 384+512)

* ✅ **Pros:** zero change.
* ⚠️ **Cons:** **rejected** — it refuses a field-proven load (raw F32 peak
  alloc 1102 MiB vs landed required 1971 MiB) and makes both unfiltered
  field snapshots unloadable on any 2 GiB card (11245/4801 MiB).

### O1pref-only — Preferred weights at 384+512

* ✅ **Pros:** kills the double-count (field granite 4801 → 1490 MiB).
* ⚠️ **Cons:** **rejected standalone** — MPNet still requires 1956 MiB and
  is refused by **20 MiB** at free 1936 MiB on a clean card.

### O1sum — Sum of all safetensors/bin/pt formats

* ✅ **Pros:** counts every plausible weight file.
* ⚠️ **Cons:** **rejected (dead)** — double-format counting makes field
  MPNet unloadable again (3017 MiB at 384+512); the sum variant is dead.

### Reserves (192, 256)

* ✅ **Pros:** smaller estimate (MPNet 1508 / granite 1042 MiB).
* ⚠️ **Cons:** **rejected** — granite then *passes* retention (1042 ≤ 1250
  MiB free) and the in-pass OOM risk reopens via the direct-CLI bypass,
  trading the typed refusal for swallowed failures. Cutting the activation
  headroom below the measured +532 MiB delta is exactly that trade.

### FP16 via `half()` (A4)

* ✅ **Pros:** resident weights halve (530.3 MiB); cosine 1.0 at 6 dp.
* ⚠️ **Cons:** **rejected** — the cast transient peaks at **1435 MiB**,
  above even the F32 load peak (1069 MiB, +366 MiB). A4b reaches the same
  resident size with no transient (545 MiB load alloc).

### FP16-saved snapshot route

* ✅ **Pros:** the disk-based estimate would shrink automatically.
* ⚠️ **Cons:** **not chosen (deferred as an alternative shape)** — it is a
  snapshot-materialization change (who writes an fp16 copy, where, and how
  it is invalidated), a larger surface than the load-time seam. A4b needs
  no materialization change; this shape remains available later if the
  conservative estimate ever needs to shrink with precision.

### Defer-all

* ✅ **Pros:** no new surface.
* ⚠️ **Cons:** **rejected** — it leaves the landed preflight refusing both
  field-proven models on the field card; the product stays broken where
  beta.25 worked.

### A5 — Raise `max_seq_length` to 512 (deferred)

* ✅ **Pros:** would stop MPNet's 128-token truncation of ~400-token chunks.
* ⚠️ **Cons:** **deferred** — T11's corpus does not discriminate truncation
  (intro leakage; recall@1 0.5 at 512 vs 0.8333 at 128, recall@3 1.0 both,
  +170 MiB smi peak / +707 ms per 8-doc embed). The verdict is inconclusive
  by design artifact, not negative proof; it needs a leak-free corpus
  first (§6).

### A2 — Granite forced FP32 (rejected)

* ✅ **Pros:** none measured.
* ⚠️ **Cons:** **rejected** — 2× resident weights (1188.9 MiB), smi peak
  1512 MiB, mean cosine vs the BF16 baseline 0.999975: cost without
  measurable gain. The guard is to leave the config dtype `auto`.

### A6 — `expandable_segments` (rejected)

* ✅ **Pros:** none measured either side.
* ⚠️ **Cons:** **rejected** — peak alloc identical (1077 MiB both sides),
  reserved −34 MiB (noise, n=1), no fragmentation OOM on either side.
  Revisit only on a field fragmentation OOM.

### A7 — GPU-in-subprocess (rejected for 2 GiB)

* ✅ **Pros:** the real flow refresh succeeded under
  `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` (rc=0).
* ⚠️ **Cons:** **rejected for 2 GiB** — sampled smi peak 874 MiB vs 766 MiB
  env-off in the T10 MCP-path run (not strictly comparable; +108 MiB
  sampled is consistent with the documented per-worker context cost,
  mechanism UNVERIFIED in T11). Evidence only; adoption would mean an env
  in `opencode.json` plus a spec note.

## 6. Consequences

* ✅ **Positives:** both field-proven models load exactly once on the 2 GiB
  card (single-model residency): MPNet 1764 MiB and granite 1298 MiB
  required vs 1936 MiB free on a clean card — the beta.25 field shape,
  restored under the preflight. Duplicate-format snapshots are no longer
  punished for files `transformers` never loads.
* ✅ [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md)
  §§VRAM/Precision are amended by this decision; this ADR **refines
  ADR-035's weights-rule/reserves paragraphs and adopts the FP16 arm
  ADR-035 deferred** — ADR-035 itself is untouched (immutable).
* ⚠️ **Negatives / Risks:** the granite retention margin is thin — under
  O2, retention refusal triggers by only **48 MiB** (required 1298 vs free
  1250 MiB with the parent-held granite model). The refusal is preserved,
  but the margin is flagged for the owner; a larger resident read model
  narrows it further.
* ⚠️ **Quality-evidence limit (FP16):** evidence is an 8-text cosine proxy
  (MPNet FP16 vs F32 mean cosine 1.0 at 6 dp, n=8, n=1 per arm). Retrieval
  quality beyond that proxy is monitored, not promised; suited to recall
  validation in a later phase if field evidence demands it. Models whose
  config dtype is already half precision (granite BF16 as-is, A1) are
  unaffected — `precision` is an opt-in load-time override for CUDA.
* ⚠️ **Conservative estimate:** precision does not shrink `required_mib`;
  an `fp16` model that would fit at 545 MiB load alloc can still be
  refused by the disk-weights estimate. That is the recorded trade for
  keeping one estimate rule for both precisions.
* ⚖️ **Neutral / Paradigm Shifts:** **A5 is deferred to TECH_DEBT** (T12
  row; prerequisite: a leak-free recall corpus — T11's micro-corpus leaks
  intro sentences and does not discriminate truncation). **A2/A6/A7 are
  rejected** with their T11 evidence numbers (§5); A6 may be revisited
  only on a field fragmentation OOM. No Rust/wizard change, no new
  dependency, and no wire change beyond ADR-035's already-landed code
  (`E_INSUFFICIENT_VRAM`, child channel, `rag_status` ceiling `<250` all
  intact).

## 7. Related Decisions

* [ADR-035](adr-035-model-lifecycle-vram-y-modelo.md) — lifecycle, release
  points and the VRAM preflight this ADR retunes; its item-5 deferral
  (D-6) is resolved here for A4b only. Untouched in file.
* [ADR-034](adr-034-model-swap-wipe-rebuild.md) — wipe-then-rebuild; the
  retuned estimate still gates before the wipe, typed refusal intact.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — explicit device;
  `fp16` applies only under an explicit CUDA device, never as a silent
  downgrade; CPU remains the owner's named remedy in `fix_hint`.
* [ADR-005](adr-005-mcp-ports-adapters.md) — MCP boundary; no wire change
  beyond ADR-035's additive code.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — `[embedding]` key location
  (`.tepochcalli/tepochcalli.toml`); sanitisation mirrors the
  `[chunking]`/`[extraction]` discipline.
* [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md) —
  normative contract (§VRAM estimate, §Precision) ·
  [docs/diagnosis/beta25-field-observations.md](../diagnosis/beta25-field-observations.md)
  §T10/§T11 — every number in this ADR.

## 8. Compliance and Review

* **Success metrics:** the §4.1 checks pass in the landed tests —
  `tests/unit/test_vram_beta26.py` (preferred-format precedence incl.
  duplicate formats never counting, sharded-index `weight_map`, root
  shards, fallback excluding `optimizer.pt`; O2 constants 192/512; MPNet
  1764 and granite 1298 passing clean free 1936; retention free 1250
  refusing both, granite by 48),
  `tests/unit/test_precision_beta26.py` (loader default/`fp16`/invalid ⇒
  warning + `fp32` with siblings intact; custom op forwarding `float16`
  dtype-at-load; CUDA builder = custom op, CPU/default = CocoIndex op;
  read-path threading), and
  `tests/unit/test_model_lifecycle_beta26.py` (read-model release before
  the local child spawn; same-dimension retention at the postcheck seam).
  Measurements: diagnosis §T10/§T11 with drivers
  `tests/benchmarks/bench_vram_beta26.py` (`just bench-vram`) and
  `tests/benchmarks/bench_item5_beta26.py` (`just bench-item5`).
* **Next review date:** at the close of Phase 6.14 (beta.26), after the
  T12 debt rows (A5) and the full local `just ci` gate.
* **Revisit triggers:** a field fragmentation OOM (reopens A6); a leak-free
  recall corpus verdict on A5; FP16 field-recall evidence demanding
  validation or rollback of the opt-in; measured consumed-before-check
  exceeding 192 MiB on a supported child shape.

## References

Internal: [ADR-035](adr-035-model-lifecycle-vram-y-modelo.md) ·
[specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md) ·
[docs/diagnosis/beta25-field-observations.md](../diagnosis/beta25-field-observations.md)
§T10 (GPU measurements, 2026-12-23) and §T11 (item-5 arms, 2026-12-23) —
all measurements in this ADR trace to those sections; nothing here
invents a number.

Official (pinned versions: `sentence-transformers 6.3.0`,
`torch 2.14.1+cu126`; URLs reused verbatim from the diagnosis/spec
citations for this phase):

* sentence-transformers v6.3.0 efficiency notes — specify `torch_dtype`
  during initialization or call `model.half()`; `max_seq_length`
  truncates longer texts:
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/docs/sentence_transformer/usage/efficiency.rst>
* PyTorch v2.14.1 CUDA notes — `torch.cuda.mem_get_info` (free memory for
  the preflight):
  <https://github.com/pytorch/pytorch/blob/v2.14.1/docs/source/notes/cuda.md>

## Amendment 2026-12-29 (note) — preferred-format weight is the wizard display reference

**Status: note only (Phase 6.15 S3)** — no change to the VRAM estimate, the 192+512 reserves or `[embedding] precision` above. The preferred-format weight rule above (only the file(s) `transformers` loads count; duplicate formats never count) is also the reference for the weight the wizard displays for an installed snapshot, labelled "Weights" ([ADR-020](adr-020-catalogo-embedders-sin-default.md) / [ADR-023](adr-023-instalacion-por-etapas.md) Amendment 2026-12-29): display parity with `flow/vram.py`, never the raw directory sum.

## Amendment 2026-12-30 (status) — the 2026-12-29 note is implemented

**Status: note only** — the preferred-format weight display reference landed in Phase 6.15 (`d1657f0`, `4b69d11`). No decision changed.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
