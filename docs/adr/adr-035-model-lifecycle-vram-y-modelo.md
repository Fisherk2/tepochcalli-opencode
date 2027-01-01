# ADR-035: Local models live in a child on writes, are released on reads, and VRAM is preflighted

* **Status:** Accepted — anticipated owner FTR granted in session, 2026-12-23 (beta.26 cycle)
* **Date:** 2026-12-23
* **Decision Makers:** Fisherk2 (owner; anticipated FTR and seals); subagent (drafting)
* **Consulted:** [ADR-034](adr-034-model-swap-wipe-rebuild.md) (wipe-then-rebuild;
  preflight before wipe) · [ADR-005](adr-005-mcp-ports-adapters.md) (MCP boundary,
  additive wire) · [ADR-020](adr-020-catalogo-embedders-sin-default.md) (no default
  embedder) · [ADR-023](adr-023-instalacion-por-etapas.md) (`MODEL_DIR`) ·
  [ADR-030](adr-030-techo-rag-status-extraction.md) (`rag_status` ceiling `<250`) ·
  [docs/diagnosis/beta25-field-observations.md](../diagnosis/beta25-field-observations.md)
  (beta.25 field evidence, 2026-12-23) · [tasks/plan.md](../../tasks/plan.md) §T00
  and decisions D-1..D-7 (Phase 6.14, beta.26)
* **Informed:** maintainers of the flow (`tepochcalli_flow`), the MCP server
  (`tepochcalli-rag`) and the Rust wizard; users on small local-GPU cards
* **Traceability:** owner seals 2026-12-23 — scope W1–W7 complete; the single new
  typed wire code is `E_INSUFFICIENT_VRAM`; `[embedding] idle_unload_seconds`
  default 300 s (`0` disables); contract-first split into a new spec file
  ([specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md)); branch
  `release/v0.1.0`, no push/tag/Release/PyPI. Normative contract:
  [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md)

## 1. Context and Problem Statement

The beta.25 field log (GTX 1050, 2048 MiB, `provider=local`, `device=cuda`) proves
two distinct failures, both hidden by opaque reporting:

* **S2 — a hot-session swap cannot land (proven).** The first clean
  `index_refresh()` ran the local write embedder **in the long-lived MCP parent**,
  which kept ~1974 MiB of VRAM for the process lifetime (model, CUDA context and
  the PyTorch caching allocator; `nvidia-smi` evidence). After a TOML-only swap
  (`config embedder`), the fresh rebuild child died in its embedder preflight with
  a raw CUDA out-of-memory error before any wipe — ADR-034's data-safety boundary
  held (rows and sidecar intact), but the swap could never complete without
  terminating the `tepochcalli-rag` process by hand. The parent can additionally
  hold a **second** live model on the read path (`search`), impossible to coexist
  with a write model on a 2 GiB card.
* **S1 — large documents fail with an opaque `embed_failed` (inner cause
  inferred).** Four large PDFs were discarded with no cause on the wire or in the
  log: the embed-phase wrapper swallows the inner exception and the closed-cause
  classifier has no out-of-memory/device branch. CUDA allocation failure inside
  the embed is the most likely candidate; it is not proven by the log as-is.

Forcing the issue: on small local-GPU setups the product is broken (a swap cannot
land; large documents are not indexed) while data integrity is safe. The fix must
respect the frozen boundaries: ADR-034 (never wipe before a passing preflight),
the additive MCP wire (ADR-005), the `rag_status` ceiling `<250` (ADR-030), and
no new dependency, MCP server or Rust change (plan D-3).

## 2. Decision Drivers

* **The long-lived parent must never hold the local write model** (owner hard
  requirement, echoed in D-5/D-7): after indexing, the model must not remain
  loaded in `tepochcalli-rag`; a fresh child that exits releases its VRAM by
  construction.
* **Single-model residency on a small card:** at any moment there is one local
  model — the write child **or** the read model, never both (D-7).
* **ADR-034 stays intact:** the VRAM preflight runs **before** the wipe; a failed
  preflight leaves rows, sidecar and lock untouched. The same preflight guards
  the normal delta child before it loads the model.
* **Additive wire only:** exactly one new typed code, `E_INSUFFICIENT_VRAM`;
  every existing consumer of `E_MODEL_MISMATCH` keeps working; the
  `index_refresh` stdout counters contract is unchanged; no new `rag_status`
  field (ceiling `<250` intact).
* **No free text on the wire, no secrets in the log:** failures cross processes
  as closed tokens; log detail is scrubbed and bounded (≤300 chars); the API key
  and document bodies never appear (D-4).
* **No new dependency, no new MCP server, no Rust change** (D-3): the levers are
  the pinned ones — CocoIndex 1.4.0 batching/runner, sentence-transformers
  6.3.0 precision/length controls, torch 2.14.1+cu126 allocator queries. The
  flow CLI `refresh` gains only an **optional** `--root`, so the wizard's
  no-argument invocation stays valid.
* **Item-5 arms are measurements, not silent adoption** (D-6): fp16 for MPNet,
  raising `max_seq_length`, `expandable_segments` and
  `COCOINDEX_RUN_GPU_IN_SUBPROCESS` are evaluated later (T11); adoption needs a
  new ADR / owner decision at CP-B26-6 **before** any code adopts them.

## 3. Considered Options

* **Option A (chosen, part 1):** Child-owned local writes — every **local** write
  refresh (`index_refresh` normal Δ and `add_source` with `provider=local`) runs
  in a fresh `tepochcalli_flow refresh` child that exits; the parent never builds
  the local write embedder. `provider=litellm` stays in-process (no GPU weights).
* **Option B (chosen, part 2):** Explicit read-model release — drop the reader and
  operation references, `gc.collect()`, `torch.cuda.empty_cache()` only if CUDA
  is initialized; release after every local write (before the child spawns) and
  on idle TTL expiry (`[embedding] idle_unload_seconds`, default 300 s, `0`
  disables); lazy reload on the next `search`. No background thread (D-7).
* **Option C (chosen, part 3):** VRAM preflight + typed failure — in the child,
  before the model loads, compare free VRAM against a conservative estimate
  (snapshot weights read from disk + named context reserve + named activation
  headroom, constants named in code and reported in the log); failure surfaces
  as the new wire code `E_INSUFFICIENT_VRAM` with a closed `details.cause` and
  free/required MiB. No CUDA ⇒ no check, never an error.
* **Observability (chosen, part 4):** the swallowed inner cause becomes legible —
  closed log tokens (`out_of_memory`, `device_unavailable`), the child failure
  channel of D-4 (stdout keeps its one JSON counters line; typed failure as
  `tepochcalli_flow refresh: <CODE> <scrubbed detail>` on stderr + non-zero rc),
  pid/phase on refresh log lines. Log-only; never free text on the wire.
* **Option D:** Keep the parent write model (status quo) and document the manual
  workaround (terminate `tepochcalli-rag` or restart `opencode serve`).
* **Option E:** Force CPU whenever VRAM is tight (silent or preflight-driven
  device downgrade).
* **Option F:** `empty_cache()` only — keep in-parent writes, add cache release
  around them.
* **Option G:** Raise `max_seq_length` alone (and/or adopt fp16/allocator arms)
  without changing where the model lives.

## 4. Decision Outcome

**Chosen option:** A+B+C+observability (plan D-3..D-7), by owner order with
anticipated FTR, 2026-12-23. The normative detail lives in
[specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md); this ADR
records why, and the sections below bind the consequences.

1. **Write residency (A).** All local write refreshes run in a fresh child that
   exits; the parent never builds the local write embedder.
   `provider=litellm` stays in-process. The rebuild child keeps `--rebuild`; the
   normal child never passes it (ADR-034 behaviour unchanged).
2. **Read residency (B).** The parent keeps the **read** model only. It is
   released after every local write (before the child spawns) and on idle TTL
   expiry, and reloaded lazily on the next `search`. Single-model residency: the
   write child **or** the read model, never both on a small card.
3. **VRAM preflight (C).** Before the model loads — in the rebuild preflight
   **before** the wipe (ADR-034 intact) and at the start of the normal delta
   child — free VRAM is compared with the conservative estimate. Insufficient
   VRAM fails typed (`E_INSUFFICIENT_VRAM`), never as a raw torch error, and
   never after a wipe. No CUDA (CPU/`litellm`) ⇒ no check, never an error.
4. **Observability.** Exactly one new wire code, `E_INSUFFICIENT_VRAM`
   (additive; shape and key order frozen in the spec). The remaining tokens are
   **log-only** and closed. The child failure channel is D-4: stdout contract
   unchanged (one JSON counters line); typed failure on stderr as
   `tepochcalli_flow refresh: <CODE> <scrubbed detail>` plus a non-zero rc; the
   parent maps `<CODE>` to the wire code.
5. **No Rust change.** `flow refresh --root` is optional and repeatable; the
   no-argument invocation the wizard uses stays valid (later task).
6. **Item-5 arms deferred (D-6).** fp16, raised `max_seq_length`,
   `expandable_segments`, `COCOINDEX_RUN_GPU_IN_SUBPROCESS`: measured later
   (T11); adoption requires a new ADR and an owner decision at CP-B26-6. This
   decision adopts none of them.

### 4.1 Confirmation

* A same-dimension hot-session swap completes without restarting OpenCode: the
  parent holds no write model at any point, the rebuild child preflights VRAM,
  and the index ends with only configured-model rows (or honestly empty, per
  ADR-034).
* `nvidia-smi` after any local write shows the write child's VRAM gone with the
  child; the parent's read model is released before the child spawns.
* A model that does not fit answers `E_INSUFFICIENT_VRAM` with
  `free_mib`/`required_mib` and an actionable `fix_hint`; rows, sidecar and lock
  are untouched (preflight precedes the wipe).
* Every discarded file carries a closed cause token in the log; no API key, no
  document body and no free text cross the wire.
* `rag_status` shape and `<250` ceiling unchanged; `E_MODEL_MISMATCH` consumers
  unaffected; the wizard's no-argument `refresh` invocation still works.

## 5. Pros and Cons of the Options

### Option A — Child-owned local writes

* ✅ **Pros:** process exit is the only reliable release — VRAM (weights, CUDA
  context, caching allocator) returns to the card with the child, which is
  exactly what the beta.25 evidence demands; reuses the existing fresh-refresh
  subprocess seam and counters contract; the parent's failure becomes a typed
  child outcome instead of an in-process traceback.
* ⚠️ **Cons:** a cold model load per write refresh (first-write latency grows);
  the read model must be released/reloaded around writes.
* ⚖️ **Neutral:** `add_source` with a local provider gains a process spawn; the
  API path is untouched.

### Option B — Explicit read-model release + idle TTL

* ✅ **Pros:** enforces single-model residency on small cards; the owner's hard
  requirement ("after indexing the model must not remain loaded") is met by
  releasing before the write child spawns; lazy reload keeps `search` correct.
* ⚠️ **Cons:** the first `search` after a release/write is cold (documented
  tradeoff; warm benchmarks already exclude cold start).
* ⚖️ **Neutral:** no background thread — TTL is checked at each tool entry
  (recorded limit, §6).

### Option C — VRAM preflight + `E_INSUFFICIENT_VRAM`

* ✅ **Pros:** answers *before* the model loads and *before* any wipe, with
  numbers (free/required MiB) and a remedy in `fix_hint`; replaces the opaque
  `AcceleratorError`/`E_MODEL_MISMATCH` outcome with an actionable typed code.
* ⚠️ **Cons:** the estimate is conservative by design — a borderline card may
  refuse a model that would barely have fit (named constants, reported in the
  log, tunable in code later).
* ⚖️ **Neutral:** one additive wire code; `rag_status` gains no field.

### Observability — closed tokens + D-4 child channel

* ✅ **Pros:** the swallowed inner cause becomes legible (token + scrubbed
  detail ≤300) without leaking secrets or bodies; the stderr token line keeps
  stdout's JSON contract byte-stable.
* ⚠️ **Cons:** log volume grows slightly (pid/phase per refresh line).
* ⚖️ **Neutral:** log-only surface; the wire gains only the one typed code.

### Option D — Keep the parent write model

* ✅ **Pros:** zero change; warm writes.
* ⚠️ **Cons:** **rejected** — it is the proven cause of S2: strong references in
  the CocoIndex environment plus the caching allocator keep ~1974 MiB resident
  for the process lifetime, and the only remedy is killing the server by hand.
  Closing the OpenCode session demonstrably does not release it.
* ⚖️ **Neutral:** none — rejected on field evidence.

### Option E — Force CPU on tight VRAM

* ✅ **Pros:** indexing would complete on tiny cards.
* ⚠️ **Cons:** **rejected** — silent or automatic downgrade violates the
  explicit-device contract (ADR-015) and the "CPU fallback must be explicit/
  degraded, never silent" diagnosis rule; a 311M-class model on CPU likely
  misses `search` <500 ms and the Δ <30 s criteria, so the user would trade a
  loud failure for a silently unusable RAG. `E_INSUFFICIENT_VRAM`'s `fix_hint`
  names CPU as the owner's explicit remedy instead.
* ⚖️ **Neutral:** none.

### Option F — `empty_cache()` only

* ✅ **Pros:** one line; frees **unused** cached blocks.
* ⚠️ **Cons:** **rejected** — `empty_cache` releases only unoccupied cache; the
  model's tensors stay allocated while references live, and occupied memory
  cannot be freed by it (torch `notes/cuda.md`). With the write model retained
  in the parent's environment, the cache call frees nothing that matters.
* ⚖️ **Neutral:** retained only as a step inside B's release seam, after the
  references are dropped.

### Option G — Raise `max_seq_length` alone

* ✅ **Pros:** addresses MPNet's `max_seq_length: 128` truncation (~2/3 of each
  ~400-token chunk silently dropped — a real quality risk).
* ⚠️ **Cons:** **rejected as the fix for S1/S2** — it changes neither where the
  model lives nor the VRAM wall, and raising the limit *increases* activation
  memory. It is a quality arm for the item-5 evaluation (T11), gated by recall
  measurement and a CP-B26-6 decision, not a lifecycle fix.
* ⚖️ **Neutral:** may still be adopted later, under its own ADR.

## 6. Consequences

* ✅ **Positives:** a model swap lands in a hot session on a 2 GiB card; after
  indexing, no local model remains loaded in the parent; insufficient VRAM is a
  typed, actionable answer with numbers instead of an opaque traceback; the
  inner cause of `embed_failed` is legible in the log (closed token + scrubbed
  detail ≤300, never the key or the body).
* ✅ The stdout counters contract of the flow child is unchanged (one JSON line);
  failures travel on the D-4 stderr token channel with a non-zero rc.
* ⚠️ **Negatives / Risks:** the first `search` after a write or an idle unload
  is cold (model reload) and may exceed 500 ms — documented; the warm benchmark
  already excludes cold start. The VRAM estimate is conservative: constants are
  named in code (`flow/vram.py`, later task) and logged, never a per-model table
  invented in the spec.
* ⚠️ **Known limit (D-7):** an idle process keeps the read model until its next
  tool call — the TTL is checked at tool entry, with no background thread. This
  is recorded as a `shortcut:` comment in the code (later task) and a TECH_DEBT
  row; the hard requirement is covered by the release after every local write.
* ⚖️ **Neutral / Paradigm Shifts:** `litellm` stays in-process (no GPU weights);
  no new dependency, no new MCP server, no Rust change — the optional
  `--root` keeps the wizard's no-argument invocation valid. ADR-034 is
  untouched in substance: the VRAM preflight is an additional gate *before* its
  existing embedder preflight and wipe. Item-5 arms (fp16, raised
  `max_seq_length`, `expandable_segments`, `COCOINDEX_RUN_GPU_IN_SUBPROCESS`)
  are evaluated later; adoption needs a new ADR/owner decision (D-6).

## 7. Related Decisions

* [ADR-034](adr-034-model-swap-wipe-rebuild.md) — wipe-then-rebuild; this ADR
  adds the VRAM gate **before** its preflight/wipe and does not amend it.
* [ADR-005](adr-005-mcp-ports-adapters.md) — MCP boundary; the single new code
  is additive and the tool contracts/shapes otherwise unchanged.
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — no default embedder;
  `E_MODEL_MISMATCH` still protects the crossing until refresh.
* [ADR-023](adr-023-instalacion-por-etapas.md) — `MODEL_DIR`; the estimate reads
  the snapshot weights from disk under it.
* [ADR-030](adr-030-techo-rag-status-extraction.md) — `rag_status` ceiling
  `<250` intact; no new field.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — explicit device; CPU is
  a remedy the user chooses, never an automatic downgrade.
* [specs/spec-model-lifecycle.md](../../specs/spec-model-lifecycle.md) —
  normative contract (this ADR's companion) ·
  [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md),
  [specs/spec-rag-engine.md](../../specs/spec-rag-engine.md),
  [specs/spec-embeddings.md](../../specs/spec-embeddings.md) — pointer rows only.

## 8. Compliance and Review

* **Success metrics:** the §4.1 confirmation checks pass in the implementation
  tasks (T01–T08 per [tasks/plan.md](../../tasks/plan.md)); the beta.25 field
  scenario (2 GiB card, hot-session swap, large PDFs) ends with a completed swap
  or a typed `E_INSUFFICIENT_VRAM` — never an opaque `embed_failed` or a
  hand-killed server; `just quality` green per touched layer.
* **Next review date:** at the close of Phase 6.14 (beta.26), after the T11
  item-5 measurements and the CP-B26-6 verdict.
* **Revisit triggers:** the pinned CocoIndex gains a model unload/close API;
  measured evidence that the in-process GPU runner with a bounded batch fits
  the small-card envelope; or adoption of any item-5 arm (each needs its own
  ADR).

## References

Official sources verified for this phase (pinned versions: `cocoindex 1.4.0`,
`sentence-transformers 6.3.0`, `transformers 5.27.1`, `torch 2.14.1+cu126`):

* CocoIndex function guide — batching, `RetryWithSmallerBatch` halving to size
  1, `coco.GPU` running **in-process by default**,
  `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` for subprocess isolation:
  <https://cocoindex.io/docs/programming_guide/function.md>
* CocoIndex context and multiple-environments guides:
  <https://cocoindex.io/docs/programming_guide/context.md> ·
  <https://cocoindex.io/docs/advanced_topics/multiple_environments.md>
* sentence-transformers v6.3.0 efficiency notes — `max_seq_length` truncates
  longer texts; `model.half()` / `bfloat16` precision controls:
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/docs/sentence_transformer/usage/efficiency.rst> ·
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/skills/train-sentence-transformers/references/troubleshooting.md>
* PyTorch v2.14.1 CUDA notes — caching allocator, `torch.cuda.empty_cache()`
  (releases only unused cached memory), `torch.cuda.mem_get_info`,
  `PYTORCH_ALLOC_CONF=expandable_segments:True`:
  <https://github.com/pytorch/pytorch/blob/v2.14.1/docs/source/notes/cuda.md>
* Field evidence: [docs/diagnosis/beta25-field-observations.md](../diagnosis/beta25-field-observations.md).

## Amendment 2026-12-24 (Accepted) — criterion-2 child-seam measurement

**Accepted** (owner order 2026-12-24: "P0 bloqueante: medir y enmendar"). The Cons
bullet of §5 ("a cold model load per write refresh (first-write latency grows)") is
corrected here: with child-owned writes **every local write** pays a fresh
`tepochcalli_flow refresh` child and its cold model load, not only the first one.

Measured on the reference machine (GTX 1050, 2048 MiB, `device=cuda`, venv `cu126`
extra per ADR-027; model `ibm-granite/granite-embedding-311m-multilingual-r2` rev
`44399559930365213510b1ee2eb15ded83374f0e`; vault under `/tmp/opencode`, 10 seed
`.md` notes ~1 KiB, minimal snapshot copy, `latency_gate=False`), n=20 single-file
deltas through the real helper `_run_normal_refresh_subprocess`
([tests/benchmarks/bench_child_seam_beta26.py](../../tests/benchmarks/bench_child_seam_beta26.py),
commit `41250c0`, recipe `just bench-child-seam`):

* **Protocol metric `elapsed_ms`** (child report): min 18 657, median 21 697,
  **p95 38 351**, max 49 122 ms.
* **User-visible `wall_ms`** (spawn + import + load + Δ): min 24 855.6, median
  28 258.7, **p95 49 877.8**, max 56 649.2 ms.
* **Locked floor** (parent holds `refresh.lock`; spawn + import only, 5 runs): min
  4 721.9, median 4 813.7, p95 4 861.1 ms, all `locked=True`.
* **Initial build** (10 notes, not counted): `elapsed_ms` 88 791.
* **Steady state** (rounds 5–20, 16 runs): 18 657–25 281 ms, all <30 s.

**Verdict:** the cold-inclusive n=20 p95 **fails** the 30 000 ms criterion-2
protocol (38 351 ms); the median passes (21 697 ms) and every steady-state round is
below 30 s. Profiling shows no safe in-architecture acceleration closes the ~8.4 s
gap: the child pays `cocoindex` + `lancedb` + `markitdown` import (the floor) and,
inside `elapsed_ms`, `torch` + `transformers` import, model load and Δ on a fresh
process per write. Architectural options remain outside this amendment (owner
decision): a warm writer process (reopens D-7 single residency), an `fp16` default
for `[embedding] precision` (ADR-036 default is `fp32`), or a lighter embedder
path; the alternative is to formalise the cold-start deviation in the TRD protocol.

Record: [docs/diagnosis/beta26-criterion2-bench.md](../diagnosis/beta26-criterion2-bench.md) ·
debt [TD-106](../TECH_DEBT.md).

**Owner decision 2026-12-25 — cold-start deviation accepted.** The criterion-2
protocol is amended in [docs/TRD.md](../TRD.md) §6.1 like criterion 3: the cold
start is excluded from the p95 budget, steady-state rounds 5–20 (n=16) p95
**25 281 ms**; the cold-inclusive numbers (n=20 p95 38 351 ms) stay in the
diagnosis record. In-architecture acceleration is insufficient — the locked floor
(spawn + import) median is 4 814 ms plus the per-write `torch`/`transformers`
import + model load + Δ — so architectural alternatives need a new ADR; TD-106
remains open for them.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
