# Diagnosis: 0.1.0-beta.16 field — reliability, PDF headings, observability, performance

**Issue:** owner field session (R1–R5, no GitHub issue)
**Date:** 2026-12-14
**Severity:** high
**Status:** implemented — beta.17 hotfix implemented and verified locally (2026-12-15); commits and deployment pending an order
**Version:** `0.1.0-beta.16` · branch `release/v0.1.0` · HEAD `6dc167c` (clean tree at start, verified)
**Scope:** original diagnosis (2026-12-14) + documentary close of the beta.17 implementation (§8, 2026-12-15). Zero commits, zero push in this closing phase.

---

## 0. Method, evidence and limits

Method (skills `debugging-and-error-recovery`, `find-docs`,
`source-driven-development`, `security-and-hardening`, `codebase-memory`):
falsifiable hypotheses against pinned code + source installed in the payload
venv + cited official docs; no external claim from memory.

Evidence produced in this session:

- Direct reading with `file:line` of the hot paths: embedder factory,
  `search`/`errors`, stdio transport (server + installed `mcp==2.3.0` and `anyio`
  SDK), converter (120 s guard), `parsers`/`citation`, Rust wizard builders and `embed-check`.
- Current specs: `spec-mcp-server`, `spec-rag-engine`, `spec-embeddings`,
  `spec-markitdown`.
- Official docs: OpenCode Go/Console and LiteLLM (URLs in §3).
- Real bench executed (`just` recipe, foreground):
  `just python-bench-pdf-heading --phase extract --pdf <16-pages.pdf>` →
  `headings_in_extract: 0`, `chunks_with_heading_if_policy_allowed: 0`
  (53.568 chars in 4,7 s). It is the session's only project execution.

Declared limits (diagnostic honesty):

- The `codebase-memory` graph (project `tepochcalli-flow`) is
  **outdated** (keeps `SearchConfig`, the `[search]` section and pre-ADR-020/021 signatures): it did not serve for tracing; tracing was done by
  direct reading with `file:line`.
- **Minimal API test: SKIPPED** (full verdict in §3): the template's variables
  (`API_MODEL_ID`/`API_KEY_MODEL`, `.env.example:16-17`) are not in
  the process environment (checked boolean: UNSET) and the gitignored file
  containing them is barred to shell/`read` by the payload's own `deny *.env` rules
  (`obsidian-workspace/opencode.json:1534-1546,1568-1576`).
  Reading it would have printed the secret in the transcript. **No secret value
  appears in this report nor left via the terminal; no key was sent
  to any host.**
- Field agent model = Pickle (low-mid range): its parallelism and its
  readings are labelled RUIDO-PICKLE as *trigger*, never as root cause.

Labels: **CONFIRMADO** (code/measurement/official doc proves it) ·
**CÓDIGO** (evident in the code, no field measurement) ·
**HIPÓTESIS** (plausible, falsifiable, insufficient evidence) ·
**RUIDO-PICKLE** (field-agent artifact).

---

## 1. R1–R5 table: observation → label → root cause

### R1 — `index_refresh` of `335-pages.pdf` (262.935 s, rows 42→894)

| Observation | Label | Root cause (`file:line`) |
| --- | --- | --- |
| 262,9 s for a PDF | CÓDIGO | D51: binaries stay **outside** the Δ<30 s by spec (`spec-rag-engine.md:223-225,360`). Bottlenecks: in-process markitdown extraction (`parsers.py:170`) — Phase 6 measured 50,6 s of extraction alone on this same PDF (`progress.py:5-6`) — + per-chunk embed on the write path (`app.py:243`). |
| `heading: null` always | CONFIRMADO | Design D54: `parsers.py:253-255` forces `None` if `doc_kind ∉ {md,markdown,txt}`; spec fixes it (`spec-rag-engine.md:215-216,274`) and a test pins it (`spec-rag-engine.md:377-379`). See §4. |
| Synopsis with loose chunks, incomplete metadata | CÓDIGO | Consequence of D54: with no heading, the citation hangs from `source_path`+offsets (`offsets_ref="extract"`, `citation.py:71-85`). It is not corruption: it is the current contract. |

### R2 — `444-pages.pdf` (249.207 s), 9 parallel searches, MCP crash

| Observation | Label | Root cause (`file:line`) |
| --- | --- | --- |
| 249,2 s | CÓDIGO | Same as R1 (D51 + extraction + embed). |
| 9 parallel searches → «Connection closed», process exit 1 (`anyio.BrokenResourceError`) | RUIDO-PICKLE (trigger) + CÓDIGO (cause) | The agent parallelised; the server does not serialise the read embed: each `search` enters `asyncio.to_thread` (`lancedb_reader.py:226`) and there `asyncio.run(op.embed(...))` with a new loop per call and thread (`embedder.py:190,224`). Nine concurrent first embeds on the same op (lazy model load is not under a lock: the `RLock` of `server.py:106-114` only covers backend/reader *construction*, `backend.py:224-235`). Full chain in §2. |
| One query also failed sequentially | HIPÓTESIS | Compatible with a cold-dead/restarted server (model reload on the first search) or with `local_cut`'s retry-once (`embedder.py:197-204`). Without a persistent log it is unverifiable — that is precisely the observability front. |
| TOC query to `16-pages.pdf`: `took_ms: 212286`, `truncated: true` | CÓDIGO | `took_ms` includes the embed **by construction** (`search.py:142-144`, spec §Latency budget): it measures cold engine + concurrent contention, not the hot search criterion 3 (<500 ms p95) presupposes. |

### R3 — Batch of 4 renamed PDFs (3.121.576 ms ≈ 52 min)

| Observation | Label | Root cause (`file:line`) |
| --- | --- | --- |
| 52 min pass; renaming = reindexing everything | CÓDIGO | The `index_file` memo key is `(FilePath with vault-relative base, config)` (`app.py:250-270`, D62): a rename is a new file ⇒ full re-extraction + re-embed. No content deduplication in the contract. |
| `scanned=5/skipped=1` with no per-file detail | CÓDIGO | `RefreshReport` has no per-file detail by design (`models.py:108-162`): detail lives only on stderr (`progress.py:45-75`, `app.py:195`). The spec leaves open whether the document Δ must be a field (`spec-rag-engine.md:402`). |
| `heading: null` on ALL PDF chunks | CONFIRMADO | D54 (`parsers.py:253-255`). Additionally, measured: these PDFs' markitdown extract contains no ATX (§4), so even lifting D54 there would be no PDF headings. |
| Corrupt/illegible chunk of `952-pages.pdf` | CÓDIGO | `parsers.py:175-180`: sole quality gate = «non-empty after strip». Garbage extraction text (pdfminer ligatures/encoding) is indexed as-is; no readability heuristic nor quarantine. |

### R4 — `convert_document`: OK 16 pages; 1313 pages `SOURCE_UNREACHABLE` at ~120 s

| Observation | Label | Root cause (`file:line`) |
| --- | --- | --- |
| 16 pages OK (53.743 B) | CONFIRMADO | The in-process converter works on small documents. |
| 1313 pages: error at ~120 s, no `.md` | CONFIRMADO | **Origin of the 120 s located**: own constant `CONVERT_TIMEOUT = 120.0` at `tools/_convert_tail.py:27`, applied with `asyncio.wait_for(..., timeout=CONVERT_TIMEOUT)` at `:101` (and at `add_source.py:135`). On expiry: `TimeoutError` → `errors.source_unreachable(..., "TimeoutError", guide=GUIDE_PARSE_TIMEOUT)` (`_convert_tail.py:104-109`). The write (`write_atomic`, `:119`) is never reached ⇒ no `.md`. **It is not the host timeout**: OpenCode's MCP execution timeout is 12 h by default (§3). |
| «The parse seemed to keep going orphaned in the background» | CONFIRMADO | Declared S4min design: the `asyncio.to_thread` thread is uninterruptible and **is not cancelled** (`_convert_tail.py:30-32`; literal guide at `errors.py:154-163`: «el parse en proceso NO se cancela: sigue en segundo plano y puede ocupar el server»); risk accepted at `spec-markitdown.md:125`. The owner ordered the opposite (blocking synchronous conversion, 2026-12-14): it is a spec decision to reverse, not an oversight. |
| No job state; `rag_status` does not expose conversions | CONFIRMADO | No conversion state exists: handlers are stateless and the `rag_status` seams (`server.py:618-628`) include no converter. |

### R5 — Switch to API (`litellm` + `qwen3-embedding-8b`): index «ok», every `search` INTERNAL

| Observation | Label | Root cause (`file:line`) |
| --- | --- | --- |
| Wizard writes bare `provider/model/api_key` | CONFIRMADO | `external_config` (`crates/.../embedder_config.rs:284-294`) emits only those three keys + `[chunking]`. **It neither asks for nor writes `api_base`** (zero occurrences of `api_base` in the whole Python payload and in the wizard). |
| `test-embed` gate does not cover the API path | CONFIRMADO | V-20 only runs if `provider == Local` (`embedder_stages.rs:199-203`); `embed-check` is local SentenceTransformer only (`flow/__main__.py:392-394`). An invalid API config (model with no provider, nonexistent endpoint, rejected key) is written **with no live test**. |
| Reindex 557.966 s «5/5», rows 6298 constant, DB 100→152 MB, `model_matches_config: true` | HIPÓTESIS | The write path's exact mechanism is inconclusive with the available evidence (no log, cannot know if there was HTTP, to which host, or what it returned). Solid facts: (a) **zero consumption on the Go panel** ⇒ no call reached the Go endpoint; (b) in the pinned LiteLLM version, a bare unknown model with no `api_base` nor prefix resolves no provider and fails **locally** with `BadRequestError` («LLM Provider NOT provided…»), without touching the network (`litellm/.../get_llm_provider_logic.py:577-591`; the bare ID does not exist in the embedded cost-map, only prefixed variants `scaleway/…`, `novita/…`); (c) the row `model` stamp is a config string (`citation.py:291-296`), not proof of which embedder computed the vector. A green `rag_status` only asserts config+rows, never does a test embed (§3). |
| Every `search` → `INTERNAL` («revisa el log local (stderr)») | CONFIRMADO | Chain: `api_cut` (`embedder.py:227-230`) turns every non-auth API failure into `EmbedderApiError`; the `search` handler **does not capture it** (only Auth/Offline/Model/Unavailable, `search.py:127-135`, with the explicit comment at `:135-136`) ⇒ `@internal_guard` turns it into canonical `INTERNAL` (`errors.py:284-314`). A provider failure is never `E_API_AUTH` nor `E_MODEL_INVALID` by this route: always `INTERNAL`, and the taxonomy says `INTERNAL` is «only our bug» (`spec-mcp-server.md:190`) — the message lies about the cause. |
| No MCP log file in the vault; traceback absent from the OpenCode log | CONFIRMADO | `__main__.py:20-21`: `logging.basicConfig(stream=sys.stderr)` and `server.run()` with nothing else. All diagnostics (guard tracebacks, `progress.py`, `_observe_component_failure`) go to a stdio-child stderr the host does not persist in the vault. There is no log file in `.tepochcalli/`. |

Write/read divergence (the brief's central question): **they do not diverge in
construction** — both paths do a bare `LiteLLMEmbedder(model, api_key=…)`
(`app.py:163` in the flow; `backend.py:259` via `embedder.py:177` on
read) and share `resolve_api_key()` (env > file precedence,
`config.py:248-259`) — but **they do diverge in execution**: the write runs
inside the CocoIndex engine (persistent loop, batching of 64 of the op,
installed `ops/litellm.py:417,460`) while the read does an
`asyncio.run(op.embed(text))` with a new loop per query (`embedder.py:224`),
outside the engine's batcher. And they diverge in error classification: the
write isolates the per-file failure in the log (`app.py:182-195`); the read
surfaces it as opaque `INTERNAL`.

---

## 2. Causal chains

### 2.1 Transport: timeout/contention → disconnect → crash (R2)

```text
agent launches 9 searches in parallel (RUIDO-PICKLE)
  → 9 threads × asyncio.run(op.embed) on the SAME local op without serialising
    (lancedb_reader.py:226 ∥ embedder.py:190; first load with no lock)
  → slow/contended concurrent embeds (took_ms 212 s measured)
  → the client abandons/cancels or the process dies under pressure
  → broken stdout pipe: stdout_writer.write/flush raises
    anyio.BrokenResourceError (mcp/server/stdio.py:204-205 of the pinned SDK)
  → NOT captured: stdio.py:206-207 only captures ClosedResourceError, and in
    installed anyio BrokenResourceError and ClosedResourceError are SIBLING classes
    (both inherit directly from Exception:
    anyio/_core/_exceptions.py:12 and :71)
  → the exception climbs through the task group (stdio.py:209-212)
  → server.run() at __main__.py:21 with no try/except
  → traceback to stderr + exit 1 → the host sees «Connection closed»
```

The host execution timeout is **not** the trigger: OpenCode MCP uses
12 h by default for `execution` (official docs, §3) and the payload does not
override it (`opencode.json:110-122` with no `timeout` field). The trigger is
contention (or a process death under the same); the exit-with-code-1 mechanism is CONFIRMED in code. Correct defence in beta.17:
capture `BrokenResourceError` in `__main__` (clean exit with no traceback) +
serialise the read embed (a single persistent loop and an inference lock),
which removes both the contention and the broken-pipe cause at once.

### 2.2 Conversion: 120 s → `SOURCE_UNREACHABLE` → orphan (R4)

```text
convert_document(1313-pages.pdf)
  → asyncio.wait_for(to_thread(markitdown), 120 s)   [_convert_tail.py:27,101]
  → TimeoutError NOT because the host cuts it (12 h), but because of its own guard
  → SOURCE_UNREACHABLE + GUIDE_PARSE_TIMEOUT        [_convert_tail.py:104-109]
  → immediate return; the parse thread KEEPS GOING (uninterruptible, :30-32)
  → no .md (the write goes after the convert, :119)
  → the orphan thread competes for the GIL/process until it finishes alone;
    rag_status does not show it (no state) ⇒ invisible to the agent
```

---

## 3. API verdict (R5)

**The endpoint exists and supports the model.** Official documentation:

- OpenCode Go exposes OpenAI-style embeddings at
  `https://opencode.ai/inference/go/openai/v1/embeddings` and lists
  `qwen3-embedding-8b` among its embedding models (with a Go key; the
  RAG clients may call without a session header):
  <https://opencode.ai/docs/console/go#embedding-models>
- OpenCode Console/Zen serves the same model at
  `https://opencode.ai/inference/openai/v1/embeddings`:
  <https://opencode.ai/docs/zen/> (§«Embedding models»: «Call them on
  OpenAI's Embeddings API with a Console key»). Its models API declares
  for `qwen3-embedding-8b`: `api.embeddings.base_url =
  https://opencode.ai/inference/go/openai/v1`.
- LiteLLM requirement for OpenAI-compatible endpoints: `openai/` prefix on the
  model **and** mandatory `api_base`:
  <https://docs.litellm.ai/docs/embedding/supported_embedding> and
  <https://docs.litellm.ai/docs/providers/openai_compatible>
  («Add `openai/` prefix to the model name… Requires api_base parameter»).
- The installed op confirms it: `LiteLLMEmbedder(model, **kwargs)` passes its
  kwargs to each `litellm.aembedding` («e.g., `api_key`, `api_base`»,
  installed `cocoindex/ops/litellm.py:292-294`) — the product never passes them.
- Host timeout (rules out the hypothesis «the harness cut at 120 s»):
  MCP `execution` default = 12 hours; configurable per server with
  `timeout.execution` in ms:
  <https://opencode.ai/docs/mcp-servers/#timeouts>
  (the spec's assumption «the harness timeout covers 120 s»,
  `spec-mcp-server.md:87`, is obsolete against this doc).

**Why `search` returns INTERNAL with an «ok» index and zero consumption on Go:**
without `api_base` nor prefix, LiteLLM cannot route `qwen3-embedding-8b` to the
Go endpoint (in the pinned version the bare ID does not even resolve a
provider: it fails locally before the network — consistent with the zero
consumption). That failure lands in `api_cut` → `EmbedderApiError` → uncaptured in
`search` → generic `INTERNAL`, while `rag_status` (which never
embeds) keeps saying ok because the rows' `model` stamp matches the
config. The reindex's «índice ok» is HIPÓTESIS (§1-R5): either there was HTTP to another
destination with a valid key there, or the report involved no new embed; the
empty Go panel rules out the Go destination in both cases.

**Minimal API test: skipped with exact reason** (§0): condition (b)
met (Go supports embeddings, cited above); condition (a) not executable
without violating the `deny *.env` policy nor exposing the secret. The key was sent to
no host.

**What the wizard should write** (owner decision: any OpenAI-style ID
via any provider): configurable `api_base` in
`[embedding]` and, when building the op, `model` with `openai/` prefix + that
`api_base` (e.g. for Go: `api_base =
"https://opencode.ai/inference/go/openai/v1"`, effective model
`openai/qwen3-embedding-8b` → POST `…/v1/embeddings` with the bare ID, which
is the official ID at that endpoint). Detail in the plan (§6-F1).

---

## 4. `null` headings on PDF

Two distinct layers (the in-house bench already separates them,
`tests/benchmarks/bench_pdf_heading.py`):

1. **Policy (ours):** D54 forces `heading=None` on every extracted
   document (`parsers.py:253-255`); the spec declares it and tests pin it
   (`spec-rag-engine.md:215-216,377-379`). It is a deliberate decision («un
   heading inventado sería una cita falsa», `parsers.py:17-19`).
2. **Extraction (markitdown):** measured in this session on
   `16-pages.pdf`: the extract **contains no ATX line**
   (`headings_in_extract: 0`; no setext either). markitdown pulls plain text
   out of the PDF (pdfminer), with no hierarchy. For `.docx`/`.pptx` it does emit `#`
   (docstring `parsers.py:17-19`).

Consequence: lifting D54 alone would give headings on Office and **keep
giving zero on PDF**. Real PDF headings demand extractor structure
(font size/layout: e.g. PyMuPDF/pdfplumber) — a new dependency
(ADR-011 decision) and greater extraction cost. Per-numbered-line heuristics
are dangerous as citations: in the measured sample the numbered lines
were footnotes references, not sections (false citations). The
beta.17 «PDF headings» front needs an owner decision (§7), not just code.

---

## 5. Performance: field vs criteria and located bottlenecks

| Criterion (spec/BACKLOG) | beta.16 field | Verdict |
| --- | --- | --- |
| C2: Δ «<30 s» | Applies only to text (D51 excludes binaries, `spec-rag-engine.md:223-225`). PDFs: 249–263 s/file; batch 52 min | Out of contract by D51, but with no published bound: the document Δ is measured in bench (`just python-bench-documents`), not in the field |
| C3: `search` <500 ms p95 | Query with `took_ms: 212286` (cold + 9 in parallel) | The criterion presupposes hot; cold/concurrent it fails by 400×. The embed goes inside `took_ms` by construction (`search.py:142-144`) |
| C5: precise citations | `heading: null` on every PDF; 1 corrupt chunk indexed | Current contract (D54) but insufficient for the owner; extraction quality with no gate (`parsers.py:175-180`) |

Bottlenecks located in code (by expected impact order):

1. **In-process markitdown extraction, synchronous per file** (`parsers.py:170`;
   50,6 s measured for 335 pages in Phase 6, `progress.py:5-6`). It is the floor
   of R1/R3; the embed can only start when the text is whole
   (`app.py:287-291`).
2. **Embedder reload per pass**: the lifespan builds the embedder on
   each `index_refresh` (`app.py:210-218`); locally, the first inference
   of each pass pays the model load. On read, reload is per
   process (cached backend, `server.py:201-228`) — after a crash, the
   first `search` pays all the cold cost (R2).
3. **1-to-1 read embed with `asyncio.run` per call** (`embedder.py:190,224`):
   no batching between queries and a new loop per call; in parallel,
   N concurrent inferences unserialised and ungrouped. The write path does
   use the ops' batching of 64 (`ops/litellm.py:417`, installed).
4. **Memo by path** (D62): renaming/moving a PDF = re-extracting + re-embedding
   whole (R3).
5. **Blind retry of the local cut** (`embedder.py:197-198`): on a
   first-load transient failure it retries once — correct against
   beta.14's race, but doubles the cost of any real failure.
6. **No per-file detail in the report**: total `elapsed_ms` is the only
   figure; knowing which file took/failed demands the stderr the host does not
   persist (§1-R3/R5).

Noise note: the field model is Pickle; its 9 parallel searches
are an agent trigger, not a reasonable use beta.17 should
optimise — but the server must *survive them* (serialise and not die).

---

## 6. beta.17 plan (P0/P1 per front)

P0 = blocks real use or breaks the process. P1 = necessary improvement after P0.
Each change: files · spec/ADR · acceptance test · risk. Recipes via
`just` always (`just quality`, `just ci`, per-layer suites).

### F1 — API reliability (`api_base`, routing, classification) · P0

| # | Change | Files | Spec/ADR | Acceptance | Risk |
| --- | --- | --- | --- | --- | --- |
| F1.1 | Additive `api_base` field in `[embedding]` (optional): https-no-userinfo validation (http loopback only), no query/fragment | `flow/config.py` (dataclass + `_resolve_embedding`), `tepochcalli.toml.example` template | Amendment to `spec-embeddings` (toml structure) | `just python-test-file api_base` (new) + `just quality` | Low: additive; malformed `api_base` degrades to `none` with a warning, never raises (loader policy) |
| F1.2 | Single API-op construction: if there is `api_base`, effective model = `openai/<id>` (if it carries no prefix) + `api_base=…` kwarg; if there is no base, pass the ID as-is (known provider prefixes keep working). **Same function on write and read** | `flow/app.py:_build_embedder`, `mcp/backend.py:_api_op` (+ `ApiOpFactory` signature in `mcp/embedder.py`) | Amendment to `spec-embeddings` §External API (today `spec-embeddings.md:37,66` assumes «LiteLLM resolves the rest» with no base) | Test with a fake op asserting `(model, api_key, api_base)` on both paths; `just test-mcp-tools`, `just test-engine` | Medium: prefix normalisation can duplicate (`openai/openai/…`) if the user already carries it — cover with a test |
| F1.3 | Wizard: ask for `api_base` (optional; Go/Zen presets + free), write it in `external_config`, warn if bare model + no base + no known prefix (unroutable) | `crates/.../embedder_config.rs`, `embedder_menu.rs`/`embedder_flow.rs`, `ui_wizard.rs` | Amendment to `spec-installer-wizard` + `spec-embeddings` | `just rust-ci` (builder tests with/without base) + `just rust-smoke` | Medium: new UX in the API menu; do not block (allow empty = current behaviour) |
| F1.4 | Live gate for API (equivalent to local `test-embed`): a real embed against `(api_base, model, key)` BEFORE writing the config; failure ⇒ nothing is written, with the cause classified without leaking the key | `crates/.../embedder_gate.rs`, `flow/__main__.py` (litellm probe subcommand) | Amendment to `spec-embeddings`/`spec-installer-wizard` | Test with a fake loopback endpoint (the `TEPOCHCALLI_RELEASE_BASE_URL` seam already used by installers) in `just rust-ci` | High in UX/design: spends a real call per embedder change; the key travels to the subprocess via env/600 file, never via argv |
| F1.5 | Provider-failure classification on read: `BadRequestError`/404 ⇒ `E_MODEL_INVALID`; 401/403 ⇒ `E_API_AUTH` (already); 429/timeout/network ⇒ `INTERNAL` **with the cause name in additive `details`**. No new codes (D39) | `mcp/embedder.py:api_cut`, `mcp/tools/search.py`, `mcp/errors.py` | Amendment to `spec-mcp-server` §errors (taxonomy intact, additive `details`) | Contract tests in `just test-mcp-tools` | Low: `details` is additive; key scrub already exists (`embedder.py:247-249`) |

Cut if reduction is needed: F1.4 (live gate) can drop to P1; F1.1–F1.3
and F1.5 are the minimum for the API path to work and be diagnosed.

### F2 — Transport reliability and synchronous conversion · P0

| # | Change | Files | Spec/ADR | Acceptance | Risk |
| --- | --- | --- | --- | --- | --- |
| F2.1 | `__main__`: capture `BrokenResourceError` (and `ClosedResourceError`) around `server.run()` → clean exit 0, no traceback | `mcp/__main__.py` | No contract change (process survival) | e2e test closing the client's pipe with a call in flight and asserting exit 0 (`just test-mcp-wire`) | Low |
| F2.2 | Read embed serialised in **one** dedicated persistent loop (thread with its `run_forever`) + inference lock: no `asyncio.run` per call; first load happens once under lock | `mcp/embedder.py` (`local_cut`/`api_cut`), `flow/adapters/lancedb_reader.py:226` | No contract change | Test of 9 concurrent cold `search` with no crash nor timeouts (`just python-test-file concurrent`) | Medium: touches the hot path; watch that `rag_status` is not blocked behind the lock |
| F2.3 | **Blocking synchronous** conversion: remove the wait-with-abandonment (`wait_for` 120 s) in `convert_document`/`convert_base64`/`add_source`; the handler waits for the parse (the host gives 12 h execution by default; even so, pin an explicit `timeout.execution` in the payload's `opencode.json`, e.g. 1 h, so as not to depend on the default) | `mcp/tools/_convert_tail.py` (out `CONVERT_TIMEOUT` as abandonment), `mcp/tools/add_source.py`, `mcp/errors.py` (out `GUIDE_PARSE_TIMEOUT`), `obsidian-workspace/opencode.json` (MCP timeout) | **Amendment reversing S4min** at `spec-markitdown.md:125` + `spec-mcp-server.md:87` (owner, 2026-12-14) | `just test-converter` + new test: slow fake large PDF >120 s finishes and writes the `.md` | Medium: a hostile parse occupies the server until it ends (risk already accepted in S4min, now with no invisible orphan); existing byte caps are kept |
| F2.4 | If F2.3 is accepted, the timeout guide disappears: a parse that never ends only dies with the process or with the host's execution timeout — declare it in the spec | `spec-markitdown`, `spec-mcp-server` | (included in F2.3) | Spec review | Low |

Out of beta.17 if cut: nothing of F2 — it is the front that kills processes.

### F3 — PDF headings · P1 (prior owner decision required, §7)

| # | Change | Files | Spec/ADR | Acceptance | Risk |
| --- | --- | --- | --- | --- | --- |
| F3.1 | Lift D54 **only where the extractor emits ATX** (docx/pptx/xlsx/xls): `scanner.heading_before` also for `doc_kind` extracted with structured markdown; PDF stays `None` | `flow/parsers.py:253-255` | Amendment to `spec-rag-engine` (D54 bounded by format) | `just test-engine` (docx with `#` ⇒ populated heading) + `just python-bench-pdf-heading --phase extract` | Low: real extract headings, no inventing |
| F3.2 | (Optional, owner OK only) Layout PDF extractor (PyMuPDF/pdfplumber) as heading source: derive heading by block/size and map offsets to the extracted text | `flow/parsers.py`, `citation.py` (per-block scanner), `pyproject.toml` | **New ADR** (new dependency; touches ADR-011's two-library policy) + amendment to `spec-rag-engine` | `just python-bench-pdf-heading --phase report` with measured heading-chunk fraction + `just test-engine` | High: extraction cost (×2–3?), extract offsets must stay exact (F1); false hierarchies = false citations |
| F3.3 | Minimal readability gate when indexing binaries: if the «garbage» character fraction (controls/replacement) exceeds a threshold, the file counts `skipped` with a reason in the detail (F4.1) instead of indexing garbage | `flow/parsers.py:_extract_markdown` | Additive (no MCP contract change) | Test with a corrupt fixture in `just test-engine` | Low: conservative threshold; never discard good text by aggressive heuristic |

### F4 — Observability · P0 (minimum) / P1 (per-file detail)

| # | Change | Files | Spec/ADR | Acceptance | Risk |
| --- | --- | --- | --- | --- | --- |
| F4.1 | Persistent log of the MCP server: `logging` to a file in `.tepochcalli/` (gitignored, simple rotation) in addition to stderr; the guard's traceback and `progress` events stay on disk in the vault | `mcp/__main__.py`, `flow/layout.py` (path) | Additive (no MCP contract); minor amendment to `spec-vault-structure` (layout) | `just test-mcp-wire`: after a forced failure, the log file exists and contains the traceback without a key | Low: mind permissions if the log could contain URIs (already redacted in handlers) |
| F4.2 | Per-file detail in the refresh report: optional additive field (name + state + ms per binary) without touching the 6 frozen keys | `flow/models.py:RefreshReport`, `flow/app.py`, `mcp/tools/index_refresh.py`, `mcp/tools/rag_status.py` (summary?) | Amendment to `spec-mcp-server` §`index_refresh` + `spec-rag-engine:402` (answers your open question: yes, as an additive field) | Contract test in `just test-mcp-tools` (old shape stays valid for old readers) | Medium: `RefreshReport` is serialised «as-is» (Hyrum); new field = None/empty list by default |
| F4.3 | `rag_status`: expose (a) in-progress conversion state («busy until HH:MM» flag while F2.3 blocks) and (b) last embedder probe result if any (F1.4) | `mcp/tools/rag_status.py`, `server.py` (seams) | Amendment to `spec-mcp-server` §`rag_status` (additive; ADR-025 token ceiling to review: <220) | `just test-mcp-tools` + measure token cost | Medium: each new field eats the 220 ceiling; prune before adding |

### F5 — Indexing performance · P1

| # | Change | Files | Spec/ADR | Acceptance | Risk |
| --- | --- | --- | --- | --- | --- |
| F5.1 | Measure before optimising: `just python-bench-documents` and `just python-bench-pdf-heading --phase report` over the 5 fixtures, with published extraction/embed/write breakdown (TRD §6.1) | — (bench only) | No change | Figures in the beta.17 PR | Null |
| F5.2 | Flow embedder built once per process instead of per pass (persistent lifespan between `refresh_blocking` if the process already has it) or, if CocoIndex does not allow it without a refactor, document the reload cost and keep it | `flow/app.py` | No contract change | `just test-engine` + Δ bench before/after | Medium: the CocoIndex environment is created per `update` (`app.py:391-401`); touching it can break the memo — only with a justifying bench |
| F5.3 | Memo by content in addition to by path (file hash as part of the `index_file` key) so renaming does not reindex | `flow/app.py`, `flow/source.py` | Amendment to `spec-rag-engine` §Δ (memo semantics) | Test: copy PDF under another name ⇒ second pass `indexed=0` | Medium: hashing 5 MB per file costs ms; the benefit is on renames (R3 case) |
| F5.4 | Cold `search`: opt-in embedder preload at server start (`tools/list` already pays little; the first search must not pay 200 s) — only if F5.1 shows loading dominates | `mcp/__main__.py`, `mcp/backend.py` | No change | `just python-bench-search` (first cold query measured) | Medium: always starting torch makes startup dearer (host's 30 s `startup`) |

Suggested execution order: F2.1 → F2.2 → F1.1/F1.2/F1.5 → F4.1 (viable minimum P0:
the server does not die, the API path routes, failures are read) →
F2.3 → F1.3/F1.4 → F4.2/F4.3 → F3.1 → F5.1 → rest of P1 per bench.

---

## 7. Decisions still open for the owner

1. **`api_base`**: strict https (recommended) with a loopback-http exception,
   or total freedom? Does the wizard offer presets (Go
   `https://opencode.ai/inference/go/openai/v1`, Zen
   `https://opencode.ai/inference/openai/v1`) or only free text? Is
   `api_base` exposed in `rag_status` (it is not a secret, but it reveals the destination) or only
   a «configured» boolean? `[F1]`
2. **Prefix normalisation**: does the wizard rewrite the user's ID to
   `openai/<id>` when there is `api_base`, or is it stored as-is and normalisation lives only in op construction? `[F1.2]`
3. **API live gate (F1.4)**: is a real call spent when changing an
   API embedder? With what timeout and how many retries?
4. **Blocking conversion (F2.3)**: MCP `timeout.execution` value in the
   payload (1 h?). Is some byte/size cap per conversion kept
   besides the current ones (fetch 105 MB / base64 140M)?
5. **PDF headings (F3.2)**: is evaluating a layout dependency authorised
   (new ADR against the two-library policy, ADR-011) or is
   «populated heading only on Office» (F3.1) accepted and PDF with offset citations? The
   `python-bench-pdf-heading --phase report` bench must give the figure before
   deciding.
6. **Persistent log (F4.1)**: path in `.tepochcalli/logs/`? Retention
   (last N MB / size rotation)? Included in the Update backup?
7. **Per-file detail (F4.2)**: additive field in the `index_refresh` report,
   or only in the log (F4.1) and in `rag_status`? It occupies the token
   ceiling (ADR-025: 220) if it goes in `rag_status`.
8. **Taxonomy (F1.5)**: is mapping «unroutable provider/model»
   to `E_MODEL_INVALID` with `details.cause` accepted, or do you prefer a new code
   (demands an ADR and breaks D39)?
9. **Write path of R5**: to close the HIPÓTESIS of the «ok» reindex without
   Go consumption would need that session's stderr (nonexistent). Is
   the historical sequence repeated (local→API swap, reindex, search) with the
   F4.1 log already present before declaring F1 field-verified?

---

## 8. beta.17 close — implementation and verification (2026-12-15)

**Hotfix status:** implemented and verified locally; commits and deployment
pending an express order. No version bump nor release section in this
phase: release preparation is a separate step, not ordered here.

### 8.1 What was implemented (S1–S9 + correctors)

The S1–S9 slices covered, by front:

- **Transport survival and log:** capture of the MCP `tepochcalli-rag` pipe closure
  (clean exit, no traceback) and persistent log rotated
  5 MB × 3 under `.tepochcalli/`, in addition to `stderr`.
- **Serialised read embed:** a single dedicated loop and inference
  lock; out with `asyncio.run` per call on the hot path.
- **`api_base`/`api_version` and single construction:** additive field in
  `[embedding]` (with the Azure exception bounded to its route), a single
  write/read construction of the API op and typed provider errors with
  `details.cause` and no new code.
- **V-12 and manual probe:** optional base-URL field with text examples (no
  presets), manual single-call probe only if the user asks for it,
  and `last_probe` persisted after an OK probe.
- **Cancellable conversion with no orphans:** subprocess conversion, bounded to
  1 h, with `timeout.execution` pinned in the payload; on expiry or cancellation, the
  parse ends before answering.
- **Reporting:** `index_refresh.files` only with binaries/problems and
  additive `rag_status` (`api_base_host`, conversion in progress, last probe).
- **ATX headings and memo by content:** heading derived only where the
  extract carries ATX; memo by content sha256 with current-path re-stamping
  at upsert (a rename neither re-extracts nor re-embeds).
- **Correctors:** correction pass after review (Critical C1 and minors) with
  gates re-green before the final rerun.

### 8.2 Verification (local figures, foreground via `just`)

- **Full pre-corrector composition:** 9/9 in 65m30s.
- **Corrector gates, green:** `just test-engine` 85 tests,
  `just test-converter` 12, `just test-mcp-tools` 82,
  `just quality` 886 unit and full `just rust-ci`.
- **Post-corrector rerun, green:** `just test-mcp-wire` 33 tests in 351 s,
  `just test-acceptance` 10 tests and delta bench (`bench-smoke`) Δ 1917 ms.
- The command/count/time detail of each stretch stays in the execution
  record; no figure in this section comes from CI nor the field.

### 8.3 Ship Decision

1. **Initial NO-GO** after the first review: Critical C1 open.
2. **Corrector applied** on that finding (and minors of the same review).
3. **Conditioned GO** on re-verifying what was corrected with gates + rerun.
4. **Condition met:** the §8.2 post-corrector rerun came out green
   (wire 33 in 351 s, acceptance 10, Δ 1917 ms) ⇒ revised decision **GO**
   for the local close. The GO publishes nothing: commits and deployment still
   pending an order.

### 8.4 Residual risks (declared, undisguised)

- **Conversion spawn untested on Windows:** the conversion subprocess
  was verified on Linux; CI is also Linux. Windows has no evidence.
- **Pathological `rag_status` combo against the 220 ceiling unmeasured:** the
  new additive fields were not measured in their maximum combination; the ceiling of
  ADR-025 was not touched and the risk stays open.
- **CLI verifier's `asyncio.run` intact by design:** serialisation
  covers the MCP server's read embed; the verification CLI keeps
  its previous shape deliberately.
- **Unverified CVEs:** there is no scanner in the environment; no claim
  of absence of vulnerabilities in dependencies is derived from this delivery.
- **Minor `anyio` used directly as transitive:** `__main__.py` imports
  `anyio` (transitive dependency of the `mcp` SDK) directly; known.
- **`ui_wizard.rs` at 983 lines:** 701–1000 CODE_STYLE band; the
  justification is left in the wizard commit, as the convention demands.
- **PDF headings stay `null` by design:** the markitdown PDF extract carries no
  ATX (0 measured, §4); there is a heading only where the extract emits it.
- **First cold `search` ~25 s accepted:** F5.4 stayed uncoded by
  decision; the cost of the first search after starting is assumed.
- **First pass after content memo reindexes once:** the content-key
  change materialises the new key with one full reindexing;
  subsequent ones already hit (§Amendment S9 of `spec-rag-engine`).

---

## References

- Code: `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/{embedder.py,server.py,__main__.py,backend.py,errors.py,convert.py,tools/search.py,tools/index_refresh.py,tools/convert_document.py,tools/add_source.py,tools/_convert_tail.py}`,
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/{app.py,config.py,models.py,parsers.py,citation.py,progress.py,adapters/lancedb_reader.py,__main__.py}`,
  `crates/tepochcalli/src/application/{embedder_config.rs,embedder_stages.rs,embedder_gate.rs}`,
  `obsidian-workspace/opencode.json:108-122` (MCP with no `timeout`).
- Pinned SDK (payload venv): `mcp/server/stdio.py:196-212`,
  `anyio/_core/_exceptions.py:12,71`, `cocoindex/ops/litellm.py:292-294,417,460`,
  `litellm/litellm_core_utils/get_llm_provider_logic.py:577-591`.
- Specs: `specs/spec-mcp-server.md:87,190,203,227-237`,
  `specs/spec-rag-engine.md:215-216,223-225,360,377-379,402`,
  `specs/spec-embeddings.md:37,66,186-193`, `specs/spec-markitdown.md:125`.
- Official docs: [OpenCode Go — embedding models](https://opencode.ai/docs/console/go#embedding-models) ·
  [OpenCode Console/Zen](https://opencode.ai/docs/zen/) ·
  [OpenCode MCP servers — timeouts](https://opencode.ai/docs/mcp-servers/#timeouts) ·
  [LiteLLM — supported embedding](https://docs.litellm.ai/docs/embedding/supported_embedding) ·
  [LiteLLM — openai_compatible](https://docs.litellm.ai/docs/providers/openai_compatible)
