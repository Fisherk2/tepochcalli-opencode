# Close diagnosis — Field observations on beta.23 (beta.24 cycle)

> Field cycle over `0.1.0-beta.23`: an install that could close green with an unusable CUDA device, a download stalled at 0%, a local benchmark raising a `files[]` question, and a swap rebuild that resealed a mixed index under a false sidecar. Root cause and fix per observation, verification figures and honest residuals follow; cycle state is §5.

## 1. Field observations on beta.23

- **Obs. 1 — Install device gap:** V-20 is opt-in and `verify_installation` checked structure only, so Install / `config embedder` with `cuda*` over a CPU torch build closed green.
- **Obs. 2 — Download stall at 0%:** minutes at 0% with an `unauthenticated` warning before `Fetching` started.
- **Obs. 4 — Local mpnet benchmark:** first local-provider run (`paraphrase-multilingual-mpnet-base-v2`); 7 scanned/indexed vs 6 entries in `files[]`; per-file times not adding up to elapsed.
- **Obs. 6 — Swap rebuild resealed falsely:** the fresh child indexed 3/7 files into a mixed index, yet the sidecar was rewritten as if the rebuild had succeeded.
- **Obs. 7 — Slow rebuild timed out:** a partial pass measured 876,869 ms inside the 900 s envelope, and the `fix_hint` prescribed the very call that had just failed.

## 2. Root cause and fix per observation

### Obs. 1 — Device verified before closing green → `9815292`

Root cause: skipped gate plus structural-only verify let an unusable `cuda*` persist. Fix: I5 runs a minimal torch probe (no model load) when the gate is skipped, same interactive CPU retry; `verify` and both config writers (C3, V-08) reject `cuda*` + `cpu` extra before persisting, sole remedy `config embedder`. Real `cu126` GPU run stays residual TD-92 (§4).

### Obs. 2 — README stall row, no wizard code → `a2aaffd`, `084d3ff`

Disposition (owner decision): documentation only. The stall is HF's anonymous metadata phase before first `Fetching` — no percentage during it, rate-limit retries can extend it; an exported token does not speed up this wizard download. README Troubleshooting is now end-user only (developer rows deleted, exit 41/42 taxonomy removed). No wizard code touched.

### Obs. 4 — `files[]` by design + parallelism → `6d8657e`, `77a5a05`

No semantics change: `files[]` lists only binary documents and files with problems, so 7 vs 6 (seventh is text) is expected; parallelism (up to 4 in flight) overlaps per-file times, whose sum must never be compared with wall clock. Semantics pinned by test (6 binary + 1 text ⇒ scanned 7, `len(files)` 6). Benchmark registered in `README.md` §Local provider (beta.23), same six-document corpus as beta.22 API table: internal `elapsed_ms` 658227 ms, wall clock 686845 ms.

**Locale-trap correction:** integer-ms values in the README tables are authoritative exactly as reported; locale grouping in field notes (dots/commas as thousand separators) is grouping, never decimal fractions — read every §Performance figure as integer milliseconds. Field device not recorded; no search latency/token claim made.

### Obs. 6 + Obs. 7 — Postcheck, passthrough, 3600 s, JSON log → `77a5a05`

Obs. 6 root cause: fresh child isolated per-file failures, exited 0 with a partial reseal; parent dropped child `files`/stderr and rewrote sidecar/roots with no postcheck — false sidecar over a mixed index. Obs. 7 root cause: 900 s inside the measured envelope (partial pass 876,869 ms) collapsed slow rebuilds into a `fix_hint` loop.

Fix: `_refresh_once` rechecks `_index_mismatch()` after invalidating the models cache, updates sidecar/roots only then; still-mismatched answers typed `E_MODEL_MISMATCH` with fresh models, both untouched. Fresh path passes child `files` through cleaned (omitted when empty); bound 3600 s safety ceiling; `FIX_MODEL_MISMATCH` prescribes `index_refresh`, then `.tepochcalli/logs/tepochcalli-rag.log`, then `uvx tepochcalli config embedder`. Failures log one JSON object per line in the rotating log (scrubbed, stderr tail ≤500 chars, never on the wire).

### ADR front (owner authorization 2026-12-21) → `092fac9`, `98f6071`, `999ebb3`

ADR-018/025 deprecated (replaced by ADR-029/030, bodies byte-identical), ADR-026 restored Accepted; partial-supersession notes on 18 Accepted ADRs (decision text untouched); indexes corrected (324 rules, 40 skills, TUI gone, census through ADR-033); payload `pyproject.toml` comments translated, values byte-identical.

## 3. Verification (real figures)

Foreground `just` recipes only, branch `release/v0.1.0`, from clean `77a5a05`:

| Gate | Result |
| --- | --- |
| `just quality` (pre-bump `77a5a05`) | EXIT 1 — **1049 passed, 1 failed**: known flake `test_latency_gate_litellm_fast_probe_is_first_and_continues` (§4) |
| `just python-test-file test_latency_gate_litellm_fast_probe` | EXIT 0 — **1 passed in 33.96 s** (solo rerun) |
| `just quality` (post-bump tree) | EXIT 0 — **1050 passed** (pytest 159.89 s) |
| `just rust-ci` (pre- and post-bump) | EXIT 0 both — **827 passed / 0 failed / 4 ignored** |
| `just md-lint` (pre/post-bump; 0/100 with this doc) | EXIT 0 — **0 issues** |
| `just test-mcp-tools` | **82 passed** — cited from mcp-builder at `77a5a05`, not re-run (487 s suite exempted) |

Not run (declared): full `just ci` and `just coverage` omitted this cycle per beta.20–23 PyPI-only practice established with the owner; accepted residual, never silent (§4).

## 4. Honest residuals

- **Full suite omitted:** `just ci` / `just coverage` skipped per owner-established beta.20–23 practice; declared in bump and close bodies (§3, §5).
- **TD-92 still open:** no real-GPU `cu126` run this cycle; Obs. 1 verifies the device-usability seam, not field GPU proof.
- **Swap at seam level:** mixed-table real-engine swap covered at seam level; existing real A→B proves row rewrite, no full mixed run claimed.
- **`locked:true` mismatch:** mismatch-while-locked now answers a typed error instead of resealing.
- **Latency-gate flake (pre-existing):** failed in pre-bump `quality` under load, passed solo (33.96 s) and in post-bump `quality` (1050). Declared.
- **Mirror leftover `deps_delta.rs:347`:** fixture still names `0.1.0-beta.22`; exact-set mirror of `15eb3a9` excludes it, no assertion compares it.

## 5. Cycle state

- **Bump:** `3e12236` («chore: prepara la versión 0.1.0-beta.24»), exact mirror of `15eb3a9`: same 16 files, locks via `just` (`rust-lock-refresh`, `payload-lock`, `third-party`), CHANGELOG `## [0.1.0-beta.24] - 2026-12-21` declaring PREPARED LOCALLY, NOT published.
- **Pre-publish evidence:** `https://pypi.org/pypi/tepochcalli/0.1.0b24/json` → `{"message": "Not Found"}` (HTTP **404**) before publication.
- **Published only on PyPI (single attempt, EXIT 0):** via `just pypi-publish-beta`, no tag, no GitHub Release, no push. Wheel `tepochcalli-0.1.0b24-py3-none-manylinux_2_39_x86_64.whl` (14,955,098 B, `upload_time` 2026-12-21T18:08:02, sha256 `29b62079659b31bb93da06b8ccfa1a546b2b1f75053f6fd957dabd7df15c4e31`); `rust-wheel-verify` OK inside the recipe (payload 956 = `git ls-files`, local probe OK) and the script CONFIRMED `0.1.0b24` with 1 file on PyPI. Full `just ci`/`just coverage` omitted per beta.20–23 practice (§4).
- **Rollback:** `0.1.0b24` filename immutable once published; correction demands a new version, never reuse — no tag, GitHub Release or push here.
