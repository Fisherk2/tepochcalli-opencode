# Criterion 3 at scale (10k/1k) and ES/EN FTS index drift (Phase 6 · T4)

> **Date:** 2026-11-12 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T4
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C3` (current criterion; formerly `tasks/plan.md` §Task T4) · `docs/TRD.md` §6.1 (method) and §6.2 (thresholds,
> set at T0/CP-0) · `specs/spec-mcp-server.md` §Latency budget.
> **Evidence hierarchy (D8):** all the figures in this document are **`measured`** on the reference
> host (`/tmp/opencode`, btrfs/NVMe, CPython 3.12.14 from the payload venv) with the
> bench `tests/benchmarks/bench_search_scale.py`; each table carries its command.
> **Archived evidence:** [search-scale.json](search-scale.json) (39 KB, includes
> **the 100 published queries** with their `source_path`, the seed and the raw samples).

## 1. Corpus, index and method (a single materialization, a single index)

| Fact | Value | Origin |
| --- | --- | --- |
| Corpus | **11 000 files** (10 000 `.md` + 1 000 PDF), 10 586 197 B, `tree_sha256` `27a20c05…3ecd2` | T1 manifest verified (`reused: true`), copied to `/tmp/opencode/t4-scale/vault` and **re-verified** byte by byte in the bench vault |
| Index | **11 006 chunks** (6 notes split into 2), `scanned=11 000`, `indexed=11 000`, `skipped=0`, root `00-resources/` | `index` phase (`refresh_blocking`) |
| Cold-indexing cost | **543 645 ms** (9 m 03,6 s), `VmHWM` **3 963 392 KiB (3,78 GiB)** | `index` phase — reference figure for T5, not a T4 criterion |
| Queries | **n = 100** sampled from the corpus (86 `.md` + 14 PDF), 12 words (7 in the PDFs), `top_k=5`, seed **20261112** | `_sample_queries`; the 100 are published in the JSON |
| Percentile | **nearest-rank** `sorted[ceil(0.95·n)-1]`; with n=100 it is the **95th ordered value** | declared in the JSON and in the bench |
| Host | i7-8750H (6C/12T), 15,5 GiB, btrfs `/dev/nvme0n1p3`, CPython 3.12.14 | `host` of the JSON |

`p95_client_ms` is the gate's door (full client call over stdio, **includes IPC**);
`p95_server_took_ms` is the spec's measurement point (inside the handler). **Both** are
published; the one that decides the criterion is the first.

## 2. Criterion 3 — result

**p95 `client` = 97 ms · p95 `server took_ms` = 94 ms · budget 500 ms ⇒ PASS**
(`client` samples: min 70 · median 88 · max 102 ms; n = 100, nearest-rank 95th).

### 2.1 Table by stage (method and margin declared)

| Stage | p95 | Budget (spec) | Measurement margin |
| --- | --- | --- | --- |
| **embed** | **27,0 ms** | 120 ms | **direct**: `perf_counter` around the real text→vector callable, inside the worker thread; the thread hop stays outside the window (~µs) |
| **ANN+FTS** | **24,5 ms** | 200 ms | **difference** `chunks_ms − embed_ms` in the SAME `reader.search()`: includes opening/closing the embedded connection, the hybrid query, `to_list` and the mapping to `CitedChunk`; it does not break down LanceDB's internal query (that would require instrumenting `flow/`) |
| **assembly** | **4,6 ms** | 30 ms | **difference** `handler_ms − chunks_ms − index_models_ms` + `json_ms` measured directly on `tools.json_result`; includes validation, `apply_budget` and the per-iteration `asyncio.run` |
| **IPC** | **3,0 ms** | 150 ms | **difference** `client_ms − took_ms` per stdio call: SDK dispatch, JSON-RPC framing, pipes, server-side serialization and ±0,5 ms of `took_ms` quantization |
| **index_state** *(outside the spec's table)* | **36,5 ms** | — | **direct** on `_VaultSearchBackend.index_models`: the handler reads the index state **on every call**; it has no row in the budget and that is why it is published separately |

**Reconciliation:** 27,0 + 24,5 + 4,6 + 3,0 = **59,1 ms** from the spec's four stages, plus
36,5 ms of `index_state` = **95,6 ms**, against 97 ms of `p95_client_ms`. The sum checks out, so
there is no hidden cost: half of the total is reading the index state, not searching.
The spec's four stages sit at 22 %, 12 %, 15 % and 2 % of their respective budget.

## 3. ES/EN FTS index drift

### 3.1 The two legs, same corpus and same 100 queries

| Arm | recall@5 | hits | MRR | Note |
| --- | --- | --- | --- | --- |
| **hybrid ANN+FTS+RRF** (production, over stdio) | **0,19** | 19/100 | 0,154 | the two measurements agree: through the server (stdio) and in-process |
| **ANN only** (same table, same embedder, no `nearest_to_text`) | **0,15** | 15/100 | 0,138 | ANN query built **inside the bench**: no keyword is added to the adapter and the `ChunkReader` port is not touched (ADR-005) |
| **FTS-only leg** (BM25, depth 50) | — | 19 in top-5 · 25 in top-50 · **75 do not appear** | — | mean rank 5,6 when it appears |

**T0/CP-0 threshold applied untouched:** relative drop = (0,15 − 0,19) / 0,15 = **−26,7 %**
(the hybrid retrieves **more** than ANN only) ⇒ **the threshold is not triggered**. A threshold that does not
trigger is also a result: it is published and is not renegotiated.

The hybrid's 19 hits are **exactly** the 19 files that the FTS leg puts in its
top-5 (`hybrid_also_fts_top5 = 19`): in this corpus the FTS leg is the one contributing signal and
ANN wins no document that FTS did not already have.

### 3.2 Why absolute recall is low (and why that does not invalidate the comparison)

| Subset | hybrid | ANN only |
| --- | --- | --- |
| **PDF** queries (n=14) | **1,00** (14/14) | 0,93 |
| **`.md` note** queries (n=86) | **0,058** (5/86) | 0,023 |

The scale corpus generates notes as bags of ~50 words from the same vocabulary: a 12-word phrase from
a ~100-word note is **indistinguishable** from another 9 900 almost
identical notes, for BM25 and for MiniLM alike. The PDFs use another vocabulary (20 words) and there are
1 000 files: there the query does identify its origin (recall 1,00). In other words: **this corpus
measures criterion 3's p95 honestly and the SIGN of the fusion, but it is not a retrieval-quality
instrument** — that is measured by T3 (recall@5 = 1,00 over a vault with
distinct concepts). The arm comparison remains valid because both see exactly the same
queries over the same index, with no re-indexing between arms.

### 3.3 The mechanism: morphological probe (English vs Spanish, measured)

The scale corpus cannot demonstrate **stemming** drift either (it has no inflection). The
probe `tests/support/fts_probe.py` measures it with 9 `(query, note)` pairs where the query uses a
form that the note does **not** contain as a token, over a 61-row vault (9 targets + 52
distractors) — recall@5 over 9 rows would be a ceiling and would measure nothing:

| FTS index (real config read from `list_indices`) | ES pairs with the file in the FTS top-50 | EN controls |
| --- | --- | --- |
| **`language="English"`** (the one the flow declares, `app.py`) | **4/7** — `presupuestos`, `evaluaciones`, `ciudades`, `mociones` (all at rank 1) | **2/2** (rank 1) |
| **`language="Spanish"`** (`create_fts_index(..., name="text", language="Spanish", replace=True)`) | **6/7** — `ciudades` fails | **0/2** — `budgets` and `run` no longer appear |

With the English index `países`, `investigar` and `aprobadas` do **not appear** (not even in the top-50):
the English stemmer does not join `país/países`, `investigar/investigó` or `aprobado/aprobadas`, which in
Spanish do share a stem. With the Spanish index they rise to 6/7 but the English controls are lost.
In both configurations the **hybrid** returns the correct file in 7/7 ES and 2/2
EN: in a 61-row vault the ANN leg compensates for it, and that is why the number that demonstrates the
mechanism is the **rank in the FTS leg**, not the hybrid's recall.

### 3.4 Decision (also written in `docs/TRD.md` §6.2 and `docs/TECH_DEBT.md`)

* **`language="English"` is kept in v1.** The threshold was not triggered: in the scale corpus the
  hybrid **does not lose** measurable recall against ANN only (−26,7 % drop, i.e. it gains).
* **The limit is documented with its figure** (TD-35): with the default config, 3 of 7
  ES inflected pairs do not reach the FTS; with `Spanish`, 1 of 7 does not reach it and the 2/2
  English forms are lost.
* **There is no bilingual configuration in a single index.** Verified against the pin
  (`lancedb==0.40.0`): `Table.create_fts_index(..., language=...)` exists and
  `lancedb/index.py` maps `"es" → "Spanish"`, but **one index governs the `text` column**;
  two indexes on the SAME column are ambiguous when querying (`fts_columns` does not
  distinguish them — verified: the second `create_fts_index` with no `name` creates `text_idx` and leaves the
  column with two configurations). A bilingual FTS would require a **second text column**
  (`ChunkRow` schema change, full re-index) and, therefore, a **new ADR**.
* **Candidate for that future decision** (not measured here, not recommended without measuring it):
  `stem=False`/`remove_stop_words=False` (neutral tokenization, with no stemming in any language) or
  a `text_es` column with a Spanish index. The cost of each option is measured with this same probe
  before deciding.

## 4. What this calpulli does NOT do

* It does **not** touch the MCP contract or the `ChunkReader` port (6 frozen fields, ADR-005): the
  pure ANN leg lives in the bench.
* It does **not** re-materialize T1's corpus (it is verified and copied) nor re-index between arms.
* It does **not** include server cold-start latency (25,8 s for the
  warm-up call, loading MiniLM inside the child): the spec excludes process cold start,
  just like `bench_search.py` and `bench_delta.py`.
* It does **not** measure criterion 6 (indexing Δ and 10 % vs 100 % ratio): that is T5, which reuses **this**
  corpus and index. The cold-indexing figure (§1) stands as its reference.
* It does **not** commit.

## 5. Reproduction (by phases, in the foreground)

```bash
just python-bench-search-scale --phase prepare   # verifies the corpus and copies its 00-resources/
just python-bench-search-scale --phase index     # ONE cold indexing (~9 min)
just python-bench-search-scale --phase queries   # n=100 over real stdio (client + took)
just python-bench-search-scale --phase stages    # n=100 by stage, in-process
just python-bench-search-scale --phase legs      # hybrid vs ANN only vs FTS only
just python-bench-search-scale --phase probe     # ES/EN morphological probe
just python-bench-search-scale --phase report    # joins everything → docs/acceptance/search-scale.json
# or all seven at once: just python-bench-search-scale --phase all   (30+ min)
```

Intermediate artifacts per phase in `/tmp/opencode/t4-scale/<fase>.json`; the bench vault
(`.tepochcalli/db/` included) stays at `/tmp/opencode/t4-scale/vault` so that
T5 reuses it with no second cold indexing. The payload
(`obsidian-workspace/.tepochcalli/{db,models}`) was not created: the `report` phase aborts if it appears.
