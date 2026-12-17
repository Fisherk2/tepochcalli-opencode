# Acceptance protocol — Phase 6

> **Date:** 2026-11-12 · **Phase:** Phase 6 — E2E Acceptance · **Status:** draft for CP-0
> (owner review; with no approval, no calpulli measures).
>
> **Source of truth of the criteria:** `docs/BACKLOG.md §1 / C1–C7`.
> **Methodology of the run:** `docs/WORKFLOW.md` §Phase 6 (lines 271-294).
> **Numeric protocols:** `docs/TRD.md` §6.1 (method, lines 80-97) and §6.2 (thresholds, 99-117).
> **Evidence hierarchy (D8):** `measured > estimated > declared`. Each figure in this
> document carries its command (`nproc`, `df -T`, `wc -l`…) or its source with `path:line`.
> **This calpulli has measured nothing:** the protocol is written before measuring (D-P6-8). The
> figures that appear are baselines **already recorded** in the repo, cited with their origin.

## 1. Reference host and filesystem (D-P6-3)

| Fact | Value | Command / source |
| --- | --- | --- |
| CPU | Intel Core i7-8750H @ 2.20 GHz, **6C/12T** | `lscpu` (`Model name`, `CPU(s)`) |
| Visible vCPUs | **12** | `nproc` → `12` |
| Total RAM | **15,5 GiB** | `awk '/MemTotal/{print $2/1048576}' /proc/meminfo` → `15.5 GiB`; `free -g` rounds to `15` |
| Pinned interpreter | **CPython 3.12.14** | `obsidian-workspace/.tepochcalli/venv/bin/python -V` |
| Host interpreter | CPython 3.14.9 (system) | `python3 -V` — **not** the one running the engine; the benches use the payload venv |
| Swap | zram **7,9 GB** (7,7 GiB, priority 100) | `swapon --show` → `/dev/zram0 7.7G`; `cat /sys/block/zram0/disksize` → `8.3 GB` raw |
| Reference FS | **btrfs / NVMe** | `df -T /tmp/opencode` → `/dev/nvme0n1p3 btrfs` |
| Contrast FS | **fuseblk (NTFS-3G)** | `df -T /mnt/HDDFish` → `/dev/sda1 fuseblk` |

**Measurement decision (D-P6-3, `docs/TRD.md:163`; formerly `tasks/plan.md:45`):**

* The figure that **decides** the PASS/FAIL of criteria 2, 3 and 6 is the one measured on
  **btrfs/NVMe** (`/tmp/opencode`). Every bench that writes a corpus passes `--dir` pointing there.
* **NTFS-3G is a known limit, not an optimization target in v1.** It is measured all the same and
  published with its figure and its cause in the limits column of table §6.3; a FAIL on
  NTFS-3G does **not** block the release by itself, but it is declared.
* The repository lives on NTFS-3G: a bench launched with no `--dir` measures the wrong filesystem
  (`tests/benchmarks/bench_delta.py:58-63`).
* **Declared deviation vs `docs/TRD.md:82`:** TRD asks for a "clean VM, 8GB, SSD"; this host is
  the development one (15,5 GiB, zram, btrfs/NVMe), not the reference VM. The deviation is already
  recorded for Phase 1 in `docs/WORKFLOW.md:38` and is maintained for lack of a VM; the FTR
  must see it written, not silenced.

## 2. The 7 BACKLOG.md criteria, literal

Copied **textually** from `docs/BACKLOG.md §1 / C1–C7` (no paraphrasing, no correcting
capitalization or accents):

1. The Obsidian vault works normally without interference
2. New files are indexed automatically in under 30 seconds when Opencode invokes the corresponding MCP function
3. Semantic searches return relevant results in under 500ms
4. Token consumption per query is below 2000 tokens (including context)
5. Agent responses include precise citations to the original sources
6. The system can handle vaults of up to 10,000 notes and 1,000 PDFs without performance degradation
7. It can process different text formats; otherwise, use the Markdown converter so that it can be manipulated appropriately.

| # | Exact bound being measured |
| --- | --- |
| 1 | Qualitative: working vault, `.obsidian/` intact, 0 new ports |
| 2 | Indexing Δ **< 30 s** (`index_refresh` invoked by the agent) |
| 3 | `search` **< 500 ms** |
| 4 | **< 2000 tokens** per query, context included |
| 5 | Citations with `source_path` + `heading` + **reproducible** offsets |
| 6 | **10 000 notes + 1 000 PDFs** with no performance degradation |
| 7 | Different processable formats, with the Markdown converter as fallback |

### Additional D9 gate — **it is not criterion 8**

`docs/WORKFLOW.md:287` says it literally: *"Additional gate (not a UH criterion) — it is not part
of the table of 7 BACKLOG.md criteria (they are not renumbered nor is a 'criterion 8' added)"*.

* **Content:** e2e methodology of the 9 commands (`/rubric → /update`) over a golden corpus,
  with D9.2 trays, D9.3 permission fixtures and asserted frontmatters (`docs/WORKFLOW.md:266`).
* **Starting state:** **not executed**. The run was deferred in Phase 5 (D-P5-10, TD-31) and
  the runbook `tests/phase5-methodology-runbook.md` is written against the format **prior** to
  the canonical wave of 2026-11-12 (`tests/phase6-methodology-runbook.md:3`; formerly `tasks/plan.md:76`).
* **Who runs it:** human QA (D-P6-2, `tests/phase6-methodology-runbook.md:3`; formerly `tasks/plan.md:44`); it is not automatable. Phase 6
  delivers scaffolding and mechanical verification (T14) and the run is T15's. With no run it is
  declared **NOT EXECUTED**, never green.

## 3. Gap table

Paths verified with `ls`/`grep` on 2026-11-12. `n` and method: nearest-rank over n=20
(`sorted[ceil(0.95·n)−1]`) is the repo convention.

| Criterion | Bench/test measuring it today | Current figure and method | Calpulli closing it |
| --- | --- | --- | --- |
| 1. No interference | `does not exist` as an executable test. Prose checklist only: `specs/spec-vault-structure.md:147` (assert `.obsidian/` byte-identical, 0 new ports, 0 `.`-prefixed files in Obsidian's API) | not measured | **T9** |
| 2. Δ < 30 s | `tests/benchmarks/bench_delta.py` (text Δ, corpus 50 md/txt, 20 cycles; binaries measured separately via `pdf_policy`, `bench_delta.py:417`) | text p95 **4 299 ms**, n=20 nearest-rank (`docs/WORKFLOW.md:115`, M11). 30-page PDF with markitdown: **not measured** (TD-2) | **T2** (PDF cost) + **T5** (scale) |
| 3. `search` < 500 ms | `tests/benchmarks/bench_search.py` (corpus 100 files, n=20, by stages) · at scale, `tests/benchmarks/bench_delta_scale.py` (walk only, no `search` at 10k/1k) | client p95 **52 ms** / `took_ms` **49 ms**, n=20, corpus 100 files (`docs/WORKFLOW.md:57`, M2). **Not measured on 10k/1k** | **T4** (with **T1**'s corpus) |
| 4. ≤ 2000 tokens | `tests/integration/test_mcp_budget_adversarial.py` (1600 ceiling by `chars/4 + 25`) · harness e2e measurer: `does not exist` | **not measured** with a real tokenizer: the 1600 bound is estimated with `chars/4 + 25` (`docs/TRD.md:92`) | **T6** |
| 5. Precise citations | `tests/e2e/test_mcp_journey.py` (recorded **golden**: real `source_path`, md slice == `text`, `heading is None` on PDF, `offsets_ref` `source`/`extract`) · re-verification against the live file: `does not exist` (TD-13) | recorded e2e green; **no post-indexing re-verification** and **no labelled recall** (TD-15) | **T7** (with **T3**'s recall) |
| 6. 10k notes + 1k PDFs | `tests/benchmarks/bench_delta_scale.py` (10 000 md + 1 000 PDF, 20 Δ + walk-only, `--dir`/`--keep`) | btrfs **26 967 ms** PASS (90 % of the budget) · NTFS-3G **39 501 ms** FAIL · walk-only 7,2 s vs **17,6 s** (`docs/TECH_DEBT.md:200-201`, P-02 bench). **No hash manifest** of the corpus | **T5** (with **T1**'s corpus) |
| 7. Multi-format | Converter tested per tool (`tests/integration/test_mcp_convert_document.py`, `tests/unit/test_formats.py`), catalog of 8 formats · **matrix** docx/xlsx/html/url → indexable: `does not exist` | "8 formats" declared, **no executable matrix** | **T8** |
| D9 gate (not criterion 8) | `tests/phase5-methodology-runbook.md` (runbook, pre-2026-11-12 format) · mechanical verifier: delivered by T14 | **not executed** (TD-31, D-P5-10) | **T14** (scaffolding) + **T15** (QA run) |

**Protocol deviations the FTR must see written (drift detected at T0):**

* **PDF corpus:** `docs/TRD.md:84` asks for 1 000 PDFs of **5-40 pages**; the existing bench
  generates **1 page** (`tests/benchmarks/bench_delta_scale.py:7,106`). With 1 page the per-document extraction
  cost is underestimated (TD-2). T1 (corpus with manifest) and T2 (30-page PDF) exist to close this.
* **`search` corpus:** TRD §6 asks for 100 queries over 10k/1k; today the bench uses 100 **files**
  and 20 queries (`tests/benchmarks/bench_search.py:133,181`).
* **Measurement point:** TRD sets "tool-call received → serialized response"; `bench_search.py`
  publishes **two** figures (stdio client and `took_ms`). The one **deciding the criterion** is
  `p95_client_ms` —it includes IPC and is what the user lives—; `p95_server_took_ms` is published
  as the spec's measurement point (`specs/spec-mcp-server.md` §Latency budget; formerly `tasks/plan.md` §5 T4).

## 4. Table §6.3 with empty `Result` and `figure origin`

Copied from `docs/WORKFLOW.md:277-285`, with a new column at the end (T16 convention, D-P6-7).
`Result` stays **☐** until the owning calpulli fills it with a figure and its origin.

| BACKLOG.md criterion | Test | Result | figure origin |
| --- | --- | --- | --- |
| 1. No interference | post-installation Vault-OK checklist (0 ports, `.obsidian/` intact, clean UI) | ☐ | T9 → checklist script + `ss -ltnp` + `.obsidian/` hash |
| 2. Δ <30s | `index_refresh` bench, 20 typical runs | ☐ | T2/T5 → `bench_delta.py` and `bench_delta_scale.py`, p95 n=20 nearest-rank, btrfs |
| 3. Search <500ms | `search` bench p95 over the 10k/1k corpus | ☐ | T4 → `bench_search.py` at scale, `p95_client_ms` (n=100 nearest-rank) + `p95_server_took_ms` |
| 4. ≤2000 tokens/query | adverse fixture + harness e2e measurer | ☐ | T6 → server payload + harness's real tokenizer |
| 5. Precise citations | golden answers: 100% with reproducible `source_path`+`heading`+offsets | ☐ | T7 → extended `test_mcp_journey.py` + `verify.py --spot-check` |
| 6. 10k notes + 1k PDFs | stress corpus + latency regression vs 10% | ☐ | T5 → `bench_delta_scale.py` (10 % vs 100 %), T1-manifest corpus |
| 7. Multi-format | conversion matrix (docx/xlsx/html/url) → indexable | ☐ | T8 → executable matrix + fixture per format |

Additional gate (`docs/WORKFLOW.md:289-291`):

| Gate | Test | Result | figure origin |
| --- | --- | --- | --- |
| Complete methodology e2e (§Phase 5 D9 Validation) on a golden corpus | `/rubric→/update` run with D9.2 trays + D9.3 permission fixtures + asserted frontmatters | ☐ | T14 → updated runbook + verifier; T15 → QA run (or **NOT EXECUTED**) |

## 5. Re-declared debt (D-P6-4)

Source: `docs/TECH_DEBT.md` (current debt; formerly `tasks/plan.md:46`). Debt **in scope** is paid in Phase 6;
debt **out of scope** is re-declared open, it is not closed by omission.

| Debt | Status | Calpulli | Reason / note |
| --- | --- | --- | --- |
| TD-2 — binary extraction cost; 30-page PDF unmeasured | In scope | **T2** | Affects criterion 2; there was never a figure with markitdown |
| TD-13 — the citation is not re-verified against the live file | In scope | **T7** | Affects criterion 5 (citation valid in form, false against the live vault) |
| TD-15 — no relevance eval (recall) | In scope | **T3** | Affects criteria 3 and 5; enables §6's threshold |
| TD-27 — PDF with no heading hierarchy (D54) | In scope | **T10** | Resolved by **measuring** the impact on criterion 5 (D-P6-5) |
| TD-28 — `embedder_menu.rs` with 894 lines | In scope | **T11** | 701-1000 stretch with a warning; refactor to <500 |
| TD-29 — `require_local_model` only checks that the directory is not empty | In scope | **T11** | Harden the snapshot check |
| TD-34 — payload refs to skills unverified | In scope | **T12** | Read-only on the payload; `git diff --stat -- obsidian-workspace` empty |
| D-b — Windows outside the matrix and untested | In scope | **T13** | Closed as an **honest declaration** of support (D-P6-6), not as "tested" |
| **M6 — CI and release never executed** | **Out** | — | Verbatim reason: it is a **product/delivery** decision (publishing a test release), not an acceptance criterion of the installed system; re-declared **open** at T16 |
| **TD-32 — size warnings in the wizard and cloned `RecordingProc`** | **Out** | — | Verbatim reason: **not selected** in D-P6-4; T11 only touches `embedder_menu.rs` and `embedder.py`, not `installer.rs` nor the test files; re-declared **open** at T16 |

## 6. Proposed thresholds (to be set at CP-0, D-P6-8)

**Status: APPROVED at CP-0 (2026-11-12) by the owner, with no changes to the proposal.** They are
in force and written in `docs/TRD.md` §6.2 since before the first measurement.

1. **Recall@5 = 1.0** over the golden vault, with **n = 10 labelled queries** (ES/EN mix,
   `query → expected source_path`), following TD-15's pattern (`docs/TECH_DEBT.md:26`).
   "Labelled" = the correct `source_path` is set **before** running the query.
2. **FTS drift = Spanish recall drop > 10 % relative** when comparing active FTS
   (`ANN + FTS` with RRF fusion) against **ANN only**, over the same labelled ES queries.
   Reference of the finding: FTS declared with no `language` ⇒ stemming/stopwords in English only
   (`docs/TECH_DEBT.md:189-190`, `flow/tepochcalli_flow/app.py:341`).

**Rules of use (D-P6-8):**

* They are written in `docs/TRD.md` §6.2 **before** measuring and **are not adjusted after seeing the
  result**; T3 and T4 apply them as-is.
* If CP-0 changes a figure, it is corrected **in this document and in TRD §6.2 before** the first
  measurement, and the change is recorded with date and reason.
* If the threshold is not met, the result is a **finding** (debt or decision), not a renegotiated threshold.

## 7. Numbering conflict in `docs/TRD.md` §6

Verified fact (`grep -n '^## ' docs/TRD.md`): **§6 has no subsections** — it runs from line 78
to 95 and §7 follows at 97. Yet the house already cites "TRD §6.2" at least twice:

* `docs/TECH_DEBT.md:26` (TD-15): *"publish method/threshold in TRD §6.2"*.
* `docs/WORKFLOW.md:38` (M1): *"TRD §6.2 protocol"*.

There exists, therefore, a reference to a section **that does not exist**. It is resolved by creating, in the
same T0 (next calpulli), two subsections inside §6:

* **§6.1 "Method"** — §6's current content (host/corpus/instrumentation + protocols table), with no substantive changes.
* **§6.2 "Thresholds"** — the two §6 thresholds approved at CP-0.

When creating them, the existing citations ("TRD §6.2") become correct with no editing.

## 8. What this protocol does NOT do

* **It does not measure.** Not a bench, not a performance test, not a `search`/`index_refresh` run.
* **It does not estimate new figures.** Those appearing are already-recorded baselines, with their origin.
* **It does not execute** any bench nor materialize a corpus; T0 is repo reading.
* **It does not touch** the `obsidian-workspace/` payload (neither agents, nor commands, nor skills).
* **It does not modify** `docs/BACKLOG.md`, `README.md`, `LICENSE` or `docs/TRD.md` (the §6.1/§6.2 is written by
  the next calpulli inside the same T0).
* **It does not close debt:** §5 re-declares; M6 and TD-32 stay **open**.
* **It approves nothing:** this document is CP-0's object; with no approval, §6's figures are
  proposals.
