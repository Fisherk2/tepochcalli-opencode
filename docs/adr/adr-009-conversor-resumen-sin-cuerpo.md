# ADR-009: The converter writes to disk and returns only a summary (no body on the wire)

* **Status:** Accepted (2026-11-03) — the §D38 note amended in place (rev. 2026-11-03, explicit owner order; precedent ADR-010 rev. 2)
* **Date:** 2026-11-02
* **Decision Makers:** Repo owner, Architect
* **Consulted:** `docs/diagnosis/fix01-conversor-satura-contexto-llm.md` (reproduced defect), installed `markitdown==0.1.9` and `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/convert.py` (real API: `MarkItDown().convert(source).markdown`), `specs/spec-markitdown.md` and `specs/spec-mcp-server.md` (D28/D31/D36/D37/D39/D64/D66/D67; formerly `tasks/plan.md` §2.1/§2.2 and §5.5-§5.9)
* **Informed:** Author of the `tepochcalli-mcp` skill (H4), maintainers of `spec-markitdown.md` and `spec-mcp-server.md`, vault users
* **Traceability:** `specs/spec-markitdown.md` (D28/D31/D36/D37/D39/D66), `specs/spec-mcp-server.md` (D35/D49/D64) and this ADR §D37/D38 (formerly `tasks/plan.md` D28 · D31 · D36 · D37 · D38 · D39 · D49 · D64 · D66 · D35); `docs/BACKLOG.md` H1-H2 (annex 2026-10-30); diagnosis `fix01`; `specs/spec-markitdown.md` (contract this ADR extends); `docs/SECURITY.md`

## 1. Context and Problem Statement

The `convert_to_markdown` tool of the standalone `markitdown` MCP returns the **complete** markdown
as `content[0].text`: with a large document the whole artifact enters the context window,
the session degenerates and criterion 4 of `docs/BACKLOG.md` (≤2000 tokens per query) is violated.
The defect is one of budget, not of exception: there is no error, only an agent trying to
re-write in parts a document that already traveled over the wire twice
(`docs/diagnosis/fix01-conversor-satura-contexto-llm.md` §Root Cause).

The same repo already has the correct discipline in `add_source` (in-process conversion, writes to
disk, `{written_to, indexed}` on the wire) and in `search` (1600-token ceiling, `truncated`). What is
missing is **a general-purpose converter with that same contract**, separate from the indexing
path (D49): the engine indexes the **original** documents with the same library, and the
converter produces the `.md` artifact the user requests.

## 2. Decision Drivers

* The wire does not transport artifacts: the token cost of a tool call is constant with respect to the
  size of the document (criterion 4, `spec-mcp-server` §budget).
* A single MCP and a single process: the venv already pins `markitdown` and `convert.py` already uses it in
  process; an extra server is one more process to start, version and debug.
* Trust boundary = the vault (D16/D47): neither reading nor **writing** outside it.
* Closed error taxonomy (D39): the agent must be able to decide with three codes, not with a
  list that grows with each edge case.
* Never overwrite user material: retrying must be safe without an `overwrite` parameter.
* One responsibility per tool (D35): converting ≠ indexing; the engine owns the Δ.
* Zero new dependencies (R1/ADR-011): the library is already installed and already used.

## 3. Considered Options

* **Option A:** three tools (`convert_document`, `convert_base64`, `list_formats`) inside the
  existing `tepochcalli-rag` server, markitdown **in process**, and a 5-key summary as the
  only possible response.
* **Option B:** keep the standalone `markitdown` MCP as the agent's path (the current
  defect; D29 retires it from the payload).
* **Option C:** return the complete markdown and trust the agent to truncate it or write it
  (the defect diagnosed in `fix01`).
* **Option D:** a converter that also indexes the result (merges conversion and engine).

## 4. Decision Outcome

**Chosen option: Option A**, because it is the only one that simultaneously satisfies the token budget
(the body never crosses the wire), the process minimum (markitdown in process in the server that already
exists) and the single trust boundary (input and output validated in `paths.py`). B reproduces
the defect by construction, C leaves it to the model's discipline (not verifiable) and D breaks the
conversion/indexing separation that D49 fixes.

### D28 — The 3 tools live in `tepochcalli-rag`, with markitdown in process

`convert_document(path, output_path?, format?)`, `convert_base64(data, output_path?, format?,
filename?)` and `list_formats()` are registered in the `tepochcalli_mcp` package of the already
existing server, alongside `search`/`index_refresh`/`add_source`/`rag_status`. The conversion runs **in
process** with `MarkItDown().convert(...).markdown` — the same call that `convert.py` already makes
today for `add_source`. Reason: one more process is one more process to start, version and debug,
and the venv already has the library; moreover the standalone is the source of the defect
(`markitdown_mcp/__main__.py` returns the body, plan OM-1). D29 retires its payload entry:
the converter has a single path.

### D31 — B′ boundary: input **and** output inside the vault

Every input `path` and every `output_path` must resolve inside the vault; `..`, an external absolute route
or an escaping symlink ⇒ `VALIDATION_ERROR`. This **extends** D16 —which only covered the
input `file:` via `paths.resolve_file_uri`— to the write destination, with
`paths.ensure_within` as defense in depth. Reason: writing outside the vault is
*arbitrary file write* (plan OM-2); the system boundary is the vault (D47), not the requested folder.
The check goes **before** converting: a 100-page conversion is not spent only to
discover at write time that the destination was illegal.

### D36 — The summary has 5 keys in fixed order, and the body never travels

The success response is exactly `written_to`, `source_uri`, `bytes`, `chars`, `preview`
(≤500 characters) and, only when applicable, `truncated`. There is no `ok` key: the summary **is** the
confirmation, and failure is an error `CallToolResult` with `{error:{code,message,details?}}`
(convention already frozen in Phase 2: never `ToolError`). Target ~200 tokens, 1600 ceiling with the
same estimator and the same discipline as `budget.py`. The summary is built **from the written file**
(real size, `preview` read from disk), not from the in-memory markdown: thus the nuclear test
—"the body does not appear in `content[0].text`"— also proves that disk is the source of
truth (mitigation of OM-1).

The written body is markitdown's markdown, **without** the traceability frontmatter that
`add_source` adds: that artifact is an indexed source and this one is a user document. Moreover,
a `converted_at` with a timestamp would make two identical conversions always differ and D66
(idempotency) would be unreachable.

### D37 / D38 — Defaults of the destination and of `source_uri`

Omitted `output_path` ⇒ the destination is derived from the document name inside the vault
(`00-resources/<slug>.md`, reusing `paths.slugify_uri`). The canonical destination does **not** rename itself
on collision: `paths.available_name` is reused to *propose* the alternative name that
accompanies D66's error, because auto-renaming (`x-1.md`) would break
idempotency and fill `00-resources/` with duplicates. Reason: H3 fixes `00-resources/` as the
default convention and the agent must not invent routes.

`source_uri` reflects the input **as it arrived**: in `convert_document`, the received path; in
`convert_base64`, the `filename` if it came. `convert_base64` requires `format` **or** `filename` —without
a type hint markitdown cannot choose an extractor, and guessing it would turn opaque bytes into
plausible but false markdown—; with neither of the two it is `VALIDATION_ERROR`. In
`convert_document`, `format` is only an optional hint (`StreamInfo(extension=…)`) for names
without an extension, not a converter selector.

> **Rev. 2026-11-03 (owner's order):** in `convert_document`, `format` FORCES the destination's suffix
> (`x.pdf` with Markdown content) and acts as a conversion hint
> `StreamInfo(extension=…)` — a file without an extension + `format=".txt"` is converted instead of
> replying with a misleading `UnsupportedFormatException`. The seam carries the hint as
> `convert_local(path, source_uri=…, extension_hint=…)`.

### D39 — The error taxonomy does not grow

Three codes, a different response each:

| Code | When | What the agent does |
| --- | --- | --- |
| `VALIDATION_ERROR` | route outside the vault or with `..`, unsupported format, base64 without a type hint, nonexistent route, wrong type, destination occupied with different content | corrects the call and retries (the `details.suggestions` suffice) |
| `SOURCE_UNREACHABLE` | the document exists and is of the requested type but cannot be converted: scanned without a text layer, corrupt, encrypted | informs the user and offers manual OCR or saving the `.md` by hand |
| `INTERNAL` | our bug | reports it; the detail lives in the log, never in the payload |

Reason: the agent needs three reactions, not twenty; one code per edge case would force
re-training prompts and widening `errors.py` at every iteration. `SYMLINK_ESCAPE` remains a
typed skip **of the engine** (D47): in the converter an escaping symlink is `VALIDATION_ERROR`.

### D64 — Existence and type are decided at the MCP edge, before touching disk

Nonexistent `path`, or one that is a directory ⇒ `VALIDATION_ERROR` with `details.suggestions`
(proposals by similarity, case-insensitive), decided in `paths.py` —pure, testable module—
**before** invoking markitdown. Verified reason: the pinned cocoindex `localfs.walk_dir` throws
`ValueError("Path is not a directory: …")` and the `internal_guard` would turn it into
`INTERNAL`, i.e. "internal failure" for having written a path wrong. The same check covers the
parent of `output_path` (must exist as a directory inside the vault) for the same reason: the
error must be correctable on a retry, not a dead end.

### D66 — Existing destination: idempotency, never overwriting

If the destination exists with **identical content** (same bytes) ⇒ success: the summary is returned with
`written_to` and retrying the same conversion does not fail. If the content **differs** ⇒
`VALIDATION_ERROR` with "the destination exists, choose another `output_path`" and the proposed alternative name.
User material is never overwritten. Reason: it is the only semantics that makes retrying safe
without adding an `overwrite` parameter (YAGNI) and without a second conversion destroying
a manual `.md` edit. D66's `ok:true` is expressed as absence of error: D36 has no
`ok` key.

### D49 — The converter is **not** the indexing path

The engine indexes the **original** documents with markitdown directly (`parsers.extract_text`,
D48); the converter produces the `.md` the user requests. Same library, different purposes.
Reason: converting-then-indexing would create a second artifact to keep synchronized
with the original and would move the citation from the real document (D41) to a derivative; moreover the engine is the
owner of the Δ and its budgets (D35, D51), and a tool that indexes would stop being a single
responsibility.

### 4.1 Confirmation

* Nuclear test (contract test): synthetic document of ≥100 000 characters with a unique sentinel
  (`TEPOCHCALLI_BODY_SENTINEL`) ⇒ the markdown written to `output_path` **contains** the sentinel and
  `content[0].text` does **not** contain it, and its length is ≤ ~4× the ceiling (1600 estimated tokens).
* Wire shape: the success JSON has exactly the keys `written_to`, `source_uri`,
  `bytes`, `chars`, `preview` (and `truncated` when the preview is trimmed), in that order, and
  `len(preview) <= 500`; no test may pass with a sixth key.
* `bytes`/`chars` coincide with `stat()` and `len()` of the written file, not with the in-memory
  buffer (proof that the summary was built from disk).
* B′ boundary: `output_path` with `..`, external absolute or escaping symlink ⇒
  `VALIDATION_ERROR`, and the external file is **not** created (assertion on the filesystem, not only
  on the error code).
* D64: nonexistent `path` and `path` that is a directory ⇒ `VALIDATION_ERROR` with
  `details.suggestions`, without invoking markitdown (spy on the conversion seam).
* D66: two identical calls ⇒ the second returns the same `written_to` and does not change the file's mtime;
  different content over the same destination ⇒ `VALIDATION_ERROR` and the original file
  intact byte for byte.
* D39: scanned without text ⇒ `SOURCE_UNREACHABLE`; unsupported format ⇒ `VALIDATION_ERROR` with
  the `list_formats` list; no new case introduces a code outside the three.
* D28: the payload's `opencode.json` registers no `markitdown` server (`MANAGED_KEYS` test), and
  the architecture test still forbids `tools/*` from importing `markitdown`.

## 5. Pros and Cons of the Options

### Option A — 3 tools in `tepochcalli-rag` with a 5-key summary (chosen)

* ✅ **Pros:** constant token cost with respect to the document size; a single process and a
  single venv; reuses `paths`, `errors`, `budget` and the existing contract tests; the B′
  boundary stays in a pure module; zero new dependencies.
* ⚠️ **Cons:** three tools and one more contract to maintain; the agent loses direct access to the
  content and needs a `read` to materialize it; `list_formats` is a curated catalog that can
  desynchronize from markitdown (OM-4).
* ⚖️ **Neutral:** `spec-markitdown.md` stops describing conversion as an exclusive capability of
  `add_source`; it is amended in T1, an Accepted ADR is not re-edited.

### Option B — Standalone `markitdown` MCP

* ✅ **Pros:** zero new code; the upstream package already exists.
* ⚠️ **Cons:** it is exactly the defect (`fix01`): it returns the body over the wire and scales
  O(document size) in tokens; a second process to start and version; surface with no
  budget or output boundary (the agent writes the `.md` by hand, with truncation or
  hallucination risk); its payload entry already contradicts `spec-markitdown.md` §Summary (the
  standalone paragraph retired).
* ⚖️ **Neutral:** D29 retires it from the payload; the package stays only as a library in the venv.

### Option C — Return the complete markdown and let the agent truncate it

* ✅ **Pros:** one tool, trivial contract, nothing to validate on the server.
* ⚠️ **Cons:** the budget depends on the model's judgment in each session —not verifiable
  nor auditable—; the damage is silent (no error, only degradation); the content crosses the
  wire twice; it violates criterion 4 and the already frozen `search`/`add_source` discipline.
* ⚖️ **Neutral:** it is the standalone's current behavior; documented here so it is not
  re-litigated as a "quick fix".

### Option D — Converter that also indexes

* ✅ **Pros:** a single call resolves "converts and use it"; fewer steps for the user.
* ⚠️ **Cons:** merges two responsibilities (D35) and contradicts D49: the engine would index a
  derivative instead of the original, with citations over an intermediate artifact; it duplicates control of the Δ
  and of the engine's budgets; `convert_base64` would index untrusted material without going through
  `add_source`.
* ⚖️ **Neutral:** whoever wants both chains `convert_document` + `index_refresh`
  (or uses `add_source`, which already does both).

## 6. Consequences

* ✅ **Positives:** converting a document of any size costs ~200 tokens; writing the
  `.md` no longer depends on the model (silent truncation/hallucination ends); a single
  validation boundary for reading and writing; errors are correctable by the agent without
  asking the user.
* ⚠️ **Negatives / Risks:** **the agent can no longer read the markdown from the tool response**:
  to use the content it needs a `read` of the file (or `search` if indexed), i.e.
  one more step and a cost that can saturate the context again if the file is huge —
  skill H4 must say "cite the path, do not reproduce the body". No OCR: a scanned document without a text
  layer is `SOURCE_UNREACHABLE` with guidance, not an empty conversion. `list_formats` is
  curated data with no upstream API backing it (OM-4). The summary forces `preview` and `truncated`
  to be computed over the written file: a bug there lies about the result.
* ⚖️ **Neutral:** `add_source` remains the ingestion path (converts, writes with
  frontmatter and indexes); the converter is the artifact path. Two tools, two intentions, one
  single library.

## 7. Related Decisions

* **ADR-005** — the MCP boundary does not change: the harness still sees only JSON-RPC over stdio and this
  ADR **extends** the same server's tool set; there is no new server nor new port.
* **ADR-002** — no daemon or port: the conversion is an in-process call inside the server
  already launched over stdio.
* **ADR-004** — `markitdown==0.1.9` and its extras live in the vault venv; the converter does not
  install anything at runtime.
* **ADR-009 ↔ ADR-010 ↔ ADR-011** — the three are the same Phase 3.5 contract seen by layers:
  this ADR fixes the converter's wire; ADR-010 fixes the multi-root index and the
  vault-relative citation (which the converter does not touch: it does not index, D49); ADR-011 fixes the
  dependency policy that makes markitdown the only document→markdown library (D48/D52/D55).
  They share the B′ boundary (D31) and the closed taxonomy (D39/D64).
* **`spec-markitdown.md`** — its conversion contract (today exclusive to `add_source`) is amended
  in T1 to include the three tools and the summary; its §Summary (standalone retired) is confirmed
  by D29. This ADR does not edit the spec.

## 8. Compliance and Review

* **Success metrics:** 0 conversion responses with a body in `content[0].text` (permanent nuclear
  test); 100% of writes inside the vault; 0 overwrites of existing files with
  different content; median cost per conversion ≤ ~250 tokens independent of the document size;
  `SOURCE_UNREACHABLE` only for real conversion causes (not for mistyped routes).
* **Next review date:** 2027-05-02
* **Revisit triggers:** (1) markitdown publishes an API of supported formats ⇒ `list_formats`
  stops being a curated catalog; (2) a real need for batch conversion (N documents
  per call) or streaming appears ⇒ new contract, new ADR; (3) a second converter is needed
  in process (e.g. anydoc as a library) ⇒ dependency ADR (ADR-011), no patch here;
  (4) the engine needs the converted `.md` files to cite ⇒ reopens D49; (5) the harness offers an
  artifact channel outside the model's context ⇒ review whether the summary remains the only
  correct form.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
