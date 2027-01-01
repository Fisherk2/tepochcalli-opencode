# Diagnosis: 0.1.0-beta.19 field — Update charges a deferred `extra` flip, API indexing pays one request per chunk and the 429 gate lies by taking long

**Issue:** owner field session (no GitHub issue)
**Date:** 2026-12-16
**Severity:** media-alta — no data loss in any of the four symptoms
(the index stays intact and `search` does not fake results), but there are 392,9 s of
Update attributable to a deferred environment change, 43,5 min of API indexing with
5327 requests avoidable in their immense majority, and a gate/`search` that burn
tens of seconds and report `timeout` where the real cause is a 429
**Status:** diagnosed — Phase 1 of this diagnosis; no code, no commits
yet; fixes for Phase 2 (A/B/C) and pin refresh for Phase 3 (D)
**Version:** field on `0.1.0-beta.19` @ `413c5f9`
**Scope:** beta.19 field report + root cause verified in the pinned code
(`cocoindex 1.0.25`, `litellm 1.110.4`), following
[diagnosis-template](diagnosis-template.md). Pins of §D verified against
external sources on 2026-12-16.

> Owner decisions (header, literals for the following phases):
>
> - Pins: **TODO** (Python + Rust + maturin) — Phase 3, with its own procedure and ADR
>   before touching a single version (§D).
> - Update **preserves the effective `extra`/`device`** and sync becomes
>   incremental: never charge on an Update an environment flip no earlier
>   command synchronised (§A).
> - **Batch + honest 429 with no new concurrency:** exploit the batcher the
>   pinned op already brings with no new fan-out (`max_inflight` intact) and report the 429
>   as 429, not as slowness nor as `timeout` (§B/§C).
> - Full flow until preparing `0.1.0-beta.20`; **publication only with express final OK**
>   from the owner.

---

## Summary

Four field symptoms on beta.19, none of data loss. A — a 392,9 s
`Update` whose cost does not come from the pins (the b18→b19 diff is one
line) but from a CUDA `torch` installed back then and never uninstalled when the
vault moved to API: the `cu126 → cpu` flip is deferred until the first Update that
synchronises. B — API indexing of 5 PDFs (3060 pp) takes 43m28s and emits 5327
requests (`2.0M` input tokens, `$0.04` on the provider panel) because the
loop embeds chunk by chunk sequentially and the pinned op's batcher never
manages to group anything, although it does know how to batch. C — the latency gate takes
38,3 s instead of the promised 30 s and a `search` under 429 burns ~120 s to
answer `INTERNAL` with `cause=timeout`: slowness disguises the rate-limit on
both paths. D — pinned pins are behind on almost every
surface (Python, Rust and maturin), with two rises that are major with
their own surface (`huggingface-hub` via `sentence-transformers`,
`mypy`) and one (`torch` 2.15) that does not exist for the CUDA variants, so the
refresh goes by extra and with a new ADR-029 ahead of it.

| Symptom | Field observation | Duration / cost | Data |
| --- | --- | --- | --- |
| A — Update 392,9 s | `cu126 → cpu` flip charged on the first Update with sync | 392,9 s (113 s uninstall + 265 s install + 14,9 s residual) | safe |
| B — API indexing | 5327 requests ≈ 1 per new chunk | 43m28s (2607,5 s); 2.0M tokens; $0.04 | safe |
| C — Gate 429 + `search` | `attempts_ms` sums 38 303 ms > 30 000 ms; `search` answers `timeout` | ~38 s of gate + ~120 s of `search` burned | safe (index intact) |
| D — Pins | owner decision: TODO | Phase 3 procedure with prior ADR-029 | n/a |

## Symptoms

### A — `Update` takes 392,9 s changing no pin

- The field `Update` totals **392,9 s**: **uninstall 113 s (28,8 %)**,
  **install 265 s (67,4 %)** — NTFS copy with no hardlinks — and **14,9 s**
  residuals. The b18→b19 pin diff is ≈0 % (`git diff uv.lock` = 1 editable
  line `b18→b19`): neither GPU re-probe nor pin change explains the time.
- The **U4 stretch (122,6 s) stays unattributed**: it is not falsifiable without
  per-line timestamps — it is declared as such and assigned no cause in this diagnosis.
- Prior field state: `tepochcalli.toml` with `litellm` provider and
  `text-embedding-3-small` model **with no `device` line** (non-secret keys quoted,
  credentials redacted); the prior `venv` carried cu126 `torch` (21
  `nvidia`/`cuda` packages).

### B — API indexing: 43,5 min and 5327 requests for 4983 new chunks

- Refresh of 5 PDFs (16+335+444+952+1313 = 3060 pp): `elapsed` **43m28s
  (2607,5 s)**, **4983 new rows** (1315→6298). The provider panel
  (OpenCode AI) reports **5327 requests, 2.0M input tokens, 0 output, $0.04**
  — field source of this section.
- 5327 ≈ **4983 new chunks + ~344 others**: practically **one request per
  chunk** (≈401 tokens/chunk), although the payload does not change when batching.
- Split in core-time: `markitdown` extraction **1730 s (25 %)** concurrent;
  embed + chunking + sealing **≈5062 s (75 %)**.
- Attempt 1 of the gate in this run measured **1313 ms** (log), not the **461 ms**
  of the probe persisted on disk: the premise «the provider is fast» did not hold
  inside the refresh.

### C — Gate taking 38,3 s promising 30 s, and `search` calling a 429 `timeout`

- Gate with provider 429: `attempts_ms = [18276, 10006, 10021]`, sum
  **38 303 ms** versus the **30 s** (3× threshold) the spec promises — the bound
  is not hard. The declared damage: **~38 s of gate burned** (mean: no data
  loss, intact index).
- `search` under the same 429: burns **~120 s** and answers `INTERNAL` with
  `cause=timeout` — the 429 is lost on the way and the visible symptom is the
  misleading «generic timeout» (~120 s of `search` burned).

### D — Pins behind on the three surfaces

- Owner decision: **TODO** (Python + Rust + maturin). The full table
  current → latest verified on 2026-12-16, with sources and `just` procedure,
  is in [§D of Proposed Solution](#d--pins-todo-python--rust--maturin-phase-3).

## Root Cause

### A — The `extra` flip is deferred until the first Update that synchronises

CONFIRMADO in code. The full chain:

- `sync_args` = `uv sync --frozen --no-dev --extra <extra>`
  (`crates/tepochcalli/src/application/installer_venv.rs:107-122`), executed
  at `:132-167` with `UV_LINK_MODE=copy` (no hardlinks on NTFS: hence the
  265 s install).
- `sync_extra` (`installer_venv.rs:84-103`): the `device` comes from the TOML
  (`embedder_config.rs:235-266`); for an API provider the `device` is `None`
  (`embedder_types.rs:78-79`), so the `extra` is **`cpu` always** (uniform
  shape, `:80-83`) — correct in itself: the import-check and the flow's imports
  assume `torch` always present.
- The problem is the **moment**: `config embedder` **never synchronises the
  `venv`**. The only callers of `run_deps_sync` are Install
  (`cli/install_venv_deps.rs:125`) and Update U5 (`update.rs:379`). Changing the
  embedder to API left the `venv` with cu126 `torch` intact, and the first Update
  with `lock_changed` (`update.rs:248,370-372`) charged the full flip:
  uninstalling 21 CUDA packages (113 s) and installing the `cpu` tree by copy
  (265 s). Quantification: uninstall 113 s (28,8 %), install 265 s (67,4 %),
  residual 14,9 s; the b18→b19 pin diff accounts for ≈0 %.

### B — The loop embeds sequentially and the op's batcher never groups

CONFIRMADO in pinned code (`cocoindex 1.0.25`):

- `_extract_and_embed` does a **sequential per-chunk** `await`
  (`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/app_chunks.py:276-277`);
  its own docstring declares it (`:244-245`: «Los embeddings de un documento
  van secuenciales en el miss»).
- The pinned op **does batch**: `@coco.fn.as_async(batching=True,
  max_batch_size=64)` emits one `litellm.aembedding` per batch — but the batcher
  only groups **concurrent** calls, and an `await` after another loop never
  overlaps any. Between files there is concurrency (`max_inflight=4`,
  `app_chunks.py:469-495`), which does not help inside the document.
- Field evidence coherent with that reading: 5327 requests ≈ 4983 new
  chunks + ~344 others; `markitdown` extraction 1730 s core-time (25 %),
  concurrent; embed+chunking+sealing ≈5062 s core-time (75 %); the gate
  measured 1313 ms on its attempt 1 versus the persisted probe's 461 ms — the
  H4 hypothesis («the provider is fast, the cost is elsewhere») stands
  falsified for this run.
- Estimate with the embeddings API's documented limits (via
  Context7/OpenAI: `input` as an array of **≤2048 items**, **≤300 000
  tok/request**, 8192 tok/input; chunk ≈401 tok): each 64-batch comfortably fits
  in a single request ⇒ **78 requests (−98,5 %)** over the 5327,
  **identical tokens (2.0M)** and **invariant cost ($0,04)** — paid the same,
  waited less: estimated wall **~10–15 min**. It is an estimate, not a measurement:
  the `opencode.ai` gateway's limits **are not documented in the repo**
  (declared risk; see Mandatory verifications).

### C — A 429 inside the `await` is not interruptible at the deadline and `search` maps it to `timeout`

CONFIRMADO in pinned code and in the current spec:

- The gate carries no own `wait_for` (`app.py:275-295`); its sole bound is the
  construction `timeout` = threshold (`app.py:272-273,222-225`). Inside that
  `await`, the op retries the 429 with backoff 1→2→4→8→16→30 **without reading
  `Retry-After`** ([spec-mcp-server](../../specs/spec-mcp-server.md):463-464).
- The `cocoindex` deadline is **cooperative between retries** (Context7,
  `cocoindex` doc): the in-flight layer attempt is not interrupted, so
  each attempt can overshoot the threshold by its in-flight HTTP's duration.
  Field result: `attempts_ms=[18276,10006,10021]`, sum **38 303 ms vs
  the promised 30 s** ([spec-mcp-server](../../specs/spec-mcp-server.md):480).
  The D-GATE2 claim that the construction `timeout` «bounds» each attempt
  to one call ([spec-mcp-server](../../specs/spec-mcp-server.md):430,
  [spec-rag-engine](../../specs/spec-rag-engine.md):482) stands **falsified as a
  hard bound**.
- The suite does not see it because its fake raises `DeadlineExceededError` instantly
  (`test_latency_gate_beta18.py:56-62`): no test exercises a 429 whose in-flight HTTP
  lasts longer than the window.
- `search` loses the cause by another path: `tools/search.py:127` →
  `lancedb_reader.py:226` (`to_thread`) → `api_cut` (`embedder.py:369-380` /
  `:322-326`, with `shield`); the read op carries `timeout=120`
  (`backend.py:268-273`) and the caller another 120 s, so what emerges is
  `DeadlineExceededError`, which `provider_cause_token`
  (`config.py:385-399`) maps to **`timeout`** (`:395-396`), losing the 429 —
  `rate_limited` (`:393-394`) would only come out if the 429 itself emerged without exhausting
  the deadline. The wire sees `INTERNAL` with `cause=timeout` via
  `search.py:137-141` / `errors.py:131-144`.
- Severity **media**: no data loss (the index stays intact and
  `search` fakes no results); the damage is diagnostic integrity — the
  system lies about the cause — plus 38 s of gate and ~120 s of `search`
  burned per refresh/query under rate-limit.

### D — Pins: the current picture and the latest verified (2026-12-16)

The full table lives in Proposed Solution §D (it is a Phase 3 proposal, not
root cause in itself): the symptom is that the three surfaces are behind and
simple readings do not suffice — `torch` 2.15 does not exist for CUDA and
`sentence-transformers` 6.x forces a `huggingface-hub` major. The
performance front's falsified hypotheses are in their own section
(H1–H5), after Impact and Environment.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | subset — who uses an API embedder and/or updates a vault whose `venv` does not match the TOML's `device`; in pure local, symptom B does not apply and A only if the effective `extra` differs from the installed one |
| Functionality | degraded — everything works, but Update pays an environment flip (A), API indexing pays one request per chunk (B) and the 429 is reported as slowness/`timeout` (C) |
| Data integrity | safe — no symptom touches the index incorrectly: the gate aborts without touching files, the breaker cuts without half-indexing and `search` returns no false citations |
| Reproducibility | environment-specific — A demands a `venv` with `extra` different from the TOML's at Update with `lock_changed`; B whenever the provider is API; C under provider rate-limit |

Per symptom: A is one-off, avoidable time cost (392,9 s in the field
case; in the long run, NTFS and CUDA trees make it the expensive case). B is
repeated time cost on every large API indexing (43,5 min → ~10–15 min
estimated) with invariant token cost. C is diagnostic damage with
burned time (38 s + ~120 s). D is maintenance risk: old pins
drag security debt and block dependency fixes.

## Environment

- **Platform:** Linux; vault on a fuseblk/NTFS-3G mount (copy with no
  hardlinks: `UV_LINK_MODE=copy`); btrfs/NVMe reference comparison in
  README §Performance (not comparable with the field picture, see the note
  proposed in Proposed Solution).
- **Version:** `0.1.0-beta.19` @ `413c5f9`; field pins `cocoindex 1.0.25`,
  `litellm 1.110.4` (constraint `<1.111`), unchanged between b18 and b19 except for the
  lock's editable line.
- **Configuration:** `tepochcalli.toml` on the vault with `litellm` provider,
  `text-embedding-3-small` model (1536 dims) **with no `device` line**;
  credentials present in the gitignored file (values **not quoted** in
  this diagnosis, only non-secret keys); prior `venv` with cu126 `torch`
  (21 `nvidia`/`cuda` packages) inherited from an earlier local configuration.

## Falsified hypotheses (performance front, H1–H5)

| # | Hypothesis | Verdict | Evidence |
| --- | --- | --- | --- |
| H1 | Update is slow due to GPU re-probe or pin change b18→b19 | **FALSA** | Pin diff ≈0 % (1 editable line); the deferred `cu126→cpu` flip's uninstall/install cost (§A) |
| H2 | The `cocoindex 1.0.25` op does not know how to batch and 5327 requests is the floor | **FALSA** | The op batches (`batching=True, max_batch_size=64`); the never-concurrent sequential loop leaves the batcher nothing to group (§B) |
| H3 | D-GATE2: the construction `timeout` bounds each gate attempt to the threshold (30 s total) | **FALSA as a hard bound** | `attempts_ms=[18276,10006,10021]` sums 38 303 ms > 30 000 ms; the deadline is cooperative between retries and the in-flight HTTP is not interrupted (§C) |
| H4 | The persisted probe (461 ms) proves the provider answers fast and the cost is elsewhere | **FALSA in this run** | Gate attempt 1 measured 1313 ms (log) inside the refresh (§B/§C) |
| H5 | `cause=timeout` on `search` faithfully describes a provider timeout | **FALSA** | What emerges is `DeadlineExceededError` after exhausting a 429's retries; `provider_cause_token` maps it to `timeout` without seeing the 429 (§C) |

## Proposed Solution

Steps with no code, per symptom and phase. None of these steps has been executed
yet: this file is Phase 1 (diagnosis) and by itself authorises no
code, spec or pin change.

### A — Phase 2: Update preserves the effective `extra` (incremental sync)

1. **Persist the effective `extra` of the sync that installed the `venv`** (marker in
   the runtime or derived from the present `torch`) and **reuse it in U5**: the
   Update synchronises against what is installed, not against what the TOML declares
   today. Declared risk: a stale marker if the vault moves to another GPU —
   mitigation: **re-probe if the marker is missing** or does not match the present
   `torch`.
2. **Show the flip at the V-19 gate if it differs**: today `update.rs:328-329`
   lists only the new `extra`; the gate must show «`cu126 → cpu`: the
   environment is reinstalled» before charging it, not discover it at U5.
3. **Decide in spec** whether `config embedder` re-synchronises the `venv` upon changing
   provider/`device` or only updates the marker/TOML and leaves the flip for
   the next explicit sync — in any case, the flip stops being a
   deferred surprise.
4. **Vendor/CC re-probe only on Install or explicit change**
   (`update.rs:332-334,376-378` stay out of ordinary Update): an Update
   with no embedder change does not re-probe hardware.
5. Acceptance: Update on a field vault like §A's with no embedder
   change ⇒ 0 uninstall/install of `torch`; with a flip decided by the user
   at the gate ⇒ the cost is announced at V-19.

### B — Phase 2: exploit the batcher with no new concurrency

1. **Launch the document's `embed()` without an immediate `await` and harvest the
   results in order**, reusing the batcher the pinned op already brings
   (`batching=True, max_batch_size=64`): calls overlap in the
   batcher, not in a new fan-out. **`max_inflight=4` intact** between
   files (no new concurrency against the provider).
2. **Preserve intact** the pre-core breaker (`app_chunks.py:252-254`),
   the per-chunk incremental digest (`app_chunks.py:280-284`) and the
   `_EmbedPhaseError`/`embed_failed` error contract (`app_chunks.py:297-298`,
   `app.py:508-523`): the per-chunk result and its order do not change, only the
   transport.
3. **Batch-64 validation probe against the `opencode.ai` gateway before
   fixing the size**, with fallback to 32: the gateway's real limits **are not
   documented in the repo** — declared risk; if the gateway rejects
   arrays, the size drops or sequential is kept with the rejection visible, not
   silent.
4. **Decide the local scope** separately: the local path
   (`SentenceTransformer`) is neither degraded nor touched in this change; `bench-smoke`
   keeps measuring the local delta as today.
5. **The breaker counts failures per batch**, not per chunk: a failed batch is a
   core failure for W=3 purposes, just as today a failed chunk aborts the
   document.
6. Acceptance: on the 5-PDF fixture — requests **≤~160** (batch-64
   estimate: 78), input tokens **≈2,0M invariant**, cost **$0,04
   invariant**, and before/after `elapsed` published with the method.

### C — Phase 2: honest 429 (single-shot gate + `search` that does not lie)

Precondition: **spec amendment prior to beta.20** — the gate is not touched without
freezing the new contract. No new `E_*` codes.

1. **Single-shot probe**: a classifiable **429 on the first attempt aborts
   with its cause**, without consuming the 3 slowness attempts. Recommended shape
   if adopted: `E_PROVIDER_LATENCY.details.cause ∈ {latency_gate,
   rate_limited}` — the same code, the honest cause in the additive detail.
2. **Single-shot gate with the wizard-probe pattern**: direct POST of probe type
   (`crates/tepochcalli/src/application/embedder_probe.rs:63-90`,
   `http.rs:233-238`) or direct `litellm` call
   (`__main__.py:464-468`), plus a **hard bound** `wait_for(threshold)` over
   the `await` — **verifying in the pin that cancellation kills the in-flight HTTP
   ** (if the pin only stops waiting without cancelling, the bound is a
   response bound, not an execution one: declare it).
3. **`search`, Phase 2 decision** between two shapes, to close in the amendment:
   **(3a)** the first 429 classifies as `rate_limited` without exhausting the 120 s if
   passthrough admits `num_retries=0` — **NOT confirmed in pin
   `litellm 1.110.4`: mandatory verification before choosing**; or **(3b)**
   direct probe-type call, losing transient resilience and the
   D59 exception knowingly.
4. **New guards**: fake with in-flight HTTP beyond the window (18276 ms class:
   the attempt must not exceed the hard bound) and immediate-429 fake
   (1 attempt, `cause=rate_limited`, 0 files touched). The current fake of an
   instantaneous `DeadlineExceededError` does not suffice (Root Cause §C).
5. Acceptance: gate under sustained 429 ⇒ aborts on the first attempt with its
   cause; gate under slowness without 429 ⇒ the 3 attempts bounded by the hard
   bound (sum ≤30 s + declared cancellation overhead); `search` under 429 ⇒
   `rate_limited` classification in seconds, not `timeout` at 120 s.

### D — Pins TODO (Python + Rust + maturin): Phase 3

Owner decision: **TODO**. Latest verified on **2026-12-16** against
PyPI/crates.io/PyTorch indexes. «SUBIR CON TEST» = rise only with its targeted
test green in the same delivery.

| Component | Current (beta.19) | Latest verified 2026-12-16 / action | Source / note |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | **1.4.0 — SUBIR CON TEST DIRIGIDO/spike** | PyPI. Uses private imports **unverified in 1.4.0**: `cocoindex._internal.deadline.DeadlineExceededError` (`app.py:62`) and `default_env_loop` (`app.py:63`) |
| `mcp` | 2.3.0 | 2.3.0 — keep | PyPI (latest of the series) |
| `markitdown` | 0.1.9 | 0.1.10 — with green `test-converter` | PyPI |
| `litellm` | constraint `>=1.110.4,<1.111` | **1.113.5** — triggers ADR-018 revisit (`docs/adr/adr-018-…:71-72,141-142` demands a new ADR upon changing the range) | PyPI |
| `torch` (extras `cpu`, `rocm714`) | 2.14.1 | **2.15.0** | PyTorch indexes (cpu / rocm7.14) |
| `torch` (extras `cu126`, `cu130`) | 2.14.1 | **No 2.15 in the cu126/cu130 indexes** ⇒ divergent pin per extra (CUDA stays at 2.14.1) or CUDA intact until one exists | Verified PyTorch indexes: no 2.15 for cu126/cu130 |
| `rocm` (extra `rocm714`) | 7.14.* | 7.14.1 — already latest | rocm7.14 index |
| `pillow` | `>=13.0.0` (constraint) | 13.0.0 — already latest | PyPI |
| `filelock`, `soupsieve`, `opentelemetry-api` | floors in constraint-dependencies (`obsidian-workspace/.tepochcalli/pyproject.toml:110`) | raise floor to latest | PyPI |
| `sentence-transformers` | via extra `cocoindex[sentence-transformers]` (no direct pin) | **6.3.0** | PyPI; forces `transformers` 5.27.1 |
| `transformers` | transitive | **5.27.1** | PyPI; forces `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 (pinned by `HF_PIN`) | **2.7.0 (major)** — align the venv with `HF_PIN` (`hf_cli.rs:30`, tests `:337,359,379`) and re-verify `snapshot_download`/new doc | PyPI; the 1.33.0 guide cited in AGENTS.md no longer applies as-is |
| `lancedb` | 0.42.1 (transitive via extra) | rise with the relock | PyPI (transitive) |
| `pyarrow` | 26.0.1 (transitive) | rise with the relock | PyPI (transitive) |
| `mypy` (dev) | 1.20.2 | **2.4.1 (major)** — `just python-typecheck` with `--strict` | PyPI |
| `ruff` | 0.17.1 — **DOUBLE pin** (`pyproject.toml` dev + `Justfile:46-47` via `uvx ruff@0.17.1`) | **0.17.7** — move both pins at once | PyPI |
| `pytest`, `coverage`, `pytest-xdist` (dev) | no pin / floors | rise to latest | PyPI |
| `dialoguer`, `tar`, `tracing*` (Rust) | `0.12`, `0.4`, `0.1`/`0.3` in range | **latest in range** (0.12.1, 0.4.47, latest tracing) — `cargo update` touching no `Cargo.toml` | crates.io |
| `indicatif`, `libc`, `thiserror`, `tempfile` (Rust) | in range | already latest in range | crates.io |
| `signal-hook` (Rust) | 0.3 | **0.4.6 — SUBIR CON TEST** (SIGINT route: exit 41 / rollback) | crates.io (major) |
| `sha2` (Rust) | 0.10 | **0.11.3 — SUBIR CON TEST** (SHA-256 verification of `uv`; eliminates the duplicate the lock today leaves) | crates.io (major) |
| `sysinfo` (Rust) | 0.36 | **0.40.5 — SUBIR CON TEST** | crates.io (major) |
| `ureq` (Rust) | 3 (lock 3.6.0) | 3.6.0 — **SUBIR CON TEST + `just rust-smoke`** | crates.io |
| `maturin` | 1.15.0 at 3 sites (`crates/tepochcalli/pyproject.toml:9`, `Justfile:463`, `wheels.yml:69`) | **1.16.0** at all three, re-probing `Justfile:458-462`'s shortcut | PyPI |
| `uv` | 0.12.9 | **0.13.16** — separate slice (quirk `UV_PROJECT_ENVIRONMENT`, `Justfile:23-27,41-42`) | astral-sh/uv GitHub Releases |

Licences of the direct ones, no copyleft in any: `cocoindex` Apache-2.0;
the rest MIT / MIT-or-Apache. **Declared gaps**: OSV/CVE audit of the
relocked tree unverified; Rust/Actions toolchain unverified.

Phase 3 procedure (only `just` recipes, in this order):

1. **New ADR-029 pin-refresh ADR** (refines ADR-011/018/020/027/028;
   ADR-018 demands a new ADR upon changing `litellm`'s range) **before**
   touching a single version.
2. `just payload-lock` (`Justfile:349-350`) and inspect the complete `uv.lock`
   diff (transitives included).
3. `just rust-update <crate>` (`Justfile:341-342`) **one crate per call**,
   watching the `Cargo.lock` delta on each.
4. `just python-sync`, and chained gates: `just quality` → `just
   test-converter` → `just test-engine` → `just test-mcp-tools` / `just
   test-mcp-wire` → `just test-acceptance` → `just bench-smoke` → `just
   rust-ci` → `just rust-wheel-verify` → `just third-party`.
5. **Gap**: no total-transitive-refresh nor OSV-audit recipe exists
   — if wanted in this change, the recipe is added in the same change
   that uses it (Justfile-first rule), `uv`/`cargo` are not run by hand.

### Pending README benchmarks (exact proposed text — NOT applied)

[README](../../README.md) adds these rows only when the owner authorises
editing it (§Performance, after the current API rows of `README.md:563-565` and
the bullet of `README.md:568`); this diagnosis **does not touch the README**:

Proposed row (after `README.md:565`):

```markdown
| OpenCode AI `text-embedding-3-small` (1536 dims), beta.19 | Refresh: 5 PDFs (16+335+444+952+1313 = 3060 pp), 4983 new rows (1315→6298) | 43m28s (2607.5 s) | 5327 requests; 2.0M input tokens; 0 output | $0.04 |
```

Proposed bullet (after `README.md:568`):

```markdown
- **Field note (beta.19, NTFS-3G/FUSE):** persisted probe 461 ms vs gate attempt 1 at 1313 ms in the same run; `markitdown` extraction ran concurrently at 19.7–520.9 s per PDF (25% core-time, 1730 s total) while embed+chunking+sealing took ≈75% core-time (≈5062 s). ≈1 request per chunk (≈401 tok/chunk, 4983 new chunks ⇒ 5327 requests incl. probes/retries): the pinned `cocoindex` op batches 64/input when calls overlap, but the per-document loop awaits sequentially, so nothing grouped. The btrfs/NVMe table above is therefore **not comparable** to this NTFS field run; tokens/cost are provider-reported (panel: 5327 requests, 2.0M input, $0.04) and invariant under batching.
```

## Workarounds

No workaround applied nor field-tested for A/B/C; known operational
mitigations, knowing their cost:

> ⚠️ **WORKAROUND (temporary, no guarantee)**
>
> - A: accept the cost once — after that Update the `venv` is already uniform
>   `cpu` and the following ones do not pay the flip; there is no flag to skip it.
> - B: none reducing requests without touching code; indexing at night or in
>   batches does not change the total (4983 new chunks are paid anyway).
> - C: retry outside the provider's rate-limit window; the reported error
>   (`timeout`/`latency_gate`) must not be read as root cause.

## Recurrences

The disguised 429 gate is a **recurrence** of the beta.18 case: it is cited, not
rewritten. Evidence and attempts policy were closed in
[beta18-field-report §8](fix09-beta18-field-report.md) (especially §8.3(b/c),
D-ATTEMPTS) and in [spec-mcp-server](../../specs/spec-mcp-server.md):481 — there
it was already recorded that `DeadlineExceededError ⇒ timeout` loses the 429 and that the op
retries without reading `Retry-After`. What is **new** in beta.19 is double: (1) the
`attempts_ms` **exceed the promised deadline** (38 303 > 30 000 ms), and
(2) **`search` lies as well as being slow** (before it only was slow).

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-12-15 | [beta18-field-report §8](fix09-beta18-field-report.md) (D-ATTEMPTS, §8.3) | Same 429 lost by deadline and same retries with no `Retry-After`; in beta.19 the gate additionally exceeds its promised bound and `search` classifies `timeout` a 429 |
| 2026-12-16 | This diagnosis (§C) | The D-GATE2 bound falsified as hard and the instantaneous fake that hid it stand declared; fix proposed single-shot with a pin-verified hard bound |

## Mandatory verifications (Phase 2/3)

Nothing of the following is verified yet; each point blocks the decision
that cites it until closed with evidence (probe, targeted test or pin API):

- **Batch against the `opencode.ai` gateway**: does it accept `input` as a 64-item
  array and with what real limits? (OpenAI's — ≤2048 items, ≤300 000
  tok/request — are not the gateway's.) Batch-64 probe before fixing size,
  fallback 32 (§B step 3).
- **Real pin cancellation**: does `wait_for(threshold)` over the gate's `await`
  cancel the in-flight HTTP in `cocoindex 1.0.25`, or only abandon the
  wait? (§C step 2.)
- **`num_retries=0` in `litellm` passthrough**: does the pinned version
  (1.110.4) admit disabling retries per call? Unconfirmed, `search` shape 3a
  is not eligible (§C step 3).
- **Private imports of `cocoindex` 1.4.0**: do `cocoindex._internal.deadline.DeadlineExceededError`
  and `default_env_loop` keep existing with that path/signature? Spike or targeted
  test before rising from 1.0.25 (§D).
- **`torch` 2.15 METADATA + `rocm 7.14` texts and CC sets**: confirm
  in the indexes (not aggregators) that `cpu`/`rocm714` have 2.15 and that
  `cu126`/`cu130` do not, and the compute-capability ranges each extra covers,
  before fixing the divergent pin per extra (§D).

## References

- Previous diagnoses: [diagnosis-template](diagnosis-template.md) (format) ·
  [beta18-field-report §8](fix09-beta18-field-report.md) (D-GATE2/D-FILE2 +
  D-ATTEMPTS §8.3: the lost 429 and retries with no `Retry-After` already
  declared) · [beta17-field-report](fix08-beta17-field-report.md)
- Specs: [spec-mcp-server](../../specs/spec-mcp-server.md):430 (D-GATE2),
  :463-464 (backoff with no `Retry-After`), :480-481 (30 s gate and
  `cause=timeout` on losing the 429) ·
  [spec-rag-engine](../../specs/spec-rag-engine.md):482 (same claim of bound) · [spec-installer-wizard](../../specs/spec-installer-wizard.md) (V-19)
- Cited code (wizard): `crates/tepochcalli/src/application/installer_venv.rs:84-103`
  (`sync_extra`), `:107-122` (`sync_args`), `:132-167` (`run_deps_sync`) ·
  `embedder_config.rs:235-266` · `embedder_types.rs:78-83` ·
  `cli/install_venv_deps.rs:125` · `application/update.rs:248,328-334,370-379` ·
  wizard probe `embedder_probe.rs:63-90`, `http.rs:233-238`
- Cited code (flow/MCP):
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/app_chunks.py:244-245,252-254,276-284,297-298,469-495`
  · `app.py:222-225,262-295,508-523` · `config.py:385-399`
  (`provider_cause_token`) · `mcp/tepochcalli_mcp/tools/search.py:127,137-141` ·
  `embedder.py:322-326,369-380` · `errors.py:131-144` · `backend.py:268-273` ·
  `lancedb_reader.py:226` · `__main__.py:464-468`
- Pins: `obsidian-workspace/.tepochcalli/pyproject.toml:14,21,26,42-48,110,114` ·
  `crates/tepochcalli/Cargo.toml:20-38` · `crates/tepochcalli/pyproject.toml:9`
  · `Justfile:23-27,41-47,341-342,349-350,458-463` · `wheels.yml:69` ·
  `hf_cli.rs:30` (+ tests `:337,359,379`) · ADR-011/018/020/027/028
  (`docs/adr/`)
- beta.19 field (§B source): provider panel — 5327 requests, 2.0M input
  tokens, $0.04; local gate log (attempt 1: 1313 ms;
  `attempts_ms=[18276,10006,10021]`); persisted probe 461 ms. Current API
  table: [README §Performance](../../README.md)
- External sources 2026-12-16: PyPI (cocoindex 1.4.0, mcp 2.3.0, markitdown
  0.1.10, litellm 1.113.5, sentence-transformers 6.3.0, transformers 5.27.1,
  huggingface-hub 2.7.0, mypy 2.4.1, ruff 0.17.7, maturin 1.16.0) · crates.io
  (signal-hook 0.4.6, sha2 0.11.3, sysinfo 0.40.5, ureq 3.6.0) · PyTorch
  cpu/cu126/cu130/rocm7.14 indexes (torch 2.15.0 only where it exists) · OpenAI
  embeddings-API limits via Context7 (≤2048 items, ≤300 000
  tok/request, 8192 tok/input) · cooperative `cocoindex` deadline via
  Context7

## 9. beta.20 close — result and verification

Original root cause: on aged pins, Update synchronised the venv although the embedder
did not change (unannounced `extra` flip), API indexing emitted one request per chunk and the
gate/`search` did not honestly treat a 429 (attempts ≥30 s and `cause=timeout`).

- **Solution per front:** Update preserves the effective `extra` (marker `.installed-extra` or
  derived from `torch-*.dist-info`), U5 reuses it with no probe and the flip is announced inside
  V-19; `config embedder` touches only TOML+marker. Embeddings batch in 64-windows over
  the op's batcher (transport `[1,63]`×window, 150 chunks ⇒ 6 requests; tokens/cost
  invariant). Single-shot gate with hard bound: 429 on the first attempt ⇒ `rate_limited` in 1
  attempt; only slowness consumes 3 attempts (sum ≤30 s + overhead). Direct-form 3b `search`
  (`_DirectLiteLLMOp`) emits the 429 in seconds. Pins refreshed (ADR-029 *Accepted*,
  FTR 2026-12-16: cocoindex 1.4.0, markitdown 0.1.10, litellm 1.113.5, divergent torch
  `cpu`/`rocm714` 2.15.0 vs `cu126`/`cu130` 2.14.1, hub 2.7.0, mypy 2.4.1, ruff 0.17.7,
  maturin 1.16.0, uv 0.13.16) and chunking 1.4.0 with `heading_for_chunk` (reindex required).
- **Close series:** `4bb5aee` bump, `1ee8113` docs T26, `1d9b769` Rust corrector (F-1
  flip→U5, a11y V-19, symlink, marker, tests), `4db3332` Python corrector (gate headroom,
  pre-import, tests G1/G2/G5/G6/G14/G16/G12, local spec; G15 is Rust), `5e10eff` docs
  corrector, `ae85c0f` partial T27. HEAD `ae85c0f`.
- **2nd-pass reviews:** code-reviewer GO (0 Critical/0 Important), security-auditor GO
  (0 Critical/High/Medium; 1 pre-existing Low), test-engineer GO (covered gaps),
  dependency-manager GO (OSV 0/213 Python + 0/180 Rust), a11y GO console.
- **Gates:** `just quality` 957 passed (ruff/fmt/mypy 46/clippy), `rust-ci` EXIT 0,
  `rust-smoke` EXIT 0, `test-engine` 85, `test-converter` 12, `test-mcp-tools` 82,
  `test-mcp-wire` 33 (composition from CP-B20-4), `test-acceptance` 10, `bench-smoke` PASS
  Δ2591 ms (cold index 167 426 ms, scanned=50 indexed=50), `md-lint` 0/92, `mermaid-check`
  OK, `rust-wheel-verify` OK (local wheel 14.924.359 B, payload 956 = `git ls-files`, uvx OK).
- **Publication:** `0.1.0-beta.20` only on PyPI (`just pypi-publish-beta`, stdin
  confirmation) — `tepochcalli-0.1.0b20-py3-none-manylinux_2_39_x86_64.whl`, 14 924 359 B,
  `upload_time` 2026-12-16T22:38:31Z, sha256
  `7037f830dd673a99876ec922750906e57007d0d4cbd9a4fb8f6451f55fb45e05`; probe
  `uvx --refresh --from tepochcalli==0.1.0b20 tepochcalli --version` → `tepochcalli
  0.1.0-beta.20` (1st failed due to propagation, 2nd OK after 20 s). Zero tag, zero GitHub
  Release, zero push.
- **Honest residuals:** full `just ci` and `just coverage` **not executed** (express
  owner decision when authorising PyPI-only publication; module suites green by
  composition along the hotfix); pre-existing Low (local MCP traceback on unclassified
  exception); `search` 3b loses transient-429 resilience; marker not gitignored in
  old vaults; theoretical marker TOCTOU; failed post-sync `verify_installation` untested;
  `installer_venv.rs` 1226 lines (debt); post-FTR out-of-scope artifacts
  (torch 2.16.0+cpu, mypy 2.5.0, litellm 1.114.0).

---

*Diagnosis created by `/diagnosis` (Phase 1). Update this file if the fix reveals additional insights.*
