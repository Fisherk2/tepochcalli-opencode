# tasks/plan.md — beta.26

## Phase 6.14 (beta.26) — Model lifecycle, hot-session swap and observable failures (beta.25 field)

> **Source:** [`docs/diagnosis/beta25-field-observations.md`](../docs/diagnosis/beta25-field-observations.md) (266 lines) and the
> phase row **6.14** in [`docs/WORKFLOW.md`](../docs/WORKFLOW.md) §1/§2/§3 (commits `603743b`, `ff8240e`, `22009e5`).
>
> **Owner seals (2026-12-23, this session):** (1) scope **W1–W7 complete**; (2) the new typed code is
> **`E_INSUFFICIENT_VRAM`**; (3) the item-5 evaluation is **complete** (MPNet fp16 + truncation quality +
> granite precision guards), not only the safe subset; (4) the plan lands on **`release/v0.1.0`**, no push,
> no tag, no Release, no PyPI.
>
> This plan **does not authorise execution**: it decomposes, orders and verifies. Execution stays blocked at
> **CP-B26-1** (owner FTR on ADR-035 + the contract text), **CP-B26-6** (the GPU must be free and the
> item-5 verdict needs a decision) and **CP-B26-7** (CHANGELOG authorisation, no push/tag/Release/PyPI).
> The executable list lives in [`tasks/todo.md`](todo.md).

### §0 — Verified data (reconnaissance of 2026-12-23, read-only)

| Piece | Datum | Consequence in the plan |
| --- | --- | --- |
| `specs/spec-mcp-server.md` | 477 lines | `<500` band ⇒ the new contract text goes to a **new** spec (D-2), not to this file; `wc -l` gate |
| `specs/spec-rag-engine.md` | 464 lines | `<500` band ⇒ pointer only (D-2) |
| `specs/spec-embeddings.md` | 489 lines | `<500` band ⇒ pointer only (D-2) |
| `mcp/tepochcalli_mcp/server.py` | 1212 lines | `>1000` band ⇒ **mandatory** extraction: the refresh/child seam leaves this file (T05) |
| `flow/tepochcalli_flow/app.py` | 886 lines | `701–1000` band (warning) ⇒ new module `flow/vram.py`, punctural edits only |
| `flow/tepochcalli_flow/app_chunks.py` | 525 lines | `501–700` band ⇒ punctural only (the `_EmbedPhaseError` wrap) |
| `flow/tepochcalli_flow/config.py` | 834 lines | `701–1000` band ⇒ the `idle_unload_seconds` key is punctural; the loader rule mirrors `[chunking]`/`[extraction]` |
| `flow/tepochcalli_flow/__main__.py` | 629 lines | `501–700` band ⇒ `--root` + the typed failure line are punctural |
| `mcp/tepochcalli_mcp/errors.py` | 413 lines | `<500` ⇒ `E_INSUFFICIENT_VRAM` may live here (one constructor + one `Final`) |
| `mcp/tepochcalli_mcp/backend.py` / `embedder.py` | 344 / 439 lines | `<500` ⇒ the lifecycle seam (release + TTL) fits here |
| `crates/.../application/flow_cli.rs` | spawns `["-m","tepochcalli_flow","refresh"]` (lines 199, 221, 389) | **no Rust change**: a new optional CLI flag keeps the no-arg invocation valid (D-3) |
| `tests/fixtures/golden_vault/` | `articulo_dorado.pdf`, `nota_dorada.md`, `transcripcion_dorada.txt` | corpus of the truncation-quality arm (T11) |
| GPU / process | GTX 1050 2048 MiB, CC 6.1; PID 15088 holds **1974 MiB** (`tepochcalli_mcp`, parent `opencode serve --service` PID 8017) | **CP-B26-6 is blocked until the owner frees it** (terminate the PID or restart the service) |
| Pinned libs | `cocoindex 1.4.0`, `sentence-transformers 6.3.0`, `transformers 5.27.1`, `torch 2.14.1+cu126` | every claim below is pinned to these versions |
| Official sources | CocoIndex `function.md` (`RetryWithSmallerBatch` halves to 1, `coco.GPU` runs **in-process** by default, `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` isolates VRAM), ST v6.3.0 (`max_seq_length` **truncates**; `model.half()`/`bfloat16()`), torch (`mem_get_info`, `PYTORCH_ALLOC_CONF=expandable_segments:True`) | no reinvention: the levers already exist (D-3) |

### Plan decisions (frozen by this plan, not by a subagent)

* **D-1 — Contract first.** ADR-035 is authored **Proposed** plus the spec text **before** any code
  (`SPEC.md` §Boundaries: *specs before code*; `AGENTS.md` §Delegation: *freeze the MCP contract first*).
  The W6 slot becomes the **acceptance and closure** of the contract, not its authoring.
* **D-2 — The new contract lives in a new spec.** The three specs sit at 477/464/489 lines: appending the
  amendment would cross the `<500` band (CODE_STYLE §Line thresholds). The contract text goes to
  **`specs/spec-model-lifecycle.md`**; the three specs keep a pointer row and stay `<500`.
* **D-3 — No new dependency, no new MCP server, no Rust change.** The levers are the pinned ones
  (torch allocator, CocoIndex runner/batching, ST precision). `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` and
  `PYTORCH_ALLOC_CONF=expandable_segments:True` are **evaluated** (T11), not adopted silently (D-6).
* **D-4 — The child failure channel is a closed token, not free text.** The child keeps its stdout
  contract (one JSON line of counters) and reports a typed failure as
  `tepochcalli_flow refresh: <CODE> <scrubbed detail>` on stderr plus a non-zero rc; the parent maps
  `<CODE>` to the wire code. Symmetric with the existing `_first_embed_failed_cause` seam.
* **D-5 — The write path moves to a child; the read path stays in the parent.** All **local** write
  refreshes (`index_refresh` normal Δ and `add_source` with `provider=local`) run in a fresh child that
  exits; the parent never builds the local write embedder. The API (`litellm`) path stays in-process
  (no GPU weights). The read path stays in the parent, with an explicit release + TTL (T06).
* **D-6 — The item-5 arms produce measurements and a verdict, not silent code.** fp16 for MPNet, raising
  `max_seq_length`, `expandable_segments` and the GPU-subprocess runner are **arms of an evaluation**
  (T11) whose adoption is an owner decision at **CP-B26-6** (each adoption is a contract change ⇒ ADR).
* **D-7 — The read-model release is explicit, not a background thread.** Release after every local write
  (the owner's hard requirement: *after indexing the model must not remain loaded*), lazy reload on the
  next `search`, plus an idle TTL (`[embedding] idle_unload_seconds`, default **300 s**, `0` disables)
  checked at the entry of each tool call. Known limit: a process that never receives another call keeps
  the model until its next call — recorded as a `shortcut:` comment in the code and as a TECH_DEBT row.

### Dependency graph and parallelisms

```mermaid
graph TB
    T00["T00 contract: ADR-035 Proposed + spec-model-lifecycle.md"]
    T01["T01 W1 flow observability<br/>cause chain + closed tokens + pid/phase"]
    T02["T02 W1 MCP observability<br/>child event + postcheck fix"]
    T03["T03 W2 flow VRAM preflight<br/>flow/vram.py"]
    T04["T04 W2 MCP E_INSUFFICIENT_VRAM<br/>+ child token channel"]
    T05["T05 W3 child-owned local writes<br/>+ flow refresh --root"]
    T06["T06 W4 read-model lifecycle<br/>release + lazy reload + TTL 300s"]
    T07["T07 W5 guards and regressions<br/>(harness fix TD-98 first)"]
    T08["T08 W5 structural invariant<br/>parent never loads write model"]
    T09["T09 W7 owner frees the GPU"]
    T10["T10 W7 GPU smoke measurements"]
    T11["T11 W7 item-5 evaluation arms"]
    T12["T12 W6 close: ADR Accepted + docs"]
    T13["T13 review of the whole phase"]

    T00 --> T01
    T00 --> T02
    T01 -.->|"token names frozen in T00"| T03
    T02 --> T04
    T03 --> T04
    T04 --> T05
    T04 --> T06
    T05 --> T07
    T06 --> T07
    T07 --> T08
    T08 --> T09
    T09 --> T10
    T09 --> T11
    T10 --> T12
    T11 --> T12
    T12 --> T13
```

* **Parallel (safe):** `T01 ∥ T02` (flow files vs MCP files), `T03 ∥ T04` (once the contract of T00 froze
  the token names and the error fields), `T10 ∥ T11` (both are GPU-gated measurements, different corpora).
* **Sequential (mandatory):** `T00 → T01/T02` (contract before code), `T04 → T05 → T07` (the write-path
  seam moves the code the tests exercise), `T05/T06 → T07` (the guards test the new behaviour),
  `T07 → T08` (the invariant asserts what the guards enabled), `T09 → T10/T11` (a busy GPU invalidates
  every measurement), `T10/T11 → T12` (the close records measured reality), `T12 → T13`.
* **Owner-gated:** `T00` (FTR), `T09` (the GPU), `T11 → T12` (the item-5 verdict), `T12` (CHANGELOG).

---

### T00 — Contract first: ADR-035 (Proposed) + `specs/spec-model-lifecycle.md` (D-1, D-2)

**Objective.** Freeze the contract before the first line of code: the model lifecycle (child-owned local
writes, read-model release + TTL), the VRAM preflight and its typed failure (`E_INSUFFICIENT_VRAM`),
the observability events (log-only) and the closed cause tokens.

**Acceptance criteria.** The task is closed when:

* [ ] `docs/adr/adr-035-model-lifecycle-vram-y-modelo.md` exists, **Status: Proposed**, MADR sections 1–8
      (template `docs/adr/adr-template.md`), with the *Chosen option* = A+B+C+observability and the
      alternatives (keep the parent write model; force CPU; empty_cache only; larger `max_seq_length`).
* [ ] `specs/spec-model-lifecycle.md` (new, `<500` lines) fixes: the parent/child rule for local writes;
      the read-model release points (after a local write; after the idle TTL) and the lazy reload; the
      `[embedding] idle_unload_seconds` key (default **300 s**, `0` disables, accepted range and the
      warning+default rule for an invalid value, mirroring `[chunking]`/`[extraction]`); the VRAM estimate
      rule (weights of the snapshot + a named context reserve + a named activation headroom) and the
      preflight-before-wipe ordering (ADR-034 intact); the new `E_INSUFFICIENT_VRAM` payload
      (`{error:{code,message,fix_hint,details}}`, `details.cause ∈ {out_of_memory, device_unavailable}`,
      free/required MiB); the closed log tokens; the child failure channel (D-4).
* [ ] The three specs keep **pointers** (one row each) and stay `<500` lines: `spec-mcp-server.md`,
      `spec-rag-engine.md`, `spec-embeddings.md`.
* [ ] `docs/ARCHITECTURE.md` §Decision Index gains the ADR-035 row (**Proposed**).
* [ ] Nothing on the wire changes yet: the spec declares the *target*; the code lands in T01–T06.

**Verification.** `just md-lint` → 0 issues; `wc -l` of the 4 spec files (all `<500`); `just mermaid-check`
if a diagram was added; `git status --short` shows only the new/edited `.md` files.

**Files.** `docs/adr/adr-035-*.md` (new), `specs/spec-model-lifecycle.md` (new), the 3 specs, `docs/ARCHITECTURE.md`.

---

### T01 — W1 (flow half): the swallowed cause becomes legible

**Objective.** The `Discarded … embed_failed` line must name the **inner** cause: the `_EmbedPhaseError`
wrapper (`app_chunks.py:278-302`) hides it; `app.py:443-448` logs only the wrapper and
`provider_cause_token` (`config.py:413-436`) has no OOM/device branch.

**Acceptance criteria.** The task is closed when:

* [ ] `provider_cause_token` gains two closed tokens — **`out_of_memory`** and **`device_unavailable`** —
      recognised by class name and message of the cause chain (torch `OutOfMemoryError`, CUDA
      `AcceleratorError`, `cudaErrorMemoryAllocation`), never by raw text on the wire.
* [ ] The `Discarded` line carries the token **and** the inner cause type + a scrubbed detail ≤300 chars
      (reuse `_scrub_secret`), never the key nor the document body.
* [ ] `flow/progress.py` adds the **pid** and the **phase** (`preflight` | `pass`) to the refresh lines;
      stdout stays reserved for JSON-RPC.
* [ ] `_EmbedPhaseError` keeps its message but exposes the cause (`cause_token`, `cause_type`) so the
      thin layer does not re-parse the chain.
* [ ] No behaviour change in the pass, the breaker or the counters (the breaker keeps its 3-strike rule).

**Verification.** `just python-test-file embed_breaker` + `just python-test-file beta19` green;
`just python-typecheck` green; a manual run over a corpus with a fake OOM shows the token in the log.

**Files.** `flow/{config.py,app.py,app_chunks.py,progress.py}` (punctural; `app.py` stays in its band).

---

### T02 — W1 (MCP half): the child's failure is captured whole

**Objective.** `fresh_refresh_failed` today keeps only the 500-char stderr tail, which truncated the very
line that explains the failure (`tepochcalli_flow refresh: AcceleratorError(...)`).

**Acceptance criteria.** The task is closed when:

* [ ] `fresh_refresh_failed` / `fresh_refresh_done` gain: `phase` (`preflight` | `pass`), `pid`,
      `first_cause` (the child's `tepochcalli_flow refresh:` line, scrubbed, ≤300), `cause` (closed token).
* [ ] `postcheck_passed.models_after` reports the **fresh** models, not the hard-coded `[]`
      (`server.py:747`).
* [ ] `mcp_tool_error` keeps its shape (`{event,tool,code}`) — the new fields are log-only.
* [ ] The API key never appears in any new field (the existing `_scrubbed_tail` discipline is reused).

**Verification.** `just python-test-file swap_rebuild` green; `just python-test-file mcp_tool_error` green;
`just python-typecheck` green.

**Files.** `mcp/server.py` (log/event helpers only — no behaviour change here).

---

### T03 — W2 (flow half): the VRAM preflight, before the model and before the wipe

**Objective.** On a 2 GiB card the child died at `_get_model()` with an opaque `AcceleratorError`, inside
the rebuild preflight and **outside** CocoIndex's OOM retry. The preflight must answer *before* the model
is loaded, with numbers.

**Acceptance criteria.** The task is closed when:

* [ ] New module `flow/vram.py` (`<500` lines, no torch import at module level) with:
      `required_mib(model_path, device)` (weights of the snapshot + a named context reserve + a named
      activation headroom, all **named constants**) and `check_free_vram(config)` using
      `torch.cuda.mem_get_info()` (no CUDA ⇒ no check, never an error).
* [ ] A typed `InsufficientVramError` (free/required MiB) raised by the preflight — never a raw torch error.
* [ ] The check runs (a) in the rebuild preflight **before** `_wipe_rebuild_artifacts` (ADR-034 intact:
      a failed preflight leaves the rows and the sidecar untouched) and (b) at the start of the normal Δ
      child, before the embedder is provided.
* [ ] The estimate is **conservative and declared**: the constants are named, documented and reported in
      the log; the plan does not invent a per-model table (the snapshot size is read from disk).
* [ ] CPU/`provider=litellm` paths are untouched (no CUDA ⇒ no preflight).

**Verification.** `just python-test-file vram` green (fake `mem_get_info`); `just python-typecheck` green;
`just test-engine` green (the rebuild preflight still passes before the wipe).

**Files.** `flow/vram.py` (new), `flow/app.py` (punctural call sites).

---

### T04 — W2 (MCP half): `E_INSUFFICIENT_VRAM` on the wire (D-4)

**Objective.** Replace the opaque `AcceleratorError` / `E_MODEL_MISMATCH` outcome with a typed, actionable
code that names the resource and the remedy.

**Acceptance criteria.** The task is closed when:

* [ ] `errors.py` gains one constructor + one `Final` fix_hint:
      `{"error":{"code":"E_INSUFFICIENT_VRAM","message":…,"fix_hint":…,"details":{"cause":…,
      "free_mib":…,"required_mib":…}}}` — the key order is part of the contract (Hyrum, ADR-005).
* [ ] The child reports the typed failure as the closed token line (D-4); the parent maps it to
      `E_INSUFFICIENT_VRAM` on **both** paths (normal Δ and rebuild). An unknown token keeps today's
      behaviour (`E_MODEL_MISMATCH` on the rebuild path, `INTERNAL` otherwise) — no regression.
* [ ] The fix_hint names the remedy: a smaller model, the CPU device, or freeing the GPU — never
      "check the log" only.
* [ ] `rag_status` keeps its `<250` token ceiling (the new code adds **no** field to `rag_status`; only
      `health.reason` may carry the new code, same length class).
* [ ] The wire contract is additive: every existing consumer of `E_MODEL_MISMATCH` keeps working.

**Verification.** `just python-test-file mcp_errors` green (the new code is pinned, key order included);
`just test-mcp-wire` green; `just python-typecheck` green.

**Files.** `mcp/errors.py`, `mcp/server.py` (translation + child event), `mcp/embedder.py` (typed error seam).

---

### T05 — W3: the local write path belongs to a child that exits (D-5)

**Objective.** The parent MCP process must never hold the local write embedder: that retention is the
**proven** cause of the blocked swap (1974 MiB in the parent ⇒ the child preflight OOMs).

**Acceptance criteria.** The task is closed when:

* [ ] `index_refresh` (normal Δ) and `add_source` with `provider=local` run the refresh in a fresh child
      (`sys.executable -m tepochcalli_flow refresh [--root …]`), which **exits** and releases its VRAM;
      the parent never calls `refresh_blocking` for a local provider.
* [ ] The parent releases its **read** model **before** spawning the child (drop the reader and the op
      references, `gc.collect()`, `torch.cuda.empty_cache()` only when CUDA is initialised) — the child's
      VRAM budget is the whole card.
* [ ] `provider=litellm` stays in-process (no GPU weights) and keeps its latency gate.
* [ ] The child returns the **same** counters contract (`scanned/indexed/skipped/elapsed_ms/locked` +
      `files[]`) and the same `locked=true` semantics; the wire shape of `index_refresh` does not change.
* [ ] The child CLI accepts an optional repeatable `--root` (validated by the existing root normalisation,
      D65); the **no-argument** invocation stays valid ⇒ the Rust wizard (`flow_cli.rs:199,221,389`) keeps
      working with **no Rust change**.
* [ ] The refresh lock, the anti-vacío guard, the breaker and the ADR-034 rebuild path keep their
      semantics (the rebuild child keeps `--rebuild`; the normal child never passes it).
* [ ] `server.py` ends the task **below 1000 lines** (the `>1000` band demands the refactor): the
      child-spawn and refresh seams move to a new module `mcp/refresh_child.py`; the residual gap to
      `<500` is recorded in TECH_DEBT.

**Verification.** `just test-mcp-tools` + `just test-engine` + `just test-mcp-wire` green;
`just python-typecheck` green; `wc -l mcp/server.py` `<1000`; the Rust suite is untouched
(`just rust-ci` only if a Rust file changes — it must not).

**Files.** `mcp/server.py`, `mcp/refresh_child.py` (new), `flow/__main__.py` (`--root`).

---

### T06 — W4: the read model is released, reloaded on demand, and expires (D-7)

**Objective.** After indexing, the model must not remain loaded; the next query reloads it lazily.

**Acceptance criteria.** The task is closed when:

* [ ] A single release seam in the MCP layer drops the reader + the op references, runs `gc.collect()`
      and calls `torch.cuda.empty_cache()` **only** if `torch.cuda.is_initialized()` (never a hard
      `torch.cuda` import in a CPU-only vault).
* [ ] The release runs (a) after every local write (before the child spawns) and (b) when the idle TTL
      expires.
* [ ] Lazy reload: the next `search` rebuilds the reader and the embedder on demand; the **first** query
      after a release/index is cold (documented, TRD note) — the latency benchmark keeps excluding it.
* [ ] `[embedding] idle_unload_seconds` (default **300 s**, `0` disables) is read by the config loader
      with the same sanitisation discipline as `[chunking]`/`[extraction]`: invalid ⇒ warning + default,
      never an exception.
* [ ] The single-model residency rule is documented: on a small card there is **one** model at a time
      (write child **or** read model, never both).
* [ ] The `shortcut:` comment states the known limit (D-7: an idle process keeps the model until its
      next call).

**Verification.** `just python-test-file lifecycle` green; `just python-test-file rag_status` green (the
`rag_status` shape and `<250` ceiling unchanged); `just python-typecheck` green.

**Files.** `mcp/backend.py`, `mcp/embedder.py`, `flow/config.py` (loader key, punctural).

---

### T07 — W5: the guards and the regressions that the beta.25 suite was missing

**Objective.** The suite gave false confidence: fake embedders on CPU, an 8→16 dim swap that recreates the
LanceDB table and hides the retention, no long-lived parent with a model, no direct test of the preflight
or of the wipe.

**Acceptance criteria.** The task is closed when:

* [ ] **First**, the harness is corrected (TD-98): the fake embedders keep the **same** dimension, so the
      table is not recreated and the row retention becomes observable. The docstring claiming that the
      partial-purge test failed pre-ADR-034 is corrected (it was masked by the dim change).
* [ ] Preflight-before-wipe ordering: a failing preflight leaves the rows, the sidecar and the lock intact.
* [ ] Wipe guards: empty target, vault root, ancestor, equal to lock/sidecar, symlink; idempotent retry.
* [ ] Same-dimension retention: partial failure (some files) and all-fail (honestly empty, typed error, no
      sidecar/roots update) — both proven on the corrected harness.
* [ ] Empty-vault anti-vacío boundary; hot-session TOML swap **without** a cache reset; the idle TTL
      (`300` and `0`); the observability events and the scrubbing (no key, no free text); the
      `E_INSUFFICIENT_VRAM` wire shape (key order included).
* [ ] No `slow` marker (the suite stays in CI).

**Verification.** `just python-test-unit` green; `just quality` green.

**Files.** `tests/unit/test_model_lifecycle_beta26.py` (new), `tests/unit/test_mcp_swap_rebuild_beta23.py`
(harness correction only).

---

### T08 — W5 (structural): the parent never loads a local write embedder

**Objective.** The invariant that would have caught beta.25: the long-lived MCP process must not build,
nor retain, a local write embedder.

**Acceptance criteria.** The task is closed when:

* [ ] An architecture test asserts that the MCP layer never reaches `tepochcalli_flow.app.refresh_blocking`
      for a local provider (the seam exists only in the child), and that the parent's flow import does not
      drag the write embedder.
* [ ] The test also pins the **no-double-model** rule: the parent holds at most the read model, and it is
      released before a write child spawns.
* [ ] The existing architecture test (`tests/unit/test_architecture.py`) stays green — the layer rules
      (the MCP does not import `cocoindex`/`lancedb`) are not relaxed.

**Verification.** `just python-test-file architecture` green; `just python-test-unit` green.

**Files.** `tests/unit/test_model_lifecycle_beta26.py` (or a dedicated architecture file).

---

### T09 — W7 (owner): free the GPU and prove the environment

**Objective.** PID 15088 holds 1974 MiB of the 2048 MiB card; every measurement below is invalid while it
lives. Closing the OpenCode session was **not** enough (proven in the field).

**Owner actions (not an agent).** The owner terminates the process and proves the card is free:

* [ ] Terminate PID 15088 (or restart `opencode serve --service`).
* [ ] Confirm `nvidia-smi` drops to ≈20 MiB and no `.tepochcalli/venv/bin/python -m tepochcalli_mcp`
      remains.

**Verification.** `nvidia-smi` output attached to the phase record; `ps` shows no MCP process.

---

### T10 — W7: the GPU smoke, with the measurements recorded

**Objective.** Prove on the real card: the swap lands in a hot session, no failure is swallowed, and the
typed error appears when the model does not fit.

**Acceptance criteria.** The task is closed when:

* [ ] Recorded: the parent's CUDA context floor after the release + `empty_cache`; the cold child load
      time; MPNet with the parent's context still present; the single-copy batch thresholds.
* [ ] A swap in a **hot** session (no OpenCode restart) completes: the report, the sidecar and the roots
      move, and no `E_MODEL_MISMATCH` is returned.
* [ ] No `embed_failed` is swallowed: every discarded file carries a closed cause token.
* [ ] When the model does not fit, the wire answers **`E_INSUFFICIENT_VRAM`** with free/required MiB, and
      the index is **not** wiped (ADR-034 intact).
* [ ] The measurements are written into `docs/diagnosis/beta25-field-observations.md` (the S1 verdict:
      the inner cause is now known, not inferred).

**Verification.** The field log of the run is attached; `nvidia-smi` before/after; the diagnosis updated.

**Files.** `docs/diagnosis/beta25-field-observations.md` (results only).

---

### T11 — W7: the item-5 evaluation arms (D-6, owner-approved complete evaluation)

**Objective.** Turn the diagnosis' "optional if the measurements demand" into numbers and a verdict.

**Acceptance criteria.** The task is closed when:

* [ ] **Arms** (each measured on the real card, same corpus): granite BF16 as-is (baseline); granite forced
      fp32 (expected ≈1190 MiB — recorded as rejected, not adopted); MPNet F32 (≈1061 MiB) vs **fp16**
      (≈530 MiB, `model.half()`); `max_seq_length=128` vs a raised limit, **quality** measured as
      recall@k over the golden fixture (`tests/fixtures/golden_vault/`) and the search bench;
      `PYTORCH_ALLOC_CONF=expandable_segments:True`; `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` (official GPU
      isolation lever).
* [ ] Each arm records: peak VRAM, wall time, retrieval quality (recall@k), and the failure mode.
* [ ] A **verdict table**: adopt / reject / defer, with the contract consequence of each adoption
      (`[embedding] precision` key? `max_seq_length` policy? allocator env in `opencode.json`?).
* [ ] **No adoption is implicit**: any adopted arm needs an ADR/amendment and an owner decision at
      **CP-B26-6**.

**Verification.** The measurements are recorded in the diagnosis; the verdict table is in the phase record.

---

### T12 — W6: close the contract and the documentation

**Objective.** Freeze the contract as accepted and reflect the measured reality.

**Acceptance criteria.** The task is closed when:

* [ ] ADR-035 moves **Proposed → Accepted** with the owner's FTR (CP-B26-1 records it; CP-B26-6 confirms
      the measured arms).
* [ ] `specs/spec-model-lifecycle.md` gains the measured constants and the verdict; the three specs' pointer
      rows stay coherent; all four stay `<500` lines.
* [ ] `docs/ARCHITECTURE.md` §Decision Index: the ADR-035 row reflects the final status; the component
      inventory mentions the child-owned writes and the read-model lifecycle.
* [ ] `docs/WORKFLOW.md`: phase 6.14 closure (gate met, metrics) and the §3 testing-strategy row.
* [ ] `docs/TECH_DEBT.md`: the new rows (e.g. the residual `server.py` gap, the D-7 idle limit, the
      item-5 deferrals) **with the header counts updated in the same change** (the counts are quoted in the
      header: pending TD rows / pending rows / completed rows).
* [ ] `docs/diagnosis/beta25-field-observations.md`: S1 verdict + measurements (the file is the field record).
* [ ] `CHANGELOG.md`: **only with the owner's authorisation** (repo rule) — the entry names the phase, the
      new code and the behaviour change.
* [ ] `tepochcalli.toml.example`: **only with the owner's approval** (credential template rule) — the
      optional `idle_unload_seconds` key with its default.

**Verification.** `just md-lint` → 0 issues; `wc -l` of every touched `.md` inside its band;
`just quality` green.

**Files.** `docs/adr/adr-035-*.md`, `specs/spec-model-lifecycle.md` (+3 pointers), `docs/ARCHITECTURE.md`,
`docs/WORKFLOW.md`, `docs/TECH_DEBT.md`, `docs/diagnosis/beta25-field-observations.md`, `CHANGELOG.md` (gated),
`obsidian-workspace/.tepochcalli/tepochcalli.toml.example` (gated).

---

### T13 — Review of the whole phase

**Objective.** A second pair of eyes on the phase before it is closed (the repo's rule: review before
integrating).

**Acceptance criteria.** The task is closed when:

* [ ] The review covers: the additive wire contract (key order, no free text), the key scrubbing, the
      ADR-034 boundary (never wipe before a passing preflight), the layer rules (the MCP never imports the
      engine), the line thresholds, and the commit hygiene (≤72 columns, trailers, atomic commits).
* [ ] The findings are either fixed or explicitly deferred (with a TECH_DEBT row).

**Verification.** The review report is attached to the phase record; `just quality` + `just md-lint` green.

---

### Assignment matrix — subagents, skills, tools and external resources

| Task | Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- | --- |
| T00 contract | `docs-writer` | `documentation-and-adrs`, `spec-driven-development`, `markdown-mermaid-writing` | context7 (library + docs), codebase-memory-mcp (structure) | CocoIndex `function.md`, `context.md`, `multiple_environments.md`; torch `notes/cuda.md`; ST v6.3.0 `efficiency.rst` |
| T01 flow observability | `python-pro` | `observability-and-instrumentation`, `debugging-and-error-recovery`, `error-handling-patterns` | codebase-memory-mcp (`search_graph`, `trace_path`), gitmcp (CocoIndex source) | CocoIndex `function.md` (batching/OOM), torch `notes/cuda.md` |
| T02 MCP observability | `mcp-developer` | `observability-and-instrumentation`, `error-handling-patterns` | codebase-memory-mcp | spec-mcp-server §Error handling; CocoIndex docs |
| T03 flow VRAM preflight | `python-pro` | `source-driven-development`, `performance-optimization`, `clean-ddd-hexagonal` | context7 (torch docs), gitmcp | torch `notes/cuda.md` (`mem_get_info`, `PYTORCH_ALLOC_CONF`), CocoIndex `function.md` |
| T04 typed error | `mcp-developer` | `error-handling-patterns`, `api-and-interface-design` | codebase-memory-mcp | `specs/spec-model-lifecycle.md` (T00), CocoIndex docs |
| T05 child-owned writes | `mcp-developer` (reviewer: `code-reviewer`) | `incremental-implementation`, `codebase-design`, `clean-ddd-hexagonal` | codebase-memory-mcp, gitmcp | CocoIndex `multiple_environments.md`, `function.md`; `crates/.../flow_cli.rs` argv (read) |
| T06 read lifecycle + TTL | `python-pro` | `codebase-design`, `performance-optimization`, `clean-code` | codebase-memory-mcp | torch `notes/cuda.md` (`empty_cache`), ST v6.3.0 docs |
| T07 guards/regressions | `test-engineer` | `test-driven-development`, `python-testing-patterns`, `doubt-driven-development` | codebase-memory-mcp | `docs/diagnosis/beta25-field-observations.md` §Test blind spots |
| T08 structural invariant | `test-engineer` | `test-driven-development`, `python-testing-patterns` | codebase-memory-mcp | `tests/unit/test_architecture.py` (existing rules) |
| T09 free the GPU | **owner** (no agent) | — | shell (`nvidia-smi`, `ps`) | — |
| T10 GPU smoke | `performance-benchmarker` | `performance-optimization`, `observability-and-instrumentation` | shell (`nvidia-smi`), bench recipes (`just bench-search`) | torch `notes/cuda.md` |
| T11 item-5 arms | `rag-pipeline-engineer` → `performance-benchmarker` (sequential) | `performance-optimization`, `performance-analysis` | bench recipes, `tests/fixtures/golden_vault/` | ST v6.3.0 `efficiency.rst` + `computing-embeddings/README.rst` + `BaseModel.max_seq_length`; CocoIndex `function.md` (`COCOINDEX_RUN_GPU_IN_SUBPROCESS`); torch `notes/cuda.md` (`expandable_segments`) |
| T12 close | `docs-writer` → `zk-steward` (sequential) | `documentation-and-adrs`, `tech-debt` | shell (awk counts) | `docs/adr/adr-template.md` |
| T13 review | `code-reviewer` | `code-review-and-quality` | codebase-memory-mcp, `just quality` | `docs/CODE_STYLE.md`, `AGENTS.md` checklist |

### Risks and mitigations

| Risk | Impact | Mitigation |
| --- | --- | --- |
| The parent's VRAM is not released by dropping the reader (a hidden reference keeps the model) | high — the swap stays blocked | T06 asserts the release with a fake-CUDA test; T10 measures the real context floor |
| The child contract change breaks the Rust wizard's `refresh` invocation | high — the wizard stops indexing | the no-arg invocation stays valid (T05); the Rust suite is untouched; `just rust-ci` only if a `.rs` changes |
| The estimate of the required VRAM is wrong (too low ⇒ OOM anyway) | medium | conservative named constants + the measured arms of T11 |
| `server.py` grows past its band while the phase adds code | medium | the seam extraction is an acceptance criterion of T05 |
| The new code on the wire breaks an existing consumer | medium | additive only; the contract tests pin the key order; `E_MODEL_MISMATCH` keeps its behaviour |
| The idle TTL never fires because the process is silent | low | explicit release after every write covers the owner's hard requirement; the residual limit is documented (D-7) and tracked |
| The GPU stays busy ⇒ W7 invalid | high for T10/T11 | CP-B26-6 is owner-gated and the measurements are repeated from a clean card |
| The specs cross the `<500` band | medium | D-2 (new spec file) + `wc -l` gate in T00 and T12 |

### Checkpoints (gates between the waves)

| CP | After | Gate |
| --- | --- | --- |
| **CP-B26-1 ⛔ owner** | T00 | ADR-035 **Proposed** + `spec-model-lifecycle.md` + 3 pointers · `just md-lint` 0 issues · `wc -l` `<500` ×4 · **owner FTR**: ADR-035 → *Accepted*, the name `E_INSUFFICIENT_VRAM`, the TTL default 300 s, the split of the spec |
| CP-B26-2 | T01 + T02 | `just python-test-file embed_breaker` + `swap_rebuild` + `mcp_tool_error` green · `just python-typecheck` green · no wire change |
| CP-B26-3 | T03 + T04 | `just python-test-file vram` + `mcp_errors` green · `just test-mcp-wire` green · the preflight precedes the wipe (asserted) |
| CP-B26-4 | T05 + T06 | `just test-mcp-tools` + `just test-engine` + `just test-mcp-wire` green · `wc -l mcp/server.py` `<1000` · the parent holds no write model |
| CP-B26-5 | T07 + T08 | `just python-test-unit` + `just quality` green · no `slow` marker · the same-dim harness proves the retention |
| **CP-B26-6 ⛔ owner** | T09 + T10 + T11 | the GPU is free (`nvidia-smi` ≈20 MiB) · the smoke PASS with the measurements recorded · the item-5 verdict table · **owner decision** on the arms (adopt ⇒ ADR; defer ⇒ TECH_DEBT) |
| **CP-B26-7 ⛔ owner** | T12 | ADR-035 *Accepted* · `just md-lint` 0 · `just quality` green · TECH_DEBT counts consistent · CHANGELOG authorised · **no push, no tag, no Release, no PyPI** |
| CP-B26-8 | T13 | the review is attached; the findings are fixed or deferred |
