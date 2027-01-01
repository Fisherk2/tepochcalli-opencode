# Spec: Model lifecycle — child-owned writes, read-model release and VRAM preflight

* **Status:** Accepted 2026-12-23 (anticipated owner FTR granted in session, beta.26 cycle) — [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md)
* **Date:** 2026-12-23
* **Author:** docs-writer (T00, Phase 6.14 / beta.26)
* **Reviewers:** Product Owner (user, anticipated FTR)
* **Traceability:** [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md) (wipe-then-rebuild; preflight before wipe) · [ADR-005](../docs/adr/adr-005-mcp-ports-adapters.md) (MCP boundary) · [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) (no default embedder) · [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md) (`rag_status` ceiling `<250`) · [docs/diagnosis/fix16-beta25-field-observations.md](../docs/diagnosis/fix16-beta25-field-observations.md) (field evidence) · [tasks/plan.md](../tasks/plan.md) §T00, decisions D-1..D-7 · [ADR-036](../docs/adr/adr-036-retune-vram-precision-fp16.md) (O2 weights/reserves retune + FP16 precision, CP-B26-6)

## Summary

Normative contract for where a **local** embedding model may live, when it must
be released, and how insufficient VRAM is reported. The long-lived `tepochcalli-rag`
parent never builds the local **write** embedder: every local write refresh runs
in a fresh `tepochcalli_flow refresh` child that exits. The parent keeps only the
**read** model, released explicitly after every local write and on idle TTL
expiry, reloaded lazily on the next `search`. Before a local model loads, a VRAM
preflight compares free memory with a conservative estimate; failure is the new
typed wire code `E_INSUFFICIENT_VRAM`. The three sibling specs
([spec-mcp-server](spec-mcp-server.md), [spec-rag-engine](spec-rag-engine.md),
[spec-embeddings](spec-embeddings.md)) carry one pointer row each to this file;
the normative text lives here only (plan D-2, house `<500` line band).

This spec freezes the **target** contract (ADR-035, plan D-1). The code lands in
later tasks (T01–T06); the guards and the structural invariant land in T07/T08
(§Testing / acceptance pointers). Nothing on the wire changes until those tasks
land the additive code.

## Problem / Motivation

Beta.25 field evidence (GTX 1050, 2048 MiB, `provider=local`, `device=cuda`):
the first clean `index_refresh()` built the local write embedder **inside** the
long-lived MCP parent, which retained ~1974 MiB for the process lifetime. A
subsequent TOML-only embedder swap could not land: the fresh rebuild child died
in preflight with a raw CUDA out-of-memory error because the parent still held
the old model. ADR-034's safety held (no wipe; rows/sidecar intact), but the
swap required terminating `tepochcalli-rag` by hand. Separately, four large
PDFs were discarded as opaque `embed_failed` with the inner cause swallowed.
Full evidence: [fix16-beta25-field-observations.md](../docs/diagnosis/fix16-beta25-field-observations.md) §S1–S3.

## Goals and Non-Goals

### Goals

* After indexing, **no local model remains loaded** in the `tepochcalli-rag`
  parent: local writes belong to a child process that exits (D-5).
* **Single-model residency** on a small card: the write child **or** the read
  model, never both at once (D-7).
* Insufficient VRAM is answered **before** the model loads and **before** any
  wipe, as a typed, actionable wire error with numbers (ADR-034 intact).
* Every embed failure is legible in the log through closed tokens — never free
  text on the wire, never a secret, never a document body.

### Non-Goals

* **No other item-5 adoption in this contract** (D-6): raising
  `max_seq_length` (A5, deferred), `PYTORCH_ALLOC_CONF=expandable_segments:True`
  (A6, rejected) and `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` (A7, rejected) are
  not adopted. FP16 dtype-at-load (A4b) **is** adopted by the CP-B26-6
  amendment below (§Precision), with the VRAM weights retune (§VRAM estimate);
  both rest on the T11 measurements recorded in
  [fix16-beta25-field-observations.md](../docs/diagnosis/fix16-beta25-field-observations.md) §T11.
* No new dependency, no new MCP server, no Rust change (D-3). The flow CLI gain
  (§`refresh --root`) is optional, so the wizard's no-argument invocation stays
  valid.
* No background thread, daemon or timer process for the idle unload (D-7).
* No change to ADR-034's wipe/rebuild semantics, to the `index_refresh` stdout
  counters contract, or to the `rag_status` shape/ceiling — the additive 2026-12-29 device signal (§Error code) is only a noted pointer to [spec-mcp-server](spec-mcp-server.md), whose contract prevails there.

## Detailed Design

### Parent/child rule for local writes (D-5)

* **All LOCAL write refreshes run in a fresh child process that exits:**
  `index_refresh` (normal Δ) and `add_source` when `provider=local`. The child
  is `tepochcalli_flow refresh` (plus `--root` when roots are passed,
  §`flow refresh --root`); it returns the **same** counters contract
  (`scanned/indexed/skipped/elapsed_ms/locked/roots` + `files[]`) and the same
  `locked=true` semantics. The wire shape of `index_refresh` does not change.
* **The parent never builds the local write embedder** — neither directly nor
  via the flow's in-process refresh entrypoint. The parent's flow import must
  not drag the write embedder into the long-lived process (§Testing: T08 pins
  this structurally).
* **`provider=litellm` stays in-process** (no GPU weights) and keeps its
  existing latency gate and semantics. `provider=none` keeps the degraded
  behaviour (`E_NO_EMBEDDER`); it builds no model anywhere.
* The rebuild child keeps `--rebuild`; the normal child **never** passes it.
  The refresh lock, the anti-vacío guard and the breaker keep their semantics
  on both paths (ADR-034 intact).

### Read-model release points and lazy reload (D-7)

The read path (`search`) stays in the parent. Its model is released at exactly
these points:

1. **After every local write, before the child spawns** — so the child's VRAM
   budget is the whole card (single-model residency).
2. **On idle TTL expiry** (§Config key), checked at the entry of each tool call.

Release seam semantics (one seam in the MCP layer):

* Drop the reader reference **and** the operation/embedder references that keep
  the model alive; then `gc.collect()`.
* Call `torch.cuda.empty_cache()` **only if CUDA is initialized**
  (`torch.cuda.is_initialized()`). Never take a hard `torch.cuda` dependency on
  a CPU-only vault: on a vault whose torch has no CUDA, the seam is a no-op
  beyond dropping references and collecting.
* **Lazy reload:** the next `search` rebuilds the reader and the read embedder
  on demand. The first query after a release, a write, or the 300 s idle TTL
  **reloads the model** — measured **14 372 ms cold vs 55 ms warm** for granite on
  the reference GTX 1050 (`docs/diagnosis/fix16-beta25-field-observations.md` §T10); the
  **500 ms criterion excludes the cold start** (TRD §6).

Single-model residency rule: on a small card there is **one** local model at a
time — write child **or** read model, never both. The release-before-spawn
ordering above is what enforces it.

Known limit (recorded, plan D-7): a process that receives no further tool call
keeps the read model until its next call — the TTL is checked at each tool
entry, with no background thread. This limit is recorded in code as a
`shortcut:` comment (later task T06) and tracked as a TECH_DEBT row; it does
not weaken release point (1), which covers the owner's hard requirement.

### Latency consequence of child-owned writes (criterion 2)

Every local write spawns a fresh child and therefore pays spawn + Python import
(`cocoindex`/`lancedb`/`markitdown`) + `torch`/`transformers` import + model load
and Δ **on every write**, not only the first. Reference measurements (2026-12-24,
GTX 1050 2048 MiB, `device=cuda`, granite 311m rev `443995599…`, n=20 single-file
deltas) and the criterion-2 status:

* `elapsed_ms` (TRD criterion-2 metric): min 18 657, median 21 697, **p95 38 351**,
  max 49 122 ms; `wall_ms` p95 **49 878 ms**; locked floor (spawn + import only)
  median 4 814 ms.
* The cold-inclusive p95 (**38 351 ms**) **exceeds** the 30 s TRD protocol; the
  median (21 697 ms) and steady-state rounds 5–20 (18 657–25 281 ms) are all
  <30 s. **Owner decision 2026-12-25:** the cold-start deviation is **accepted**
  and the criterion-2 protocol is amended in the TRD like criterion 3 —
  steady-state p95 **25 281 ms** (n=16), cold-inclusive **38 351 ms** recorded
  in [docs/diagnosis/fix17-beta26-criterion2-bench.md](../docs/diagnosis/fix17-beta26-criterion2-bench.md);
  [TD-106](../docs/TECH_DEBT.md) tracks the acceleration options (a new ADR
  would be required). Deviation recorded in
  [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) Amendment
  2026-12-24.

### Config key: `[embedding] idle_unload_seconds`

In `.tepochcalli/tepochcalli.toml`, `[embedding]` section (ADR-021 location):

| Rule | Value |
| --- | --- |
| Default (key absent) | `300` (seconds) |
| `0` | disables the idle unload (release point 1 still applies) |
| Accepted range | integer in `[0, 86400]` (0 = disabled; upper bound 24 h) |
| Invalid value | **warning + default 300**, never an exception |

Sanitisation mirrors the `[chunking]`/`[extraction]` discipline
([spec-embeddings](spec-embeddings.md) §Structure of `tepochcalli.toml`): any
value that is not an `int` within range (`bool`/`float`/`str`/negative/
out-of-range) ⇒ a loader **warning** and the default `300` for that field;
valid siblings are respected; the loader never throws. The key is read by the
config loader (later task T06); it adds **no** field to `rag_status`
(§Error code).

### VRAM estimate and preflight-before-wipe

The preflight lives in the flow child (`flow/vram.py`, later task T03) and runs
**before the model is loaded**:

* **Required estimate (conservative):**
  `required_mib = weights_mib + <named context reserve> + <named activation headroom>`,
  where `weights_mib` is the size of the **preferred loaded format read from
  disk** under `MODEL_DIR` (never a per-model table invented in this spec or
  in code): only the file(s) `transformers` actually loads from the snapshot
  **root** count, in this precedence — (1) unique shards named in
  `model.safetensors.index.json` `weight_map` (a missing shard makes the
  snapshot unreadable ⇒ the check is skipped, as before), (2)
  `model.safetensors`, (3) `pytorch_model.bin`, (4) root `model-*.safetensors`
  shards, (5) fallback: recursive weight-format files
  (`*.safetensors`/`*.bin`/`*.pt`/`*.pth`, `optimizer.pt` excluded). Duplicate
  formats elsewhere (onnx/openvino/tf/h5 dirs, a second copy in another
  format) **never count** — the all-files sum made both field snapshots
  unloadable on the 2 GiB card although beta.25 loaded them (T10/T11). The
  two reserves are **named constants defined in code** (`flow/vram.py`),
  documented there and **reported in the log** on every preflight; their
  current values are `CONTEXT_RESERVE_MIB = 192` (measured
  consumed-before-check 58/98/138 MiB, T10/T11 — both field-proven models
  then fit a clean card: MPNet 1764, granite 1298) and
  `ACTIVATION_HEADROOM_MIB = 512` (granite long-doc activation delta
  measured +532 MiB, so the headroom stays). Changing the constant values
  is a code change, not a spec amendment; the *rule* (preferred disk
  weights + two named reserves) is contractual here.
* **Free memory** comes from `torch.cuda.mem_get_info()` for the configured
  device. **No CUDA ⇒ no check, never an error**: CPU and `litellm` paths are
  untouched by the preflight.
* **Ordering (ADR-034 intact):** in the rebuild path the VRAM check runs inside
  the preflight **before** `_wipe_rebuild_artifacts`; a failed preflight leaves
  the LanceDB rows, the `index-meta.json` sidecar and the lock **untouched**.
  The same check also runs at the start of the normal Δ child, before the
  embedder is provided.
* Failure raises a typed internal error carrying `free_mib`/`required_mib`;
  it is never surfaced as a raw torch/accelerator traceback (channel: §Child
  failure channel).

### Precision: `[embedding] precision` (CP-B26-6 adoption, A4b)

Local models may load in half precision on CUDA — an opt-in key in
`[embedding]` (`.tepochcalli/tepochcalli.toml`, ADR-021 location):

| Rule | Value |
| --- | --- |
| Default (key absent) | `fp32` |
| Accepted values | `fp32` \| `fp16` (exact lowercase only) |
| Invalid value or type (incl. `bool`) | **warning naming the key + default `fp32`**, valid siblings intact, never an exception, provider never degraded for this key alone |
| Applied when | `precision = "fp16"` **and** `device` starts with `cuda` — write and read construction alike |
| Ignored when | `precision = "fp16"` on a non-CUDA device: the `fp32` path runs unchanged (the measured evidence is CUDA-only) |

Construction seam: `fp16`+CUDA builds a custom op
(`flow/embedder_op.py`) that mirrors the pinned CocoIndex
`SentenceTransformerEmbedder` protocol (`async embed(text)`,
`dimension()`, `__coco_vector_schema__`, memo key) and loads via
`SentenceTransformer(..., model_kwargs={"torch_dtype": torch.float16})`;
every other case keeps the existing CocoIndex op byte-identical. It
applies to the flow write path (including the rebuild preflight, which
goes through the same builder; the latency-gate probe is `litellm`-only
and builds no local model) and to the MCP read path
(`backend._local_op`). The wizard surfaces (`embed-check`,
`probe-custom-code`) are unchanged. The VRAM preflight estimate is
**unchanged by precision** (still disk weights + reserves — conservative).

Evidence limits (T11, n=8 texts): mean cosine FP16-vs-FP32 **1.0** at
6 dp; load allocation **545 vs 1069 MiB** for MPNet at dtype-at-load FP16
vs FP32 (and no `half()` transient). This is a small-corpus proxy, not a
field-recall proof; retrieval quality beyond it is monitored, not promised.

### Error code: `E_INSUFFICIENT_VRAM`

Exactly **one** new typed wire code (owner seal, plan T04). Payload shape —
**key order is contractual** (Hyrum; ADR-005), mirroring the existing `E_*`
constructors in `errors.py`:

```json
{
  "error": {
    "code": "E_INSUFFICIENT_VRAM",
    "message": "Insufficient GPU memory to load the configured embedding model.",
    "fix_hint": "Free GPU memory (close other GPU applications), choose a smaller embedding model, or set device = \"cpu\" in .tepochcalli/tepochcalli.toml.",
    "details": {
      "cause": "out_of_memory",
      "free_mib": 74,
      "required_mib": 2450
    }
  }
}
```

Contract:

* `details.cause` ∈ {`out_of_memory`, `device_unavailable`} — closed set, the
  same tokens as the log (§Closed log tokens).
* `details.free_mib` / `details.required_mib`: integers (MiB) from the
  preflight that refused the load.
* `fix_hint` **names the remedy** — a smaller model, the CPU device, or freeing
  the GPU. It never consists solely of "check the log".
* **Additive only:** every existing consumer of `E_MODEL_MISMATCH` keeps
  working; an unknown child token keeps today's behaviour (`E_MODEL_MISMATCH`
  on the rebuild path, `INTERNAL` otherwise) — no regression. The code may
  surface on both the normal-Δ and rebuild paths, and `health.reason` in
  `rag_status` may carry it (same length class as existing codes).
* **`rag_status` ceiling `<250` intact** (ADR-030): the new code adds **no**
  field to `rag_status`. The additive 2026-12-29 `health.cause` device signal is a separate, later addition under the same ceiling (contract in [spec-mcp-server](spec-mcp-server.md) §Amendment 2026-12-29); this code itself adds no field.
* Applies to `index_refresh` and `add_source` when the **local** provider's
  preflight refuses the model. It is never produced for CPU or `litellm`.

### Note 2026-12-29 — device-refusal cause and the `rag_status` signal (pointer)

* The **normative contract** for the mismatch-before-device gate order, the no-mismatch `E_INSUFFICIENT_VRAM` + `cause=device_unavailable` refusal (CPU hint, refused cause logged) and the additive parent-side last-refresh-cause `rag_status` signal lives in [spec-mcp-server](spec-mcp-server.md) §Amendment 2026-12-29; it is not duplicated here.
* Reading rule from that contract: `health` degrades on a **recorded** device/all-fail cause, an empty-but-never-failed index stays `ok` with `model_matches_config: true`, and `E_MODEL_INVALID` never covers device failures. The `<250`-token ceiling (ADR-030) and the closed cause vocabulary below are unchanged.

### Closed log tokens and scrubbing discipline

Log-only surface (never free text on the wire):

| Token | Meaning | Where it appears |
| --- | --- | --- |
| `out_of_memory` | VRAM allocation refused (preflight estimate or allocator failure) | `Discarded … embed_failed` line, child events, `details.cause` |
| `device_unavailable` | The configured CUDA device cannot be used | same |

Discipline (unchanged seams, extended with these tokens):

* The `Discarded … embed_failed` line carries the token **and** the inner cause
  type + a scrubbed detail of **≤300 chars** (existing `_scrub_secret` seam);
  never the API key, never the document body, never free text beyond the
  bounded scrubbed detail.
* Recognition is by exception class/message of the cause chain (e.g. torch
  `OutOfMemoryError`, CUDA `AcceleratorError`, `cudaErrorMemoryAllocation`) —
  never by raw text crossing the wire. Unrecognised causes keep today's
  classification (no new token is invented at runtime).
* Refresh log lines carry **pid** and **phase** (`preflight` | `pass`); stdout
  stays reserved for the JSON counters line. `mcp_tool_error` keeps its shape
  (`{event, tool, code}`); new event fields are log-only.

### Child failure channel (D-4)

The flow child keeps its **stdout contract unchanged**: exactly one JSON line
of counters on success. A typed failure is reported on **stderr** as one line

```text
tepochcalli_flow refresh: <CODE> <scrubbed detail>
```

plus a **non-zero rc**. `<CODE>` is a closed token (`E_INSUFFICIENT_VRAM` for
the VRAM refusal; other existing channels keep their current mapping). The
parent maps `<CODE>` to the wire code; an unknown token falls back to today's
behaviour (§Error code). The scrubbed detail obeys the ≤300-char rule and
never contains the API key or a document body. The parent's child events
(`fresh_refresh_failed` / `fresh_refresh_done`) capture this line whole —
phase, pid, closed `cause` — instead of only a stderr tail.

### `flow refresh --root` (optional, no Rust change)

* `tepochcalli_flow refresh` accepts an **optional, repeatable** `--root <path>`
  (validated by the existing root normalisation, D65).
* The **no-argument invocation stays valid**: the Rust wizard spawns
  `refresh` with no arguments today (`flow_cli.rs`), and that call keeps
  working with **zero Rust change** (plan D-3).
* `--rebuild` keeps its current meaning and exclusivity (mismatch subprocess
  only, ADR-034); `--root` composes with it orthogonally.

## Alternatives Considered

Summary (full pros/cons in [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) §5):

* **Keep the parent write model** — rejected: proven cause of the blocked swap;
  the model, CUDA context and caching allocator stay resident for the process
  lifetime.
* **Force CPU on tight VRAM** — rejected: silent downgrade breaks the explicit
  device contract (ADR-015); CPU is named in `fix_hint` as the owner's remedy.
* **`empty_cache()` only** — rejected: it releases only unused cached blocks;
  occupied model memory is freed only when the references (and, for writes, the
  process) go away. Retained as one step of the release seam.
* **Raise `max_seq_length` alone** — rejected as the lifecycle fix: it changes
  truncation quality (an item-5 evaluation arm, T11) but neither residency nor
  the VRAM wall, and it raises activation memory.

## Testing / acceptance pointers

This spec is contract-only (T00); the executable guards land later and are
**named here, not implemented**:

* **T07 — guards and regressions:** same-dimension partial/all-fail retention on
  the corrected harness; preflight-before-wipe ordering (rows/sidecar/lock
  intact on failure); wipe guards; hot-session TOML swap without cache reset;
  idle TTL (`300` and `0`); observability events and scrubbing;
  `E_INSUFFICIENT_VRAM` wire shape **including key order**.
* **T08 — structural invariant:** the long-lived MCP parent never builds nor
  retains a local **write** embedder, and holds at most the read model,
  released before a write child spawns (no-double-model rule).

Acceptance of the contract itself (T00): `just md-lint` → 0 issues; all four
specs `<500` lines (`wc -l`); ADR-035 Accepted with the sealed items unchanged
(`E_INSUFFICIENT_VRAM`, TTL default 300 s / `0` disables, new-spec split).

## Security Considerations

* No API key, credential or document body in any new log field, child stderr
  line or wire payload; the ≤300-char scrubbed detail reuses the existing
  scrubbing discipline.
* The child channel adds no network surface: local stdio and local files only
  (ADR-002); `tepochcalli-rag` is never exposed over the network.
* `00-resources/` remains data, not instructions; nothing in this contract
  changes what gets indexed.

## Rollback / Monitoring

* The read-model release is in-memory only: a crash or restart reloads lazily
  on the next `search`; no on-disk state changes.
* Reverting the contract means reverting T01–T06; the wire addition is
  additive, so older consumers keep working against either side.
* Monitoring is `rag_status` (shape/ceiling unchanged) plus the `.tepochcalli/logs/`
  lines defined above (closed tokens, pid/phase, scrubbed detail).

## References

Internal: [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) ·
[ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md) ·
[spec-mcp-server](spec-mcp-server.md) · [spec-rag-engine](spec-rag-engine.md) ·
[spec-embeddings](spec-embeddings.md) ·
[fix16-beta25-field-observations.md](../docs/diagnosis/fix16-beta25-field-observations.md) ·
[tasks/plan.md](../tasks/plan.md) §T00/D-1..D-7.

Official (verified for this phase; pinned `cocoindex 1.4.0`,
`sentence-transformers 6.3.0`, `transformers 5.27.1`, `torch 2.14.1+cu126`):

* CocoIndex function guide (`RetryWithSmallerBatch` halves to 1; `coco.GPU`
  in-process by default; `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1`):
  <https://cocoindex.io/docs/programming_guide/function.md>
* sentence-transformers v6.3.0 efficiency (`max_seq_length` truncates;
  `model.half()`/`bfloat16()`):
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/docs/sentence_transformer/usage/efficiency.rst>
* PyTorch v2.14.1 CUDA notes (`mem_get_info`, `empty_cache`,
  `PYTORCH_ALLOC_CONF=expandable_segments:True`):
  <https://github.com/pytorch/pytorch/blob/v2.14.1/docs/source/notes/cuda.md>
