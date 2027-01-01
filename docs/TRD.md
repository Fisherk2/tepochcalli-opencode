# Technical Requirements Document — Tepochcalli v1 (MVP)

**Date:** 2026-10-21 | **Author:** Architect (interview /spec) | **Status:** Approved (aligned to docs/BACKLOG.md + ADRs)

## 1. Reference Architecture

Layered hexagonal architecture with a single MCP boundary (ADR-005). Detail and diagrams:
[docs/ARCHITECTURE.md](ARCHITECTURE.md). Dependency summary:

* `obsidian-workspace` (data/prompt payload) → no code dependencies.
* OpenCode V2 (harness) → only `mcp.servers` in `opencode.json`.
* `tepochcalli-rag` (read/refresh/ingest adapter) → CocoIndex flow (write
  adapter) → LanceDB (persistence). No reverse arrows.
* Rust wizard (distribution) → orchestrates uv/venv/model/flow/config; it is not runtime.

## 2. Supported platforms matrix

| OS | Archs | Notes |
| --- | --- | --- |
| Linux | x86_64, aarch64 | primary (distro-agnostic: static uv/wizard binaries; torch CPU wheel) |
| macOS | arm64 (Apple Silicon), x86_64 | standard Obsidian paths; Gatekeeper quarantine → documented in wizard UX |
| Windows | x86_64 | `install.ps1`; venv layout `Scripts\` — the opencode.json merge uses per-platform paths. **Supported with verification pending** (see note) |

**Windows support status in v1 — signed decision (2026-11-13):** **Windows is supported
with verification pending** (`declared` label). What **does** exist in the repo: the target
`x86_64-pc-windows-msvc` (`crates/tepochcalli/dist.toml` and the `release.yml` job), the
`install.ps1`, the `Scripts/` venv layout with `venv/Scripts/python.exe` (D20) and the wizard's
`cfg!(windows)` branches. What **was never executed**: neither the installer on Windows, nor the smoke
path-5, nor the CI matrix (it was ubuntu+macos; `release.yml` has never run — M6).
**Consequence for the user:** you can install it on Windows by that path, but nobody has
verified that it works; if it fails, **no support is committed**. **The "verification
pending" caveat drops** with a path-5 smoke (`--non-interactive --skip-model`) run on a
`windows-latest` runner over a **real release**, the `Scripts/` layout verified in the installed
vault, the evidence archived and a Windows row in the CI matrix; then the evidence
moves from `declared` to `measured`. Artifact detail: [docs/TECH_DEBT.md](TECH_DEBT.md) §D-b.

Per-platform requirements: Obsidian installed; OpenCode V2 in PATH (wizard phase 1 only
detects and instructs, it does not install).

## 3. Resource floors (minimum hardware)

| Resource | Minimum | Recommended |
| --- | --- | --- |
| RAM | 8 GB | 16 GB (bge-m3/large local) |
| CPU | 4 cores (AVX2 desirable for local embedders) | 8+ |
| Disk for `.tepochcalli/` | 3-4 GB free | +0.5 GB per 1k PDFs (~150MB per 100k chunks + LanceDB margin) |
| Network | Internet on first start ( `uvx` wheel, uv wheels and chosen model weight; the payload already travels in the wheel) | — (later `--offline` possible) |

Measured v1 breakdown **(Phase 3.5, development host — not the §6 VM)**: canonical venv
**1,921 GiB** (`du -sb` 2 063 018 440 B; `du -sh` 2.1G) with **135 packages**; model ~470MB;
initial sample LanceDB ~50MB. The figure prevails over the 1-2GB range of the original estimate.

## 4. Pinned versions (pin plan; concrete values in Phase 1)

| Component | Plan | Pinned in |
| --- | --- | --- |
| CPython | 3.12.x managed by uv (`uv python pin 3.12`) | `.tepochcalli/` (uv marker) |
| uv | latest stable when building the release (binary in `.tepochcalli/bin/`) | wizard release lock |
| cocoindex | `cocoindex[lancedb,sentence-transformers,litellm]` (granular extras; not `[all]`) — exact pin on closing Phase 1, bump only with a green suite | `.tepochcalli/pyproject.toml` + `uv.lock` |
| sentence-transformers | `>=3,<4`; the model is chosen by the user (HF ID with SHA-pinned revision) | pyproject + `models/` |
| markitdown | `markitdown[docx,pptx,xlsx,xls,pdf]==0.1.9` — **in-process library** (engine + converter); no `markitdown-mcp` | pyproject + `uv.lock` |
| lancedb | via cocoindex `[lancedb]` extra (do not pin separately → avoid version divergence) | uv.lock |
| OpenCode V2 | `>=` the minimum version supporting the `mcp.servers` form used (see §5) | wizard phase 1 detection |
| tepochcalli (wizard) | own semver; **contractual** release by `tepochcalli-v*` tag (PyPI wheel via maturin/`uvx`, Releases compatibility only); betas `0.1.0b11`–`0.1.0b15` published only on PyPI by order of the owner, with no tag/Release | `publish.yml` / `release.yml` |

Rule: no bump enters without the §6 benches green (docs/WORKFLOW.md gate).

## 5. MCP config schema notes (OpenCode V2)

Structure used by the wizard (source: <https://opencode.ai/v2/docs/mcp-servers/>):

```jsonc
{ "mcp": { "servers": {
    "<name>": {
      "type": "local",                 // local stdio — the only one supported by design (no remote)
      "command": ["<argv...>"],        // array; e.g. [".tepochcalli/venv/bin/tepochcalli-mcp"]
      "cwd": ".",                      // relative to the vault root = opencode cwd
      "environment": { "VAR": "{env:VAR}" }, // secret substitution without committing them
      "disabled": false                // allows turning RAG off without deleting the entry
    } } } }
```

* The wizard **merges** these entries preserving the user's previous servers (phase 8,
  spec-installer-wizard) and publishes the file with `<file>.tmp` + atomic `rename`
  ([ADR-022](adr/adr-022-instalacion-staging-atomico.md)).
* `tepochcalli-rag` runs under the vault venv (ADR-004): the same `uv sync` installs it;
  no `uvx` in the default (offline reason in spec-markitdown). `markitdown` is an **in-process
  library** of that venv, not a server: there is no `mcp.servers.markitdown` entry (ADR-011).
* Diet rule: two main libraries (`cocoindex` + `markitdown`) and their
  granular extras; `docling`, `torchvision` and `markitdown-mcp` stay out of the venv (ADR-011).

## 6. Performance methodology (numeric criteria of BACKLOG.md)

### 6.1 Method

Measurement reference: **clean VM per platform**, CPU-only, 8GB, SSD; corpus = golden vault
(sample) for smoke + **synthetic corpus** 10k `.md` notes (1-8KB, ES/EN mix) + 1k PDFs
(5-40 pages, generated template→PDF) for stress. Instrumentation: `monotonic_ms` timestamps
inside the MCP server handlers (measurement point = tool-call received→serialized response;
definition in spec-mcp-server §latency).

| Criterion | Test protocol | Pass |
| --- | --- | --- |
| 2. Indexing Δ <30s | Runs ×20: touch/create 1-50 md files in the indexed roots (`INDEXER_DIR`), then `index_refresh()`; record `elapsed_ms` | p95 < 30000ms; binary documents (`pdf/docx/pptx/xlsx/xls`) measured and published **separately** (D51) |
| 3. Search <500ms | 100 queries sampled from the 10k/1k corpus, `search(top_k=5)`, after a stable index | p95 < 500ms on minimum HW |
| 4. ≤2000 tokens/query | Adverse fixture (unicode, tables, long lists): chars/4 estimator over the `search` payload + citation overhead + user query; validate against the harness's real tokenizer in e2e | payload ≤1600 tokens guaranteed by the server **by the estimator** + e2e total <2000 with a **real tokenizer** (`cl100k_base`; `o200k_base` published alongside) |
| 6. 10k/1k scale with no degradation | Delta bench after stress: search and refresh latency on the full corpus vs 10% | no regression >2× between sizes; ANN/FTS index rebuild < budget |

**Criterion-2 note (child-seam measurement, 2026-12-24; owner decision 2026-12-25).**
With child-owned local writes (ADR-035) the reference run
([docs/diagnosis/fix17-beta26-criterion2-bench.md](diagnosis/fix17-beta26-criterion2-bench.md))
measured p95 `elapsed_ms` **38 351 ms** cold-inclusive against the 30 000 ms limit,
while the median (21 697 ms) and steady-state rounds 5–20 (18 657–25 281 ms) are
below 30 s. **Owner decision 2026-12-25:** the cold-start deviation is accepted — the
cold start is excluded from the criterion-2 p95 budget exactly like criterion 3
(warm-up rounds discarded; steady state starts once the local model and OS caches are
warm). The steady-state rounds 5–20 (n=16) measure p95 **25 281 ms** (< 30 000); the
cold-inclusive n=20 p95 **38 351 ms** is retained in the diagnosis record. **TD-106**
tracks the acceleration options.

**Criterion-3 note (cold start excluded, 2026-12-25).** The warm criterion excludes
the cold start: `tests/benchmarks/bench_search.py:17-20` runs one warm-up call before
the samples. Every local write releases the read model (ADR-035) and the 300 s idle
TTL unloads it, so the first `search` afterwards reloads the model — measured
**14 372 ms cold vs 55 ms warm** (granite, GTX 1050;
`docs/diagnosis/fix16-beta25-field-observations.md` §T10). The **<500 ms p95** applies to
warm queries.

Relevance of non-numeric criteria: 1 (non-interference) → e2e checklist of
spec-vault-structure §Testing; 5 (citations) → golden answers with reproducible `source_path`/
`heading`/offsets asserts, plus `verify.py --spot-check` re-verifying F1 identity
against the live file; 7 (formats) → markitdown conversion matrix fixtures.

**Binary documents (D51, measured separately from the text Δ).** In-process markitdown extraction,
btrfs/NVMe, CPython 3.12.14: **30-page** PDF = **3 144 ms p50 / 4 172 ms p95** (n=3,
`VmHWM` 191,6 MiB); real **1 313-page** book = **128 015 ms p50** (n=3); cost per page
**not constant** (97,5-221 ms/page depending on document composition ⇒ not extrapolated). Command:
`just python-bench-documents --doc-pages 30 --n 3 --json …`; detail, n per row and JSON in
[docs/acceptance/documents.md](acceptance/documents.md).

### 6.2 Thresholds

> **Validity:** set at T0 (2026-11-12) **before measuring** (D-P6-8) and **approved at CP-0 on
> 2026-11-12** by the owner, unchanged from the proposal. They are not adjusted after seeing the
> result; if they changed, the correction would be here and in
> `docs/acceptance/protocol.md` §6 **before** the first measurement. The protocol these
> thresholds interpret is §6.1.

| Threshold | Value | Method | Calpulli applying it | Source |
| --- | --- | --- | --- | --- |
| **Recall@5** | **1.0** | n = **10** labelled ES/EN queries (`query → expected source_path`) over the golden vault; `search(top_k=5)` in a subprocess, asserting the expected `source_path` appears in the top-5 | **T3** | TD-15 (`docs/TECH_DEBT.md:26`) |
| **FTS drift** | **ES recall drop > 10 % relative** | Compare `ANN + FTS` (RRF fusion) against **ANN only**, with the same labelled ES queries and the same corpus | **T4** | 5-axis review finding: FTS declared with no `language` ⇒ stemming/stopwords in English only (`docs/TECH_DEBT.md:189-190`, `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/app.py:341`) |

**Consequence of breaching.** Breaching a threshold does **not** renegotiate the threshold: it produces a
**finding** documented with its figure in `docs/TECH_DEBT.md` and, if it touches an
`Accepted` contract, requires a **new ADR**.

**FTS drift measurement (T4, 2026-11-12).** Over the T1 corpus (10 000 md + 1 000 PDF,
`tree_sha256 27a20c05…3ecd2`), the **same 100 sampled queries** (seed `20261112`) and
the **same index** (11 006 chunks, no rebuilding between arms): hybrid recall@5 (ANN+FTS+RRF)
**0,19** (19/100) vs **ANN only** **0,15** (15/100) ⇒ relative variation **−26,7 %** (the hybrid
retrieves more): **the threshold is not triggered**. The FTS-only leg places the source file in the
top-5 in 19/100 queries and does not reach it (top-50) in 75/100 — with a fixed-vocabulary corpus
(~50 words, no inflection) the scale corpus measures the **sign** of the fusion, not morphological
drift. The targeted probe (9 inflected pairs + 2 EN controls, `tests/support/fts_probe.py`)
does measure it: with the **`language="English"`** index declared by `app.py`, 4/7 ES pairs reach the
FTS top-50 (`países`, `investigar`, `aprobadas` do **not** appear) and the 2 EN controls rank
1; with **`language="Spanish"`** they rise to 6/7 ES and fall to **0/2** EN. A single FTS index governs the
`text` column (`lancedb==0.40.0`; two indexes on the same column are ambiguous: `fts_columns` does not
distinguish them), so the bilingual configuration would require a second text column +
re-index + new ADR. **Decision: v1 keeps `language="English"`** (the hybrid loses no
measurable recall) and the limitation is recorded as **TD-35**. Figures, tables, method and JSON:
[docs/acceptance/search-scale.md](acceptance/search-scale.md).

**Criterion 6 measurement at scale (T5, 2026-11-13).** Over the T1 corpus, with the 100 %
arm on the T4 index (11 006 chunks) and the 10 % arm on a subset derived from the manifest
(1 100 entries, own cold index), same host and same 100 queries: **Δ p95 = 15 695 ms
(100 %) vs 2 543 ms (10 %) ⇒ ratio 6,17× = FAIL** of the 2× bound (the 100 % does fit in the
absolute budget: 52 % of 30 s); **`search` p95 = 87 ms vs 51 ms ⇒ ratio 1,71× = PASS**; and
**walk-only 6 115 ms vs 555 ms (11,0×)** as mechanism: the walk is linear and there is no watcher
(ADR-002), so the bound between sizes is not reachable on refresh without changing the walk design
(new ADR; **TD-36**). The bound is **not renegotiated**: the result is published as a measured FAIL.
On fuseblk/NTFS-3G the Δ is **52 996 ms (FAIL, 1,77× the budget)** with a 22 945 ms walk: it goes to the
limits, it does not decide (D-P6-3: a vault on NTFS/network/sync degrades the Δ; keep it on local disk).
Figures, method, samples and commands: [docs/acceptance/scale-ratio.md](acceptance/scale-ratio.md).

**Criterion 4 measurement (T6, 2026-11-13).** With a **real tokenizer** — `tiktoken 0.14.0`,
`cl100k_base` (the more expensive of the two public BPE in measured ES/CJK; `o200k_base` published alongside)
— over the T7 adverse fixture (unicode, CJK, emoji, tables, long lists) and the real `search` handler
(n = 7 faces, `top_k=5` and `top_k=20`):

* **(a) server payload: 1 600 by the estimator** `chars/4 + 25` — contract invariant
  (`apply_budget`, T7 gate) — and up to **1 789 with a real tokenizer** (`o200k`: 1 801). The 1 600
  is **not** a real-token bound: the JSON wrapper (query echo, keys, `source_path`, `score`)
  does not enter the formula and `chars/4` is optimistic for ES in `cl100k` (0,27 real tok/char).
* **(b) e2e total: 1 995 < 2 000** in the worst case (`top_k=20`, 4 results; `o200k`: 1 785) and
  1 675 on the golden query. Breakdown: query + `content[0].text` (serialized with the production
  packer, `json_result`) + **minimal cited-answer skeleton** in the payload format
  (`source_path » heading (chars x–y)`, one claim per result).
* **Worst-case margin: 5 tokens** ⇒ finding **F-T6-1** (see below). **The criterion is met**; the
  MCP contract and the server ceiling **are not** touched.
* The guard is live: `tests/integration/test_mcp_token_budget.py` runs in `just test-mcp-tools` and turns
  red if the total reaches 2 000 — with 2 sentences per result it gives **2 023** (sensitivity probe).
  Queries with errors are counted (query included), never discarded.

Figures, per-case breakdown, measurement stability and command:
[docs/acceptance/token-budget.md](acceptance/token-budget.md) · JSON
[docs/acceptance/token-budget.json](acceptance/token-budget.json).
Finding F-T6-1: if the payload grows, the adjustment is to the **server ceiling** (e.g. lower it to 1 500)
or to the §5 formula of the plan — **owner's decision**; ADR-005 (MCP contract) is not touched by this.

**Criterion 5 measurement (T7, 2026-11-13).** `verify.py --spot-check N` samples up to N rows of the
index and **re-verifies F1 identity against the live file** reusing
`citation.verify_slice_identity`: `offsets_ref == "source"` slices the original file and `"extract"`
re-extracts the binary with markitdown (D50), without mixing the two spaces. Over the golden vault
(md + txt + pdf) indexed in a subprocess: **6/6 reproducible citations (100 %), 0 broken, `exit 0`**;
after **editing a file after indexing it**: 3/6 (50 %), **`exit 1`** — the pair shows the
guard discriminates. A missing `source_path` is reported as `MISSING` (also `exit 1`). The
verifier **only reads**: `(mtime_ns, size)` snapshot of `db/` identical before/after in the three
runs. On PDF, `heading is None` is asserted in the golden (D54/TD-27) and the golden does **not**
require it. Figures, limits (n = 6 rows; deterministic sampling by storage order) and command:
[docs/acceptance/citations.md](acceptance/citations.md) · JSON
[docs/acceptance/citations.json](acceptance/citations.json). TD-13 is **closed**; the
index obsolescence remains TD-4 (the spot-check detects it, `index_refresh()` cures it).

### 6.3 Formats matrix (criterion 7)

**Measurement (T8, 2026-11-13).** Criterion 7 is not a hand-written table: it is a parametrized test
(`tests/e2e/test_format_matrix.py`) that builds a vault with the 7 indexable formats +
a scanned PDF + the converter sources, indexes it and **reads each cell from the wire**
(`search` over stdio: `source_path`, `offsets_ref`, `heading`) and from the index (LanceDB `doc_kind`
column). The two tables below are **literal output of the test** — `test_published_matrix_matches_docs_trd`
fails if this document and the measurement diverge. No new dependencies (R1): the fixtures are
generated with the stdlib (`zipfile`, `struct`) and the already-installed extras (`openpyxl`, `python-pptx`);
the `.xls` is a minimal BIFF2 written with `struct` because `xlwt` is absent.

**What each edge guarantees.** The **index** processes originals (D49): `md/markdown/txt` with
`offsets_ref="source"` and `pdf/docx/pptx/xlsx/xls` with `offsets_ref="extract"` and null `heading`
(D54). The **converter** produces a `.md` on disk and returns only the 5-key summary (ADR-009):
`written_to` is **not** a citation — the citation of a binary is its indexed original, and for `html` the
`.md` artifact only becomes citable after `index_refresh` (`.html` is not on the whitelist).
In the measured run, the refresh after the two conversions indexed the 2 artifacts and skipped
the 8 already-memoized originals (`{scanned: 10, indexed: 2, skipped: 8}`, with no published latency:
this calpulli does not measure time).

| format | entry | result | doc_kind | offsets_ref | indexable | source_path | note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| md | index | PASS | md | source | yes | 00-resources/nota.md | — |
| txt | index | PASS | txt | source | yes | 00-resources/prosa.txt | — |
| pdf | index | PASS | pdf | extract | yes | 00-resources/articulo.pdf | null heading (D54) |
| docx | index | PASS | docx | extract | yes | 00-resources/informe.docx | null heading despite the original's `#` (D54) |
| pptx | index | PASS | pptx | extract | yes | 00-resources/diapositivas.pptx | null heading (D54) |
| xlsx | index | PASS | xlsx | extract | yes | 00-resources/hoja.xlsx | null heading (D54) |
| xls | index | PASS | xls | extract | yes | 00-resources/legado.xls | minimal BIFF2 generated with `struct` (no `xlwt`) |
| html | converter | PASS | md | source | yes, after index_refresh | 00-resources/pagina.md | the original `.html` is not on the whitelist: never citable |
| url | converter | GAP | — | — | not verified | — | no egress (`nonet`) and the SSRF guard rejects loopback; requires a networked host or allowlist (ADR) |

**Declared GAPs (not supported), run against the wire — not simulated:**

| format | entry | result | doc_kind | offsets_ref | indexable | source_path | note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| .doc | index/converter | GAP | — | — | no | — | no legacy converter in markitdown 0.1.9: `VALIDATION_ERROR` + catalog; save as `.docx` or pass the text to `.md` |
| .ppt | index/converter | GAP | — | — | no | — | no legacy converter in markitdown 0.1.9: `VALIDATION_ERROR` + catalog; save as `.pptx` or pass the text to `.md` |
| scanned pdf | index/converter | GAP | — | — | no | — | no text layer and no OCR: `skipped` when indexing and `SOURCE_UNREACHABLE` + `GUIDE_OCR` when converting (manual OCR and retry) |

**The `url` cell is a GAP with its declared method, not a PASS.** The `http(s)` path of `add_source`
requires network: the suite host runs with the `nonet` canary (zero egress) and
`paths._deny_internal_host` rejects loopback/private addresses by design (SSRF, W-02), so a local HTTP server
**cannot** serve the happy case — the only executable thing is the edge rejection
(`VALIDATION_ERROR`, with no write). Testing the happy path requires a networked host or a loopback
allowlist that does not exist today (it would be security policy: ADR). The equivalent offline converter
(`file:`, same in-process `markitdown`) is covered by the `html` cell.

Command: `TEPOCHCALLI_FORMAT_MATRIX_EVIDENCE="$PWD/docs/acceptance/format-matrix.json" just
python-test-file format_matrix` (~2 min). Detail, fixtures and literal messages:
[docs/acceptance/format-matrix.md](acceptance/format-matrix.md) · JSON
[docs/acceptance/format-matrix.json](acceptance/format-matrix.json).

**Figure-source rule (D-P6-7).** Every figure published in the §6.3 table of
`docs/WORKFLOW.md` carries **bench + n + method + filesystem**; the evidence hierarchy is
`measured > estimated > declared` (D8) and a number with no command does not enter `docs/`.

## 7. Additional non-functional requirements

* **Privacy:** no egress in the default runtime (local embeddings; only the agent uses its LLM).
* **Portability:** deleting `.tepochcalli/{venv,db,models,bin}` = uninstalling with no traces;
  the vault sources stay intact (spec-vault-structure).
* **Local observability:** installation logs outside the vault (XDG/LOCALAPPDATA); per-tool-call metrics
  on the MCP process stderr (spec-mcp-server §rollback/monitoring).
* **Security:** entirely in [docs/SECURITY.md](SECURITY.md) (stdio-only, markitdown
  file-read, env-based keys).

### 7.1 Offline resilience and wizard cancellation (R-offline-1..4, ADR-016 / BACKLOG §4 D-009)

Mechanics ordered on 2026-11-20 for **H6/H7/H9** (not H8); product detail in [PRD.md §Note 2026-11-20](PRD.md).

* **Network preflight (R-offline-1):** before the first write, it probes the minimum connectivity the operation requires (wheel/model sources). With no network ⇒ abort with typed error `E_OFFLINE_*` with reason and corrective action, **without creating** `.tepochcalli/`, backups or markers. `--offline`/degraded does not apply to the installation phase.
* **Cancellation signal (R-offline-2):** shared cancellation token —then triggered by the TUI (button) and the Ctrl+C handler; since [ADR-019](adr/adr-019-asistente-cli-consola.md) (Accepted 2026-12-01) **SIGINT/Ctrl+C is the only interactive trigger**, collected by `SigintGuard` (`crates/tepochcalli/src/adapters/std_proc.rs:29-58`) with `kill_group` on the child's process group (`process_group(0)` + `libc::kill(-pid, SIGKILL)`, `:103,124-131`); prompts run on `dialoguer` and progress on `indicatif`, with no screen owner—, propagated to the download thread/call; when triggered it stops the stream, deletes the partial files and runs the full compensation, cancelling the entire operation. Verify that `models/` retains no half model.
* **Compensation (R-offline-3):** discard the **atomic staging** (`.tepochcalli-staging/`) to
  undo the operation: the destination was not touched until the `rename` and the staging is deleted; do not touch
  notes, PDFs, `.obsidian/` or the user's own configuration. With no journal or named backup
  ([ADR-022](adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04). After the rollback,
  verify that no remnants remain (staging, state markers).
* **Distinction (R-offline-4):** the runtime degraded mode (ADR-007 / `rag_status`) stays intact. "No data" from the requirements-estimate API affects **only** the prior estimate; the real download with no network is cancelled.

## 8. Build dependencies (dev)

* Rust: stable toolchain; release wheel via maturin/`publish.yml` (`release.yml` compatibility only); clippy/rustfmt (docs/CODE_STYLE.md).
* Python 3.12 + uv for flow/MCP development (tests with the CI venv, fixture vault in the tests repo).
* Tag-based release CI `tepochcalli-v*` (`publish.yml` + `release.yml`, ADR-014) is the contractual path; betas `0.1.0b11`–`0.1.0b15` went to PyPI only by order of the owner, with no tag/Release; PR CI: unit+contract+smoke benches (no full stress).
