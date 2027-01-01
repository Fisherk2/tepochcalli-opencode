# Spec: MCP server `tepochcalli-rag` (communication layer)

* **Status:** Approved 2026-10-27 (FTR Phase 2→3, docs/WORKFLOW.md §4) · Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · Amended 2026-11-03 (rev. 2: `index_refresh` with no arguments, owner's order) · Amended 2026-11-12 (T2-bis: progress trace in `index_refresh` via `stderr`; JSON contract intact) · **Amendment 2026-12-01 (Accepted 2026-12-01) — config path and end of the default** (§Amendment 2026-12-01) · **Amendment 2026-12-02 (Accepted) — `trust_remote_code` in `rag_status`** (§Amendment 2026-12-02) · **Amendment 2026-12-02 C5.5 (Accepted) — no default model in the examples** · **Amendment 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR` in `environment` and `revision` sidecar** (§Amendment 2026-12-07) · **Amendment beta.17 — contract freeze 2026-12-14** (§Amendment beta.17 — contract freeze) · **Amendment beta.18 — latency gate in `index_refresh` 2026-12-15** (§Amendment beta.18) · **Amendment beta.19 — D-GATE2/D-FILE2 2026-12-15** (§Amendment beta.19) · **Addendum beta.19 D-ATTEMPTS 2026-12-15** (§Amendment beta.19 (addendum D-ATTEMPTS)) · **Amendment beta.20 — single-shot gate, honest bound and `search` 3b (FZ-1)** (§Amendment beta.20) · **Amendment beta.22 — `config.extraction` in `rag_status` and ceiling <250 (ADR-030)** (§Amendment beta.22) · **Amendment 2026-12-22 — mismatch rebuild wipes and rebuilds (ADR-034)** (§Amendment 2026-12-22) · **Amendment 2026-12-29 — mismatch-before-device gate order and `rag_status` device signal (Phase 6.15 S1)** (§Amendment 2026-12-29)
* **Date:** 2026-10-21
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md (MCP Server layer; H1-H2 annex 2026-10-30), ADR-005 (ports/adapters), ADR-007 (`rag_status` tool + `E_*` dialect, D7.3), ADR-009 (summary-only converter), ADR-010 (multi-root index), ADR-011 (dependency diet), specs/spec-rag-engine.md, specs/spec-markitdown.md, specs/spec-embeddings.md, docs/WORKFLOW.md Phase 2

## Summary

`tepochcalli-rag` is a Python MCP server (`.tepochcalli/mcp/`) running as a local stdio process inside the project venv and exposing to the OpenCode V2 harness **seven** tools with a fixed contract: the four pre-existing `search`, `index_refresh`, `add_source` and `rag_status` (D7.3/ADR-007 observability), and the converter's three `convert_document`, `convert_base64` and `list_formats` (D28/ADR-009). It is the (hexagonal) port behind which the CocoIndex/LanceDB engine lives; it guarantees structured-citation responses and a token budget ≤2000 per query. The four pre-existing ones keep their shape except for the **additive** fields documented here (`roots` in `index_refresh`; `last_refresh_roots`, `available_roots` and `configured_roots` in `rag_status` — the latter from `INDEXER_DIR`, with `available_roots`/D67 intact).

## Problem / Motivation

Without a typed boundary, the agent would read raw vault files (tokens through the roof, no reliable citations) or depend on the engine's internal API (coupling that breaks prompts when migrating the engine). The harness needs stable tools whose schemas make an uncited or over-budget query impossible.

> As a research agent, I want a `search` tool that returns fragments with their file, heading and offsets, so I can cite the exact original source in every claim.

## Goals and Non-Goals

### Goals

* Exact D6 contracts with JSON examples and typed errors (single error format).
* End-to-end `search` (tool-call→response) **<500ms** p95 on CPU (criterion 3); defined measurement point.
* Per-response token budget: deterministic design ≤~1600 payload tokens (criterion 4, with margin).
* Delta-only `index_refresh` over the root set declared in **`INDEXER_DIR`**, with report `{scanned, indexed, skipped, elapsed_ms, locked, roots}` and atomic `fail-fast` validation (criterion 2; ADR-010).
* `add_source` = markitdown conversion + write to `00-resources/<subdir>/` + refresh (criterion 7).
* `rag_status` = provider/embedder and index diagnosis (`ok`/`degraded` state, `E_*` reasons with actionable `fix_hint`, available and indexed roots), cost <250 tokens per shape (D7.3/ADR-007, D67; current ceiling `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)).
* The converter's 3 tools return **only** the 5-key summary; the body never crosses the wire (H1/H2, D36).

### Non-Goals

* Network endpoints (HTTP/socket) — local stdio exclusively (docs/SECURITY.md).
* LLM response generation inside the server (that is the agent layer).
* Multi-turn chat, history, or stateful sessions: the tools are stateless except for the index and the last pass's roots.
* Converting ≠ indexing: the converter does not index (D35/D49); ingest remains `add_source`.
* OCR of scanned documents: out of v1 (⇒ `SOURCE_UNREACHABLE` with guidance).

## Proposed Solution

A `tepochcalli_mcp` package installed in `.tepochcalli/venv/` (ADR-004), launched by OpenCode via `mcp.servers.tepochcalli-rag` (stdio). It uses the official MCP Python SDK; the handlers implement the fine context-selection logic over the flow's LanceDB read API (spec-rag-engine).

## Detailed Design

### API / Interface Design — `search` tool

Contract: `search(query: str, top_k: int = TEPOCHCALLI_TOP_K (5), path_filter: str | None = None)`

```jsonc
// request (tool-call arguments)
{ "query": "what metrics does model X use in pediatric patients?",
  "top_k": 5, "path_filter": "00-resources/lit-pediatría/**/*.pdf" }

// response (content[0].text = canonical JSON)
{ "query": "…", "took_ms": 142, "truncated": false,
  "results": [
    { "text": "…fragment…",
      "source_path": "00-resources/lit-pediatría/ruiz2024.pdf",
      "heading": "2.3 Outcome measures",
      "char_start": 4120, "char_end": 5088, "score": 0.87 } ] }
```

* `path_filter`: glob relative to the vault root; applied as a pre-filter in the LanceDB query (`WHERE source_path LIKE …` translated from `*`→`%`).
* `top_k`: by default the value of **`TEPOCHCALLI_TOP_K`** (5) — it is the schema's `default`, fixed **at startup** of the MCP process. The agent may override it per call; `budget.effective_top_k` accepts 1–20 and caps the effective value at **8** (out of range ⇒ `VALIDATION_ERROR`). A non-integer or out-of-`[1,20]` `TEPOCHCALLI_TOP_K` falls back to 5.
* `source_path`: POSIX path **relative to the vault** (D41/ADR-010 §4.2). With N roots, `materiales/a.pdf` and `documentos/a.pdf` are different citations; the `00-resources/` prefix only appears when the material lives there. It is a *breaking* change to the field, assumed by the owner.
* `score`: normalized similarity [0,1] of the ANN+FTS hybrid; descending order guaranteed.
* Additive field (T7, 2026-10-23): `offsets_ref: "source" | "extract"` — `source` if the original file's slice reproduces `text` (`md/markdown/txt`), `extract` if the offsets cite the markdown extracted by **markitdown** (`pdf/docx/pptx/xlsx/xls`; the binary is never the citation space). No Docling (ADR-011/D53).
* Fields frozen by contract (Hyrum, ADR-005): future extensions additive/optional only.

### `index_refresh` tool

Contract: `index_refresh()` — **no arguments**. Runs a delta update cycle of the flow (with a single-process lock) over the root set the user declares in **`INDEXER_DIR`** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`; **comma** multi-value, `strip`, empties discarded; absent or empty ⇒ `["00-resources"]`, D32/D42). The MCP **cannot add or remove roots**: the set lives only in that variable — not in the call and not in `tepochcalli.toml` — and changing it means editing the variable and restarting the MCP, never an argument. The rest of the multi-root contract (recursion, file root, overlapping dedup) applies to that set.

> **The `directories` argument was retired on 2026-11-03 (owner's order).** The retired argument **has no effect**: the SDK validates by signature and discards unknown keys, so the tool runs with the `INDEXER_DIR` set. It is not an error — it is the guarantee that the wire cannot change the set. Reason: with CocoIndex's target a pass **declares the complete index state**, so accepting a subset ("index only `documentos/`") **would purge** the other roots' rows — allowing it contradicted the rule that only the user changes the set. The delta is already memoized, so rescanning the complete set costs only what changed: no performance is lost.

```jsonc
{ "scanned": 214, "indexed": 3, "skipped": 211, "elapsed_ms": 8200, "locked": false,
  "roots": ["00-resources", "03-Citations"] }
```

* `scanned`: files visited in the pass; `indexed`: (re)written to the index; `skipped`: memoized/unchanged/excluded; `elapsed_ms`: pass duration. The identity `scanned == indexed + skipped` holds on every pass (including `locked` and empty directory).
* `roots`: **additive** field (ADR-005/Hyrum) with the complete set `INDEXER_DIR` declares for that pass. Adding it does not break consumers; removing or renaming it does.
* **Edge validation, before the seam** (`paths.validate_roots`, pure): nonexistent root, wrong type (a document where a directory is expected or vice versa), outside the vault or with `..` ⇒ `VALIDATION_ERROR` with `details: {requested, exists, suggestions[], vault_dirs[]}`. `suggestions` are by case-insensitive similarity (`Documentos` → `documentos`). The server reads the variable from its own environment on each call; editing `opencode.json` requires restarting the MCP for the process to receive the new value.
* **Atomic fail-fast (D65):** the **complete** set is validated before walking any root. One bad root ⇒ none is indexed and the index row count does not change. A partial index nobody asked for is worse than a correctable error.
* **Empty directory is not an error:** `{scanned: 0, indexed: 0, skipped: 0, …}` — the agent must not read it as a failure.
* Overlapping or repeated roots of the set are **deduplicated**; a root may be a single file (ADR-010 §4.4). Recursion and dot-directory pruning (`.tepochcalli/`, `.obsidian/`, `.trash/`) are already resolved by the `localfs` connector.
* Binary documents (`.pdf/.docx/.pptx/.xlsx/.xls`) stay **outside** the Δ<30 s budget and are measured separately (D51): criterion 2 applies to text deltas. A large delta may exceed 30 s: the server responds on completion and the harness timeout covers 120 s (TRD).
* **Progress trace (T2-bis, 2026-11-12):** this tool's JSON **does not change** (still those 6 keys and nothing else). What is added is that the process writes to **`stderr`** — via `logging`, which `python -m tepochcalli_mcp` pins to `sys.stderr` — one line opening the cycle with the roots, one `extracting` / `extracted in N ms` line per **binary document** (the only ones costing seconds; `.md`/`.txt` are not traced one by one: 10 000 notes would be 10 000 lines of noise), the honest `lock held` trace when another process holds the lock, and the final counts. Reason: a 335-page PDF takes 50.6 s just to extract ([documents](../docs/acceptance/documents.md) §2) and whoever called it saw silence. `stdout` stays **exclusively** for JSON-RPC: a log line there corrupts the protocol, and a test asserts it.
* **Rebuild on `E_MODEL_MISMATCH` ([ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md), 2026-12-22):** when the index models differ from the configured model, `index_refresh` does not run the hot delta: it spawns a fresh flow child with the internal `refresh --rebuild` flag (only that mismatch subprocess passes it; the normal delta path and the wizard refresh are unchanged). The child, with the process lock held and after the latency gate, preflights the embedder (build + one control embed) **before deleting anything** — preflight failure leaves the old index intact — then wipes exactly the two derived artifacts (LanceDB dataset dir and CocoIndex engine-state dir, `$COCOINDEX_DB` precedence as in code; never the process-lock file, never the `index-meta.json` sidecar) and rebuilds the whole vault with the embed breaker **not** armed, so every file gets a genuine attempt and `files[]` stays truthful. The server postcheck passes iff no mismatch remains **and** not (`scanned > 0` and `indexed == 0`): partial success (`indexed > 0` with `files[]` problem entries) returns the refresh report — no foreign rows can exist by construction; all-fail (zero indexed over `scanned > 0`) returns typed `E_MODEL_MISMATCH` naming the pre-wipe models, with the index honestly empty, no sidecar/roots update, and the first `embed_failed` cause logged server-side only (never on the wire). Wire shapes and error codes are unchanged. **Gate order (2026-12-29):** `_refresh_once` evaluates `_index_mismatch()` **before** `_guard_device()`, so a mismatch enters this rebuild path even when a `cuda*` device is unusable; only with no mismatch does the device guard stop the refresh (§Amendment 2026-12-29).

### `add_source` tool

Contract: `add_source(uri: str, subdir: str | None = None)` — converts URL/file to Markdown (markitdown capability, spec-markitdown), writes under `00-resources/<subdir|_inbox>/`, then invokes the `index_refresh` cycle internally.

```jsonc
{ "ok": true, "written_to": "00-resources/_inbox/paper-2026-03.md",
  "indexed": { "scanned": 215, "indexed": 1, "skipped": 214, "elapsed_ms": 2600 } }
```

* **`00-resources` must be declared in `INDEXER_DIR`:** if it is not, `add_source` rejects with `VALIDATION_ERROR` **before writing**, with `details: {requested, allowed, hint}` — `requested` = `00-resources`, `allowed` = the declared set, `hint` = add it to the variable or use `convert_document` with an `output_path` inside an indexed root. Writing a file the index will not see is a false promise; previously the tool added it to that call's refresh union, and with the set fixed in the variable that is no longer possible without the MCP modifying roots.
* Edge validation: normalized `subdir`, no `..`, stays inside `00-resources/`; `uri` accepts `http(s):`, `file:` (see security warning). A nonexistent `file:` ⇒ `VALIDATION_ERROR`: a mistyped path is a correctable argument, not an unreadable document deserving `SOURCE_UNREACHABLE` (D64). The response shape **does not change**.

### `rag_status` tool (D7.3/ADR-007)

Contract: `rag_status()` — no arguments. Returns the minimal diagnosis of the embeddings provider, the index and the config; cheap by design (<250 tokens, current ceiling `<250` per [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md); see §Token budget) so the agent calls it before any `E_*` without penalizing the conversation.

```jsonc
// request (tool-call arguments)
{ }

// response — healthy installation with chosen model (example; no default or preselection)
{ "embedder": { "mode": "local",
                "model": "paraphrase-multilingual-MiniLM-L12-v2",
                "dims": 384, "provider": null, "trust_remote_code": false },
  "index":    { "rows": 1240, "model_matches_config": true,
                "last_refresh": "2026-10-21T14:32:10Z", "db_size_bytes": 18400000,
                "last_refresh_roots": ["00-resources"],
                "available_roots": ["00-resources", "documentos", "materiales"],
                "configured_roots": ["00-resources"] },
  "config":   { "path": ".tepochcalli/tepochcalli.toml", "model_dir": ".tepochcalli/models",
                "valid": true, "problems": [], "unknown_env": [],
                "extraction": { "max_file_bytes": 104857600, "max_total_chars": 20000000,
                                "max_output_chars": 10000000 } },
  "health":   { "state": "ok", "reason": null, "fix_hint": null } }

// response — installation with "Set up later" (embedder menu exit 5)
{ "embedder": { "mode": "none", "model": null, "dims": null, "provider": null, "trust_remote_code": false },
  "index":    { "rows": 0, "model_matches_config": true,
                "last_refresh": null, "db_size_bytes": 0,
                "last_refresh_roots": [], "available_roots": ["00-resources"],
                "configured_roots": ["00-resources"] },
  "config":   { "path": ".tepochcalli/tepochcalli.toml", "model_dir": ".tepochcalli/models",
                "valid": true, "problems": [], "unknown_env": [],
                "extraction": { "max_file_bytes": 104857600, "max_total_chars": 20000000,
                                "max_output_chars": 10000000 } },
  "health":   { "state": "degraded", "reason": "E_NO_EMBEDDER",
                "fix_hint": "Run `uvx tepochcalli config embedder` and then `index_refresh()`" } }
```

* `index.last_refresh_roots`: roots of the last indexing **of the session** (D42/ADR-010 §4.1); `[]` if there has been no refresh yet. It makes observable what the previous pass left indexed.
* `index.available_roots`: **first-level** vault directories that are indexable; dot ones (`.tepochcalli/`, `.obsidian/`, `.trash/`) stay out (D67). The agent **asks** what there is instead of guessing which folder to index. It is the vault inventory, **not** the configured set.
* `index.configured_roots` (additive, beta.15): roots declared in `INDEXER_DIR` exactly as config parses them — the set `index_refresh` actually indexes. It lives at the end of the `index` block; the <250-token ceiling (ADR-030) still applies and is pinned by the budget tests with the canonical lists (a pathological root list could strain it; the budget is not redesigned here).
* Exit 5 ("Set up later"): the vault is installed COMPLETE (all other wizard phases run), initial indexing is skipped, RAG stays `degraded`, and the wizard shows the final re-entry checklist without writing half-config.

* `embedder.mode`: `local` (weight in `MODEL_DIR` — default `.tepochcalli/models/`), `api` (LiteLLM: `provider` names the provider, `model` its id) or `none` (no provider — exit 5).
* `embedder.trust_remote_code`: **additive** field, boolean and always present (`false` by default), read from `.tepochcalli/tepochcalli.toml` ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.4): `true` only if the user granted third-party code after the notice with the `.py` list, the repo and the SHA. Added **at the end** of the `embedder` block —`mode`/`model`/`dims`/`provider` keep their order—, without deducing it from the model name, without touching the `E_*` taxonomy and without breaking the <250-token ceiling (current `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)). With `dims: null` (no default) it remains `false`.
* `index.model_matches_config`: `false` when the index metadata's `model` field ≠ config's `[embedding].model` **or** when `revision` ≠ `[embedding].revision` (anti-dim-crossing gate; the `db/index-meta.json` sidecar records `model + dims + revision` at installation — D7.1; name+SHA matching closes the crossing of two models with the same dims, §Amendment 2026-12-07).
* `health.reason` uses exclusively the codes of §Structured error codes; `fix_hint` is the exact solution for the user (the vault rule in specs/spec-agent-workflow.md obliges the agent to report it, not the raw error).
* `health.cause` (additive, 2026-12-29; §Amendment 2026-12-29): the recorded **last-refresh cause** from a small parent-side state (closed vocabulary: `device_unavailable` | `out_of_memory`; cleared at the start of every refresh attempt and ignored when the embedder config no longer matches the recorded one), present only when it degrades `health`, absent otherwise — observed from the refresh child, **never** a live `torch` probe on the status path. Precedence (highest first): `E_NO_EMBEDDER` > `E_MODEL_MISMATCH` > recorded cause (`degraded` + `E_INSUFFICIENT_VRAM`, CPU hint in `fix_hint` for `device_unavailable`) > `ok`. An empty index that never failed a refresh stays `ok` with `model_matches_config: true`; the row count alone never degrades. No key is removed or renamed; the `<250`-token ceiling ([ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)) still applies.
* `config.valid` = the toml parses **and** there are no **blocking** problems (`valid` is not "`problems` empty"): an accepted `MODEL_DIR` notice — inside the vault but outside `.tepochcalli/` — is published in `problems` with `valid: true` (see §Criteria 2026-12-07 and `tools/rag_status.py`). It measures configuration coherence, not file existence: absent ⇒ `true` (the defaults are canonical).
* `config.problems`: short messages (≤80 chars, cap 3 + `"… and N more"`) of what the user typed wrong in the `environment` — nonexistent or non-directory `TEPOCHCALLI_ROOT`, **each** failing `INDEXER_DIR` root (with the suggestion when there is one), non-integer or out-of-`[1,20]` `TEPOCHCALLI_TOP_K`, and a `MODEL_DIR` that resolving **inside** the vault stays **outside `.tepochcalli/`** (notice: the value is accepted, §Amendment 2026-12-07). It is complete diagnosis: `index_refresh` stays fail-fast and names only the first bad root (D65).
* `config.unknown_env`: names that **look like** our variables and are not (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…), cap 3. It is the only configuration error no value validator can catch: a mistyped key would be silently ignored.
* `config.extraction` (additive, beta.22; [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)): **effective** `[extraction]` limits —`max_file_bytes`/`max_total_chars`/`max_output_chars`, the TOML names— read from post-sanitization `Config.extraction` (engine defaults 104857600/20000000/10000000 if the section is missing; the TOML is never re-parsed in the handler). Always present, **last** key of `config`. Current limitation: loader warnings over an invalid value (e.g. `max_total_chars = -1` ⇒ field default) are **not** surfaced in `problems` — they live only in the log — and do not invalidate `valid`. No `[chunking]` on the wire (not requested).
* Neither `problems` nor `unknown_env` degrades `health`: a bad `INDEXER_DIR` does not break `search` (the already-built index keeps serving) and a `degraded` state would require a new `E_*`, which D39 forbids.

### Converter tools (D28/ADR-009)

`convert_document(path, output_path?, format?)` and `convert_base64(data, output_path?, format?, filename?)` convert a document to Markdown **in-process** and return only the summary; `list_formats()` publishes the catalog. The body never travels in `content[0].text` (H1/H2, D36). Catalog, fallback chain and converter detail: [spec-markitdown](spec-markitdown.md).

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

* **No `ok` key**: success is the absence of error; `truncated` only appears when `preview` (≤500 characters) was cut. `bytes`/`chars`/`preview` are read from the written file, not the in-memory buffer.
* **B′ (D31):** input and `output_path` must resolve inside the vault; `..`, external absolute path or escaping symlink ⇒ `VALIDATION_ERROR`. Validation runs **before** converting.
* **Existence and type at the edge (D64):** a nonexistent `path` or one that is a directory ⇒ `VALIDATION_ERROR` with `details.suggestions`, without invoking markitdown. The `output_path` parent must exist as a directory inside the vault.
* **Idempotency (D66):** destination with the same bytes ⇒ same success response; with different bytes ⇒ `VALIDATION_ERROR` ("choose another `output_path`") and proposed alternative name. Never overwritten.
* `convert_base64` requires `format` **or** `filename`; with no type hint ⇒ `VALIDATION_ERROR`. Omitted `output_path` ⇒ `00-resources/<slug>.md` (`paths.slugify_uri`).
* The written `.md` carries **no** frontmatter and no `converted_at`: a timestamp would break idempotency (D66).

### Error handling (single format)

Every failure → tool result with `isError` and canonical JSON payload (never free text): legacy codes carry `details`; D7.3's `E_*` codes carry `fix_hint` (see §Structured error codes).

```jsonc
{ "error": { "code": "INDEX_EMPTY",
             "message": "The index does not exist; run index_refresh().",
             "details": null } }
```

| Code | Meaning | Suggested agent action |
| --- | --- | --- |
| `VALIDATION_ERROR` | invalid arguments: out-of-range `top_k`, malformed glob, `subdir` outside `00-resources`, **nonexistent path, wrong type, root outside the vault or with `..`, unsupported format, base64 with no type hint**, busy destination with different content | retry fixing args (the `details.suggestions` suffice) |
| `INDEX_EMPTY` | `chunks` table missing **with embedder configured** (with no embedder the state is `E_NO_EMBEDDER`, which takes precedence) | invoke `index_refresh()`; if it returns `E_NO_EMBEDDER` → `rag_status()` and report the fix_hint |
| `INDEX_STALE_MODEL` | index dims/model ≠ current config | warn the user: `index_refresh()` rebuilds with the configured model — wipe-then-rebuild via the fresh `--rebuild` child ([ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md); spec-embeddings; D7.3 alias: `E_MODEL_MISMATCH`); partial success returns the report with `files[]` problems, all-fail answers typed `E_MODEL_MISMATCH` (snapshot/device/dims) with `uvx tepochcalli config embedder` guidance |
| `ENGINE_LOCKED` | `add_source`: its internal refresh was blocked by another process (`index_refresh` does **not** emit this error: it returns `{scanned:0, indexed:0, skipped:0, locked:true}`) | retry in seconds |
| `SOURCE_UNREACHABLE` | **only** the document exists and is of the requested type but cannot be read/converted (scanned without text layer, corrupt, encrypted); in `add_source`, fetch/convert failure | inform and offer manual OCR or saving the `.md` by hand |
| `INTERNAL` | **only** our bug (details to the log, never to the client) | report an issue |

Shape of `details` when the error is correctable (paths, roots, format):

```jsonc
{ "error": { "code": "VALIDATION_ERROR",
             "message": "The root does not exist: 'Documentos'",
             "details": { "requested": "Documentos", "exists": false,
                          "suggestions": ["documentos"],
                          "vault_dirs": ["00-resources", "documentos", "materiales"] } } }
```

* `suggestions` are computed by **case-insensitive** similarity (`Documentos` → `documentos`); `vault_dirs` lists what does exist so the agent corrects on a retry.
* **The taxonomy does NOT grow (D39):** no new case introduces a code outside D39's three —`VALIDATION_ERROR`, `SOURCE_UNREACHABLE`, `INTERNAL`— plus the legacy ones (`INDEX_EMPTY`, `INDEX_STALE_MODEL`, `ENGINE_LOCKED`) and D7.3's `E_*`. An unsupported format, a mistyped root or a nonexistent `file:` are `VALIDATION_ERROR`; `SOURCE_UNREACHABLE` does not blame the path.
* `SYMLINK_ESCAPE` remains a typed **engine** skip, not a wire code.

### Structured error codes (D7.3/ADR-007)

In addition to the legacy codes in the previous table, tools emitted from the provider frontier use the `E_*` dialect with payload `{error:{code,message,fix_hint}}`:

```jsonc
{ "error": { "code": "E_API_AUTH",
             "message": "The OpenAI (LiteLLM) key was rejected when embedding the query.",
             "fix_hint": "Run `uvx tepochcalli config embedder` and re-enter the key; the key is never logged" } }
```

| Code | Meaning | Tools that may emit it |
| --- | --- | --- |
| `E_NO_EMBEDDER` | no local model or API configured (`none` mode) | `search`, `index_refresh`, `add_source` (diagnosis in `rag_status`) |
| `E_API_AUTH` | invalid/expired API key — detected at the first embed; the provider is named, the key is NEVER logged | `search`, `index_refresh`, `add_source` |
| `E_MODEL_MISMATCH` | `config.model` ≠ model recorded in the index metadata **or** `config.revision` ≠ sidecar `revision` (name+SHA matching, §Amendment 2026-12-07); `search` refuses to cross dims; in `index_refresh`/`add_source` the mismatch rebuild (fresh flow subprocess with `refresh --rebuild`, [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md)) could not complete — all-fail leaves the index honestly empty naming the pre-wipe models — never `INTERNAL` for this swap | `search`, `index_refresh`, `add_source` |
| `E_MODEL_INVALID` | custom HuggingFace model that would fail test-embed or is not an embedding model (e.g. post-install corrupted `MODEL_DIR` snapshot); **device failures are never `E_MODEL_INVALID`** (§Amendment 2026-12-29) | `search`, `index_refresh`, `add_source` |
| `E_INSUFFICIENT_VRAM` | local model cannot load — VRAM preflight refusal, or configured `cuda*` device unavailable (`details.cause = "device_unavailable"`, CPU hint in `fix_hint`); producible by the pre-index device guard on the no-mismatch path, by the refresh/rebuild child preflight, and by the read path's local embed when the device is unusable (`search`, review 2026-12-30); the refused cause is logged (structured event, no secrets, no free text on the wire) | `search`, `index_refresh`, `add_source` |
| `E_OFFLINE_NO_CACHE` | `--offline` mode with no cached snapshot in `MODEL_DIR` and no API config present | `search`, `index_refresh`, `add_source` |

* Compatibility note: `E_MODEL_MISMATCH` is the D7.3 term for the condition legacy code `INDEX_STALE_MODEL` already described; while the v1 contract tests pin it, both travel in the payload (`code` = `E_MODEL_MISMATCH`, `details.legacy_code` = `INDEX_STALE_MODEL`). The other `E_*` are new and have no alias.
* Vault rule (`AGENTS.md` of the workspace, specs/spec-agent-workflow.md): before any `E_*`, the agent calls `rag_status()` and reports to the user the exact solution from the `fix_hint`, not the raw error.

### Latency budget (<500ms, criterion 3)

Measurement point: from the server receiving `tools/call(search)` (mark in the handler) until it serializes the complete response — excludes MCP process startup (harness cold start, amortized per session) and includes the query embed.

| Stage | p95 budget |
| --- | --- |
| Query embed (local model, 1 sentence) | ≤120ms |
| ANN+FTS search (≤100k chunks) | ≤200ms |
| Assembly/truncation/JSON | ≤30ms |
| IPC/stdio margin | ≤150ms |
| **Total** | **≤500ms** |

### Token budget (≤2000, criterion 4)

Deterministic design in the server (model-independent):

* Maximum payload returned by `search`: effective `top_k` = min(requested, `TEPOCHCALLI_TOP_K` —5 by default—; hard cap 8) × chunk ≤1024 chars ≈ 5×~260 tokens ≈ **1300 tokens**.
* Per-result citation overhead ≈25 tokens (compact path+heading+offsets) → +125 tokens.
* Hard ceiling: if the estimated sum (per-character weight: CJK/emoji ⇒ 1 token/char, ES/EN ⇒ 4 chars/token — Phase 2 revision, 2026-10-27) exceeds 1600, lower-`score` results are discarded and `truncated: true` is marked — leaving ≥400 tokens of margin for the user's question and the generated answer within the 2000 total (REAL criterion 4 also in Chinese/Japanese).
* Test fixtures assert the bound with adversarial queries (unicode, lists, PDFs with tables).
* `rag_status`: its fixed four-block shape (`embedder/index/config/health`) keeps it **<250 tokens** by construction (current ceiling `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md): `config.extraction` adds 26 measured tokens and the corrected diagnostic measures 240; ADR-025's `<220` is replaced) — the cost of calling it before any `E_*` is negligible (D7.3/ADR-007). The two D67 lists (`last_refresh_roots`, `available_roots`) are first-level directory names; `configured_roots` comes from `INDEXER_DIR` (D67 intact): none breaks the `<250` budget.
* Converter: ~200 typical tokens (5-key summary, `preview` ≤500) and a 1600 ceiling with the **same estimator** of `budget.py`. The cost is constant with respect to document size because the body does not cross the wire (D36).

### Configuration loading

* The server reads `.tepochcalli/tepochcalli.toml` on **every call** (no cache; so a model swap is picked up without restarting the server): `[embedding] provider/model/revision/device`, `[chunking] sizes`. External API keys only via `{env:VAR}` or that file (gitignored). The `[search]` section is **retired**: if an old toml carries it, the loader warns about an unknown section and does **not throw** — the value is ignored.
* Paths derived from a single `TEPOCHCALLI_ROOT` (vault cwd injected by `opencode.json` → `cwd`): `db/`, `flow/`, `models/`.
* Harness environment variables (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`):

  | Variable | Required | Default | Validation and effect |
  | --- | --- | --- | --- |
  | `TEPOCHCALLI_ROOT` | yes | — | vault root; every contract path is validated against it (B′) |
  | `INDEXER_DIR` | no | `00-resources` | split by **commas** + `strip`, empties discarded (never `os.pathsep`: `:` collides with `C:\`); each root vault-relative —absolute only if it resolves **inside**—, existing, no `..`; otherwise `VALIDATION_ERROR` at the edge. Absent or empty ⇒ `00-resources`. It is the **only** index root set: `index_refresh()` does not receive it and the MCP does not modify it; the process receives it at startup, so editing it requires restarting the MCP |
  | `TEPOCHCALLI_TOP_K` | no | `5` | integer in [1,20]; non-integer or out of range ⇒ `5` + `problems`. Read **at startup** of the process: it is the `search` schema's `default` (effective range 1–8) and changing it requires restarting the MCP |
  | `MODEL_DIR` | no | `.tepochcalli/models` | `<slug>@<sha>/` snapshot folder (§Amendment 2026-12-07, ADR-023/D-015): vault-relative path, or absolute only if it resolves **inside** — B′: `..` or escape ⇒ `VALIDATION_ERROR`; inside the vault but outside `.tepochcalli/` ⇒ accepted with a notice in `config.problems`. Read **at startup** of the process (`INDEXER_DIR` pattern, `config.py:244-254`): changing it requires restarting the MCP. Downloading is the wizard's (subprocess `hf download`), never the server's |

* A **mistyped** variable is not silently ignored: its name appears in `rag_status().config.unknown_env` (the filter is narrow — `TEPOCH*`, any name containing `INDEXER` or the literal `MODEL_DIR`—, so it does not spit out the harness environment; `KNOWN_ENV` of `diagnostics.py` gains `MODEL_DIR`, without which the correctly written variable would appear as a typo — §Amendment 2026-12-07). An invalid **value** appears in `config.problems` and leaves `config.valid: false`. Both signals arrive on the first call, without indexing anything.

### Packaging in the venv

* Entrypoint: the server is invoked as `python -P -m tepochcalli_mcp` (D17 — the executable bit is lost on NTFS/fuseblk, Phase 1 lesson (f); `-P` prevents a vault-local `tepochcalli_mcp/` from hijacking `sys.path` with `cwd` = vault root). `opencode.json` launches it as `[".tepochcalli/venv/bin/python", "-P", "-m", "tepochcalli_mcp"]` with `cwd` = vault root (spec-installer-wizard §config merge); the `tepochcalli-mcp` console script remains defined in the package but is **not used**.

## Alternatives Considered / Trade-offs

OpenCode plugin (harness coupling) and JSON CLI via bash (no typed schema) rejected by ADR-005; delegating top-k/token budget to the agent prompt, rejected (measurable guarantee → non-determinism). Pros: testable contracts without an LLM, criteria 2-5 centralized, interchangeable engine. Cons: an extra process per session and deterministic truncation that may cut context.

## Testing Strategy

* Contract tests against a vault fixture: exact request/response shape, error codes, `path_filter` globs.
* Multi-root contract tests: `INDEXER_DIR` with two roots, overlapping dedup, file root; `roots` in the report and `scanned == indexed + skipped` in all cases. `index_refresh` called with the retired `directories` ⇒ the `INDEXER_DIR` set is indexed, **with no error**: the SDK discards the unknown key.
* Environment contract tests: multi-value `INDEXER_DIR` (comma, `strip`, empties), `00-resources` fallback with the env empty, and invalid `TEPOCHCALLI_TOP_K` (non-integer, ≤0 or >20) ⇒ `5` with the `search` schema `default` equal to the startup value.
* Nonexistent root in `INDEXER_DIR` ⇒ `VALIDATION_ERROR` with non-empty `details.suggestions` and **never** `INTERNAL`; atomicity: the index row count does not change (D65).
* `add_source` with `00-resources` outside `INDEXER_DIR` ⇒ `VALIDATION_ERROR` with `details: {requested, allowed, hint}` and **no file written** (the tree is checked before/after).
* Empty directory ⇒ three zeros, **not** an error. `rag_status` exposes `available_roots`/`last_refresh_roots` and `configured_roots` and fits in <250 tokens (current `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)); nonexistent `file:` ⇒ `VALIDATION_ERROR`.
* Converter 3-tool contract tests (same shape as spec-markitdown): 5 keys and order, `preview` ≤500, body absent from `content[0].text` with a ≥100 000-character document, idempotency and B′ boundary.
* D7.3 contract tests: `rag_status` with the exact 4-block shape and <250 tokens (current `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)); the five `E_*` codes (`E_NO_EMBEDDER`, `E_API_AUTH`, `E_MODEL_MISMATCH`, `E_MODEL_INVALID`, `E_OFFLINE_NO_CACHE`) with payload `{error:{code,message,fix_hint}}`; degraded installation (exit 5) → `search` = `E_NO_EMBEDDER` + `rag_status` = `degraded` with `fix_hint`.
* Budget fixtures: token asserts per the §Token budget formula (Σ over results ≤1600, with the wrapper bound separately) and `rag_status` <250 (current `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)), in `just quality` (unit tests). Latency is **measured** in `tests/benchmarks/bench_search.py`: p95 <500 ms **locally**, publishing n and the percentile method (TRD methodology) — **no latency assertions in CI**, which is the house anti-flake rule: a red that depends on the machine is not a red.
* Golden answers: ES/EN queries over the `00-resources/` sample (md+PDF) verifying each result cites a real `source_path` and reproducible offsets.

## Security Considerations

* Local stdio only; no network binding (docs/SECURITY.md).
* `path_filter`/`subdir`: path validation (path traversal → `VALIDATION_ERROR`); the server never writes outside the **vault** (`00-resources/` is `add_source`'s default destination, not the only one: the converter writes the requested `output_path`, always inside the vault — B′). **`file:` in `add_source` is REJECTED if it stays outside the vault** (D16, ratified 2026-10-26): markitdown with `file:` would read any file accessible to the process (documented risk of the markitdown channel, docs/SECURITY.md), and validation runs **before** the converter touches disk (`tepochcalli_mcp.paths.validate_source_uri` / `resolve_file_uri`).
* **B′ (D31/ADR-009):** the converter also validates the **destination**: `output_path` inside the vault, no `..` or escaping symlink, avoiding *arbitrary file write*. `paths.ensure_within` is the defense in depth before `os.replace`.
* Existence and type validation (roots, `path`, `output_path` parent) is **pure** (`paths.py`) and runs **before** touching disk; if the engine received a mistyped path, the `internal_guard` would turn it into `INTERNAL`. That is why the edge decides `VALIDATION_ERROR` (D64).
* `INTERNAL` errors never expose stack traces to the harness.
* API keys never appear in logs or error payloads: `E_API_AUTH` names only the provider (D7.3/ADR-007); the key lives only in `.tepochcalli/tepochcalli.toml` (per-file gitignored) or `{env:VAR}`.

## Rollback / Monitoring

* The server is stateless: revert = checkout + `uv sync`; the index survives. Per-tool-call metrics (`took_ms`, `results_n`, `truncated`, codes) in the log — persistent since beta.17, §MCP log—.

## Open Questions

* Should `add_source` deduplicate by `uri` hash to avoid re-downloading the same thing? (Phase 2 proposal: hash in `_inbox/.sources.json`)

## References

* MCP Python SDK — <https://github.com/modelcontextprotocol/python-sdk>
* OpenCode V2 MCP servers — <https://opencode.ai/v2/docs/mcp-servers/>
* ADR-005; ADR-007 (`rag_status` + `E_*` dialect, D7.3); ADR-009 (summary-only converter); ADR-010 (multi-root index and vault-relative citation); ADR-011 (dependency diet); specs/spec-rag-engine.md; specs/spec-markitdown.md; specs/spec-embeddings.md

## Amendment 2026-12-01 — config path on the wire and end of the default (ADR-021/ADR-020)

**Status: Accepted 2026-12-01** (owner's FTR) — [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) (path) and [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) (no default). **The seven contracts, the `E_*` dialect, the token budget and B′ stay intact**: on the wire one field value changes (`config.path` → `.tepochcalli/tepochcalli.toml`, from `CONFIG_RELPATH.as_posix()`) and this spec's body already incorporates the result (§`rag_status` examples, additive `trust_remote_code` at the end of `embedder` —concession visible to the agent—, per-call no-cache read with plaintext `api_key` `600`, per-file gitignore).

Criteria (contracted in beta.18; detail in ADR-020/021): `config.path == ".tepochcalli/tepochcalli.toml"` in both arms; `config.valid` = OK parse with no **blocking** problems (erratum 2026-12-09); no toml ⇒ `E_NO_EMBEDDER` (**absence of a default is not a new code**) and 4096 dims over a 384 index ⇒ `E_MODEL_MISMATCH`. `trust_remote_code` from the toml (`true` only after warning, ADR-020 §4.4; no tool deduces it from the name); no response contains `config/tepochcalli.toml` or `api_key`; `budget.py` unchanged; `server.py`/`tools/rag_status.py` consume `CONFIG_RELPATH`, verified by `verify_payload_install.py` and the tests.

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** (decision C4.5) — confirms §Amendment 2026-12-01's additive `trust_remote_code`. Current S6 precision in the body: **boolean and always present** (`false` by default, order `mode/model/dims/provider/trust_remote_code`; `dims` stays `null` with no model), recorded **by `id`+SHA** so a swap does not inherit the concession; default-deny and `--non-interactive` intact. Contracts, `E_*`, tokens and B′ unchanged.

## Amendment 2026-12-07 — `MODEL_DIR` in the contract and name+SHA matching (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (owner's FTR; D-014…D-020 in [wizard-etapas](../docs/backlog/wizard-etapas-instalacion.md) §6/§7; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md)). The seven contracts, `E_*`, tokens and B′ intact; the body already incorporates the result: `environment` row for `MODEL_DIR` (default `.tepochcalli/models`, B′, read at startup), **name+SHA** matching (`db/index-meta.json` gains `revision`; it closes two models with the same dims and different commits), `KNOWN_ENV`/filter with `MODEL_DIR`, and "`MODEL_DIR`" instead of the literal "`models/`". The wizard's CLI download (I2) does not cross this layer: the MCP never downloads. Criteria: typo in `unknown_env`; outside the vault/`..` ⇒ `VALIDATION_ERROR`; inside but outside `.tepochcalli/` ⇒ valid with notice; same name different SHA ⇒ `E_MODEL_MISMATCH`.

## Amendment 2026-12-08 — `rag_status` ceiling 220 and `config.model_dir` (Accepted 2026-12-08)

Decision: [ADR-025](../docs/adr/deprecated/adr-025-techo-rag-status-220.md). Replaces at its point "NO `embedder.model_dir` is added" and 2026-12-07's <200: the canonical destination is **`config.model_dir`** (not in `embedder`; short relative form, B′-validated), the ceiling rises to **<220 tokens** (`RAG_STATUS_TOKEN_CEILING`) —the field adds ~9 and the diagnostic state measures 205 (healthy 157 · `none` 167 · mismatch 157 · 3 roots 174)— and D7.3, `search` 1600, criterion 4 and the converter stay intact. Gates: `test_payload_stays_under_220_tokens_in_every_state`, `_assert_tokens_under_ceiling` and the wire asserts in `test_mcp_contract`.

## Amendment 2026-12-10 — `protocol: "legacy"` in the managed entry (beta.13)

Config correction, without rewriting the previous Accepted text: the managed entry `mcp.servers.tepochcalli-rag` pins **`"protocol": "legacy"`** after `cwd`. Without the field, OpenCode uses `auto` (probes `server/discover` 2026-07-28) and the dual-era server rejects the later `initialize` (`-32022`); `legacy` skips the probe and negotiates pre-2026 (≤2025-11-25). The pin is the client's: `tepochcalli_mcp`/`mcp==2.3.0`, the 7 tools, shapes, `E_*` and B′ intact. `merge_mcp_config` writes it on Install (I1) and Update (U2: a beta.12 vault is repaired without reinstalling). No new ADR: it touches neither D1-D8 nor dependencies (OpenCode docs §MCP servers / `protocol`).

## Amendment beta.17 — contract freeze

**Status: freeze 2026-12-14** — decisions closed by the owner on 2026-12-14 (report [../docs/diagnosis/fix07-beta16-field-report.md](../docs/diagnosis/fix07-beta16-field-report.md) §3/§6/§7, citations reused with no new external ones added). Everything in this amendment is **additive** except blocking conversion, which reverts the S4min abandonment ([spec-markitdown](spec-markitdown.md) §Amendment beta.17): the 7 tools and the closed taxonomy (D39) **do not grow** — no new code.

### Provider errors: same taxonomy, cause in `details.cause`

* Provider failure when embedding (read *and* in the wizard probe) is classified with no new code: **404 / BadRequest ⇒ `E_MODEL_INVALID`**; **401 / 403 ⇒ `E_API_AUTH`** (as today); **429 / timeout / network ⇒ `INTERNAL` with cause**. In all three cases the response gains the additive **`details.cause`** field: short name of the provider cause class (e.g. `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`), **scrubbed** — never the key, never the request body. `fix_hint`/`message` name the cause; for a provider `INTERNAL` the guidance no longer claims "our bug": that sentence stays bounded to an `INTERNAL` with no provider `details.cause`. Old consumers ignore `details` (additive, ADR-005's Hyrum pattern).
* Justification (report §1-R5/§6-F1.5): today every non-auth API failure fell to opaque `INTERNAL` via the generic guard; with this table the agent distinguishes "wrong model/endpoint" from "key" and from "provider down" without inventing codes (D39 intact).

### Synchronous conversion bounded to 1 h (reverts S4min)

* `convert_document`, `convert_base64` and `add_source` convert **synchronously and blocking**: the handler does not abandon the parse at 120 s nor return while it continues. Execution is bounded by **`timeout.execution` = 3600000 ms (1 h)** in the payload `opencode.json`'s managed entry `mcp.servers.tepochcalli-rag` (implementation task; this amendment freezes it). The host default is not relied on (12 h: <https://opencode.ai/docs/mcp-servers/#timeouts>, report §3) — the historical §`index_refresh` sentence "the harness timeout covers 120 s" is superseded at that point. Current input byte caps are maintained.
* **When the bound expires or on cancellation** (client/host): the parse execution **is terminated before returning** — nothing keeps running in the background after the response, no invisible orphan. The response is a typed error with cause and the MCP log (below) carries a **mandatory line with the reason** (`timeout` | `cancelled`). `.md` is written only if the parse finished within the bound (the write still goes after conversion, as today).
* **Code chosen for this timeout: `SOURCE_UNREACHABLE`** (existing, no ADR). Justification: it is the current ladder's code (`spec-markitdown` §Amendment beta.17) for "the document exists and is of the requested type but cannot be converted" — a parse that does not finish in time is not an invalid argument (`VALIDATION_ERROR` would blame the path, against D64) nor our bug (`INTERNAL` would lie about the cause). It also maintains continuity with the previous `TimeoutError` → `SOURCE_UNREACHABLE` mapping (report §1-R4), now with `details.cause` = `timeout_execution` | `cancelled` distinguishing the reason.

### `index_refresh`: additive per-file detail

* The response gains the **additive optional `files`** field: when present, one entry per pass file `{path, status, ms, reason?}` — vault-relative POSIX `path` (same shape as `source_path` in `search`), `status` ∈ `indexed` | `skipped` | `error`, `ms` the file's pass duration and `reason` only when applicable (error or typed skip, short text with no secrets). If the detail is not computed, the field **is omitted** (never ambiguous `null`).
* **Scope decided by the owner (2026-12-14, after this freeze):** `files` does NOT enumerate the complete pass — it lists **only binary documents** (extracted via markitdown) and **any file with a problem** (`skipped`/`error` with reason). Unchanged text and normally indexed text do not appear; with no binaries or problems, the field is omitted.
* The **6 frozen keys do not change**: `scanned`, `indexed`, `skipped`, `elapsed_ms`, `locked`, `roots`, nor the counters' current semantics. This resolves the historical open question (§`index_refresh`, "no per-file detail") in favor of an additive response field, not only in the log.

### Additive `rag_status`: host, in-progress conversion and last probe

* Three additions, **all omitted if absent** (current shape intact when they do not apply): `embedder.api_base_host` — **only the host** of the configured `api_base` (no scheme, port, path, query or userinfo; revealing the full destination adds no diagnosis and does add surface); `embedder.last_probe` — summary of the last manual probe if any (`dims`+`latency_ms` on success, classified `cause` on failure), absent if never probed; `index.conversion_in_progress` — flag present as `true` **only while** a blocking conversion is in progress in this process.
* The [ADR-025](../docs/adr/deprecated/adr-025-techo-rag-status-220.md) ceiling (`<220` tokens) **is not touched in this freeze**: the implementation re-measures it with the fields present and, if a state exceeds it, reports it before touching the ceiling. `search` (1600) and criterion 4, intact.

### MCP log

* The server additionally writes to `.tepochcalli/logs/` (contract in [spec-vault-structure](spec-vault-structure.md) §Amendment beta.17); **`stderr` is kept**, `stdout` stays exclusively JSON-RPC and the termination line/tracebacks go to that log **with secrets redacted** (no key in the log or in `details.cause`), replacing §Rollback / Monitoring's historical "non-persistent rotating log".

### Acceptance criteria of this freeze

* Contract with a provider fake: 404 ⇒ `E_MODEL_INVALID`, 401 ⇒ `E_API_AUTH`, 429/timeout/network ⇒ `INTERNAL`, all three with a key-less `details.cause`; no new code appears on the wire.
* Conversion of a parse slower than the bound ends with `SOURCE_UNREACHABLE` + `details.cause`, a log line with the reason and **no live parse after the response**; a parse within the bound writes its `.md` as today.
* `index_refresh` with no detail ⇒ exact historical shape; with detail ⇒ the identical 6 keys plus `files`. `rag_status` with no base/probe/conversion ⇒ exact historical shape and <220 tokens.

## Amendment beta.19 — per-attempt bounded gate and per-file classification (D-GATE2/D-FILE2)

**Status: documentation freeze 2026-12-15** — beta.18 field ([../docs/diagnosis/fix09-beta18-field-report.md](../docs/diagnosis/fix09-beta18-field-report.md) §3/§4). **Replaces beta.18's mechanism** (1 call) and extends beta.17's `files[]`; shapes intact. Current from beta.18: only `litellm`, after lock, `add_source` `latency_gate=False`, failure classification, `fix_hint`, `LATENCY_GATE_THRESHOLD_MS = 10_000`. Engine: [spec-rag-engine](spec-rag-engine.md) §Amendment beta.19.

### D-GATE2 — up to 3 bounded attempts of the probe measurement (only `litellm`)

* **Order and construction:** after the lock (`locked:true` precedes, zero calls) and before the walk, only provider `litellm` (local/`none`: zero extra). The gate op is built **once per refresh** and reused; write/read: 120 s deadline (§Amendment beta.19 (addendum D-ATTEMPTS)).
* **Measurement:** up to **3 sequential attempts** of the wizard probe measurement: text `test`, `embed("test")` with `perf_counter` immediately around, **with no own waits**. The gate construction `timeout` = threshold (10000 ms): expiring it counts as slow (includes the op's `DeadlineExceededError`). **beta.20 correction:** that bound is not hard —the in-flight attempt can exceed the threshold and the sum exceed 30 s (beta.19 field: 18276 ms)—; the current bound is §Amendment beta.20's (`wait_for(threshold)` per attempt).
* **Cut/abort and cost:** first attempt `<=10000` ⇒ continue. Only 3 slow attempts ⇒ abort without touching the index or `last_refresh`, with `E_PROVIDER_LATENCY` and beta.18's `fix_hint` (retry or change provider/model in Change Embedder). A saturated provider pays up to 3 probes (vs 1 in beta.18); a single spike no longer aborts a viable indexing and an unchanged refresh pays equally (no pre-walk to avoid it).
* **Failure ≠ latency:** an attempt failed **not** by deadline (non-retryable auth/model/network) aborts there with its current classification (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` + `details.cause`), never `E_PROVIDER_LATENCY`, without consuming more attempts. No provider text in `error.code`/`message`; closed scrubbed cause in `details.cause`.
* **Log, exceptions and memo:** one line per attempt with numbers only (`probe attempt <i>: <ms> ms`) and the existing adapted verdict. `ProviderLatencyGateError`/`EmbedderLatencyError` carry additive `attempts_ms`; `server.py`/`errors.py` translation intact. `latency_gate=True` in `index_refresh`, `False` in `add_source`; `search`/converter unchanged. Each attempt is a **real** call to the provider (no `embed("test")` memo outside the `Environment`): verify the mechanism in `cocoindex 1.0.25`; if not cleanly avoidable, residual declared in the diagnosis, not disguised.

### Error table — new row and precedences

| Code | Meaning | Tools that may emit it |
| --- | --- | --- |
| `E_PROVIDER_LATENCY` | `index_refresh`'s 3 probe attempts exceeded 10000 ms (per-attempt bound per §Amendment beta.20; a 429 on the first attempt aborts with `cause: "rate_limited"`): aborts without indexing anything. `details: {cause: "latency_gate", latency_ms: <ms of the last attempt>, threshold_ms: 10000, attempts_ms: [<ms of each attempt, numbers only>], attempts: 3}` (`attempts_ms`/`attempts` additive); `fix_hint` = retry later or change provider/model in Change Embedder | `index_refresh` |

* **Precedences:** (1) `locked:true` precedes (no lock, zero calls); (2) a non-deadline failure commands its classification, never `E_PROVIDER_LATENCY`; (3) abort ⇒ no walk or files and `last_refresh` intact. `attempts_ms`/`attempts` are additive.

### D-FILE2 — `files[]`: `embed_failed`, `cause` and core `ms`

* `reason: extraction_failed` **only** for extraction failures (corrupt or textless markitdown, UTF-8, read `OSError`, hash TOCTOU). New stable token **`embed_failed`** for embedder failures inside the core (provider 429/timeout/5xx/auth…, vector conversion): a rate-limit is never disguised as a "corrupt PDF".
* Additive **`cause`** field: always on `error` (`null` if unclassified), absent if no-error (beta.17 convention). Closed `provider_cause_token` vocabulary (`config.py:376-399`): `auth` · `not_found` · `bad_request` · `rate_limited` · `timeout` · `network`; beta.26 adds the local-provider tokens `out_of_memory` · `device_unavailable` ([spec-model-lifecycle](spec-model-lifecycle.md) §Closed log tokens) — additive values on this same field, no new field.
* `ms` measures what its docstring promises: extraction + chunking + embed (core) + sealing, per file; on error, time to the failure. A core error can no longer yield `ms=0` except a real instant failure (<1 ms truncated). Remaining fields unchanged.
* No new pass-level backoff (the pinned op's already exists, bounded by a per-batch deadline) and no OCR: a textless PDF stays an honest `extraction_failed`. `max_inflight_requests`/concurrency against the provider: outside beta.19. (The D-ATTEMPTS addendum below bounds that per-batch deadline to 120 s with no new backoff.)

### Acceptance criteria of this amendment

* Provider `litellm` with 3 attempts >10000 ms ⇒ `E_PROVIDER_LATENCY` with `details.cause="latency_gate"`, `latency_ms` = last attempt, `threshold_ms: 10000`, `attempts_ms` (3 numbers) and `attempts: 3`; 0 files and `last_refresh` intact.
* One attempt `<=10000` (even the 3rd) ⇒ the refresh continues; local/`none` ⇒ 0 extra calls; unchanged refresh with API ⇒ pays the gate equally.
* Non-deadline failed attempt ⇒ `E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` with its current `details.cause`, never `E_PROVIDER_LATENCY` and without consuming more attempts; no provider text in `code`/`message`; busy lock ⇒ `locked:true` and 0 calls.
* `files[]`: embedder failure ⇒ `reason: "embed_failed"` + `cause` from the closed vocabulary; extraction failure ⇒ `extraction_failed`; `ms` covers the core to the failure (no spurious `ms=0`) and no-error entries carry no `cause`.

## Amendment beta.19 (addendum D-ATTEMPTS) — external embedder attempt policy

**Status: freeze addendum 2026-12-15 (owner's decision)** — closed field-log evidence in [beta.18 diagnosis](../docs/diagnosis/fix09-beta18-field-report.md) §8.3. Replaces only §Amendment beta.19's "write/read keep their default deadline" (600 s); D-GATE2, D-FILE2, shapes, `E_*` taxonomy and budget intact. Editorial contraction to stay <500 lines: only manual line breaks were removed from the previous beta.19 prose (full text); no current norm is lost.

### Pin facts (cocoindex 1.0.25 / litellm 1.110.4)

* The `LiteLLMEmbedder` op **exposes no attempt cap**: it retries the retryable (429/408/409/425/5xx/transport) with backoff 1→2→4→8→16→30→30… within the `timeout` deadline (default 600 s). Deadline→max layer attempts equivalence: 30 s=5, 60 s=6, **120 s=8** (starts 0, 1, 3, 7, 15, 31, 61, 91), 600 s=24 — the field "attempt 23" is emitted by that layer. Each layer attempt can be ≤3 HTTP (openai SDK, `openai/<id>` branch).
* The loop does **not** read `Retry-After` or `X-RateLimit-Reset` and does **not** distinguish a per-minute 429 from a daily one: with the deadline unbounded, an exhausted quota is retried for up to 600 s per batch.

### N1/N1b — 120 s deadline on write and read (only `litellm`)

* **Write (N1):** the write lifespan op is built with `timeout=120` using the existing `EMBED_TIMEOUT_SECONDS=120` constant (`config.py:366`, no other created) ⇒ max. 8 layer attempts per call. Only the `litellm` branch receives `timeout` (the local op does not); the gate op keeps its own deadline = threshold (10000 ms), intact.
* **Read (N1b):** the read op (MCP read path, `search`) is also built with `timeout=120`. The caller's visible bound does not change (already 120 s), but the zombie coroutine of up to 600 s that retained the lock after the caller timeout disappears.

### N2/N3 — per file and W=3 breaker per refresh

* **N2 (unchanged):** a failed embed batch declares the file `embed_failed` (beta.19 D-FILE2 status quo).
* **N3 — W=3 breaker:** cores (unique content) with an `embed_failed` result are counted **in completion order**; a successful core resets the consecutive counter; at the **3rd consecutive failure** the breaker fires and stays **latched** for the rest of the pass (a later in-flight success does **not** re-arm it).
* At the start of a **MISS** core body (before extracting), if fired it aborts **without extraction**, throwing the embed failure with the **last stored `cause`**; memo hits do not execute the body and stay **immune** (re-sealed equally).
* **Already in-flight cores are not cancelled** (no cross token in the pin): they finish to their deadline in parallel; already-indexed ones stay indexed. Fired pending items exit `embed_failed` with the last `cause` and `ms` ≈ 0 (sealing only), inside `skipped` — the identity `scanned == indexed + skipped` and the `RefreshReport`'s 6 keys (+ additive `files[]`) stay intact, **with no new tool exception**. Applies to any provider and also to `add_source` (same refresh pass with `latency_gate=False`).

### Gate intact and `cause` on deadline deaths

* **No network from the start: unchanged** — the gate aborts at 30 s (3×10 s) with `E_PROVIDER_LATENCY` and zero touched files; the breaker never arms. The mechanics live in [spec-rag-engine](spec-rag-engine.md) §Amendment beta.19 (addendum D-ATTEMPTS).
* `cause` on deadline deaths = **`timeout`**: `DeadlineExceededError` inherits from `TimeoutError` ⇒ `provider_cause_token` (`config.py:395`) already classifies it `timeout` with no table change; cutting by deadline loses the original 429 (not `rate_limited`). `rate_limited` only when the emerging exception is the 429 itself, without exhausting the deadline. The local log keeps the provider detail (beta.17/18 scrub intact); the wire sees only the closed vocabulary.

### Acceptance criteria of this addendum

* Write and read `litellm` construction with `timeout=EMBED_TIMEOUT_SECONDS` (120); the gate's stays at 10000 ms. Deadline deaths ⇒ `cause: "timeout"`; emerging 429 without exhausting the deadline ⇒ `cause: "rate_limited"`.
* After 3 consecutive core `embed_failed`s, the next MISS core does not extract: it exits `embed_failed` with the last `cause` and `ms` ≈ 0; a memo hit re-seals; an in-flight core finishes on its own and its success does not re-arm the breaker; the refresh returns its normal `RefreshReport`.
* A core success before the 3rd failure resets the consecutives (2 failures + success + 1 failure does not fire); `add_source` is subject to the breaker though not to the gate; with no network at start, the gate commands (30 s, `E_PROVIDER_LATENCY`, zero files).

## Amendment beta.20 — single-shot gate on 429, honest bound and `search` 3b (FZ-1)

**Scope:** `index_refresh` (gate) and `search` (read); shapes and taxonomy intact, no new `E_*` codes. Replaces at its point §Amendment beta.19's D-GATE2 bound (the construction `timeout` is no longer declared a hard bound) and the `search` path on a 429. SP1 (Go gateway accepts 128 batches via curl UA-httpx) is batch context ([spec-rag-engine](spec-rag-engine.md)), not a contract of this spec.

### Gate in `index_refresh`: single-shot provider error

* **429 on the first attempt aborts with its cause:** a classifiable provider error (429) on the first attempt aborts in 1 attempt, without consuming the 3 reserved for slowness and without touching the index or `last_refresh`, with `E_PROVIDER_LATENCY` and `details.cause = "rate_limited"` —same code as slowness: `details.cause ∈ {latency_gate, rate_limited}` according as it is slowness or 429—. Other classifiable errors keep their current classification (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` + `details.cause`, beta.17/beta.19).
* **Precedence:** `locked:true` > provider error (429) > slowness. Only slowness with no provider error consumes the 3 attempts; 3 slow ⇒ `details.cause = "latency_gate"` as in beta.19.

### Per-attempt bound (SP2)

* Each slowness attempt carries a hard `wait_for(threshold)` over the `await`: the promised bound becomes **sum ≤30 s + declared cancellation overhead**.
* SP2 over the pin declares an **execution bound** (cancellation reaches the transport, no lasting zombie); the 18276 ms field anomaly was not reproduced in the doubles and a cold first call as explanation is not excluded. In the regression fakes, `attempts_ms` does not exceed the per-attempt threshold.

### `search`: 3b shape (SP3)

* SP3 falsified shape 3a in litellm 1.110.4 and 1.113.5: neither `num_retries=0` nor `max_retries=0` makes the 429 emerge on the first attempt. `search`'s read cut therefore uses **shape 3b**: a single direct probe-like call, no internal retries; the first 429 emerges and classifies `INTERNAL` + `details.cause="rate_limited"` in seconds, without exhausting the 120 s deadline.
* **Accepted cost:** resilience to a transient per-minute 429 is lost (write keeps the D-ATTEMPTS addendum's policy); it is a conscious exception to D59 (same write/read op), to be referenced from [spec-embeddings](spec-embeddings.md).

### Guards (acceptance criteria)

* In-flight HTTP fake >window (18276 ms class) ⇒ no attempt exceeds the bound (`wait_for(threshold)`); per-attempt `attempts_ms` ≤ threshold.
* Immediate 429 fake in the gate ⇒ 1 attempt, `cause="rate_limited"`, 0 touched files and index/`last_refresh` intact.
* `search` under 429 (fake) ⇒ `INTERNAL` with `cause="rate_limited"` in seconds, without exhausting the 120 s; slowness with no 429 in the gate ⇒ 3 bounded attempts, sum ≤30 s + declared overhead.

## Amendment — configurable extraction limits and `files[]` feedback

**Scope:** additive; no new code (D39 intact) or ADR (config like `[chunking]`; limits and ranges in [spec-embeddings](spec-embeddings.md) §Structure of `tepochcalli.toml` and [spec-rag-engine](spec-rag-engine.md) §Sources F5).

* **`files[]` gains limit fields** (`size_bytes`, `limit_bytes`, `limit_kind`, `limit_chars`, all `None` by default in the dataclass): on the wire they travel only when applicable (non-null value), like `reason`/`cause`. Semantics per status: `oversized` ⇒ real `size_bytes` + `limit_bytes` = effective `max_file_bytes`; `extraction_failed` by a PDF quota ⇒ `limit_kind` ∈ {`pdf_total_chars`, `pdf_output_chars`, `pdf_per_page_chars`, `pdf_input_bytes`} + `limit_chars` = the effective value that bound (in `pdf_input_bytes` in bytes) + walk `size_bytes`, with `limit_bytes = None` (not a size discard); the remaining statuses (`indexed`/`unchanged`/other errors) carry none. A char count is never invented.
* **Honest converter on limit:** a markitdown `ResourceLimitExceeded` no longer falls to `SOURCE_UNREACHABLE` ("inaccessible/corrupt"): it responds `VALIDATION_ERROR` with `details: {limit_kind, limit_chars}` and message "exceeds the processing limit … (kind: value)" in `convert_document`, `convert_base64` and `add_source`. It is the faithful available code without growing the taxonomy: the document exists and is of the requested type, but violates a configurable input quota —the agent's action is to split it or adjust `[extraction]`—; the detail lives in `details`, not free text.

## Amendment beta.22 — `config.extraction` in `rag_status` and ceiling <250 (Accepted)

**Status: Accepted 2026-12-17** (express owner's order, beta.22 cycle — Fix 3) — [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md). Replaces at its point ADR-025's `<220` ceiling (§Budget and body already incorporate the result): `config` gains **`extraction`** as its last key, always present, with the effective `[extraction]` integers (`max_file_bytes`/`max_total_chars`/`max_output_chars`, TOML names, post-loader-sanitization; defaults 104857600/20000000/10000000 if the section is missing). The fragment adds **26 measured tokens** in each canonical state (healthy 192 · `none` 203 · mismatch 215 · 3 roots 217 · diagnostic 240, defaults = override) and the ceiling rises to **`<250`** (`RAG_STATUS_TOKEN_CEILING`): the diagnostic pin was corrected to real `Problem` objects (with `str` it measured `INTERNAL`'s 57 tokens, not the diagnostic). `problems[]` intact —loader warnings over an invalid `[extraction]` stay only in the log (current limitation)—, no `[chunking]` on the wire, and `search` (1600)/criterion 4 (≤2000) intact.

## Amendment 2026-12-22 — mismatch rebuild wipes and rebuilds (ADR-034)

**Status: Accepted 2026-12-22** (owner's order, beta.24 field evidence) — [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md). On `E_MODEL_MISMATCH` detection `index_refresh` rebuilds from scratch via a fresh `refresh --rebuild` child (internal flag, only the mismatch subprocess passes it): embedder preflight under lock + latency gate before any deletion, wipe of exactly the LanceDB dataset dir and the CocoIndex engine-state dir (never the lock file or `index-meta.json`), breaker not armed. Postcheck: pass iff no mismatch and not (`scanned > 0` and `indexed == 0`); partial success (`indexed > 0`) returns the report with `files[]` problems; all-fail → typed `E_MODEL_MISMATCH` naming the pre-wipe models, honestly empty index, no sidecar/roots update, first `embed_failed` cause server-log only. **Wire shapes and codes unchanged**; the normal delta path does not pass `--rebuild`. Procedure in [spec-embeddings](spec-embeddings.md) §Model-swap procedure.

## Amendment 2026-12-29 — mismatch-before-device gate order and `rag_status` device signal (Phase 6.15 S1)

**Status: contract text (owner seals 2026-12-29; implemented in Phase 6.15 S1a/S1b, and `search` added to `E_INSUFFICIENT_VRAM` by the 2026-12-30 review)** — spec text for the [ADR-034](../docs/adr/adr-034-model-swap-wipe-rebuild.md) rebuild and [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) / [spec-model-lifecycle](spec-model-lifecycle.md) `E_INSUFFICIENT_VRAM`; the wire codes and the closed cause vocabulary do not grow (no new `E_*`, D39 intact).

* **Gate order:** in `_refresh_once`, `_index_mismatch()` is checked **before** `_guard_device()`. Mismatch + unusable `cuda*` ⇒ the ADR-034 `--rebuild` child runs and its preflight answers `E_INSUFFICIENT_VRAM`; `E_MODEL_INVALID` never appears on that path.
* **No-mismatch device failure:** ⇒ `E_INSUFFICIENT_VRAM` with `details.cause = "device_unavailable"` and a `fix_hint` naming `device = "cpu"`; the refused cause is logged as a structured event (no secrets, no free text on the wire). `E_MODEL_INVALID` keeps its meaning (not an embedding model / corrupted snapshot, table above) and **no longer covers device failures**.
* **`rag_status` device signal (additive):** a parent-side last-refresh-cause state (closed vocabulary `device_unavailable` | `out_of_memory`, cleared at the start of every refresh attempt — so it reflects the latest attempt only — and dropped as stale when the configured embedder differs from the one recorded; observed from the refresh child — never a live `torch` probe on the status path) surfaces as `health.cause`, with precedence `E_NO_EMBEDDER` > `E_MODEL_MISMATCH` > recorded cause (`degraded` / `E_INSUFFICIENT_VRAM`) > `ok`; a device refusal or an all-fail rebuild therefore reads `degraded` when the recorded cause classified, while an empty-index-but-never-failed index stays `ok` with `model_matches_config: true`. No key is removed or renamed, and the payload stays **<250 tokens** ([ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)).
* **Acceptance:** mismatch + unusable `cuda*` ⇒ rebuild child, never `E_MODEL_INVALID`; no mismatch + unusable `cuda*` ⇒ `E_INSUFFICIENT_VRAM` + `cause=device_unavailable` + CPU hint + logged refused cause; `rag_status` degraded after a device refusal or an all-fail rebuild, `ok` on an empty-but-healthy index.

| Contract | Location |
| --- | --- |
| Model lifecycle, VRAM preflight and `E_INSUFFICIENT_VRAM` (beta.26) | [spec-model-lifecycle](spec-model-lifecycle.md) · [ADR-035](../docs/adr/adr-035-model-lifecycle-vram-y-modelo.md) (Accepted 2026-12-23) |
