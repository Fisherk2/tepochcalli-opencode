# Real cost of extracting documents with markitdown (Phase 6 · T2 · TD-2)

> **Date:** 2026-11-12 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T2
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/TECH_DEBT.md` TD-2 (current criterion; formerly `tasks/plan.md` §5 T2 and `tasks/todo.md` T2) ·
> `docs/TRD.md` §6.1 · `docs/acceptance/protocol.md` §1 (host).
> **Evidence hierarchy (D8):** every figure in this document is **`measured`** on the reference
> host (btrfs/NVMe, `/tmp/opencode`) with the pinned venv interpreter; each row carries
> its JSON and its command. The only two **derived** figures (not measured) are marked.

## 1. What is measured and with what method

TD-2 asked for the cost of **markitdown** on a 30-page PDF and on large PDFs: the historical
figure of 49-51 s belonged to **Docling**, which ADR-011 retired, and it is not extrapolated (ADR-011 §4.3).

| Method decision | Value |
| --- | --- |
| Extraction | `MarkItDown().convert(path).markdown` in a **clean child process per sample** (markitdown in-process, like the engine) |
| Clock | `time.monotonic()` **inside the child**; `construct_ms` and `convert_ms` are published separately |
| RSS | **`VmHWM`** from `/proc/self/status` read by the child itself before exiting: real peak of the extracting process (not parent sampling that can miss the maximum) |
| Indexing | `RefreshReport.elapsed_ms` from `flow_app.refresh_blocking()` on a temporary vault; a **warm-up** with model loading **outside** the samples (`cold_ms`) |
| Percentiles | **nearest-rank** `sorted[ceil(p·n)-1]`, n declared per row |
| Filesystem | **btrfs / NVMe** (`df -T /tmp/opencode` → `/dev/nvme0n1p3 btrfs`, D-P6-3); the books are **copied** to `/tmp/opencode/phase6-docs/` before measuring |
| Host | Intel i7-8750H, 12 vCPU, 15,8 GiB, CPython **3.12.14** (payload venv), Linux 7.3.1 |
| Bench | `tests/benchmarks/bench_documents.py` · `just python-bench-documents …` |
| Execution | one document per call, **in the foreground** (AGENTS.md §Commands) |

## 2. Extraction — full table (n=3 per row, `measured`)

| Document | Pages | Bytes | p50 | p95 | ms/page (p50) | chars | chars/page | Peak RSS (MiB) | JSON |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `generated-30-pages.pdf` (generated) | **30** | 85 924 | **3 144 ms** | **4 172 ms** | **104,8** | 51 761 | 1 725,4 | 191,6 | `t2-30p.json` |
| `16-pages.pdf` | 16 | 266 288 | 3 535 ms | 3 759 ms | 221,0 | 53 568 | 3 348,0 | 194,3 | `t2-16.json` |
| `335-pages.pdf` | 335 | 6 903 167 | 50 557 ms | 50 704 ms | 150,9 | 1 000 523 | 2 986,6 | 221,7 | `t2-335.json` |
| `444-pages.pdf` | 444 | 8 414 896 | 95 068 ms | 100 446 ms | 214,1 | 527 068 | 1 187,1 | 244,0 | `t2-444.json` |
| `952-pages.pdf` | 952 | 6 580 624 | 121 483 ms | 125 724 ms | 127,6 | 2 278 941 | 2 393,8 | 254,8 | `t2-952.json` |
| `1313-pages.pdf` | 1 313 | 5 076 764 | 128 015 ms | 133 730 ms | 97,5 | 3 344 734 | 2 547,4 | 248,2 | `t2-1313.json` |

Raw samples (ms), so the reader can judge them:

| Document | `extract_samples_ms` (n=3) |
| --- | --- |
| 30 pages | 2 847,4 · 3 143,9 · 4 172,3 |
| 16 pages | 3 759,0 · 3 409,7 · 3 535,3 |
| 335 pages | 50 557,0 · 47 600,7 · 50 704,3 |
| 444 pages | 90 956,2 · 95 067,5 · 100 446,0 |
| 952 pages | 125 723,7 · 121 483,2 · 111 676,0 |
| 1 313 pages | 133 729,6 · 128 015,2 · 118 296,1 |

Real n: **3 in every row**. For the large books it was not raised above 3: the 1 313-page one
costs ~2,1 min per sample and the variance between samples is small (118-134 s), so more n
buys precision that does not change the conclusion. The cost of the interpreter + `MarkItDown()` is
constant and small (`construct_ms` p50 = **45-57 ms**); it does not explain the differences.

### Contrast: T1's 1-page corpus (sample, n=3 per PDF, `measured`)

T1's 1 000 1-page PDFs (`/tmp/opencode/phase6-corpus/00-Resources/pdfs/`) are
**minimalist** (51-58 extracted chars): their extraction is dominated by the fixed cost of the
process, not by the content.

| PDF | Bytes | p50 | p95 | chars | Peak RSS (MiB) |
| --- | --- | --- | --- | --- | --- |
| `informe-00000.pdf` | 707 | 67,0 ms | 67,6 ms | 54 | 189,0 |
| `informe-00001.pdf` | 704 | 65,5 ms | 88,4 ms | 51 | 189,1 |
| `informe-00002.pdf` | 711 | 75,7 ms | 79,1 ms | 58 | 190,9 |

In **8 independent calls** (each JSON repeats the sample) the per-file p50 always falls in
**59-110 ms**; no sample dropped below 59 ms even though the pure `convert()` of these PDFs is ~15-19 ms:
the rest is interpreter startup + markitdown imports. JSON: `t2-30p.json`, `t2-16.json`,
`t2-335.json`, `t2-444.json`, `t2-952.json`, `t2-1313.json`, `t2-index-16.json`, `t2-index-335.json`.

## 3. Indexing separate from extraction (n=3, `measured`)

Same protocol, temporary vault, a child that loads the model **once** (the `cold_ms` includes
the load and stays **outside** the samples). Each sample writes a copy with a unique PDF comment
so that content memoization cannot skip parse+embed.

| Document | Pages | `extract_ms` p50 | `index_ms` p50 | `index_ms` p95 | Delta (embed+upsert) | Peak RSS (MiB) | JSON |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `16-pages.pdf` | 16 | 3 535 | **6 413** | **7 381** | ≈ 2 878 ms | 1 522,1 | `t2-index-16.json` |
| `335-pages.pdf` | 335 | 50 557 | **108 478** | **118 219** | ≈ 57 921 ms | 1 789,2 | `t2-index-335.json` |

* indexing samples: 16 pages `[7 381, 6 266, 6 413]`; 335 pages `[108 478, 102 390, 118 219]`.
* `cold_ms` (excluded from the sampling): **43 293 ms** and **52 272 ms** — model loading + index
  creation. Cold-child `VmHWM`: **1 338-1 342 MiB**, which is the indexing RSS floor.
* The indexing RSS includes the model (≈1,3 GiB); the extraction one is markitdown only
  (**190-255 MiB**). They are not comparable with each other and are not mixed.

## 4. Reading the data

1. **The cost per page is NOT a constant of the format.** 221 ms/page (16 pages) → 97,5
   ms/page (1 313 pages): factor **2,3×**, but **not monotonic** — 444 pages (214,1) is more expensive
   per page than 335 pages (150,9). What rules is the document's **composition** (objects,
   images, text density: `chars/page` ranges from 1 187 to 3 348), not the page count.
   **Corollary: extrapolating ms/page from one document to another is invalid**; the good figure is the
   measured one, and that is how the 30-page PDF is published (measured, not derived).
2. **The Docling figure was not extrapolated and is also unnecessary:** markitdown extracts 30 pages in
   **3,14 s p50**, against Docling's 49-51 s — an order of magnitude. The RSS peak is
   **191,6 MiB** against the historical 2 048-2 189 MiB.
3. **1-page PDFs are not 1/30 of a 30-page PDF:** 65-76 ms against 3 144 ms does not
   scale (30 × 70 ms = 2,1 s ≠ 3,1 s). The fixed part (startup + imports) is half of the
   small figure and disappears in the large one.

## 5. Derivations (declared as derivation, **not** measured)

| Derivation | Calculation | Result |
| --- | --- | --- |
| Extraction of 30 pages from the books | range 97,5-214,1 ms/page × 30 | **2,9-6,4 s** — the measured one (3,14 s) falls inside |
| Extraction of T1's 1 000 1-page-PDF corpus | 1 000 × (59-110 ms) sampled | **59-110 s** of extraction **once** (initial index), not a Δ |
| Indexing of 30 pages (embed+upsert) | Delta of the 16-page one (2 878 ms / 16 pages) × 30 | **≈ 5,4 s**; total extraction+indexing ≈ **8,5 s** |

## 6. TD-2 condition, resolved with the data

**TD-2 question:** how much does a 30-page PDF cost with markitdown, and does it break the perception
of the 30 s Δ (criterion 2)?

* **30 pages ⇒ it does NOT break it.** Measured: **3,14 s p50 / 4,17 s p95** of extraction; with the
  derived indexing (~5,4 s) the refresh of that document stays at **≈ 8,5 s**, below
  30 s with a 3,5× margin.
* **A book of 335+ pages DOES exceed 30 s**: 50,6 s of extraction and 108,5 s of
  extraction+indexing (335 pages); 121-128 s of extraction (952/1 313 pages). D51 already declares
  documents **outside** the text-Δ budget, but the user **perceives** that refresh:
  it is the difference between "the budget does not cover it" and "the operation takes two minutes".

**TD-2 closure:** the debt was the **absence of a figure**. With the figure measured above, TD-2 is
**closed** in its measurement part: the 30-page PDF is comfortably inside 30 s and the
format's cost is published (`docs/TRD.md` §6.1). What remains open is not TD-2 but a
**product decision** on large books, proposed below — drafted for
the owner's signature, **unimplemented and with no ADR**.

### Proposal for the owner (choose one; not implemented)

| Option | What it implies | Estimated cost | Risk |
| --- | --- | --- | --- |
| **A. Keep D51 as is** (recommended for v1) | Binary documents stay outside the 30 s budget; the figure and the warning to the user that the first refresh of a book takes minutes are published | **0 code**; 1 note in TRD (done) + 1 sentence in the MCP spec | The user sees a 2 min `index_refresh` with no progress; it is not a failure, it is UX |
| **B. Progress notice in `index_refresh`** | Keep D51 and add stderr traces per document (the contract returns the summary at the end, with no JSON change) | **~0,5 day**: log per file + contract test that does not change the shape | None on the contract (ADR-005 intact) |
| **C. Configurable size limit** | `max_document_pages` (e.g. 200) in `tepochcalli.toml`: PDFs exceeding it are counted as `skipped` with a typed reason | **~1-2 days**: config + skip taxonomy + tests + spec | A vault with large books stops indexing them: it degrades criteria 6/7 and must be documented |
| **D. Parse cache on disk** | Cache the markdown by the binary's sha256 so as not to re-parse after deleting the index | **~2-3 days**; **does not fix the first ingest** (which is the measured case) and CocoIndex already memoizes inside the index | Low value for the measured problem |

**Recommendation:** **A + B**. The figure is already there; the remaining problem is one of expectation, not of
performance, and B resolves it without touching the MCP contract (ADR-005) or the payload (D-P6-1). C and D
only if the owner decides that large books must fit in 30 s, which D51 does not promise today.

## 7. Evidence and guarantees

| Artifact | Path |
| --- | --- |
| Bench | `tests/benchmarks/bench_documents.py` (`--pdf`/`--index`/`--n`/`--json`/`--doc-pages`/`--matrix`) |
| Multi-page generator | `tests/fixtures/pdf/gen_fixture_pdf.py` (`--pages N`; the 1-page one stays byte-for-byte identical — `sha256` verified against `articulo_t7.pdf`) |
| Generator test | `tests/unit/test_gen_fixture_pdf.py` (real xref, `/Count 30`, text present; <1 s) |
| Archived JSON | `/tmp/opencode/t2-{16,335,444,952,1313,30p,index-16,index-335}.json` |
| Copy of the books on btrfs | `/tmp/opencode/phase6-docs/` |

* **No background processes:** each row was measured in a foreground call and finished
  inside it.
* **Zero changes in `obsidian-workspace/`** (`git status --short` lists only `tests/` and `docs/`;
  the `Justfile` already had the `python-bench-documents` recipe).
* The 30-page PDF **does not enter CI**: it is generated on demand in `/tmp/opencode` and the bench is not
  `test_*`.
* `VmHWM` is the **child's** peak; in the indexing rows it includes the embedding model
  (≈1,3 GiB), which is why 1 522-1 789 MiB and not the 190-255 MiB of pure extraction.
