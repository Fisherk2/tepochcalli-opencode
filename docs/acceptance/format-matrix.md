# Criterion 7: multi-format conversion matrix (Phase 6 · T8)

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T8
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C7` — "Can process different text
> formats; otherwise, use the Markdown converter so that it can be handled appropriately" ·
> (formerly `tasks/plan.md` §Task T8) · `specs/spec-rag-engine.md` §Sources · `specs/spec-markitdown.md`
> §Catalog and §Fallback chain · ADR-009 (D28/D36) and ADR-010 (D41/D49).
> **Evidence hierarchy (D8):** §3 is **`measured`** (real wire over stdio + real index);
> the GAP cells in §4 are `measured` = the message the wire returns; the `url` cell in §5 is
> **`declared`** (not executed) and is stated as such.
> **Archived evidence:** [format-matrix.json](format-matrix.json) (cells, GAPs, refresh and the two
> tables exactly as the test prints them).

## 1. Result in one line

**8 of the 9 executed cells PASS, 1 `url` cell declared GAP by method (no egress in the
suite) and 3 unsupported formats declared GAP with their real message** — no simulated PASS.

## 2. Method

A **parametrized** test (`tests/e2e/test_format_matrix.py`, 16 tests) builds a temporary vault
and measures it on a single `tepochcalli-rag` server over stdio:

| Step | What it does | What it proves |
| --- | --- | --- |
| Index | `00-resources/` with `nota.md`, `prosa.txt`, `articulo.pdf`, `informe.docx`, `diapositivas.pptx`, `hoja.xlsx`, `legado.xls` + `escaneado.pdf` (1 indexing pass in a subprocess) | the 7 index cells: the row's `doc_kind` and the wire's `source_path`/`offsets_ref`/`heading` |
| Conversion | `convert_document` on the indexed `.docx` and on `staging/pagina.html` | the 5-key summary (ADR-009): the body does not travel |
| D49 | `search` after converting, **before** refreshing | the just-written `.md` is not a citation: the `.docx` citation is still the original |
| Refresh | `index_refresh()` over the wire (10 scanned → 2 indexed, 8 memoized) | the `.md` artifact from `html` becomes citable |
| GAP | `convert_document` on `.doc`, `.ppt` and `escaneado.pdf`; `add_source` with `http://127.0.0.1` | the real actionable message, not an invented one |

The fixtures are generated in the test with **zero new dependencies** (R1): `.docx` with the stdlib's `zipfile`,
`.xlsx` with `openpyxl` and `.pptx` with `python-pptx` (extras ALREADY installed from markitdown), the
PDF copied from T3's fixture and the `.xls` as a **minimal BIFF2 written with `struct`** — there is no
`.xls` generator in the stdlib nor is `xlwt` installed, so the `.xls` cell is really executed
instead of being declared best-effort (what `test_mcp_list_formats` did).

**No latency** (anti-flake rule): the test asserts format and citation, never time.

## 3. The matrix (literal test output)

| format | entry | result | doc_kind | offsets_ref | indexable | source_path | note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| md | index | PASS | md | source | yes | 00-resources/nota.md | — |
| txt | index | PASS | txt | source | yes | 00-resources/prosa.txt | — |
| pdf | index | PASS | pdf | extract | yes | 00-resources/articulo.pdf | null heading (D54) |
| docx | index | PASS | docx | extract | yes | 00-resources/informe.docx | null heading despite the original's `#` (D54) |
| pptx | index | PASS | pptx | extract | yes | 00-resources/diapositivas.pptx | null heading (D54) |
| xlsx | index | PASS | xlsx | extract | yes | 00-resources/hoja.xlsx | null heading (D54) |
| xls | index | PASS | xls | extract | yes | 00-resources/legado.xls | minimal BIFF2 generated with `struct` (no `xlwt`) |
| html | converter | PASS | md | source | yes, after index_refresh | 00-resources/pagina.md | the original `.html` is not on the whitelist: it is never citable |
| url | converter | GAP | — | — | not verified | — | no egress (`nonet`) and the SSRF guard rejects loopback; requires a host with network or an allowlist (ADR) |

**Reading the columns.** `entry` = the edge through which the format arrives: the index whitelist
(8 extensions, `spec-rag-engine` §Sources) or the converter's 3 tools. `doc_kind` and `offsets_ref`
come from `citation.DocKind`/`offsets_ref_for` when reading the row and the wire — not from memory.
`source_path` is **the citable path** that `search` returns, not `written_to`.

## 4. `html` and `url`: `written_to` is not a citation

The confusion this calpulli closes: the converter **writes a `.md`** and returns `written_to`,
but **does not index it** (D49, `spec-markitdown` §Non-Goals). What is citable is what `search` returns:

| Case | `written_to` | Citable `source_path` | When |
| --- | --- | --- | --- |
| `docx` (index format) | `00-resources/informe.md` | **`00-resources/informe.docx`** (`offsets_ref="extract"`) | always: the originals are indexed |
| `html` (outside the whitelist) | `00-resources/pagina.md` | **`00-resources/pagina.md`** (`offsets_ref="source"`) | **only after `index_refresh`** |
| `url` (GAP) | — | — (not executed) | requires network: see §5 |

Executed and asserted in the test: before the refresh the artifact **does not appear** in the top-5 of its
own marker (`test_html_is_citable_only_after_refresh_and_never_as_html`) and the `.docx` marker
returns the **original** with `offsets_ref="extract"`
(`test_the_original_is_the_citation_and_the_converted_md_is_not`). No `.html` path ever appears
as `source_path`, because the whitelist does not admit it.

## 5. The `url` cell: GAP with declared method, not PASS

The `http(s)` path exists (`add_source`, with its own fetch and SSRF per hop — W-02), but **it is not
executable in this suite**:

* the test host runs with the `nonet` canary (`tests/support/nonet`): any `connect AF_INET`
  raises `OSError` in the server child — zero egress;
* `paths._deny_internal_host` rejects `localhost`, `127.0.0.0/8`, `10/8`, `172.16/12`, `192.168/16`
  and link-local **by design** (SSRF), so a local HTTP server does **not** serve the happy case: the
  positive test with loopback was retired in Phase 2 (`test_mcp_add_source.py`).

What was executed, and the only thing asserted: `add_source("http://127.0.0.1:9/pag.html")` ⇒ `VALIDATION_ERROR`
("red interna") **before** connecting and writing nothing. Turning the cell into a PASS requires
a host with real network or a loopback allowlist — that would be a security-policy
change (ADR), not a test adjustment. The equivalent no-network path (`file:`, same markitdown in
process) is covered by the `html` cell.

## 6. Declared GAPs (unsupported) — literal wire messages

| format | result | executed message | Action for the user |
| --- | --- | --- | --- |
| `.doc` | GAP | `VALIDATION_ERROR` — "formato no soportado: '.doc'" + catalog in `details.formats` | save as `.docx` (or paste the text into an `.md`) |
| `.ppt` | GAP | `VALIDATION_ERROR` — "formato no soportado: '.ppt'" + catalog in `details.formats` | save as `.pptx` (or paste the text into an `.md`) |
| scanned pdf | GAP | `SOURCE_UNREACHABLE` — "Sin OCR: el documento no tiene capa de texto; guárdalo como `.md` a mano o pásalo por un OCR y reintenta la conversión" | manual OCR and retry |

The three are **executed**: `.doc`/`.ppt` never reach markitdown (the catalog cuts them at the edge) and
the scanned one is closed with `GUIDE_OCR` **without writing a partial**. When indexing, the scanned one stays
`skipped` and **never** produces an empty row (OM-11) — asserted in the same test. The "scanned"
detector is the extractor itself: markitdown returns empty markdown ⇒ `ExtractionError` "sin capa
de texto" when indexing and `SOURCE_UNREACHABLE` when converting; `list_formats` declares it beforehand
(`notes`: "Sin OCR…").

## 7. Archived RED

First run of the full test **before** publishing §6.3 in `docs/TRD.md`:

```text
test_format_matrix.py ...............F                                   [100%]
FAILED test_format_matrix.py::test_published_matrix_matches_docs_trd
E       AssertionError: docs/TRD.md §6.3 no coincide con la salida del test; pega esta tabla:
=================== 1 failed, 15 passed, 882 deselected in 118.68s ===================
```

The 15 cells/GAPs already measured green; what was missing was **the publication**, and the guard requires it. With
§6.3 pasted from the test output: **16 passed**. The table was never hand-written at any
moment: `test_published_matrix_matches_docs_trd` compares the document with what was measured.

## 8. Limits of this measurement (declared)

* **n = 1 run** per form of each fixture (functional matrix, not statistical).
* The matrix vault has 9 files: it demonstrates the edge and the citation, **not** scale (that is T5).
* The `.xls` is a minimal BIFF2: it tests the `XlsConverter`→`pandas`/`xlrd` path, not the variety of
  real legacy books (BIFF5/8 with OLE2); a corrupt or encrypted `.xls` falls into
  `EXTRACTION_FAILED`, already covered by `test_documents.py`.
* The `url` cell **is not verified** (§5): it is not extrapolated to "`http(s)` works".
* No latency: criteria 2/3 are not measured here.

## 9. Command

```bash
TEPOCHCALLI_FORMAT_MATRIX_EVIDENCE="$PWD/docs/acceptance/format-matrix.json" \
  just python-test-file format_matrix        # ~2 min; without the env var it writes nothing
```

The test runs in the `just test-mcp-wire` suite, with no `slow`/`heavy` markers and no network.
