# Close diagnosis — Field observations on beta.24 (beta.25 cycle)

> Field cycle over `0.1.0-beta.24`: after an embedder swap to granite the model-mismatch rebuild spun ~950 s per attempt forever — a fresh child exiting rc=0 with `indexed=0`/`skipped=5`, the previously indexed rows retained, and the index still holding `[granite, mpnet]` against a configured `granite`. Root cause, the ADR-034 wipe-then-rebuild fix, verification figures with their honest caveats, and residuals follow; cycle state is §6.

## 1. Field evidence on beta.24

- **The swap that never lands:** `index_refresh` on `E_MODEL_MISMATCH` spawns the beta.23 fresh-subprocess “rebuild”, but its child exits rc=0 having indexed nothing; the retry loop repeats the same ~950 s pass indefinitely.
- **Attempt duration 952.15 s** for the observed cycle (the two logged attempts below measure 1,011,594 ms and 937,238 ms end to end).
- **Rows retained: 6,352** — the LanceDB rows declared under the previous model survive every “rebuild” attempt untouched.
- **Index models `[granite, mpnet]` vs configured `granite`:** the sidecar was never resealed (and must not be — the beta.24 postcheck holds), so `rag_status` honestly reports the mixed provenance of the retained rows.
- **`last_refresh_roots=[]` explained:** roots are rewritten only after a passing postcheck; with every attempt failing the postcheck, the recorded roots stay at their never-refreshed value. `[]` does not mean “no roots configured”.

## 2. Root cause and mechanism

### Per-file isolation + lifespan swallow → rc=0 with nothing indexed

The engine isolates each file: `_load_core` catches embed exceptions per content and records a typed `embed_failed` (`app.py:428-449`, `Discarded %s: embed_failed`). The failing core then raises `RuntimeError(reason)` (`app_chunks.py:476`), which the CocoIndex lifespan exception handler (`app.py:319`) absorbs — by design for a normal delta pass, where one bad file must not kill the pass. In a *rebuild* child the same isolation is fatal to the semantics: every file fails, every failure is swallowed, and the child exits 0 with `indexed=0`/`skipped=5`.

### Breaker aborts the unattempted files

The per-pass embed breaker (W=3 consecutive failures, `app_chunks.py:174-195`) trips after the third `embed_failed` and aborts the remaining cores with the breaker's prefixed token: files 4–5 are never genuinely attempted, so even their `files[]` entries are placeholders, not evidence.

### Retention: a delta pass never deletes

Nothing in the beta.23 “rebuild” purged anything — no wipe ever existed. A delta pass only upserts memo-miss chunks; rows of files whose embed now fails are simply not rewritten and stay in LanceDB under the old model. The cause behind the first failure was also invisible: the beta.24 JSON failure log capped the child stderr tail at 500 chars, truncating the `Discarded … embed_failed` line that names it.

### Refuted hypotheses

- **H1 (memo short-circuit) — refuted:** the memo already misses on a model change (chunk identity is embedder-dependent); the child really re-embeds, and really fails.
- **H4 (dimension change as the observed failure) — refuted as observed:** the field failure is `embed_failed` per file, not a dimension error. A dimension change does recreate the table — which is precisely why it masked retention in the harness (§4).

### History

`4d17c57` (beta.23) assumed child delta ≡ rebuild: a fresh subprocess seemed to guarantee a clean re-embed, but delta semantics retain failed files' rows. `dad5aeb` retired the wizard `reindex`, leaving the MCP fresh-subprocess delta as the only rebuild path — so its retention bug became the whole swap story. Beta.24 (`77a5a05`) added an honest postcheck (no false reseal) but no purge, converting a false success into an honest infinite retry loop.

## 3. Fix — ADR-034 (`313bf25`) + wipe-then-rebuild (`a98860d`)

ADR-034 (Accepted, owner order 2026-12-22) supersedes spec-embeddings' “not emptied by hand” and amends `spec-mcp-server`/`spec-rag-engine`; wire shapes/codes unchanged. Implementation: additive internal flow-CLI `refresh --rebuild` (wizard and normal delta never pass it). In the fresh child, after the lock and the latency gate, **preflight before wipe**: build the embedder and embed a control phrase — a preflight failure leaves the old index intact. Only then wipe exactly the LanceDB dataset dir and the CocoIndex engine-state dir (never the flock file — unlinking it would split the lock — never the `index-meta.json` sidecar, with empty/vault-root/equal-path guards), and rebuild with the embed breaker **unarmed** so every file gets a genuine attempt and `files[]` is truthful. Server-side, the postcheck gains the anti-vacío guard: `scanned>0` with `indexed==0` fails typed `E_MODEL_MISMATCH` naming the pre-wipe models, sidecar and roots untouched; partial success passes with the report. Log-only observability: the first `Discarded … embed_failed` cause (scrubbed, 300 chars) and the child error-file count/reasons ride `fresh_refresh_done`/`postcheck_failed` — never the wire.

**Tradeoff (ADR-034):** once preflight passes and the wipe has happened, an all-fail rebuild leaves an honestly empty index (typed error, no false sidecar) instead of a mixed one — empty and truthful beats populated and wrong; re-running `index_refresh` after fixing the embedder is the recovery.

## 4. Verification (real figures) and the honest caveat

Foreground `just` recipes only, branch `release/v0.1.0`, HEAD `a98860d` (pre-bump) and bump tree `b2ff1b6` (post-bump); `test-mcp-tools` re-run by this publisher on `a98860d` because `server.py` changed this cycle — not cited from any prior run:

| Gate | Result |
| --- | --- |
| `just quality` (pre-bump `a98860d`) | EXIT 1 — **1052 passed, 1 failed**: known flake `test_latency_gate_litellm_fast_probe_is_first_and_continues` (§5) |
| `just python-test-file test_latency_gate_litellm_fast_probe` (pre-bump solo) | EXIT 0 — **1 passed in 45.67 s** |
| `just quality` (post-bump tree) | EXIT 1 — **1052 passed, 1 failed**: same flake; solo rerun EXIT 0 — **1 passed in 43.49 s** |
| `just rust-ci` (pre- and post-bump) | EXIT 0 — **827 passed / 0 failed / 4 ignored** both |
| `just md-lint` (pre/post-bump) | EXIT 0 — **0 issues in 101 files** |
| `just test-mcp-tools` (`a98860d`) | EXIT 0 — **82 passed** (pytest 738.13 s; recipe reports 805 s vs the 600 s soft cap, TD-38) |
| `just python-test-file test_mcp_swap_rebuild_beta23` | EXIT 0 — **16 passed in 373.57 s** (13 pre-existing + 3 ADR-034: purge, all-fail, preflight-intact) |

**Honest caveat — the partial-bravo harness passed pre-fix.** The pre-existing partial-success harness swapped across a dimension change (8→16): LanceDB recreates the table on a dimension change, so the old rows vanished for the wrong reason and the retention bug stayed masked. Retention is instead proven by (a) the field log itself — 6,352 rows and models `[granite, mpnet]` surviving two rc=0 `indexed=0` attempts with `postcheck_failed` and the sidecar intact — and (b) the new fail-first tests: the all-fail and preflight cases failed against the pre-fix code (**2 failed**) and pass after `a98860d`. No same-dimension field swap is claimed.

**Still undetermined:** why granite embedding itself fails on the owner's device. The mechanism above explains why that failure was invisible and unrecoverable; it does not name the embedder failure. Beta.25 now logs the first `Discarded … embed_failed` cause, so the next field attempt will show it (§5).

Not run (declared): full `just ci` and `just coverage` omitted this cycle per beta.20–24 PyPI-only practice established with the owner; accepted residual, never silent (§5–§6).

## 5. Honest residuals

- **Full suite omitted:** `just ci` / `just coverage` skipped per owner-established beta.20–24 practice; declared in bump and close bodies, CHANGELOG and §6.
- **Embedder health on the owner device — open:** the root cause of granite's `embed_failed` on that device is still undetermined; beta.25 captures the first cause in the log, pending the beta.25 field attempt to name it.
- **TD-92 still open:** no real-GPU run this cycle.
- **Latency-gate flake (pre-existing):** `test_latency_gate_litellm_fast_probe_is_first_and_continues` failed under load in both pre- and post-bump `quality` (litellm import `_ModuleLock` deadlock) and passed solo both times (45.67 s / 43.49 s). Declared, not hidden by the solo passes.

## 6. Cycle state

- **Bump:** `b2ff1b6` («chore: prepara la versión 0.1.0-beta.25»), exact mirror of `3e12236` (beta.24): same 16 files, locks via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`), CHANGELOG `## [0.1.0-beta.25] - 2026-12-22` declaring PREPARED LOCALLY, NOT published.
- **Pre-publish evidence:** `https://pypi.org/pypi/tepochcalli/0.1.0b25/json` → HTTP **404** before publication.
- **Published only on PyPI (single attempt, EXIT 0):** via `just pypi-publish-beta`, no tag, no GitHub Release, no push. Wheel `tepochcalli-0.1.0b25-py3-none-manylinux_2_39_x86_64.whl` (14,958,246 B, `upload_time` 2026-12-22T18:11:26.855766Z, sha256 `8786e2526fde608c337df6fc3a39ec9928e1f39a0b5dc06a201b167193a95f36`); `rust-wheel-verify` OK inside the recipe (payload 956 = `git ls-files`, local probe OK) and the script CONFIRMED `0.1.0b25` with 1 file on PyPI. Full `just ci`/`just coverage` omitted per beta.20–24 practice (§5).
- **Rollback:** `0.1.0b25` filename immutable once published; correction demands a new version, never reuse — no tag, GitHub Release or push here.
