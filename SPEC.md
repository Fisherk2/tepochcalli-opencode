# SPEC — Tepochcalli

> Distributable Obsidian workspace powered by OpenCode V2 + RAG engine, for cited semantic
> search over research notes and PDFs at minimal LLM token cost.
> Requirements source: [docs/BACKLOG.md](docs/BACKLOG.md) (source of truth, only with the owner's authorization); the change log lives in [CHANGELOG.md](CHANGELOG.md) and, if it is a decision, requires an ADR/amendment.
> This document indexes the modular specs (`specs/spec-*.md`) and the ADRs (`docs/adr/`).

## Objective

Researchers and students obtain, with a single installation command, an Obsidian vault
where OpenCode V2 answers questions with precise citations to their sources
(`00-resources/`), thanks to the CocoIndex + LanceDB RAG engine exposed by the local MCP server
`tepochcalli-rag`. Four layers: Vault (user) → RAG Engine (processing) →
MCP Server (communication) → OpenCode V2 (agent). See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Acceptance criteria (verbatim, docs/BACKLOG.md)

The system is considered correctly implemented when:

1. "The Obsidian vault works normally without interference"
2. "New files are indexed automatically in under 30 seconds when Opencode invokes the corresponding MCP function"
3. "Semantic searches return relevant results in under 500ms"
4. "Token consumption per query is below 2000 tokens (including context)"
5. "Agent responses include precise citations to the original sources"
6. "The system can handle vaults of up to 10,000 notes and 1,000 PDFs without performance degradation"
7. "It can process different text formats; otherwise, use the Markdown converter so that it can be manipulated appropriately."

Coverage: criteria 1-2-3-4-5-6-7 → [spec-rag-engine](specs/spec-rag-engine.md),
[spec-mcp-server](specs/spec-mcp-server.md), [spec-vault-structure](specs/spec-vault-structure.md),
[spec-markitdown](specs/spec-markitdown.md); phase-by-phase verification in
[docs/WORKFLOW.md](docs/WORKFLOW.md) Phase 6.

## Workspace commands (methodology)

| Command | Phase | Owner agent |
| --- | --- | --- |
| `/rubric` | Definition | Nezahualcóyotl |
| `/research` | Collection | Pochteca |
| `/validate` | Critical evaluation | Chilam |
| `/synthesize` | Analysis | Nezahualcóyotl |
| `/cite` | Bibliographic management | Chilam |
| `/draft` | Writing | Tlacuilo |
| `/review` | Refinement | Chilam |
| `/transform` | Dissemination | Tlacuilo |
| `/update` | Maintenance | Tlacuilo |

The vault's real commands and agents live in `obsidian-workspace/.opencode/` (documented,
not modified, in [spec-agent-workflow](specs/spec-agent-workflow.md)).

## Project structure

```text
repo                                # this repository (product + template)
├── AGENTS.md                       # rules for AI assistants (guide line ≤200)
├── SPEC.md                         # this central index
├── specs/                          # modular specification
│   └── spec-*.md                   #   12 specs (engine, MCP, vault, embeddings, wizard… + 5 payload ones)
├── docs/                           # BACKLOG.md (requirements), ARCHITECTURE, PRD, TRD, APPFLOW…
│   └── adr/adr-NNN-*.md            #   8 ADRs Accepted 2026-10-21 + 3 Accepted 2026-11-03 + ADR-012 (2026-11-11) + ADR-013 (2026-11-13) + ADR-014/015 (Accepted 2026-11-19) + ADR-016 (2026-11-20) + ADR-017/018 (2026-11-24) + ADR-019/020/021 (Accepted 2026-12-01) + ADR-022 (2026-12-04) + ADR-023/024 (Accepted 2026-12-07) + ADR-025 (2026-12-08; deprecated 2026-12-21) + ADR-026 (2026-12-10) + ADR-027/028 (Accepted 2026-12-11) + ADR-029 (Accepted 2026-12-16) + ADR-030/031/032/033 (Accepted 2026-12-17) + ADR-034 (Accepted 2026-12-22) + ADR-035 (Accepted 2026-12-23) + ADR-036 (Accepted 2026-12-23)
└── obsidian-workspace/             # installable PAYLOAD (templated vault) → template/
    ├── 00-resources/ · 01-tasks/…05-outputs/ (agent trays) · 10-templates/ · 10+ personal library
    ├── .opencode/{agents,commands,skills}/
    ├── .tepochcalli/               # RAG runtime (D2): flow/ mcp/ db/ models/ venv/ bin/ + tepochcalli.toml (root, ADR-021 Accepted 2026-12-01)
    ├── AGENTS.md  opencode.json
    └── (the Rust wizard materializes it into the user's vault)
```

## Technical stack (D1-D8 decisions, immutable without a new ADR)

| Component | Decision | ADR |
| --- | --- | --- |
| RAG engine | **CocoIndex** (`pip install cocoindex`; flow `@coco.fn(memo=True)`; runner-up LEANN) | [ADR-001](docs/adr/adr-001-motor-rag-cocoindex.md) |
| Runtime dir | **`.tepochcalli/`** engine-neutral (flow/mcp/db/models/venv/bin + `tepochcalli.toml` at the root; farewell `config/`: [ADR-021](docs/adr/adr-021-config-tepochcalli-toml.md) Accepted 2026-12-01) | [ADR-002](docs/adr/adr-002-lancedb-embebido.md) (db) + D2 layout |
| Vector store | **Embedded LanceDB** (file-based, no daemon/port) | [ADR-002](docs/adr/adr-002-lancedb-embebido.md) |
| Embeddings | **no default and no preselected model** ([ADR-020](docs/adr/adr-020-catalogo-embedders-sin-default.md) Accepted 2026-12-01; amendment 2026-12-02 C5.5): the user writes an HF ID (embedding tags, `test-embed` gate) or chooses an API; with no model configured, RAG is `degraded` with `provider = none` and `E_NO_EMBEDDER`; explicit device in the wizard: [ADR-015](docs/adr/adr-015-dispositivo-inferencia-wizard.md) (Accepted 2026-11-19) | [ADR-006](docs/adr/deprecated/adr-006-minilm-multilingue-default.md) (historical: default; replaced by ADR-020) |
| Embedder selection (wizard) | **suggested** catalog, **no automatic preselection**; HF ID sanitized to embedding tags + `test-embed` gate; API key in `.tepochcalli/tepochcalli.toml` (600); `degraded` mode + `rag_status` (D7) | [ADR-007](docs/adr/adr-007-seleccion-embedder-instalacion.md), [ADR-020](docs/adr/adr-020-catalogo-embedders-sin-default.md) (Accepted 2026-12-01) |
| Installer | **Rust console CLI wizard** (`dialoguer 0.12` + `indicatif` — authorized by the owner on 2026-12-01; retirement of `ratatui 0.30`/`crossterm 0.29`: [ADR-019](docs/adr/adr-019-asistente-cli-consola.md) Accepted 2026-12-01); **approved** channel `uvx tepochcalli` (PyPI wheel via maturin `bindings = "bin"`): [ADR-014](docs/adr/adr-014-distribucion-uvx-pypi.md) (Accepted 2026-11-19) replaces the channel of [ADR-013](docs/adr/deprecated/adr-013-distribucion-cargo-binstall.md) and declares the retirement of the [ADR-003](docs/adr/deprecated/adr-003-distribucion-cargo-dist.md) backend (retired: `dist.toml` deleted, TD-51 closed); the flow goes from "8 phases" to **per-operation stages (I/U/C/D/R)** with canonical `MODEL_DIR` and `uvx hf download` download — **Amendment 2026-12-07 (Accepted)** | ADR-019 (interface, Accepted 2026-12-01) · ADR-014 (channel) · ADR-003 (retired backend) · ADR-013 (inherited channel) · [ADR-023](docs/adr/adr-023-instalacion-por-etapas.md) (stages/`MODEL_DIR`, Accepted 2026-12-07) · [ADR-024](docs/adr/adr-024-update-backup-merge.md) (Update backup/merge, Accepted 2026-12-07) |
| Agent↔engine boundary | **MCP `tepochcalli-rag`**: `search`/`index_refresh`/`add_source`/`rag_status` + `convert_document`/`convert_base64`/`list_formats` (Phase 3.5); the set of index roots is only `INDEXER_DIR` | [ADR-005](docs/adr/adr-005-mcp-ports-adapters.md), [ADR-007](docs/adr/adr-007-seleccion-embedder-instalacion.md), [ADR-009](docs/adr/adr-009-conversor-resumen-sin-cuerpo.md), [ADR-010](docs/adr/adr-010-indice-multi-raiz-cita-vault.md) |
| Supporting converter | **markitdown** as an **in-process** library in the venv (the standalone `markitdown-mcp` server is retired from the payload) | specs/spec-markitdown.md, [ADR-011](docs/adr/adr-011-politica-dependencias-dos-librerias.md) |
| Python deps | **uv + local venv** (`.tepochcalli/venv`; user with no Python on the host); `uv` runs from `state_dir()` and the vault receives a symlink on Unix | [ADR-004](docs/adr/adr-004-uv-venv-aislado.md) (refined by [ADR-017](docs/adr/adr-017-instalacion-filesystem-agnostica.md), without re-editing) |

Code style summary: [docs/CODE_STYLE.md](docs/CODE_STYLE.md) (ruff + Python type hints,
rustfmt + wizard clippy, kebab specs, `adr-NNN-kebab` ADRs, Documentation in English ([ADR-032](docs/adr/adr-032-documentation-in-english.md))).

## Testing strategy

* **Offline integrity (2026-11-20, D-009 / ADR-016; mechanism revised 2026-12-04, ADR-022):** verify in H6/H7/H9 that the preflight
  cancels before the first write, that Ctrl+C (SIGINT + `killpg`, console since the CLI wizard
  v2 of 2026-12-01) stops the download and compensates via atomic staging
  (`.tepochcalli-staging/`, no journal or backup), and that rollback leaves no remnants and does not touch
  notes/PDFs/`.obsidian/`; degraded remains runtime-only (`rag_status`), never an
  installation outcome.
* **Per-layer unit:** flow transformations (pure, no network); config parsers; MCP truncation/token-budget helpers.
* **MCP contract tests:** vault fixture → exact shape of `search/index_refresh/add_source`, error codes, `path_filter` globs.
* **Performance fixtures (the 4 numeric criteria):** delta <30s; `search` <500ms p95; payload ≤~1600 tokens/call (bound ≤2000 with overhead); synthetic stress 10k notes + 1k PDFs (methodology in [docs/TRD.md](docs/TRD.md)).
* **Golden-vault e2e:** sample wizard vault (1 md + 1 PDF in `00-resources/`) → real query → correct cited answer.
* **Wizard idempotency:** `install` twice → no duplicates in the payload or `opencode.json`.

## Boundaries

| Always | Ask first | Never |
| --- | --- | --- |
| Respect D1-D8 contracts or write a new ADR | Adding dependencies to the pinned `pyproject.toml` — **`maturin`/PyPI (release toolchain) and `ratatui`/`crossterm` (TUI) were approved by the owner on 2026-11-19** ([ADR-014](docs/adr/adr-014-distribucion-uvx-pypi.md) §4.3); `ratatui`/`crossterm` **being retired** since [ADR-019](docs/adr/adr-019-asistente-cli-consola.md) (Accepted 2026-12-01) and `indicatif` **added authorized by the owner on 2026-12-01**; anything else still requires approval | Committing keys, `tepochcalli.toml`, `db/`, `models/`, `venv/` |
| Specs before code; atomic Conventional Commits | Changing the default top_k or the chunk size | Modifying `docs/BACKLOG.md` or `CHANGELOG.md` without the owner's authorization (and ADR/amendment if it is a decision), `obsidian-workspace/.opencode/` (agents/commands/skills), `README.md`, `LICENSE` |
| Validating inputs at the MCP edge (`add_source` paths) | Adding a new MCP server to the payload | Exposing the RAG over the network (local stdio only) |
| Structured citations in every RAG response | Re-index strategy other than "swap=full" | Making the installer touch `.obsidian/` |

## Spec index

| Spec | Status | Scope |
| --- | --- | --- |
| [specs/spec-rag-engine.md](specs/spec-rag-engine.md) | Approved; Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · **Amendment 2026-12-07 (Accepted) — stages/MODEL_DIR** | CocoIndex flow: N roots declared in `INDEXER_DIR`, markitdown extraction (8 formats, no Docling), text Δ<30s and documents separately, scale; canonical `MODEL_DIR` and `index-meta.json` with `revision` |
| [specs/spec-mcp-server.md](specs/spec-mcp-server.md) | Approved; Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · **Amendment 2026-12-01 (Accepted) — CLI wizard/config** · **Amendment 2026-12-07 (Accepted) — stages/MODEL_DIR** | 7 tool contracts, `E_*` errors, B′ boundary, latency/token budget, config (`tepochcalli.toml` at the `.tepochcalli/` root); `MODEL_DIR` in the `opencode.json` `environment` |
| [specs/spec-vault-structure.md](specs/spec-vault-structure.md) | Approved; Amended 2026-11-02 (Phase 3.5; ADR-010 Accepted 2026-11-03) · **Amendment 2026-12-01 (Accepted) — CLI wizard/config** · **Amendment 2026-12-07 (Accepted) — stages/MODEL_DIR** | Numbered folders, `.tepochcalli/` layout (no `config/`), **per-file** gitignore of `tepochcalli.toml`, non-interference, indexable roots; `MODEL_DIR` under `.tepochcalli/models/` and gitignored backup/staging |
| [specs/spec-embeddings.md](specs/spec-embeddings.md) | Approved · Amendment 2026-11-18 (Accepted 2026-11-19) — target flow · **Amendment 2026-12-01 (Accepted) — catalog with no default** · **Amendment 2026-12-02 (Accepted, C5.5) — no model fallback** · **Amendment 2026-12-07 (Accepted) — stages/MODEL_DIR** | Suggested catalog with **no default or preselection** + sanitized HF ID + API key, local/external matrix, cache, swap + re-index; model accumulation with no auto-GC and download via the HF CLI |
| [specs/spec-model-lifecycle.md](specs/spec-model-lifecycle.md) | Accepted 2026-12-23 · ADR-035/036 | Local model lifecycle: child-owned writes, read-model release + idle TTL, VRAM preflight (preferred-format weights + 192+512 reserves, ADR-036), `[embedding] precision` fp32/fp16 on CUDA, `E_INSUFFICIENT_VRAM` |
| [specs/spec-installer-wizard.md](specs/spec-installer-wizard.md) | Approved (FTR Phase 3→4, 2026-10-28) · Amendment 2026-11-18 (Accepted 2026-11-19) — target flow · **Amendment 2026-12-01 (Accepted) — console CLI wizard** · **Amendment 2026-12-07 (Accepted) — stages/MODEL_DIR** · **Split 2026-12-08 (S3) + Amendment S3 Install I1–I5** | Rust CLI wizard (console), per-operation stages (I/U/C/D/R) — relabels the "8 phases" (Amendment 2026-12-07, ADR-023), V-19 gate, leveled log, flags, failure UX; current contract <500, history in spec-installer-historial |
| [specs/spec-installer-historial.md](specs/spec-installer-historial.md) | Historical (split S3 2026-12-08, TD-82/TD-83) — Accepted amendments 2026-11-13…2026-12-04 (b10) intact | Pre-stages: binstall channel, target flow, offline, filesystem-agnostic, TUI, F6, QA b6, payload, CLI, V-18/V-05, V-10, staging, b10 |
| [specs/spec-markitdown.md](specs/spec-markitdown.md) | Approved; Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) | In-process markitdown: 3 summary-only converter tools, B′ boundary, `anydoc` fallback, security |
| [specs/spec-agent-workflow.md](specs/spec-agent-workflow.md) | Proposed | 9 commands + 5 agents, vault AGENTS.md, skills audit annex |
| [specs/spec-payload-vault.md](specs/spec-payload-vault.md) | Approved (BLUEPRINT APPROVED 2026-11-09, freeze 40; materialized in Phase 5, amended 2026-11-09 — D-P5-2/T2/T8) · **Amended 2026-11-11 ([ADR-012](docs/adr/adr-012-formato-payload-revisado.md))** | Parent spec: V2 format rules, vault AGENTS.md blueprint, executable testing and Phase 4 decisions |
| [specs/spec-payload-skills.md](specs/spec-payload-skills.md) | Approved (BLUEPRINT APPROVED 2026-11-09, freeze 40; materialized in Phase 5, amended 2026-11-09 — D-P5-2/T2/T8) · **Amended 2026-11-11 (41 skills, D-P5-1 SUPERSEDED)** · **Amended 2026-11-12 (39 real ones after the `c815eb0` and `e785072` retirements; 9×4 table and delegations regenerated from the bodies)** · **Amended 2026-12-09 (40, `latex-document-skill`)** | Inventory **40** (39 from 2026-11-12 + `latex-document-skill` 2026-12-09, `197d534`; `database-lookup/` and `writing-skills/` retired 2026-11-12) + current 9×4 table (§Amendment E2) + installer samples; Phase 4 9×4 table and 17-row matrix SUPERSEDED |
| [specs/spec-payload-permissions.md](specs/spec-payload-permissions.md) | Approved (BLUEPRINT APPROVED 2026-11-09, freeze 40; materialized in Phase 5, amended 2026-11-09 — D-P5-2/T2/T8) · **Amended 2026-11-11 (D-P4-2 SUPERSEDED)** | V2 `permissions` blocks as historical design + revised format (inline + global 298 rules) |
| [specs/spec-payload-agents.md](specs/spec-payload-agents.md) | Approved (BLUEPRINT APPROVED 2026-11-09, freeze 40; materialized in Phase 5, amended 2026-11-09 — D-P5-2/T2/T8) · **Amended 2026-11-11 (inline permissions)** | 5 system prompts in English with the house skeleton (≤60 lines) |
| [specs/spec-payload-commands.md](specs/spec-payload-commands.md) | Approved (BLUEPRINT APPROVED 2026-11-09, freeze 40; materialized in Phase 5, amended 2026-11-09 — D-P5-2/T2/T8) | 9 bodies in English (≤35 lines) + Spanish reference contract |

(Templates: [specs/spec-template.md](specs/spec-template.md), [docs/adr/adr-template.md](docs/adr/adr-template.md).)

> **Phase 3.5 closed (FTR 2026-11-03):** ADR-009/010/011 became *Accepted* and the four
> amended specs became **definitive** (`spec-vault-structure` promoted to *Approved*). Phase 4
> (blueprint) was unblocked (today completed at checklist level, see below).
>
> **Phase 4 COMPLETED (2026-11-09) — BLUEPRINT APPROVED granted by owner freeze:**
> definitive blueprint in 5 **Approved** specs (freeze 40 definitive skills, `cf17f31`/`2e62e60`;
> 17-row matrix SUPERSEDED, goal <60 met).
>
> **Phase 5 COMPLETED (2026-11-09) — payload materialized, with the D-P5-10 caveat:** the 15
> text artifacts, the 40 skills (tree hash identical to the baseline) and the `opencode.json` without
> the global 313-rule array were installed and verified by the static gate and the install
> e2e. **The D9 run (methodology e2e of the 9 commands) is deferred to the project-close QA**
> — the runbook `tests/phase5-methodology-runbook.md` is delivered and the debt remains as TD-31. Phase 6
> (E2E acceptance) is enabled.
>
> **Post-Phase 5 revisions (2026-11-10/11, [ADR-012](docs/adr/adr-012-formato-payload-revisado.md)):**
> 9 commits (`baf2993`..`1c4a90b`) pin the ongoing canonical format — the vault's `AGENTS.md` as a
> harness-agnostic generic guide, inline per-agent permissions + global 313
> rules (D-P4-2/D-P5-4 SUPERSEDED), `00-resources/` + `10-templates/`, 41 skills
> (D-P5-1 SUPERSEDED). The 4 payload specs carry the 2026-11-11 amendment.
>
> **Ongoing canonical format (2026-11-12, 12 commits `2072121..c815eb0`):** 9 hardened commands
> (rubric phases 0-2; research Pre-Flight + multi-source; validate 4 phases;
> synthesize Pre-Flight + outline; cite Rn + EN gate; draft 3 inputs; review revA→B;
> transform A-G EN; surgical update), `chilam.md` with no trays of its own,
> `tepochcalli-mcp` with generic `INDEXER_DIR` (retires `anydoc`), `database-lookup/`
> deleted (83 files, zero refs; 40 skills). **PHASE 5 COMPLETED 2026-11-12** with the
> D-P5-10 caveat intact (TD-31 deferred); **PHASE 6 (E2E acceptance) READY to
> be planned** (runbook `tests/phase5-methodology-runbook.md`).
>
> **Evolution 2026-11-18 (/evolve over `docs/BACKLOG.md §2 «Wizard de instalación: flujo destino (2026-11-18)»`) — historical:** ADR-014/015 were born **Proposed** (single
> `uvx` channel + explicit device in the wizard), with "Amendment 2026-11-18 — target flow
> (then Proposed)" amendments in `spec-installer-wizard.md` and `spec-embeddings.md`, and Phase 6.5 declared
> not executable in `docs/WORKFLOW.md` (D68 wave). **Owner FTR 2026-11-19:** ADR-014/015 **Accepted**, both
> amendments **Accepted**, version aligned to `0.1.0` and Phase 6.5 **unblocked and then
> COMPLETED** the same day (metrics and caveats in WORKFLOW §Phase 6.5); the channel is
> decided; beta.11–beta.15 were later published **only to PyPI** via `just pypi-publish-beta`
> (no tag, no GitHub Release).
>
> **Filesystem-agnostic installation (2026-11-24, [ADR-017](docs/adr/adr-017-instalacion-filesystem-agnostica.md), Accepted):** the verified `uv` runs from `state_dir()` outside the vault and `.tepochcalli/bin/uv` is a symlink on Unix; `resolve_vault_dir` uses the cwd by default (`--vault` still wins) and F3/F4/F5/F7 show progress. ADR-003/004/014 intact; detail in spec-installer-historial §Amendment 2026-11-24.
>
> **Console CLI wizard (2026-12-01, ADR-019/020/021 **Accepted 2026-12-01**):** the full-screen TUI (`ratatui 0.30`/`crossterm 0.29`) is retired in favor of `dialoguer 0.12` + `indicatif` (new, authorized by the owner on 2026-12-01); screens V-01…V-20 and per-operation stages I/U/C/D/R (ADR-023, instead of F1–F8); canonical `remove` (deprecated `uninstall`/`desinstall` aliases); embedders with no default (ADR-020) and `.tepochcalli/tepochcalli.toml` config with plaintext `api_key` + `600` + per-file gitignore (ADR-021). Flow in [docs/APPFLOW.md](docs/APPFLOW.md) §Target journey v2; Accepted 2026-12-01 amendments in the 4 affected specs.
>
> **beta.15 (2026-12-11, published to PyPI):** the wizard builders emit `[chunking]` 1536/192 bytes (Change/Delete preserve it verbatim), `index.configured_roots` is additive from `INDEXER_DIR` and the transient embedder race is fixed with a single `RLock`; detail in [CHANGELOG.md](CHANGELOG.md) §`0.1.0-beta.15`.

## Decision log

Single index in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) §Decision Index; records in [docs/adr/](docs/adr/) and deprecated ones in [docs/adr/deprecated/README.md](docs/adr/deprecated/README.md).

## References

* [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · [docs/PRD.md](docs/PRD.md) · [docs/TRD.md](docs/TRD.md) · [docs/APPFLOW.md](docs/APPFLOW.md)
* [docs/WORKFLOW.md](docs/WORKFLOW.md) — Phase 0-6 plan
* [docs/CODE_STYLE.md](docs/CODE_STYLE.md) · [docs/SECURITY.md](docs/SECURITY.md) · [docs/TECH_DEBT.md](docs/TECH_DEBT.md)
