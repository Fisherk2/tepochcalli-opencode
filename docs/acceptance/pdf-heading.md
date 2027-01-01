# TD-27 — the real impact of the PDF citation with no `heading` (D54) · Phase 6 · T10

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T10
> **Status:** **measured** and **signed by the owner (2026-11-13): D54 is reaffirmed**.
> **Source of truth:** [ADR-011](../adr/adr-011-politica-dependencias-dos-librerias.md) §4.3
> (D54) · [spec-rag-engine](../../specs/spec-rag-engine.md) §Document path ·
> [TECH_DEBT](../TECH_DEBT.md) TD-27 · [protocol](protocol.md) §5 (D-P6-5; formerly [plan](../../tasks/plan.md) §Task T10).
> **Evidence hierarchy (D8):** `measured > estimated > declared`. What was measured carries its command;
> what could not be measured is written as unmeasured.
> **Archived evidence:** [pdf-heading.json](pdf-heading.json) (11 records: 9 documents,
> 1 corpus sample, 1 query).

## 1. Result in one line

Over **8 real PDFs** (1 to 1 313 pages, **6 303 chunks**) **100 % of PDF citations go with no
`heading`** (0/6 303) — and if D54's policy did not force it, **7 of those 8 PDFs would still be without
it**: markitdown emits not a single ATX line in them. In the 1 313-page one there are **2 lines with
heading shape and both are junk** (`"   !#` and `"`); accepting them would give a false heading to
**79,0 %** of the document. **The null PDF `heading` is not caused by D54: it is caused by the extractor.**

## 2. What can be measured here, and why there are two layers

D54 mixes two things in one sentence ("markitdown extracts plain text, so `heading` stays null").
They are measured separately because only the first is in our hands:

| Layer | Where it lives | What is measured | Result |
| --- | --- | --- | --- |
| **Policy** (our code) | `parsers._to_document_chunk`: `heading_before(...) if kind in SOURCE_OFFSETS_DOC_KINDS else None` | `chunks_with_heading` | **0/6 303** in PDF (**0/6 307** counting §6's `.docx`) — it is `1,0` **by construction**, not by the corpus |
| **Extraction** (markitdown 0.1.9) | `MarkItDown().convert(path).markdown` | `headings_in_extract` (with `citation.HeadingScanner`, the pipeline's scanner) and `chunks_with_heading_if_policy_allowed` | **3 373/6 303 PDF chunks with not a single ATX line**; the remaining 2 930 (CLRS), 2 artifacts |

The figure that **discriminates** is the second: it says how much would be recovered if the policy let through
what the extractor delivers. The first, alone, would be a tautological 100 %.

## 3. T1's corpus does not allow measuring this (and that is the finding)

[T1](corpus.md)'s 1 000 PDFs are **1-page stubs**: 707 B, **54 characters**,
7 lines, 1 chunk. Sample of **n = 20** (the first by lexicographic order):

| Measurement | Value |
| --- | --- |
| PDFs / chunks | 20 / 20 (1 chunk per PDF) |
| `chars` per PDF | **54** (7 lines of loose text: "Informe PDF 00000 / Oficina / Rincon…") |
| ATX lines in the extract | **0** |
| PDF citations with no `heading` | **20/20 = 100 %** — **by design of the fixture**, not by D54 |

A one-page PDF of 54 characters has no sections to lose: publishing that 100 % as
"impact" would be exactly the rework the plan forbids. **It is measured on the real PDFs** that the
repo already has (`tests/fixtures/pdf/`, T2's 5 books + 3 fixtures), which do have structure.

## 4. Measurement on real PDFs (n = 8 documents, 6 303 chunks)

| PDF (pages) | Characters | Chunks | ATX lines in the extract | `heading` today | `heading` if the policy allowed it |
| --- | --- | --- | --- | --- | --- |
| `16-pages.pdf` (Brooks, *No Silver Bullet*) | 53 568 | 42 | 0 | 0 | **0** |
| `335-pages.pdf` (SWEBOK v3) | 1 000 523 | 852 | 0 | 0 | **0** |
| `444-pages.pdf` (EPUB book) | 527 068 | 421 | 0 | 0 | **0** |
| `952-pages.pdf` (Code Complete) | 2 278 941 | 2 053 | 0 | 0 | **0** |
| `1313-pages.pdf` (CLRS) | 3 344 734 | 2 930 | **2 (artifacts)** | 0 | **2 315 (79,0 %), all with the same junk value** |
| `articulo_t7.pdf` · `articulo_dorado.pdf` | 1 718 each | 2 each | 0 | 0 | **0** |
| `tablas_t7.pdf` | 991 | 1 | 0 | 0 | **0** |
| **Total** | — | **6 303** | **2** | **0 / 6 303** | **2 315 / 6 303 (36,7 %), 0 usable** |

The `chars` match those published in [documents.md](documents.md) §3 for the same books
(53 568 · 1 000 523 · 527 068 · 2 278 941 · 3 344 734): it is **the same extraction**, not an
imitation.

**Reading the 1 313-page case.** The two lines the scanner recognizes are born at `char_start`
693 939 (`"   !#`) and 1 350 314 (`"`); the scanner returns the last preceding heading, so the
artifact propagates to **2 315 chunks** (79 % of the document) and then changes from one junk to another.
It is not a lost hierarchy: it is **extraction noise** that D54 avoids. An invented heading is a
false citation (ADR-011 §4.3).

**What survives in those PDFs, and is usable:** the section titles are **in the plain
text** even though they are not a field. SWEBOK: 1 269 lines with numbered-section shape
("1.1. Definition of a Software Requirement 1-1"); Code Complete: 1 583; CLRS: 2 367. The agent
can cite them **by citing the text**, not by a structured field.

**Contrast of the alternative explanation (the scanner only understands ATX).** `HeadingScanner`
recognizes ATX (`#`) and **not** setext (`===`/`---` under a line), a limitation documented in
`citation.py`. So that the absence of headings is not scanner bias, setext is also counted:
**0 setext underlines in the 8 PDFs** (and 0 in the `.docx`). markitdown delivers no hierarchy
in PDF **in either syntax**.

## 5. Query whose only material is a PDF: the fields left for the agent

Temporary vault with **a single file** (`16-pages.pdf`, 42 chunks), real index, `search(top_k=5)`
through the server path (`LanceDBChunkReader`, hybrid ANN+FTS+RRF):

> `¿cuál es la diferencia entre la esencia y el accidente de la ingeniería del software?`
> — refresh `scanned 1, indexed 1`; **5/5 citations from the same `source_path`, 0 with `heading`,
> 5/5 with verified F1 identity**.

| Score | `heading` | `offsets_ref` | `char_start`–`char_end` | Cited text (start) |
| --- | --- | --- | --- | --- |
| 0,969 | `null` | `extract` | 0–1 446 | "No Silver Bullet —Essence and Accident in Software Engineering…" |
| 0,500 | `null` | `extract` | 5 055–6 303 | "Second, to see what rate of progress we can expect…" |
| 0,492 | `null` | `extract` | 45 178–46 670 | "F. Brooks: No Silver Bullet—Essence and accident…" |
| 0,492 | `null` | `extract` | 14 020–15 376 | "**Past Breakthroughs Solved Accidental Difficulties** If we exam…" |
| 0,484 | `null` | `extract` | 23 706–25 089 | "3 Booch, G., “Object-oriented design,”…" |

**Can it cite precisely?** Yes for criterion 5 (**the exact text reproduces itself**, F1 5/5,
and `text` is persisted in the row) — **no** for locating the section in the PDF viewer. The wire's real
fields (`CitedChunk`, ADR-005) are:

`text` · `source_path` · `heading` (**`null`**) · `char_start` · `char_end` · `score` ·
`offsets_ref` (**`"extract"`**). **`doc_kind` does not travel** (the `source_path` extension gives it away;
`offsets_ref` is the additive field that does cross).

What is **missing** in that case, and no `heading` policy fixes: **page number**. The
offsets are of the *extracted text*, not of the binary; `source_path` + offsets are not navigable in a
PDF reader. The only thing anchoring the citation to a section is **the cited text itself** — in the 4th
row, the section title "Past Breakthroughs Solved Accidental Difficulties" travels *inside* the
chunk. With 5 citations from the same file, the agent distinguishes them by `char_start` and by the text, not
by section. (In **2 of the 8** documents the extract **does** preserve page separators —
`\x0c`: 15 in `16-pages`, 442 in `444-pages` —, so deriving the page would be possible with no extractor change;
it is neither in the schema nor in the contract, and it is neither measured nor proposed here.)

## 6. Collateral finding (it was not in the commission, unsigned): `.docx` does bring headings

D54's policy is not PDF-exclusive: `else None` covers **all** extracted `doc_kind`s.
And there the extractor **does** deliver hierarchy:

| Document | Chunks | ATX lines in the extract | `heading` today | `heading` if the policy allowed it |
| --- | --- | --- | --- | --- |
| `.docx` with `Heading1`/`Heading2` (`informe-heading.docx`, generated with hand-made OOXML) | 4 | **2** ("Informe Trimestral", "Resultados") | **0** | **3/4 (75 %)** |

In other words: for `.docx` (and presumably `.pptx`) D54 **does** discard real structure, and
recovering it **does not cost Docling**: it would be removing the gate for the `doc_kind`s whose extract *is*
markdown. **It is not proposed here as a signable option** for two measured reasons: (a) it would change an
`Accepted` decision ⇒ a new ADR anyway; (b) the CLRS case shows that applying the scanner with no
gate can poison a whole document, so the change requires its own per-format measurement.
It is left as a **finding for a separate decision** by the owner.

## 7. The two options, with their cost

### (a) Reaffirm D54 — null `heading` in extracted documents

* **What the data supports:** in PDF, removing the policy **recovers nothing** (0 of 6 303 chunks;
  2 315 would be false citations in a single book) and criterion 5 is met with `source_path` +
  `offsets_ref="extract"` + offsets + persisted `text` (F1 5/5, [citations.md](citations.md) 6/6).
* **Cost of reverting (documented, not paid):** reintroducing Docling = **≈225 MB** of
  dependencies (`opencv` 153, `docling_parse` 33, `rapidocr` 32) and **≈2,0 GB of peak RSS** in the
  Δ cycle — figures from [ADR-011](../adr/adr-011-politica-dependencias-dos-librerias.md) §4.3,
  **not measured at T10** — plus a full re-index (cold index of the 11k corpus: **543 645 ms**
  on btrfs / **944 019 ms** on NTFS, [search-scale.md](search-scale.md) and
  [scale-ratio.md](scale-ratio.md)) and the re-validation of the phase's benchmarks.
* **What stays written:** TD-27 closure note with the figure + the limitation in
  `spec-mcp-server` §citations. No code changes.

### (b) Revert ADR-011 — recover the heading hierarchy in PDF

* **What it requires:** **ADR-013** replacing ADR-011's §4.3 + re-synchronizing
  `spec-mcp-server`, `spec-rag-engine`, `spec-markitdown` and `spec-vault-structure` + reopening the two-library rule (ADR-011 §4.2) + measuring Docling's cost on **this** host
  (it is not installed: it cannot be measured here).
* **What it would buy, per this data:** nothing demonstrated. What was measured is that **markitdown** does not deliver
  the hierarchy; that Docling delivers it well in these 5 books **has not been measured** and is not asserted.

### Recommendation (signed 2026-11-13)

**(a) reaffirm D54**, for a reason the data supports and not an opinion: the loss of `heading`
in PDF is **the extractor's, not the policy's** — removing it gains not a single heading and can introduce
false citations. Paying 225 MB and 2,0 GB of RSS for a hierarchy criterion 5 does not require, with no
prior measurement that Docling produces it better in these books, is a cost with no measured counterpart.
And separately, decide the **`.docx`/`.pptx`** case (§6), where the extractor does deliver
structure and Docling is not needed.

**Signed by the owner (2026-11-13): D54 is reaffirmed.** This document does **not** touch the payload
(D-P6-1), does **not** touch the MCP contract and does **not** write ADR-013: it prepares the decision, and the closure
of TD-27 is recorded in [TECH_DEBT](../TECH_DEBT.md).

## 8. How to reproduce it

Tool: `tests/benchmarks/bench_pdf_heading.py` (new recipe `just python-bench-pdf-heading`).
Each phase is a foreground call and archives its JSON in `/tmp/opencode/phase6-t10`:

```bash
# 1) the 5 books and the 3 fixture PDFs (one or two per call: the 1 313-page one ~130 s)
just python-bench-pdf-heading --phase extract \
  --pdf "$PWD/tests/fixtures/pdf/16-pages.pdf" --pdf "$PWD/tests/fixtures/pdf/335-pages.pdf"
# 2) T1's corpus (why it does not work: 54-character stubs)
just python-bench-pdf-heading --phase corpus-sample --n 20
# 3) query whose only material is a PDF (indexes a 1-file vault and searches top_k=5)
just python-bench-pdf-heading --phase query --pdf "$PWD/tests/fixtures/pdf/16-pages.pdf" \
  --query '"¿cuál es la diferencia entre la esencia y el accidente de la ingeniería del software?"'
# 4) the .docx finding (generates the fixture with hand-made OOXML, with no dependencies)
just python-bench-pdf-heading --phase extract --docx
# 5) join everything → archived JSON
just python-bench-pdf-heading --phase report
```

Method published in each record: extractor `markitdown==0.1.9` (`MarkItDown().convert`),
chunker `parsers.chunk_document` (1536/192 bytes, D11), scanner `citation.HeadingScanner` (the pipeline's,
not a custom regex), percentiles do not apply (exact counts). Host: 12 vCPU, CPython
3.12.14, reads from `/mnt/HDDFish` (fuseblk/NTFS-3G). **The counts are deterministic**; the
`extract_ms` of this JSON are **not** T2's figure (that one is measured on btrfs with n=3, see
[documents.md](documents.md)) and are not used here as performance.

## 9. What this calpulli does NOT do

* It does **not** sign the decision itself (it changes an `Accepted` decision: it is the owner's); the signature
  (2026-11-13) and the closure of TD-27 live in `docs/TECH_DEBT.md`.
* It does **not** write ADR-013 nor touch `docs/adr/`; it does **not** touch `specs/` (the re-synchronization of the 4
  specs is path (b)'s, and only if signed).
* It does **not** measure Docling (it is not installed) nor assert that Docling produces good headings.
* It does **not** rewrite the payload (D-P6-1) nor the MCP contract (ADR-005).
* It does **not** propose code: path (a) changes not a line; the `.docx` case stays as a separate finding
  with its own measurement gate.
