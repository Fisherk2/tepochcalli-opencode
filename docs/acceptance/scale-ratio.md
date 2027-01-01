# Criterion 6 at scale: 10 % vs 100 % arms and filesystem contrast (Phase 6 · T5)

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T5
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C6` (current criterion; formerly `tasks/plan.md` §Task T5) · `docs/TRD.md` §6 (criterion 6: "no
> >2× regression between sizes") and §6.2 (threshold set at T0/CP-0, **not touched**) · host and FS protocol
> in [protocol.md](protocol.md) §1 and §6.
> **Evidence hierarchy (D8):** everything here is **`measured`** on the reference host with the
> bench `tests/benchmarks/bench_scale_ratio.py`; each table carries its command.
> **Archived evidence:** [scale-ratio.json](scale-ratio.json) (single JSON with **both FSs and the
> three arms**: raw Δ samples, the 100 queries per arm, walk-only and cold index).

## 1. Result in one line

**Indexing Δ: FAIL (6,17× between 10 % and 100 %, 2× bound) · `search`: PASS (1,71×) ·
fuseblk/NTFS-3G: FAIL declared as a known limit (52 996 ms, 1,77× the budget).**

Criterion 6 is decided with **btrfs** (D-P6-3). The part the user feels on each query
(`search`) complies; the part paid on each refresh **cannot comply with the current design**,
because the walk is linear in the number of entries — and that is exactly what is measured below.

## 2. Method: what is compared and what is kept fixed

| Fact | Value |
| --- | --- |
| Corpus | T1: **11 000 files** (10 000 md + 1 000 PDF), `tree_sha256 27a20c05…3ecd2` |
| **100 %** arm | T4 vault (`/tmp/opencode/t4-scale/vault`), **11 006 chunks**, with no re-indexing |
| **10 %** arm | **1 100 entries** (1 000 md + 100 PDF) derived **from T1's manifest**: one in 10 in canonical path order, by type; each copy verified against its `sha256`; own manifest `tree_sha256 66a194d5…701d65a`; **own cold** index (1 101 chunks) |
| Δ per cycle | rewrite **10 `.md`** + `index_refresh()`; 20 cycles; p95 **nearest-rank** `sorted[ceil(0.95·20)-1]` = 19th value |
| Queries | T4's **100** (seed `20261112`), same text, `top_k=5`, over real stdio |
| Host | i7-8750H (6C/12T), 15,5 GiB, btrfs `/dev/nvme0n1p3`, CPython 3.12.14 from the payload venv |
| Order | `prepare → index10 → search` (indexes intact) `→ delta b100 → delta b10 → walk → ntfs → report` |

**Why 10 files in BOTH arms (and not 10 vs 100).** The parse+embed work stays
constant, so the ratio isolates the **walk/engine at scale**, which is the criterion's question. It is
the *favourable* option for the 100 % arm: with proportional rewriting (100 files) the ratio
would rise, not fall.

**The arms do not share an index, and that is declared.** 100 % uses T4's index; 10 % has its
own, built cold on this host with the same method. Comparing an index against itself would measure
nothing. Both arms are the **same corpus** (one is a strict subset of the other, byte by
byte) and are measured on the same host, same day and same bench.

## 3. Indexing Δ — btrfs arms

| Arm | Entries | p95 | min / median / max | Budget |
| --- | --- | --- | --- | --- |
| **100 %** | 11 000 | **15 695 ms** | 11 787 / 13 627 / 16 051 | 30 000 ms |
| **10 %** | 1 100 | **2 543 ms** | 1 863 / 2 155 / 2 680 | 30 000 ms |

**Ratio = 15 695 / 2 543 = 6,17× ⇒ FAIL against TRD §6's 2× bound** (set before measuring,
D-P6-8; it is not renegotiated here). The 100 % arm **does** fit in the absolute budget (52 % of
30 000 ms); what does not comply is the comparison between sizes.

### 3.1 P-02 baseline (declared, not renegotiated)

| Figure | Value | Difference |
| --- | --- | --- |
| P-02 (Phase 3.5, `bench_delta_scale.py` bench, corpus **without** a manifest) | **26 967 ms** | — |
| This calpulli (T5, T1 corpus with manifest, T4 index) | **15 695 ms** | **−11 272 ms (−41,8 %)** |

The difference is **measured, not estimated**: same host and same rotation of 10 files per cycle.
The conditions are not identical and that is declared: P-02 materialized the corpus inside the same
process and built the index in that run; here the vault is warm and the index already existed
(T4). It is not used to decide anything: the baseline was a reference, not a threshold.

### 3.2 The mechanism: the walk is linear and eats the ratio

| Component | 11 000 entries | 1 100 entries | Ratio |
| --- | --- | --- | --- |
| **walk-only** (`source.scan_items`, n=5, median) | **6 114,7 ms** | **555,1 ms** | **11,0×** |
| rest of the cycle (engine memo/stat + parse+embed of 10 docs) | ~9 580 ms | ~1 988 ms | ~4,8× |
| **Full Δ (p95)** | **15 695 ms** | **2 543 ms** | **6,17×** |

The walk —which on btrfs is **not** the dominant cost of the cycle, but is its proportional-to-size part—
scales with the entry count because the design **has no resident watcher** (ADR-002:
zero daemons) and each `index_refresh()` walks the declared roots. With 10× corpus, any
budget expressed as "≤2× latency" is unreachable for the refresh: the bound could only
be met if the walk stopped being linear (an `mtime` snapshot/engine update integration),
which is the follow-up P-02 already left open and which requires a design decision, not a bench
adjustment. It stays as **TD-36** with the figure.

## 4. `search` latency — btrfs arms (n = 100, same queries)

| Arm | Chunks | Client p95 | `server took_ms` p95 | Budget |
| --- | --- | --- | --- | --- |
| **100 %** | 11 006 | **87 ms** | 84 ms | 500 ms |
| **10 %** | 1 101 | **51 ms** | 49 ms | 500 ms |

**Ratio = 87 / 51 = 1,71× ⇒ PASS** (2× bound). Both arms are well below criterion 3's
budget (17 % and 10 %). The 100 % p95 (87 ms) reproduces T4's (97 ms) with the same
100 queries: the difference is host noise, not an index change.

## 5. Walk-only, published separately (with no embed and no Δ)

| Arm | Entries | Samples (n=5) | Median |
| --- | --- | --- | --- |
| btrfs 100 % | 11 000 | 6 487,5 · 6 114,7 · 5 839,6 · 5 974,3 · 6 916,1 ms | **6 114,7 ms** |
| btrfs 10 % | 1 100 | 562,8 · 552,0 · 590,6 · 555,1 · 554,5 ms | **555,1 ms** |
| fuseblk 100 % | 11 000 | 21 964,6 · 22 705,9 · 23 978,8 · 24 217,5 · 22 945,3 ms | **22 945,3 ms** |

It is the figure that explains the slow FS and the one that makes the Δ linear. Pure `scan_items`: it does not touch the
embedder or the update cycle.

## 6. fuseblk/NTFS-3G — known limit (D-P6-3), with no dressing up

| Figure | Value | Verdict |
| --- | --- | --- |
| Δ p95 (n=20) | **52 996 ms** | **FAIL** (1,77× the 30 000 ms budget) |
| min / median / max | 38 491 / 46 894 / 53 533 ms | — |
| walk-only (n=5, median) | **22 945 ms** | 76 % of the budget **by itself** |
| Cold indexing of the 11 000 entries | **944 019 ms** (15 m 44 s) | vs 543 645 ms on btrfs (T4) ⇒ **1,74×** |

**Cause.** Walking 11 000 entries over NTFS-3G costs **22,9 s** (17,6 s in P-02): the update cycle is
dominated by the walk and the tree's `stat`/memo over FUSE, not by the embed of the 10 documents.
With that floor, no refresh fits in 30 s on this FS.

**Recommendation to the user.** The 30 s budget is for a **fast local FS** (btrfs/ext4/APFS).
A vault on NTFS-3G (not even over a network) already brushes it, and a network unit or a synced folder
(OneDrive/Dropbox, which add their own I/O and locks) makes it worse: **the vault goes on the system's local
disk**, never on the NTFS mount or in a sync folder.

**Discarded attempt, with its figure (so as not to repeat it).** Copying the already-built btrfs index to the
fuseblk mount **does not work**: the engine memo does not cross the path change, so **every**
refresh re-extracts and re-embeds the 11 000 entries (96-204 s per cycle with `indexed=0`, i.e. a
full re-embed disguised as a Δ). It was discarded and the arm was measured with a **cold-built index
on the FS itself**, which is the only thing comparable with P-02.

## 7. Documents (D51) — separate, not mixed

The Δ above is for **text**. PDFs of 30+ pages keep being measured and published separately
(T2: 30-page PDF = **3 144 ms p50 / 4 172 ms p95**, n=3 — [documents.md](documents.md)). This
calpulli does **not** mix them with the 10-note Δ, and that is why the scale arm's PDF corpus is
1-page (see the declared deviation in [protocol.md](protocol.md) §6).

## 8. Measurement integrity: two artifacts found and corrected

1. **First cycle of each stretch inflated (~+15 s).** Each call opens a new process and the first
   `refresh` paid the engine initialization: cycles 0, 5 and 10 came out at ~30 s against
   ~13-16 s for the rest. It was corrected with a **discarded warm-up Δ cycle** on the same
   files as the first measured cycle (the measured one rewrites with another marker ⇒ it remains a real
   change). Without that correction the p95 was set by the chunking, not by the system.
2. **Δ stretches lost to a file name.** The 100 % arm's first pass wrote its
   four stretches under the same name and they overwrote each other. It was corrected (`delta-<arm>-<start>.json`) and the
   published pass is the second, with `rewrite_pass = 2` in the arm's stretches
   (`delta-b100-<start>.json`, in the bench's working directory): the rewritten content carries
   a pass marker so that a repetition is again a real change (`--pass N`). Time
   does not depend on the text; each stretch's warmup requires `indexed = 10`, so a stretch that
   changed nothing **fails**, it does not average garbage.

In addition, both btrfs vaults were measured with the index **consistent with the disk** at the start (the
warmup verifies it) and the payload (`obsidian-workspace/.tepochcalli/{db,models}`) is checked
absent at the end of each phase.

## 9. What this calpulli does NOT do

* It does **not** touch the MCP contract, the `ChunkReader` port, `lang` or the fusion weights
  (ADR-005/ADR-010): this is measurement; the bench measures through the real path (`stdio`) and, when it measures
  by stage, in-process.
* It does **not** re-materialize T1's corpus nor re-index T4's vault between arms.
* It does **not** move the 2× bound nor reinterpret it a posteriori: the Δ FAIL is published as such.
* It does **not** mix arms with different indexes without declaring it (§2) nor publish the NTFS FAIL as if
  it were a PASS.
* It does **not** run in CI nor in `just ci` (it is not `test_*`); it remains a one-shot tool.
* It does **not** commit.

## 10. Reproduction (by stretches, in the foreground)

```bash
just python-bench-scale-ratio --phase prepare     # derives and verifies the 10 % (1 100 entries)
just python-bench-scale-ratio --phase index10     # cold indexing of the 10 % (~61 s)
just python-bench-scale-ratio --phase search      # n=100 in BOTH arms (~1 min)
for s in 0 5 10 15; do                            # Δ of the 100 % (~2 min per stretch)
  just python-bench-scale-ratio --phase delta --arm b100 --start $s --cycles 5
  just python-bench-scale-ratio --phase delta --arm b10  --start $s --cycles 5
done
just python-bench-scale-ratio --phase walk --arm b100
just python-bench-scale-ratio --phase walk --arm b10
just python-bench-scale-ratio --phase ntfs        # corpus + cold index on fuseblk (~17 min)
just python-bench-scale-ratio --phase walk --arm ntfs
for s in 0 5 10 15; do                            # Δ on fuseblk (~8 min per stretch)
  just python-bench-scale-ratio --phase delta --arm ntfs --start $s --cycles 5
done
just python-bench-scale-ratio --phase report       # ratio + verdicts → docs/acceptance/scale-ratio.json
```

Intermediate artifacts per stretch in `/tmp/opencode/phase6-scale-ratio/*.json`; the btrfs vaults
stay there for reuse. The fuseblk vault lives at `benchmarks/t5-ntfs/` (gitignored working data,
deletable: `benchmarks/README.md`) and is deleted when running `--phase report` unless `--keep`.
