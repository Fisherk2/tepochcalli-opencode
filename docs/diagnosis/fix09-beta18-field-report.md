# Diagnosis: 0.1.0-beta.18 field — the gate aborts at 32265 ms and the retry takes 28 min disguising the cause

**Issue:** owner field session (no GitHub issue)
**Date:** 2026-12-15
**Severity:** media — no data loss (the index stays intact and the retry
indexes), but a viable indexing is aborted by a transient spike and provider failures
are reported as if they were corrupt PDFs
**Status:** `0.1.0-beta.19` contract implemented and verified locally
(D-GATE2/D-FILE2; §8) — ready for commits + beta.19 PyPI-only bump/publication.
**Post-close addendum 2026-12-15 (§8.3):** log evidence received and decision
D-ATTEMPTS frozen and implemented and verified locally (§8.3(c));
beta.19 committed locally **unpublished** (express owner pause);
the corrector-delta commits, bump and publication remain to be ordered.
**Version:** field on `0.1.0-beta.18` · beta.19 contract · branch `release/v0.1.0` @ `01e6a19`
**Scope:** owner field report on beta.18 + root-cause diagnosis
verified in the pinned code. beta.19 implementation and real verification in §8.

---

## 0. Method, evidence and limits

Evidence for this diagnosis, with no new execution:

- Owner's beta.18 field report (2026-12-15), transcribed in §1: initial
  API-model probe, two `index_refresh()` and `rag_status` before/after.
- Root-cause diagnosis **already verified** in the pinned code
  (`cocoindex 1.0.25`, payload venv and wizard), cited by file:line in
  §3/§4. This phase does not re-derive it: it uses it as source and orders it as R1/R2.
- Specs in force when freezing: `spec-mcp-server` §Amendment beta.18 (D-GATE of
  1 call) and `spec-rag-engine` §Incremental Δ semantics (beta.18 note).

Declared limits:

- The exact split of the second refresh's ~28 min **is not determinable
  from code** (§4): there are three possible sinks and no per-stretch breakdown
  in the field evidence. The log evidence that would close it is requested in §6.
- The gate's 32265 ms are indistinguishable between backoff retries and a
  single slow response (§3): the pinned loop does not log attempts.
- A minor open hypothesis remains (memo of `embed("test")` outside the
  `Environment`, §3): it is neither claimed nor ruled out without verifying the pin, and
  D-GATE2 turns it into a declared requirement/residual.

Labels: **CONFIRMADO** (measured in the field or verified in code) ·
**SOSPECHA DEL DUEÑO** (unverified) · **DECISIÓN** (frozen for beta.19,
not re-litigated).

---

## 1. R1–R2 table: observation → label → reading

### R1 — The gate aborts a refresh the probe measured healthy

| Observation | Label | Reading |
| --- | --- | --- |
| Initial API-model probe (OpenRouter, `nvidia/nemotron-3.5-embed-8b:free`, 4096 dims): `last_probe_latency_ms = 344` | CONFIRMADO | The model answers in 344 ms by the wizard's measurement |
| 1st `index_refresh()`: aborted by `E_PROVIDER_LATENCY` (`latency_ms=32265`, `threshold_ms=10000`, `cause=latency_gate`), indexing nothing; healthy pre/post `rag_status` | CONFIRMADO | The beta.18 gate (1 call) aborts without touching the index; the installation is not degraded |
| The gate measurement (32265 ms) is not comparable to the probe's (344 ms) | CONFIRMADO (§3) | They are two timers over different calls: inside the first go the pinned op's internal retries |

### R2 — The retry takes ~28 min and mislabels 4 of 5 files

| Observation | Label | Reading |
| --- | --- | --- |
| 2nd `index_refresh()`: success after `elapsed_ms=1,706,700` (~28 min), `scanned=5, indexed=1, skipped=4` | CONFIRMADO | The full pass with slow/saturated APIs |
| `files[]`: `00-resources/16-pages.pdf` indexed (`ms=298`); 4 large PDFs (335/444/952/1313 pages.) in `error/extraction_failed` with `ms=0` | CONFIRMADO | The only indexed one is the small PDF; the 4 large ones come out as extraction failure |
| «Los 4 fallos son el límite de requests del proveedor gratuito» | SOSPECHA DEL DUEÑO | Plausible (§4), but `extraction_failed` does not distinguish cause: without the log's real type (§6) it cannot be confirmed |

beta.19 correction: D-GATE2 (§5) for R1 — up to 3 attempts bounded by the threshold,
same measurement as the wizard probe; D-FILE2 (§5) for R2 — `embed_failed` +
`cause` so a provider failure is not disguised as extraction.

---

## 2. Field in one table

| Measure | Field value (beta.18) |
| --- | --- |
| Wizard probe (OpenRouter `:free`, 4096 dims) | `last_probe_latency_ms = 344` |
| Gate 1st attempt | `E_PROVIDER_LATENCY`, `latency_ms=32265 > threshold_ms=10000`, 0 indexed, healthy pre/post `rag_status` |
| 2nd `index_refresh()` | `elapsed_ms=1,706,700` (~28 min), `scanned=5, indexed=1, skipped=4` |
| `16-pages.pdf` | indexed, `ms=298` |
| 4 large PDFs (335/444/952/1313 pages.) | `error/extraction_failed`, `ms=0` on all four |

---

## 3. Verified diagnosis — R1: the gate timer and the probe timer measure different things

**CONFIRMADO in code.** The gate measurement **is not comparable** to the
wizard probe's:

- The gate timer (`flow/tepochcalli_flow/app.py:235-245`) wraps only
  `await op.embed("test")`, but inside go the **internal backoff retries of the
  pinned op** (`cocoindex 1.0.25`, venv's `litellm.py:214-236`:
  408/409/425/429/5xx/transport, backoff 1→30 s, **no attempt cap**,
  default deadline 600 s not overridden at `app.py:203-208`). A `:free` queue
  with 429s turns «one slow call» into «1+2+4+8+16 s of waits +
  the responses».
- The wizard probe with base is **one retry-less ureq POST**, global
  timeout 30 s (`embedder_probe.rs:63-90`, `http.rs:233-243`); with no base,
  subprocess with a timer after imports and
  `litellm.embedding(timeout=120)` (`flow/tepochcalli_flow/__main__.py:451-476`).
  Both timers **exclude construction/imports**.
- The gate builds a **disposable instance per refresh** (`app.py:238`),
  distinct from the write one (`app.py:347`) and the read one
  (`mcp/tepochcalli_mcp/embedder.py:241`): its first use pays
  client/DNS/TLS **inside** the timer.
- The 32265 ms are **indistinguishable** between «several 429s with backoff
  (1+2+4+8+16 = 31 s)» and «one slow response queued on `:free`»: the pinned
  loop does not log attempts, so not even the current log can separate them.
- Minor open hypothesis: possible memo hit of `embed("test")` outside the
  CocoIndex `Environment`. If it occurred, the gate would measure a cache, not the
  provider — in the opposite direction to observing 32 s, but it must be
  excluded by design (D-GATE2 §5 of the plan).

R1 conclusion: beta.18 compared against the 10000 ms threshold a measurement that
includes uncapped retries and cold start. The threshold was not the problem:
what was being timed was.

---

## 4. Verified diagnosis — R2: `extraction_failed` is the drawer where the embedder lands

**CONFIRMADO in code.** A provider failure (exhausted 429/timeout/5xx, or
a hard error) ends as `error/extraction_failed`, and the reported `ms` does not
measure the work it claims to measure:

- The core **has no try on the embed** (`flow/.../app_chunks.py:177`) and
  `_load_core` **collapses every core exception to the same token**
  (`app.py:428-439`); the exception's real type only lives in one
  WARNING log line. That is why the visible symptom is «PDF corrupto» although the
  cause is a rate-limit — exactly the owner's R2 suspicion, which the
  current report can neither confirm nor refute.
- `ms=0`/`ms=298` measure **only the sealing** (`app_chunks.py:300-333`, with
  `started` at `:306`), never extraction nor embed — against what the
  docstring of `models.py:115-127` promises. A core error that took minutes to
  exhaust retries is published as `ms=0`.
- The ~28 min split among three sinks, **with no determinable split
  from code**: per-batch retries (op deadline 600 s/batch),
  sequential per-chunk embeds (`app_chunks.py:176-177`) and markitdown extraction
  in-process with no timeout nor streaming (single 100 MiB cap in
  `source.py:72`; `parsers.py:171-182`).
- A PDF with no text layer produces an honest `ExtractionError` (never 0 chunks
  silently indexed): that case is indeed `extraction_failed` and the beta.19 design
  preserves it.
- Failures **are not memoised**: each pass retries the whole core, so
  a saturated provider is paid in full on every refresh.

R2 conclusion: beta.17's `files[]` vocabulary has a single core-error token
and uses it for two opposite causes (extraction vs embedder);
and its `ms` measures the sealing, not the core. The owner's suspicion (free-tier
limit) is compatible with the code, but the evidence that closes it
is the exception type in the log (§6), not the public token.

---

## 5. beta.19 plan (closed decisions)

Frozen in [spec-mcp-server](../../specs/spec-mcp-server.md) §Amendment
beta.19 (contract) and [spec-rag-engine](../../specs/spec-rag-engine.md)
§Amendment beta.19 (pipeline/core). The wizard probe **does not change**
(`spec-installer-wizard` intact).

| # | Decision | Changes relative to beta.18 | Acceptance (summary) |
| --- | --- | --- | --- |
| D-GATE2 | Per-attempt bounded latency gate, only `litellm` and only in `index_refresh` (after lock; `add_source` stays `latency_gate=False`): the gate op is built **once per refresh** and reused across up to **3 sequential attempts** of the wizard probe's measurement (text `test`, `embed("test")` with `perf_counter` around it, no waits of its own); the gate construction `timeout` = threshold (10000 ms), so expiring it —including `DeadlineExceededError`— counts as a slow attempt and bounds the op's internal retries (one attempt = one bounded call, not a 600 s pass). Cut at the first `<=10000`; abort only if all 3 exceed, with `E_PROVIDER_LATENCY` and additive `details` `{attempts_ms, attempts: 3}` (+ `latency_ms` of the last attempt). Non-deadline failure ⇒ current classification, never `E_PROVIDER_LATENCY`. No memo per attempt (real call; declared residual if the pin does not allow it). Per-attempt log numbers only. Write/read keep their default deadline | From «1 call wrapping uncapped retries» to «3 attempts bounded by the threshold, same op reused» | 3 slow ⇒ abort without touching index/`last_refresh`; one `<=10000` attempt (even the 3rd) ⇒ continues; local/`none` ⇒ 0 extra; declared cost: up to 3 probes before aborting |
| D-FILE2 | Per-file reporting: `extraction_failed` **only** for extraction failures (markitdown corrupt/no-layer, UTF-8, read `OSError`, hash TOCTOU); new stable token **`embed_failed`** for embedder failures in the core (429/timeout/5xx/auth…, vector conversion). Additive `cause` field: always on `error` entries (`null` if unclassified), absent if no-error; closed vocabulary = the flow's real `provider_cause_token` (`config.py:376-399`: `auth`, `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`). `ms` = extraction+chunking+embed (core) + sealing; on error, up to the failure (no spurious `ms=0` except real <1 ms) | From one token for the whole core and a sealing-only `ms` to extraction/embed classification with cause and core time | Provider failure ⇒ `embed_failed` + `cause` (e.g. `rate_limited`); no-layer PDF ⇒ honest `extraction_failed`; no new pass backoff nor OCR; `max_inflight_requests` out of beta.19 |

---

## 6. Pending field evidence (to close the concrete case)

To confirm the R2 suspicion in **this** field session, needed from the log
`.tepochcalli/logs/tepochcalli-rag.log`, **only the types** — no message
detail nor keys (redact any free text before sharing):

1. The `Descartado <ruta>: extraction_failed — <Tipo>` lines of the 4 large
   PDFs (335/444/952/1313 pages.): `<Tipo>` is the real exception today
   only seen in the WARNING (§4). If they are rate-limit/timeout/network types ⇒
   they were embedder failures (the owner's suspicion stands confirmed and
   D-FILE2 would have published them as `embed_failed`); if they are
   `ExtractionError` ⇒ honest extraction and the problem is elsewhere.
2. The `extrayendo` / `extraído en <n> ms` lines per PDF: they separate how much of
   the ~28 min was markitdown extraction versus embeds/retries.
3. The 1st attempt's gate line (verdict with attempts after beta.19;
   in beta.18, the abort line): it anchors `latency_ms=32265` to its log.

Without those lines, §4 holds by code reading but the owner's concrete case
stays **open**: neither the 4 failures' cause nor the 28 min split is claimed.

---

## 7. Declared risks and trade-offs

- **Up to 3 probes before aborting** (vs 1 in beta.18): a saturated
  provider pays all three calls; in exchange, a single transient spike no longer
  aborts a viable indexing. A no-change refresh keeps paying the gate
  (beta.18 trade-off intact, not pre-walked to avoid it).
- **Possible residual memo:** if in `cocoindex 1.0.25` it cannot be cleanly prevented
  that an attempt be served from memoisation outside the `Environment`,
  D-GATE2 demands declaring it residual in the verification diagnosis (§8),
  not disguising it as a real call.
- **No new backoff nor new concurrency in beta.19:** the pinned op's backoff
  already exists (bounded by per-batch deadline) and
  `max_inflight_requests`/concurrency against the provider stays out
  (separate spec if applicable). A saturated free tier will keep being slow;
  beta.19 only stops aborting it over a spike and calling it «PDF corrupto».
- **No OCR:** a no-text-layer PDF stays honest `extraction_failed`.
- **`search` stays gateless** (beta.18 scope intact): a query with a
  slow provider takes whatever the provider takes.

---

## 8. beta.19 close — real verification (2026-12-15)

**Hotfix status:** implemented and verified locally with the figures of
this section, as executed (no silent rounding); commits,
`0.1.0-beta.19` bump and PyPI-only publication pending an order — this
section publishes nothing.

### 8.1 Verification table per front

| Front / suite | Real result | What it asserts regarding D-GATE2 / D-FILE2 |
| --- | --- | --- |
| Documentary freeze | `just md-lint` **0 issues in 90 files** (stays 0 after this close) | D-GATE2/D-FILE2 contracts frozen in specs and exact-quoted `provider_cause_token` vocabulary |
| Python gate | `just python-test-file latency_gate` **16 passed (58,26 s)** —includes the security Info hardening: marker planted in the deadline exception and absence in payload/str and `caplog`— | D-GATE2: up to 3 attempts bounded by the threshold (gate construction timeout = 10000 ms threshold), op built once per refresh and reused; cut at the first `<=10000` attempt; 3 slow ⇒ `E_PROVIDER_LATENCY` with `attempts_ms`/`attempts: 3`; non-deadline failure ⇒ current classification, never `E_PROVIDER_LATENCY`; `locked:true` ⇒ 0 calls; local/`none` ⇒ 0 extra; per-attempt log numbers only; `add_source` exempt (`latency_gate=False`) |
| Python files/`ms` | `just python-test-file refresh_files` **5 passed (73 s)**; real engine in subprocess: 429 ⇒ `embed_failed`/`cause="rate_limited"`/`ms≥50`, corrupt ⇒ `extraction_failed`, docx indexed with core `ms` | D-FILE2: embedder failure ⇒ `embed_failed` + `cause` from the closed vocabulary; extraction failure ⇒ honest `extraction_failed`; `ms` = core up to the failure + sealing (no spurious `ms=0`); no `cause` on wire no-error entries |
| Python quality | green `just quality`: clean ruff, fmt-check **328 files**, strict mypy **44 files**, **904 unit passed (134 s)**, rust-lint included with no Rust changes | No contract or type regression in flow/MCP after wiring the 3-attempt gate and `files[]` reporting |
| Engine | `just test-engine` **85 by composition**: 1st run 83 passed / 2 failed (990,74 s pytest; 999 s recipe), both intentional beta.19 shape failures (`"cause": None`; real `ms` 14 in `extraction_failed`; the `broken_symlink` skip keeps `ms=0` because it is born in the shadow walk, `app.py:620`, outside core/sealing); adjustment only in `tests/integration/test_documents.py` and focused re-run of those 2 tests: **2 passed (132,50 s)** | `index_refresh`/`files[]` shapes at the flow layer after the lock and before walking any file; PDF headings stay `null` unchanged; write/read keep their default deadline |
| MCP tools | `just test-mcp-tools` **82 passed** (pytest 1586,32 s; recipe 1595 s), with no edits | MCP wiring of the 3-attempt gate and `files[]` (`embed_failed` + `cause` + core `ms`); `search`/conversion with no gate and no change |
| Security (beta.19 diff) | **GO** — 0 new Critical, 0 High, 0 Medium, 0 Low; 2 Info: (1) tautological marker test on the attempts path ⇒ closed BEFORE publishing (marker planted in the deadline exception + absence in payload/str and `caplog`); (2) this §8 pending ⇒ closed with this task | The gate attempts path leaks no provider text to the wire nor to the log via exception, and its test asserts it with a planted marker (not tautological) |
| Gate memo (cocoindex 1.0.25 pin) | Verified in the pin: `embed("test")` outside the `Environment` cannot be served from memo (`function.py`: `parent_ctx is not None` required) ⇒ **no residual by that route** | Measured D-GATE2: each gate attempt is a real provider call, not a cache (§3, minor hypothesis closed) |
| Final sweep over the full tree | `just test-mcp-wire` **33 passed** (433,53 s pytest; 434 s recipe —under TD-38's 600 s informative limit in this run, with no regression nor improvement claimed: inter-run variability is known—) · `just test-acceptance` **10 passed (2,23 s)** · `just bench-smoke` **PASS, Δ 2566 ms < 10000 ms** (cold 34789 ms, scanned=50/indexed=50, n=1 with no percentile; `bench-run-20261216T020116Z.json`) · `just md-lint` **0 issues / 90 files** | Wire shapes (including the `E_PROVIDER_LATENCY` row with `attempts_ms`/`attempts`), golden acceptance and delta benchmark green on the already-corrected tree |
| Field (owner retry) | **Not executed in this verification** — still depends on the §6 evidence | With a saturated `:free` provider: a transient spike no longer aborts if one attempt enters threshold; provider failures are published as `embed_failed` with their `cause` (asserted in subprocess with a real engine, not in the field vault) |

### 8.2 Declared residuals (undisguised)

- **Concrete cause of the 4 `extraction_failed` and split of the ~28 min
  indeterminable** without the §6 log lines (exception types and
  `extrayendo`/`extraído` stretches): the request to the owner stays open; §4 holds
  by code reading, but the concrete field case is not closed.
  **[Post-close amendment 2026-12-15]** — closed by the field logs received
  after this close: see §8.3 (the 4 PDFs were indeed extracted; cause =
  exhausted daily free quota, retried to the per-batch deadline). The
  preceding text stays intact as history; it is not silently rewritten.
- **Twin `api_cut` pattern on the read route intact** (`embedder.py`):
  still carries scrubbed `str(exc)` outside the gate path; it is the same
  pattern the security corrector closed on the attempts path and remains
  a candidate for an analogous corrector, **outside beta.19**.
- **Local WARNING with exact-match scrub** (log with `0600` permissions,
  never the wire): pre-existing residual of the core path, unchanged in
  beta.19.
- **`latency_ms` of an attempt cut by deadline is a time bound
  ≈ threshold by design**: the gate construction timeout (= threshold) bounds
  the attempt, so the original `>10000 ms` magnitude is not preserved in the
  reported value.
- **Legitimate `ms=0` only in shadow-walk skips** (e.g. `broken_symlink`,
  born at `app.py:620`, outside core/sealing); in all other errors
  `ms` measures the core up to the failure.
- **At flow level (`asdict`) no-error entries also carry
  `cause: None`**: the wire filters it —only `error` entries expose it—,
  but the internal dict does not distinguish «absent» from «null».
- **`test-engine` green by composition** (83 intact passed + 2 focused
  after the shape adjustment in `test_documents.py`), not a full re-run after
  that adjustment: the full suite was not re-executed on the final tree.
- **`test-engine` (999 s) and `test-mcp-tools` (1595 s) times over the
  TD-38 informative limit** (600 s), with no failure; and `test-mcp-wire` under that
  limit in this run (434 s) **with no improvement claimed**: run-to-run
  variability is known.
- **`bench-smoke` with n=1 does not substitute p95**: PASS of delta with a single
  sample (Δ 2566 ms, `bench-run-20261216T020116Z.json`), with no percentile.
- **PDF headings:** stay `null` unchanged (markitdown's PDF carries no
  ATX; no new heuristic in beta.19).
- **D-GATE2 trade-off:** a no-change refresh with an API provider likewise pays
  up to 3 probe calls in the worst case (1 in beta.18).

### 8.3 Post-close addendum — field log evidence and D-ATTEMPTS decision (2026-12-15)

After §8 closed, the owner's field logs arrived that §6 asked for: they close
the concrete case (R2/§4) and motivate an attempts-policy addendum —
**D-ATTEMPTS**, approved by the owner and frozen in
[spec-mcp-server](../../specs/spec-mcp-server.md) §Amendment beta.19 (D-ATTEMPTS
addendum) and [spec-rag-engine](../../specs/spec-rag-engine.md) §Amendment
beta.19 (D-ATTEMPTS addendum). beta.19 is committed locally **unpublished**
(express owner pause; branch `release/v0.1.0`): this addendum is corrected in
beta.19 **before** publishing.

#### (a) Log evidence and closed conclusion

Failed refresh of `elapsed_ms=1,706,700` (~28 min; the same as §2):

| PDF | Extraction per log (`extrayendo`/`extraído`) | Result on the pass |
| --- | --- | --- |
| 335 pages. | 230348 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 444 pages. | 427030 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 952 pages. | 422341 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 1313 pages. | 489916 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 16 pages. | 21327 ms | sole indexed |

- The 4 large PDFs **were indeed extracted** (table times) and failed
  afterwards, at the embed: first 429 `free-models-per-min` (20/min limit,
  `remaining=0`) and then 429 `free-models-per-day` (50/day limit,
  `remaining=0`; the error itself offers as remedy the daily reset or adding
  credits). Retries reached **attempt 23** and the pass closed
  with `DeadlineExceededError` ×4 (beta.18 label; the real type is the
  op deadline reached after exhausting retries).
- **Closed conclusion (CONFIRMADO):** it was neither extraction nor corruption — the
  same PDFs indexed in prior refreshes of the same log —; it was the
  **exhausted daily free quota**, retried to the per-batch deadline
  with ≤4 cores in flight. §6 stands closed and the R2 suspicion confirmed in
  cause (and corrected in shape by D-FILE2 + this addendum).
- Minor noise with no effect: `Task was destroyed… LoggingWorker` on a prior
  **successful** refresh (`indexed=3`): teardown of the probe loop.

#### (b) Owner decision — D-ATTEMPTS, with its numbers

Pin facts (`cocoindex 1.0.25` / `litellm 1.110.4`, verified in the
venv; not re-derived here): the `LiteLLMEmbedder` op exposes no attempt cap
and retries the retryable (429/408/409/425/5xx/transport) with
backoff 1→2→4→8→16→30→30… inside its `timeout` (default 600 s); layer
deadline→maximum-attempts equivalence: 30 s=5, 60 s=6, **120 s=8** (starts 0,
1, 3, 7, 15, 31, 61, 91), 600 s=24 — the log's «attempt 23» is that layer, and
each layer attempt can be ≤3 HTTP (openai SDK, `openai/<id>` branch). The
loop neither reads `Retry-After` nor `X-RateLimit-Reset` nor distinguishes the per-minute 429
from the daily one.

- **N1 — write deadline = 120 s:** the write lifespan's op is
  built with `timeout=120` via the existing constant
  `EMBED_TIMEOUT_SECONDS=120` (`config.py:366`, creating no other) ⇒ max. 8
  layer attempts per call. Only the `litellm` branch (the local op receives no
  `timeout`); the gate keeps its own deadline = threshold (10 s), intact.
- **N1b — read deadline = 120 s:** the read op (MCP read path)
  is likewise built with `timeout=120`; the caller's visible bound does not
  change (already 120 s), but the zombie coroutine of up to 600 s that
  held the lock after the caller's timeout disappears.
- **N2 — per file (unchanged):** a failed embed batch declares the
  file `embed_failed` (D-FILE2 status quo).
- **N3 — per-refresh circuit-breaker W=3:** cores (unique content) with
  `embed_failed` are counted in completion order; a success resets the
  consecutive ones; at the 3rd consecutive failure the breaker trips and stays
  **latched** for the rest of the pass (a later in-flight success does not
  re-arm it). At the start of a MISS core's body (before extracting), if it is
  tripped, abort without extraction by raising the embed failure with the last stored
  `cause`; memo hits do not run the body and stay
  immune. Cores already in flight are not cancelled (no cross-token in the
  pin) and run to their deadline in parallel; tripped pending ones
  exit `embed_failed` with the last `cause` and `ms` ≈ 0 (sealing only), the
  already-indexed stay indexed and the refresh returns its normal `RefreshReport`,
  with no new tool exception. It holds for any provider and
  also for `add_source` (same pass, `latency_gate=False`).
- **Gate intact:** with no network from the start, the gate aborts at 30 s
  (3×10 s) with `E_PROVIDER_LATENCY` and zero files touched; the breaker is not even
  armed. **`cause`:** `DeadlineExceededError` inherits from `TimeoutError` ⇒
  `provider_cause_token` (`config.py:395`) already classifies deadline death
  as `timeout`, with no table change — on cut, the original 429 is lost
  —; `rate_limited` only if the 429 itself emerges without exhausting the
  deadline. The local log keeps the provider detail (beta.17/18 scrub
  intact).
- **Expected effect on this case (policy estimate, not measurement):**
  commanding route ≈ longest extraction (489916 ms) + new embed deadline
  (120 s) ≈ **610 s versus 1706700 ms** observed: **−62 %** expected,
  because pending ones no longer pay retries to 600 s per batch after the
  3rd consecutive failure.

#### (c) Correction in beta.19 before publishing — real corrector verification

The D-ATTEMPTS addendum was implemented in the corrector delta on beta.19
(timeout 120 s on write and read with the existing constant + breaker
W=3: counting in `_load_core`, pre-extraction check in the miss core's body,
latching and pending semantics of §(b)) and verified with the
following figures, as executed. Intact: the D-GATE2 gate
(3 attempts × threshold, abort at 30 s with no network), D-FILE2
(`embed_failed`/`cause`/core `ms`) and the log/payload scrub. The
§8.1 figures are pre-addendum beta.19's.

| Front | Real corrector result | What it asserts |
| --- | --- | --- |
| 120 s timeouts | `embed_breaker` **6 passed**, captures-verified timeouts: lifespan **120**, real op `_timeout==120s` versus **600 s with no parameter**, read **120** | Write and read are bounded to 120 s (max. 8 layer attempts per call versus 24 at 600 s), reusing the single existing constant |
| Breaker W=3 | `embed_breaker` **6 passed** (state: 2 failures do not trip / 3rd does with last `cause` / reset with no unlatching; the body aborts before extracting) · `refresh_files` **6 passed** (real engine with an always-429 embedder recording to a side file: 8 docs, **0 indexed**, all `embed_failed`/`rate_limited`, between 3 and 6 docs reached the embedder, ≥2 pending without touching it and with `ms` lower than all real work) | At the 3rd consecutive embed failure the breaker latches; pending ones exit `embed_failed` with no extraction nor embedder call and with sealing-only `ms` |
| Targeted tests and quality | `latency_gate` **16 passed** · green `just quality`: clean ruff, fmt **329 files**, strict mypy **44 files**, **912 unit passed** (101 s) | The D-GATE2 gate and type/style contracts stay intact after the addendum |
| Engine / MCP tools suites | `just test-engine`: **85 by composition** —1st run **84 passed / 1 failed** (pytest 2132 s; recipe 2150 s), the failure was the source literal `_build_embedder(config)` at `test_pipeline_integration.py:470` (the addendum changes the lifespan call), adjusted to the full call keeping the order assertion and focused re-run: **1 passed (76,59 s)**— · `just test-mcp-tools`: **82 passed** (recipe 1256 s), with no edits | Wire and engine shapes green on the corrected tree; `test-engine` green by composition, not by full re-run after the adjustment |
| Delta security | **GO, 0 findings** (Critical/High/Medium/Low/Info = 0): module holder restored on all `refresh_blocking` paths (`locked` creates no state at all; gate/cancellation/exception via `finally` with captured previous); `cause_token` only from the closed vocabulary or `null`; 120 timeouts reusing the single constant | No provider-text leak to the wire nor to the log by the addendum, no duplicated constants |
| Final sweep | `just test-mcp-wire` **33 passed** (392 s) · `just test-acceptance` **10 passed** (2 s) · `just bench-smoke` **PASS, Δ 1935 ms** (n=1, cold 26548 ms, 50/50; `bench-run-20261216T035710Z.json`) · `just md-lint` **0 issues / 90 files** | Wire, golden acceptance and delta benchmark green on the final tree |
| Deadline inheritance (pin) | Verified in the venv (debugger): `DeadlineExceededError` inherits from `TimeoutError` ⇒ `cause:"timeout"` on deadline deaths **without touching the table** | Current classification covers the deadline with no new vocabulary |

**Declared implementation deviation:** the breaker's transport is
a module holder (`_active_breaker`, the pre-existing `_active_roots` pattern) and **not**
`ContextVar` as the initial brief prescribed — the
engine test falsified it (Rust core tasks do not inherit the calling thread's context: the 8 docs reached the embedder); the evidence stayed in the
holder's docstring. The frozen specs do not name the mechanism, with no
conflict.

**Addendum residuals (undisguised):**

- **The holder assumes lock-serialised passes:** two
  concurrent in-process refreshes would demand another transport; today the lock
  prevents it.
- **The probability of aborting a viable indexing** (batch savable
  between 120–600 s) stays **unquantified** (it depends on the quota
  window).
- **`cause:"timeout"` on deadline deaths loses the original 429**
  (owner decision, pin limitation); the local log keeps the
  provider detail.
- **`test-engine` green by composition** (see the suites row): the
  source-literal adjustment was focused re-run, not the whole suite.
- **`Task destroyed… LoggingWorker` noise** may keep appearing upon
  closing the probe loop (observed harmless in the field, unchanged in
  this addendum).
- **`api_cut` and the other §8.2 residuals intact.**

Publication stays paused: beta.19 is not published as it stands
committed locally; the corrector delta's commits, the
bump and publication remain to be ordered.

### 8.4 Conclusion (amended by §8.3)

It replaces the previous close («Ready for commits + PyPI-only
beta.19 bump/publication»): the local commits already exist, publication is paused
and D-ATTEMPTS is already implemented and verified locally (§8.3(c));
the corrector delta's commits, the bump and
publication remain to be ordered.

---

## References

- Contract: [spec-mcp-server](../../specs/spec-mcp-server.md) §Amendment
  beta.19 · [spec-rag-engine](../../specs/spec-rag-engine.md) §Amendment
  beta.19 and §Incremental Δ semantics (gate)
- Previous diagnoses: [beta17-field-report](fix08-beta17-field-report.md) (D-GATE
  beta.18, §8 closed) · [beta16-field-report](fix07-beta16-field-report.md)
- Cited code: `flow/tepochcalli_flow/app.py:203-208,235-245,347,428-439` ·
  `app_chunks.py:176-177,300-333` · `config.py:376-399` (`provider_cause_token`)
  and `:363` (`LATENCY_GATE_THRESHOLD_MS`) · `models.py:115-127` · `source.py:72`
  · `parsers.py:171-182` · `mcp/tepochcalli_mcp/embedder.py:241` · pinned op
  `cocoindex 1.0.25` (`litellm.py:214-236`, venv) · wizard probe
  `embedder_probe.rs:63-90`, `http.rs:233-243`, `flow/__main__.py:451-476`
