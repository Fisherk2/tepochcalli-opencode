# Spec: MarkItDown integration (engine extractor and wire converter)

* **Status:** Approved 2026-10-27 (FTR Phase 2→3, docs/WORKFLOW.md §4) · Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · **Amendment beta.17 — contract freeze 2026-12-14** (§Amendment beta.17 — contract freeze)
* **Date:** 2026-10-21
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md (H1-H2 annex 2026-10-30; criterion 7) · specs/spec-mcp-server.md (7 tools) · specs/spec-rag-engine.md (whitelist and extraction) · docs/SECURITY.md · ADR-009 (summary-only converter) · ADR-010 (multi-root index) · ADR-011 (dependency diet)

## Summary

`markitdown==0.1.9` is used in **two** ways for different purposes, in the same venv and in-process:

1. **Engine extractor** — `parsers.extract_text` (D48) indexes the **original** document; there is no "convert and then index" step (D49). `.md/.markdown/.txt` are read in strict UTF-8 (`offsets_ref="source"`); `.pdf/.docx/.pptx/.xlsx/.xls` are extracted with markitdown (`offsets_ref="extract"`, `heading` null in PDF, D54).
2. **Converter of the 3 tools** — `convert_document`, `convert_base64` and `list_formats` (D28) produce the `.md` the user asks for and return **only a summary**.

One library, two consumers. The standalone `markitdown` server is **retired from the payload** (D29): the converter has a single path, inside `tepochcalli-rag`.

## Problem / Motivation

Criterion 7 of BACKLOG.md: "It can process different text formats; otherwise, use the Markdown converter so that it can be manipulated appropriately." The flow's native parser covers md/txt; office formats and PDF enter via markitdown. The defect this amendment closes (H1/H2, annex 2026-10-30; diagnosis `fix01`): the standalone MCP returned the **complete** markdown in `content[0].text`, so the cost of a tool call grew with document size and saturated the context. Conversion must be an on-disk artifact with a constant-cost summary on the wire.

> As a researcher, I want to convert a DOCX or a PDF to Markdown without opening Word or copy/pasting, and for the operation not to consume my context window.

## Goals and Non-Goals

### Goals

* **5-key summary, no body on the wire** (H1/H2, D36): success = `{written_to, source_uri, bytes, chars, preview}` (+ `truncated` when the preview is cut). The markdown never travels in `content[0].text`; cost ~200 tokens regardless of size.
* **B′ boundary** (D31): input **and** output inside the vault; `..`, external absolute path or escaping symlink ⇒ `VALIDATION_ERROR` before converting.
* **Honest catalog** (D55/ADR-011): `list_formats` publishes exactly what the installation converts; a format outside the catalog is `VALIDATION_ERROR` with the list in `details`.
* **Single process** (D28): markitdown in-process inside `tepochcalli-rag`, no standalone server or second venv. `convert.py` is the only module that imports `markitdown` (architecture test).

### Non-Goals

* **OCR / scanned documents**: a PDF without a text layer ⇒ `SOURCE_UNREACHABLE` with guidance (save the `.md` by hand or manual OCR); v1 does no OCR.
* **Audio and image**: out of v1 (not even installed by the extras diet).
* Bulk or batch conversion, and streaming: one call, one document.
* Indexing the converted `.md` (D49): the engine indexes originals; the converter does not index.
* Replacing the engine extractor or reintroducing Docling (D53): two parse paths would produce different text for the same file.

## Proposed Solution

`convert.py` (already existing for `add_source`) gains `convert_local()` and `convert_bytes()`; `formats.py` publishes the catalog as pure data; `summary.py` builds the summary from the written file; `writer.py` centralizes the atomic, idempotent write. The handlers `tools/convert_document.py`, `tools/convert_base64.py` and `tools/list_formats.py` receive the seams injected from `server.py` (composition root) — they never import `markitdown`, an architecture rule already in force for `tools/*`.

## Detailed Design

### Contract of the 3 tools (D28, D36)

```jsonc
// convert_document(path, output_path?, format?)  → and convert_base64(data, output_path?, format?, filename?)
{ "written_to": "00-resources/annual-report.md",
  "source_uri": "00-resources/sources/annual-report.docx",
  "bytes": 48213, "chars": 47120,
  "preview": "# Annual report 2026\n\n…", "truncated": true }

// list_formats()
{ "formats": [".pdf", ".docx", ".pptx", ".xlsx", ".xls", ".html", ".htm", ".csv",
              ".txt", ".md", ".markdown", ".json", ".jsonl"],
  "count": 13, "notes": "…no OCR: a scanned PDF has no text layer…" }
```

* **No `ok` key**: success is the absence of error (D36/D66). `truncated` only appears when `preview` was cut; `preview` ≤500 characters, read **from the written file** (not from the in-memory buffer), just like `bytes` (`stat()`) and `chars` (`len()`).
* `source_uri` reflects the input as it arrived: the path in `convert_document`, the `filename` in `convert_base64` (if one came).
* `convert_base64` requires `format` **or** `filename`; with no type hint ⇒ `VALIDATION_ERROR` (guessing the extractor would produce plausible but false markdown). In `convert_document`, `format` is only an optional hint (`StreamInfo(extension=…)`) for extensionless names — **rev. 2026-11-03 (owner's order):** and it FORCES the destination suffix (`x.pdf` with Markdown content) and acts as a real conversion hint: an extensionless file + `format=".txt"` gets converted (via `convert_local(…, extension_hint=…)`).
* Omitted `output_path` ⇒ `00-resources/<slug>.md` (`paths.slugify_uri`). The destination is not auto-renamed on collision: `paths.available_name` only **proposes** the alternative that accompanies the D66 error.

### Format catalog (verified against the installation)

Verified on `markitdown==0.1.9` with extras `[pdf,docx,pptx,xlsx,xls]` — not on an estimate: each extension is passed through `MarkItDown().convert` on a fixture in the contract tests.

| Family | Extensions | Converter |
| --- | --- | --- |
| PDF | `.pdf` | `PdfConverter` (`pdfminer.six` + `pdfplumber`) |
| Word | `.docx` | `DocxConverter` (`mammoth`) |
| PowerPoint | `.pptx` | `PptxConverter` (`python-pptx`) |
| Excel | `.xlsx`, `.xls` | `XlsxConverter`, `XlsConverter` |
| Web | `.html`, `.htm` | `HtmlConverter` |
| Tabular | `.csv` | `CsvConverter` |
| Text | `.txt`, `.md`, `.markdown`, `.json`, `.jsonl` | `PlainTextConverter` |

**Outside the catalog, with reason:**

* `.doc` and `.ppt` (legacy binaries): `markitdown 0.1.9` **has no converter** — verified in the installed package: neither `_doc_converter.py` nor `_ppt_converter.py` exists. Promising them would be a late error, at conversion time.
* `.zip`, `.epub`, `.ipynb`, `.xml`, `.jpg`: a converter is present, but they stay out of v1 — no OCR and they multiply the untrusted-input decoding surface (ADR-011). `.msg` does not enter either: its converter depends on `olefile`, which leaves with the `[all]`→extras diet (ADR-011 D55), so after T4 it would fail on a missing dependency.

A format outside the catalog ⇒ `VALIDATION_ERROR` with the catalog list in `details`.

### Destination, idempotency and write (D31, D37, D66)

* **B′ — input and output inside the vault.** `paths.validate_vault_path` validates the input and the parent of `output_path`; `paths.ensure_within` is the defense in depth before writing. The check runs **before** converting: no 100-page conversion is spent to discover the destination was illegal.
* **The written `.md` carries no frontmatter and no `converted_at`.** This is the rule that makes D66 possible: a timestamp would make two identical conversions always differ and idempotency would be unreachable. The traceability frontmatter (`source_uri`, `converted_at`) is exclusive to `add_source`, whose artifact is an indexed source.
* **Idempotency (D66):** if the destination exists with **the same bytes** ⇒ same success response, without touching the file. If the content **differs** ⇒ `VALIDATION_ERROR` ("the destination exists, choose another `output_path`") with the proposed alternative name. User material is never overwritten.
* The write is atomic (`writer.write_atomic`: temp file in the same directory + `os.replace`), shared with `add_source`.

### Format fallback chain (criterion 7)

The engine indexes **originals** (D49): there is no "convert and then index" step. The converter produces the `.md` the user asks for; if they also want to cite it, they chain `convert_document` + `index_refresh` (or use `add_source`, which does both and requires `00-resources` declared in `INDEXER_DIR`).

```mermaid
flowchart LR
    A["document in the vault"] --> B{"extension in the whitelist?"}
    B -- "md/txt" --> C["flow: UTF-8 read<br/>offsets_ref=source"]
    B -- "pdf/docx/pptx/xlsx/xls" --> D["flow: markitdown<br/>offsets_ref=extract"]
    B -- no --> E["VALIDATION_ERROR<br/>+ list_formats catalog"]
    F["user asks for .md"] --> G{"exists and of the type?"}
    G -- no --> H["VALIDATION_ERROR<br/>+ details.suggestions"]
    G -- yes --> I["convert_document<br/>in-process markitdown"]
    I -- "cannot convert" --> J["SOURCE_UNREACHABLE<br/>guidance: manual OCR or save the .md"]
    I --> K["writer: writes the .md<br/>no frontmatter, idempotent"]
```

**Error ladder** (three codes, D39 — the taxonomy does not grow):

| Situation | Code |
| --- | --- |
| Does not exist, is a directory, outside the vault, `..`, format outside the catalog | `VALIDATION_ERROR` |
| Exists and is of the requested type, but cannot be converted (scanned without text, corrupt, encrypted) | `SOURCE_UNREACHABLE` |
| Our bug | `INTERNAL` (the detail lives in the log) |

### Channel security (critical)

* markitdown with `file:` can read **any file accessible to the process user** — not just the vault. `paths.py` is the **ONLY** gate deciding which `file:` and which path reach the converter (`validate_source_uri`/`resolve_file_uri` for `add_source`, `validate_vault_path` for the 3 tools), and it runs before markitdown touches disk. Documented in docs/SECURITY.md §markitdown and in the vault's AGENTS.md.
* **B′**: the output also stays inside the vault; writing outside would be *arbitrary file write*. `ensure_within` is the last defense before `os.replace`.
* `http(s):` downloads untrusted content ⇒ prompt-injection risk via ingested material; mitigation: chunks travel as cited data and the citation rule requires verifying source/author.
* **Accepted resource exhaustion (S4min, review 2026-11-17):** the Office/PDF parsers run **in-process** (D-b) with no CPU/RAM cap — a hostile document can monopolize the vault server during conversion. The risk is accepted with the existing compensations: input byte caps (fetch 105 MB, base64 140M chars, ingest 100 MB), a 120 s wall guard over the convert in the handlers (the parse thread is not cancelled and keeps running in the background) and the refresh lock as the retention surface. **Subprocess + RLIMIT was rejected** because it contradicts D-b (deliberate in-process, zero additional cost over D18).

## Alternatives Considered

* **Standalone `markitdown` MCP:** rejected — it reproduces the defect (body on the wire, O(size) cost), one more process to version and a second gate that does not apply B′ (D29).
* **Return the complete markdown and let the agent truncate it:** rejected — the budget would depend on the model, with silent degradation; it violates criterion 4 (D36).
* **Converter that also indexes:** rejected — it merges two responsibilities and would move the citation to the derivative instead of the original (D35/D49).

## Trade-offs

* ✅ **Pros:** extends formats with no custom code; constant token cost; a single read/write gate; a single process and a single venv.
* ⚠️ **Cons / Risks:** the agent no longer reads the markdown from the response (it needs `read` or `search`); `list_formats` is curated data with no upstream API backing it (OM-4); with no OCR, a scanned document is `SOURCE_UNREACHABLE`.
* ⚖️ **Neutral:** `add_source` remains the ingest path (converts, writes with frontmatter and indexes); the converter is the artifact path.

## Testing Strategy

* **Contract tests of the 3 tools:** exact 5-key shape (+`truncated` only when cut), key order, `len(preview) <= 500`, `bytes`/`chars` equal to the file's `stat()`/`len()`.
* **Core test:** synthetic document ≥100 000 characters with `TEPOCHCALLI_BODY_SENTINEL` ⇒ the marker **is** in the written `.md` and **is not** in `content[0].text`.
* **Catalog vs. installation:** a test passes each `list_formats` extension through `MarkItDown().convert` on a fixture and fails if the catalog promises something the package does not convert (or vice versa).
* **Idempotency:** two identical calls ⇒ same `written_to` and untouched mtime; different content over the same destination ⇒ `VALIDATION_ERROR` and the original intact byte for byte.
* **Negatives:** nonexistent path/directory ⇒ `VALIDATION_ERROR` without invoking markitdown (spy on the seam); format outside the catalog ⇒ `VALIDATION_ERROR` with the list; scanned ⇒ `SOURCE_UNREACHABLE`; `output_path` with `..` or an escaping symlink ⇒ `VALIDATION_ERROR` and the external file is **not** created.

## Security Considerations

See §Channel security; central policy in docs/SECURITY.md (no ingestion of untrusted material, no keys in committed configs). Path validation is pure and runs before any disk access; `INTERNAL` errors never expose the traceback to the harness.

## Rollback / Monitoring

* Disabling the converter is trivial: the library lives behind the `server.py` seam; without markitdown, the 3 tools degrade to an actionable error without breaking `search` or `index_refresh`.
* Monitoring: conversions per week and `SOURCE_UNREACHABLE` / total ratio; the fallback must not exceed ~5 % of normal ingest.

## References

* MarkItDown — <https://github.com/microsoft/markitdown> (`markitdown` library, granular extras; the `markitdown-mcp` server is no longer used)
* OpenCode V2 MCP servers — <https://opencode.ai/v2/docs/mcp-servers/>
* specs/spec-mcp-server.md; specs/spec-rag-engine.md; docs/SECURITY.md; ADR-009; ADR-010; ADR-011

## Amendment beta.17 — contract freeze

**Status: freeze 2026-12-14** — owner's decision of 2026-12-14 (report
[../docs/diagnosis/fix07-beta16-field-report.md](../docs/diagnosis/fix07-beta16-field-report.md) §1-R4/§2.2/§6-F2.3).
**Reverts S4min at its root**: the historical text of §Channel security ("120 s wall guard… the parse thread
is not cancelled and keeps running in the background") is **superseded by
this amendment** without being rewritten. The rest of the spec (5-key summary, B′ boundary,
idempotency, catalog, byte caps) does not change.

* **Blocking synchronous conversion, bounded to 1 h:** `convert_document`, `convert_base64` and the
  `add_source` parse wait for the parse inside the call; there is no abandonment at 120 s. The
  bound is **`timeout.execution` = 3600000 ms** in the payload's managed `opencode.json` entry
  (host MCP configuration, not the converter's: <https://opencode.ai/docs/mcp-servers/#timeouts>,
  report §3 citation). The current byte caps (fetch 105 MB, base64 140M chars, ingest
  100 MB) are maintained.
* **No orphan:** when the bound expires or on cancellation, the parse execution **is terminated before
  returning** — at contract level, no handler returns while its parse continues, and nothing
  keeps running in the background after the response. The historical "background parse" guidance is
  retired. Only a parse finished within the bound reaches the atomic `.md` write.
* **Typed error:** `SOURCE_UNREACHABLE` with `details.cause` ∈ `timeout_execution` | `cancelled`
  (additive field, [spec-mcp-server](spec-mcp-server.md) §Amendment beta.17, where the
  full justification of the choice over `VALIDATION_ERROR`/`INTERNAL` lives) and **mandatory line
  in the MCP log with the reason** for the termination (log in
  `.tepochcalli/logs/`, [spec-vault-structure](spec-vault-structure.md) §Amendment beta.17).
* **Updated risk (replaces the S4min acceptance):** a hostile document can still
  occupy the server *in-process* (D-b intact), now at most until the 1 h bound and always
  visibly — the `conversion_in_progress` flag of `rag_status` declares it while it
  blocks (spec-mcp-server §Amendment beta.17). What is reverted is the invisibility of the work
  after the response, not the deliberate in-process cost.

### Acceptance criteria of this freeze

* Fake parse slower than the bound ⇒ typed error before 1 h of bounded execution clock,
  reason in the log, zero `.md` and no live parse after the response.
* Parse within the bound ⇒ written `.md` and 5-key summary identical to today's.

## Amendment — extraction limit exceeded in the converter

A pin `ResourceLimitExceeded` (effective `[extraction]` quotas via `load_config(vault_root)` at the three `convert.py` sites; engine: [spec-rag-engine](spec-rag-engine.md)) no longer rises as a generic failure to `SOURCE_UNREACHABLE`: it crosses the worker as a typed limit (`limit_kind` closed + effective value) and the three tools respond `VALIDATION_ERROR` with `details: {limit_kind, limit_chars}` and the message "exceeds the processing limit". The rest of the ladder (D39) is intact: corrupt/encrypted/textless keep `SOURCE_UNREACHABLE`; detail in [spec-mcp-server](spec-mcp-server.md) §Amendment — configurable extraction limits.
