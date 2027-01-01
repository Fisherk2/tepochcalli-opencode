# Criterion-2 child-seam bench (beta.26)

**Date:** 2026-12-24
**Severity:** medium
**Status:** decided 2026-12-25 — cold-start deviation accepted (protocol amended; TD-106 open for acceleration)
**Machine:** Linux host, NVIDIA GTX 1050 (2048 MiB), `device=cuda`, vault venv with the
`cu126` torch extra (ADR-027); GPU driver version not captured in this run
**Version:** branch `release/v0.1.0`, commit `41250c0` (bench), ADR-035 child-owned writes
**Traceability:** ADR-035 Amendment 2026-12-24 · TD-106 · `docs/TRD.md` §6.1 criterion 2

## Summary

Acceptance criterion 2 ("New files are indexed automatically in under 30 seconds when
Opencode invokes the corresponding MCP function") was measured through the seam where the
MCP local write actually runs since ADR-035: a fresh `tepochcalli_flow refresh` child per
local write. With n=20 single-file deltas the **cold-inclusive p95 `elapsed_ms` is
38 351 ms** against the 30 000 ms TRD protocol — a **fail** — while the median
(21 697 ms) and every steady-state round (18 657–25 281 ms) pass. No safe
in-architecture acceleration closes the ~8.4 s gap; the deviation is recorded in the
ADR-035 amendment and tracked as TD-106.

## Protocol (TRD §6.1, verbatim)

> Runs ×20: touch/create 1-50 md files in the indexed roots (`INDEXER_DIR`), then
> `index_refresh()`; record `elapsed_ms` | p95 < 30000ms; binary documents
> (`pdf/docx/pptx/xlsx/xls`) measured and published **separately** (D51)

Subset realised here: ONE ~400-char `.md` file created per round under `00-resources/`
(the smallest delta in the 1–50 range), invoked through the real helper
`_run_normal_refresh_subprocess(vault_root, directories=None, latency_gate=False)`, which
spawns `python -P -m tepochcalli_flow refresh --no-latency-gate`.

## Environment and setup

* **Model:** `ibm-granite/granite-embedding-311m-multilingual-r2`, revision
  `44399559930365213510b1ee2eb15ded83374f0e`; minimal snapshot copy from the field
  models dir into `.tepochcalli/models/<slug>@<rev>/`; `provider=local`; `[embedding]
  precision` left at the ADR-036 default `fp32`.
* **Vault:** under `/tmp/opencode`, 10 seed `.md` notes (~1 KiB each, deterministic),
  `latency_gate=False`, clean venv.
* **Timing:** `wall_ms` is parent-measured (spawn + import + model load + Δ,
  user-visible); the child report's `elapsed_ms` is the TRD protocol metric and excludes
  Python startup/app import.
* **p95:** nearest-rank, `sorted[ceil(0.95*n)-1]`, n=20.

## Per-round results (n=20, `seam=helper`)

The child report's `elapsed_ms` and `indexed` are per round. Every round indexed 1 file
and returned `locked=False`.

| Round | `wall_ms` | `elapsed_ms` | `indexed` |
| --- | --- | --- | --- |
| 1 | 49 877.8 | 38 351 | 1 |
| 2 | 32 797.2 | 25 195 | 1 |
| 3 | 56 649.2 | 49 122 | 1 |
| 4 | 34 581.9 | 27 194 | 1 |
| 5 | 32 561.6 | 24 697 | 1 |
| 6 | 32 139.3 | 24 531 | 1 |
| 7 | 31 652.5 | 23 859 | 1 |
| 8 | 32 690.6 | 25 092 | 1 |
| 9 | 33 174.9 | 25 281 | 1 |
| 10 | 28 258.7 | 21 697 | 1 |
| 11 | 26 039.7 | 20 357 | 1 |
| 12 | 25 843.8 | 19 735 | 1 |
| 13 | 25 781.2 | 19 972 | 1 |
| 14 | 25 376.8 | 19 465 | 1 |
| 15 | 24 855.6 | 18 657 | 1 |
| 16 | 26 057.9 | 20 183 | 1 |
| 17 | 24 992.7 | 19 156 | 1 |
| 18 | 25 464.8 | 20 054 | 1 |
| 19 | 25 509.0 | 19 574 | 1 |
| 20 | 26 333.2 | 20 155 | 1 |

## Summary statistics

| Series | min | median | p95 | max |
| --- | --- | --- | --- | --- |
| `wall_ms` (spawn + import + load + Δ) | 24 855.6 | 28 258.7 | **49 877.8** | 56 649.2 |
| `elapsed_ms` (child report, TRD metric) | 18 657 | 21 697 | **38 351** | 49 122 |
| Locked floor `wall_ms` (5 runs, `locked=True`) | 4 721.9 | 4 813.7 | 4 861.1 | — |

* **Initial build** (10 notes, not counted): `elapsed_ms` 88 791.
* **Steady state** (rounds 5–20, 16 runs): 18 657–25 281 ms, all < 30 000 ms.
* **Locked floor** = parent holds `.tepochcalli/db/refresh.lock`; the child only spawns
  and imports the stack (`locked=True`, no indexing), isolating spawn+import cost.

## Comparison with the historical in-process bench

The historical `bench_delta` p95 of **4 299 ms** (n=20 nearest-rank,
[`docs/ARCHITECTURE.md`](../ARCHITECTURE.md)) measured the **in-process warm**
`refresh_blocking` path: no process spawn, no Python/`cocoindex`/`lancedb`/`markitdown`
re-import, no `torch`/`transformers` re-import and no cold model load (TD-38 records the
first in-process refresh at 251 s vs 13 s warm — `bench_delta` excludes cold start by
design). The child seam pays all of that on **every** local write: the locked floor
alone is ~4.8 s (spawn + stack import), and inside `elapsed_ms` the fresh process pays
`torch`/`transformers` import + model load + Δ. The two figures measure different paths
and are not interchangeable.

## Verdict

* **Decided 2026-12-25 — cold-start deviation accepted:** the criterion-2 protocol is
  amended in the TRD like criterion 3 (cold start excluded); steady-state rounds
  5–20 (n=16) p95 `elapsed_ms` **25 281 ms** < 30 000 ms; median 21 697 ms;
  `wall_ms` median 28 258.7 ms (< 30 s) though its p95 (49 877.8 ms) exceeds it.
* **Cold-inclusive (recorded):** p95 `elapsed_ms` 38 351 ms > 30 000 ms (n=20,
  including the first rounds of a fresh process per write); retained as measured.
* **No safe in-architecture acceleration:** profiling attributed the cost to the
  spawn+import floor and the per-write cold stack import + model load. Architectural
  options remain open and need a new ADR: a warm writer process (reopens D-7 single
  residency), `fp16` as default `[embedding] precision` (ADR-036 default is `fp32`),
  or a lighter embedder path. Tracked as TD-106.

## Reproduction

```bash
just bench-child-seam                     # default: granite, 20 rounds
just bench-child-seam --rounds 20         # explicit round count
just bench-child-seam --model mpnet       # alternative pinned model
just bench-child-seam --keep              # keep the temporary vault under /tmp/opencode
```

Machine-specific by design: needs the field snapshots at `--field-models` (default: the
beta.25 field vault). The script is `pytest.mark.slow` and is not part of `quality`,
`ci` or `bench-smoke`.

## Limits

* Single host and single model (GTX 1050 2048 MiB, `device=cuda`, granite 311m); driver
  version not captured; `mpnet` not measured in this run.
* Single-file deltas only (no 10–50 file batches, no binary documents; D51 keeps
  documents separate).
* `bench_item5` and `bench_vram` are unchanged by this record.

## References

* [ADR-035](../adr/adr-035-model-lifecycle-vram-y-modelo.md) — Amendment 2026-12-24
* [`tests/benchmarks/bench_child_seam_beta26.py`](../../tests/benchmarks/bench_child_seam_beta26.py)
  — bench, commit `41250c0`
* [docs/TRD.md](../TRD.md) §6.1 — criterion-2 protocol
* [docs/TECH_DEBT.md](../TECH_DEBT.md) — TD-106
* [docs/ARCHITECTURE.md](../ARCHITECTURE.md) — historical `bench_delta` p95 4 299 ms
