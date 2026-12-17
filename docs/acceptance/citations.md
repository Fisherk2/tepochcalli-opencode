# Criterion 5: precise citations and re-verification against the live file (Phase 6 · T7)

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T7
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C5` — "agent responses include
> precise citations to the original sources" (formerly `tasks/plan.md` §Task T7) · `docs/TECH_DEBT.md` TD-13.
> **Evidence hierarchy (D8):** everything here is **`measured`** on the recorded golden vault;
> each figure carries its command.
> **Archived evidence:** [citations.json](citations.json) (figures per run).

## 1. Result in one line

**PASS: 6/6 reproducible citations (100 %) on the golden (md + txt + pdf); 0 broken citations.**
Re-verification **detects** an external edit: the same spot-check goes from `exit 0` (100 %)
to `exit 1` (3/6, 50 %) when a file is edited after being indexed.

## 2. What is measured and what is not

The F1 identity of the contract —`text[char_start:char_end] == chunk.text`— is asserted when indexing
(`parsers.chunk_document`) and in the recorded e2e. TD-13 opened the remaining gap: **nobody
re-checked it against the LIVE file**. `verify.py --spot-check N` closes it:

| Piece | How it is obtained |
| --- | --- |
| Sampling | `LanceDBChunkReader.sample_rows(N)` → `table.head(N)`: first N rows in storage order (deterministic, with no query vectorization) |
| `offsets_ref == "source"` | the **original file** is re-read (md/markdown/txt) and sliced at `[char_start, char_end)` |
| `offsets_ref == "extract"` | the binary is **re-extracted** with markitdown (`parsers.extract_text`) and the extracted text is sliced — the binary is never citation space (D50/D54) |
| Verdict | `verify_slice_identity` (the SAME function from the write path, reused, not duplicated) |
| Severity | `OK` · `BROKEN` (the slice does not reproduce `text` or the extractor fails) · `MISSING` (file absent) |
| Output | `exit 0` if all reproduce; `exit 1` if any does not (the index exists and was read) |

**Not measured here** (declared): the fidelity of the agent's final answer to the returned chunks
(TD-14 — it lives in the payload prompts, not in code), nor retrieval relevance (TD-15/T3), nor 10k/1k scale (the spot-check is an identity check, not
a bench). The golden has **n = 6 rows**; the sampling is declared as such, it is not extrapolated.

## 3. Measurement on the golden vault

Vault copied from `tests/fixtures/golden_vault/` and indexed in a subprocess (`index_vault`, T8/T9 pattern).
`--spot-check 100` (asks for more rows than exist ⇒ covers the whole index):

| Run | Rows (`source`/`extract`) | Rate | Broken | Exit |
| --- | --- | --- | --- | --- |
| Clean golden | 6 (4 / 2) | **6/6 (100.0 %)** | 0 | **0** |
| After editing `00-Resources/nota_dorada.md` after indexing | 6 (4 / 2) | 3/6 (50.0 %) | **3** | **1** |
| After deleting `00-Resources/transcripcion_dorada.txt` | 6 | — | ≥1 (`MISSING`) | **1** |

* **Published broken-citation rate: 0/6 = 0 %** on the clean golden. It is not dressed up: the case
  that must fail does fail (3 broken md rows ⇒ `exit 1`), so the 0 % is not an "always green".
* The two coordinate spaces are asserted in the SAME run: md (3 chunks, `source`), txt
  (1 chunk, `source`) and pdf (2 chunks, `extract`).
* **Read-only:** the test snapshots `(mtime_ns, size)` of `<vault>/.tepochcalli/db/` before and
  after each run ⇒ **0 changes**, also when it detects breakage.

## 4. Extended golden (md + txt + pdf)

`tests/e2e/test_mcp_journey.py` asserts on the wire the three formats:

| Source | Real `source_path` | `heading` | Offsets | Identity |
| --- | --- | --- | --- | --- |
| `nota_dorada.md` | yes | ATX in some chunk (D13: nullable, not nulled) | `source` | slice of the original == `text` |
| `transcripcion_dorada.txt` | yes | **`None`** (prose with no ATX; field present, D13) | `source` | slice of the original == `text` |
| `articulo_dorado.pdf` | yes | **`None` asserted** (D54: markitdown does not preserve headings) | `extract` | offsets cite the extracted text |

The golden refresh goes to `(scanned, indexed, skipped) = (3, 0, 3)` (md + txt + pdf memoized).

## 5. How to reproduce it

```bash
TEPOCHCALLI_CITATIONS_EVIDENCE="/mnt/HDDFish/Documents/Programacion/PROYECTOS/14-tepochcalli-opencode/docs/acceptance/citations.json" \
  just python-test-file spot_check
```

The 3 tests of the pair (clean ⇒ 0, edit ⇒ 1, missing ⇒ `MISSING`) run in `just test-engine`.
The coverage figure for this new code is reconciled in **T16** with `just coverage` (it is not
run here: ~1 h and heats up the host).

## 6. Limits and related debt

* **TD-4** (shared root): the index does not refresh itself (no watcher, ADR-002). The spot-check
  **detects** obsolescence but does not fix it: remedy = `index_refresh()` (cheap,
  typical Δ 58–178 ms) or re-indexing of the edited document. If the rate of a real run were > 0,
  that remedy is opened in TD-4 with the figure.
* The spot-check samples in storage order, not randomly: with N smaller than the
  index rows the report is stable across runs, but it is not a statistical sample.
