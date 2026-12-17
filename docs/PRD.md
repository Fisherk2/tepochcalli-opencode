# Product Requirements Document — Tepochcalli v1 (MVP)

**Date:** 2026-10-21 | **Author:** Architect (interview /spec) | **Status:** Approved (requirements: docs/BACKLOG.md)

## 0. General Description

Tepochcalli is an **Obsidian workspace for research and study, powered with
OpenCode V2 and a local RAG engine**. It allows semantic queries over research notes,
academic PDFs and technical documentation, minimizing the LLM token consumption through
incremental indexing and precise fragment retrieval. It is installed with a Rust console CLI wizard
(sequential blocks with `dialoguer`/`indicatif` — [ADR-019](adr/adr-019-asistente-cli-consola.md),
Accepted 2026-12-01; previously full-screen TUI), which leaves the vault ready-to-use without the user
installing Python, Node or native dependencies.

## 1. Target user

* **Researcher or graduate student** with their own Obsidian vault (hundreds–thousands of
  notes, PDFs in Spanish and English), with no DevOps profile, who already uses (or will adopt) OpenCode as
  agent harness.
* Usage context: laptop with 8GB RAM, CPU with no dedicated GPU, reasonably free disk.

## 2. Problem

* RAG-as-a-service and "do it yourself" pipelines force you to (a) install/maintain toolchains,
  (b) pay tokens on indexing/querying, (c) expose the research material, or (d) accept
  answers with no verifiable citations.
* Obsidian is a folder: any system that puts daemons, ports or visible files
  interferes with the user's main tool.

## 3. Objectives (success = criteria of §6)

1. Semantic search **with precise citations** to the original file/heading/offset.
2. Minimal token cost: indexing with no LLM; answer with bounded context (≤2000 tokens).
3. Zero transparency break: the vault remains a normal Obsidian vault.
4. One-command installation; index update in seconds when the agent asks for it.
5. Complete research methodology (9 commands, 5 agents) on top of the RAG base.

## 4. Features

| # | Feature | Description | Spec |
| --- | --- | --- | --- |
| F1 | Templated vault | Numbered folders `00-resources/` (indexable, free nesting), `01-tasks/`, `02-drafts/`, `03-citations/`; `.opencode/` with agents+commands+skills; `AGENTS.md` with MCP-first rule; md+PDF samples | spec-vault-structure, spec-agent-workflow |
| F2 | Incremental RAG engine | CocoIndex flow: live-watch `00-resources/**`, RecursiveSplitter chunking, embeddings from the model chosen by the user (no default), LanceDB ANN+FTS; Δ-only | spec-rag-engine |
| F3 | MCP tools | `tepochcalli-rag`: `search` (citable chunks), `index_refresh()` (delta of the set declared in `INDEXER_DIR` + report), `add_source` (converted ingestion), `rag_status` (diagnostics) | spec-mcp-server |
| F4 | Markdown converter | markitdown **as an in-process library** in the venv: `convert_document`/`convert_base64`/`list_formats` write to disk and return only the summary (summary-only); URL/DOCX/PPTX/XLSX/XLS/PDF/HTML → indexable Markdown; `anydoc` fallback disabled (criterion 7) | spec-markitdown, ADR-009, ADR-011 |
| F5 | Atomic wizard | Rust console CLI wizard (`dialoguer 0.12` + `indicatif` — [ADR-019](adr/adr-019-asistente-cli-consola.md) Accepted 2026-12-01; retirement of `ratatui`/`crossterm` completed in S7), per-operation stages I/U/C/D/R with rollback ([ADR-023](adr/adr-023-instalacion-por-etapas.md)), bootstrap uv→venv→model→index→MCP config; flags `--offline`, `--skip-model`; sequential menu V-01…V-04 with gating by visible text (previously: H5 buttons by state) | spec-installer-wizard, ADR-014, ADR-019 |
| F6 | Versioned distribution | Single channel `uvx tepochcalli` (PyPI wheel via maturin, ADR-014); inherited `cargo binstall` + cargo-dist channel being retired (TD-51); one-command installation; payload and wizard version together | ADR-014, ADR-013 |
| F7 | Research methodology | `/rubric /research /validate /synthesize /cite /draft /review /transform /update` with agents Kukulkán/Nezahualcóyotl/Pochteca/Chilam/Tlacuilo | spec-agent-workflow |

### Target note 2026-11-18 (approved by FTR on 2026-11-19 — current state)

The `/evolve` evolution over [docs/BACKLOG.md §"Wizard de instalación: flujo destino"](BACKLOG.md) (H5-H11)
fixes the **current** state of F5/F6, approved by the owner's FTR on 2026-11-19:

* **Single channel `uvx tepochcalli`** (PyPI wheel via maturin `bindings = "bin"`; refresh
  `uvx --refresh tepochcalli`) — [ADR-014](adr/adr-014-distribucion-uvx-pypi.md), **Accepted
  2026-11-19**: prepared and verified locally (then PyPI 404); betas `0.1.0b11`–`0.1.0b15` were published afterwards only on PyPI, with no tag or GitHub Release (CHANGELOG.md);
  `cargo binstall` + cargo-dist remain as the inherited channel being retired (TD-51).
* **Interface (current 2026-11-19; being retired since 2026-12-01):** then full-screen TUI with
  buttons by state (4 version scenarios, H5; block = disabled button with visible
  reason) instead of line-based `dialoguer` (D23). [ADR-019](adr/adr-019-asistente-cli-consola.md)
  (**Accepted 2026-12-01**) replaces it with a sequential console menu with the same gating: the
  reason for a blocked option is printed as text and `Esc` is left only for navigation/exit.
* **Update (H7) and Remove (H8)**: new/extended operations that overwrite or remove
  vault material **with atomic staging and visible warning** ([ADR-022](adr/adr-022-instalacion-staging-atomico.md),
  Accepted 2026-12-04; it replaces the mandatory backup of the owner's 2026-11-18 exception).
* **Explicit inference device** (`cpu`/`cuda`/`cuda:N`, H9) —
  [ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md).

Implementation and closure: [docs/WORKFLOW.md](WORKFLOW.md) Phase 6.5 (**COMPLETED 2026-11-19**), with the declared caveats (Windows/TD-52, `uvx` from PyPI, Change Embedder e2e, full payload/TD-53).

### Note 2026-11-20 — offline resilience of the wizard (F5, H6/H7/H9)

Owner's order ([BACKLOG.md §4 D-009](BACKLOG.md), ADR-016): in **Install, Update and Change Embedder**, the user sees that **with no network the operation is cancelled**: the wizard checks the connection before writing anything, shows a typed error with the reason and what to do, and leaves the vault **exactly as it was** — neither degraded mode nor half installation at installation time. If the model download has already started, the user can **cancel at any time with Ctrl+C** (SIGINT, sole trigger since [ADR-019](adr/adr-019-asistente-cli-consola.md) Accepted 2026-12-01; then also the TUI button): the download stops, the partials are deleted and everything already applied is undone; no half model remains in `.tepochcalli/models/`. The `rag_status` degraded mode is **runtime**-only and does not change; a `no data` in the requirements estimate does not authorize an offline download. Notes, PDFs and `.obsidian/` are never touched.

## 5. Out of scope (v1)

* **Implementing our own RAG engine** — CocoIndex is incorporated (decision D1/ADR-001).
* **Sync/cloud/multi-user of the index** — the index is local to the vault (ADR-002).
* **Own UI** (app, web, graphical plugin) — the user's UI is Obsidian + the OpenCode TUI.
* Indexing `01/02/03` by default; image OCR; OpenCode plugin replacing AGENTS.md (future).
* Full Zotero-style reference management (that is provided by the `/cite` flow + skills).

## 6. Acceptance Criteria (verbatim from docs/BACKLOG.md — v1 contract)

1. The Obsidian vault works normally without interference
2. New files are indexed automatically in under 30 seconds when Opencode invokes the corresponding MCP function
3. Semantic searches return relevant results in under 500ms
4. Token consumption per query is below 2000 tokens (including context)
5. Agent responses include precise citations to the original sources
6. The system can handle vaults of up to 10,000 notes and 1,000 PDFs without performance degradation
7. It can process different text formats; otherwise, use the Markdown converter so that it can be manipulated appropriately.

Verification: methodology and fixtures in [docs/TRD.md](TRD.md); final gate in
[docs/WORKFLOW.md](WORKFLOW.md) Phase 6 (E2E); coverage links in [SPEC.md](../SPEC.md).

## 7. Product metrics

* Time first-installation→first-cited-answer < 15 min on minimum HW.
* % of responses with no structural citation ≈ 0 (guaranteed by contract, not by prompt).
* Delta re-index p95 < 30s; `search` latency p95 < 500ms; tokens/query p95 < 2000.

## 8. Main risks (with owners)

| Risk | Mitigation | Where |
| --- | --- | --- |
| CocoIndex API unstable (early-stage) | version pin in pyproject; documented escape hatch | ADR-001/004, spec-rag-engine |
| Binary documents slow to extract | measured separately from the 30s criterion; the text Δ is published separately from the documents Δ; TD-2 | TECH_DEBT |
| Inflated skills payload (208) | Annex A audit → Phase 4 conflict matrix (blueprint) → cleanup executed in Phase 5 | spec-agent-workflow |
| User expects full offline operation | clear communication: first start requires internet; `--offline` only with cache | TRD, wizard UX |
