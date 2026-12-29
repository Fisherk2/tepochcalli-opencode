# Architecture — Tepochcalli

> Executive index of the architecture decisions. Each significant decision is
> recorded as an ADR in [`docs/adr/`](adr/) following the MADR format.
> Requirements: [docs/BACKLOG.md](BACKLOG.md) · Specification: [SPEC.md](../SPEC.md)

[![Architecture diagram of fisherk2/tepochcalli-opencode](https://gitdiagram.com/fisherk2/tepochcalli-opencode/diagram.png)](https://gitdiagram.com/fisherk2/tepochcalli-opencode?utm_source=readme&utm_medium=picture)

## The system in one sentence

A distributable Obsidian vault where the **OpenCode V2** harness obtains cited answers
over the user's research material (`00-resources/`) by querying —via **local MCP
stdio**— an **incremental** vector index built by **CocoIndex + LanceDB** with
embeddings from the **model chosen by the user** (local or API, no default), delivered by a
**Rust wizard** requiring neither Python nor Node on the host.

## Container diagram (C4 level 2)

```mermaid
graph TB
    subgraph USUARIO["User Layer — Obsidian Vault"]
        OB["Obsidian<br/>note/PDF authoring"]
        RES["N vault roots<br/>00-resources/ by default"]
        WORK["01-tasks · 02-drafts · 03-citations<br/>user work"]
        VAG["Vault AGENTS.md<br/>harness-agnostic generic guide"]
    end

    subgraph AGENTE["Agent Layer"]
        OC["OpenCode V2<br/>harness, commands /rubric../update,<br/>agents Kukulkán..Tlacuilo"]
        CFG["opencode.json<br/>mcp.servers"]
    end

    subgraph MCP["Communication Layer"]
        RAG["MCP server tepochcalli-rag<br/>7 tools: search · index_refresh() · add_source · rag_status<br/>convert_document · convert_base64 · list_formats<br/>local stdio, no port"]
    end

    subgraph ENGINE["Processing Layer"]
        FLOW["CocoIndex multi-root flow<br/>.tepochcalli/flow/ — memoized, Δ-only<br/>markitdown (8 formats) · RecursiveSplitter · chosen embedder"]
        DB[("Embedded LanceDB<br/>.tepochcalli/db/<br/>ANN + FTS")]
        MODELS[".tepochcalli/models/<br/>SBERT/HF cache"]
        VENV[".tepochcalli/venv/ + bin/uv<br/>pinned deps (ADR-004)"]
    end

    OB --- RES
    OC -->|tool call| RAG
    RAG --> FLOW
    RAG -->|read| DB
    FLOW -->|Δ write| DB
    FLOW --> MODELS
    RAG -->|add_source and convert_* write Markdown| RES
    VAG -.->|system prompt| OC
    CFG -.->|stdio spawn| RAG
    VENV --- FLOW
    RES --- FLOW
```

Dependency rule: the flow ALWAYS goes user→agent→MCP→engine→storage. The harness does not
import CocoIndex; the engine knows nothing about OpenCode. Single point of contact: the tool
contracts of [specs/spec-mcp-server.md](../specs/spec-mcp-server.md) (ADR-005).

## Sequence diagram — cited query

```mermaid
sequenceDiagram
    actor U as Researcher (Obsidian)
    participant A as Agent (OpenCode V2)
    participant S as tepochcalli-rag (MCP stdio)
    participant F as CocoIndex flow
    participant D as LanceDB (db/)

    U->>U: writes a note / adds a PDF in a vault root
    U->>A: "state of the art on X" (+/research)
    A->>S: index_refresh()
    S->>F: multi-root delta cycle (memo/update)
    F->>D: upsert of new/modified files only
    S-->>A: {scanned, indexed, skipped, elapsed_ms, locked, roots} (text Δ p95 <30s)
    A->>S: search(query, top_k=5, path_filter?)
    S->>D: embed query + hybrid ANN/FTS (<500ms)
    D-->>S: chunks + {source_path, heading, char_start, char_end, score, offsets_ref}
    S-->>A: JSON ≤~1600 tokens, truncated flag
    A->>A: generates an answer citing source_path+heading
    A-->>U: answer with precise citations to the indexed roots
```

## External ingestion flow (URL → index)

```mermaid
sequenceDiagram
    actor U as User
    participant A as Agent (OpenCode V2)
    participant S as tepochcalli-rag
    participant M as markitdown (in-process)
    participant F as flow → db
    U->>A: "convert this document into my sources"
    A->>S: convert_document(path, output_path?)
    S->>M: convert(Path) — library, no server
    M-->>S: markdown (never travels on the wire)
    S-->>A: 5-key summary {written_to, source_uri, bytes, chars, preview}
    S->>S: (or add_source: writes to 00-resources/ + traceability frontmatter)
    A->>S: index_refresh()
    S->>F: delta cycle
    F-->>S: {scanned, indexed, skipped, elapsed_ms, roots}
    A-->>U: confirmation with citable path
```

## Component inventory

| Component | Layer | Location | Spec/ADR |
| --- | --- | --- | --- |
| Numbered vault (00-resources, 01-tasks…) + `10-templates/` | User | `obsidian-workspace/` (payload) | spec-vault-structure, [ADR-012](adr/adr-012-formato-payload-revisado.md) |
| Vault AGENTS.md (harness-agnostic generic guide, EN) | User/Agent | `<vault>/AGENTS.md` | spec-agent-workflow, [ADR-012](adr/adr-012-formato-payload-revisado.md) |
| OpenCode V2 + agents/commands/skills | Agent | `<vault>/.opencode/` | spec-agent-workflow |
| `opencode.json` (`mcp.servers`) | Agent | `<vault>/opencode.json` | spec-markitdown §config |
| `tepochcalli-rag` (**7 tools**: `search`/`index_refresh()`/`add_source`/`rag_status` + `convert_document`/`convert_base64`/`list_formats` — Phase 3.5) | Communication | `.tepochcalli/mcp/tepochcalli_mcp/` — 4 tools delivered in Phase 2 (T1-T8); the 3 converter ones in Phase 3.5 (ADR-009) | spec-mcp-server, ADR-005, ADR-009, ADR-010 |
| `markitdown` (library) | Communication/Processing | vault venv — **in-process** in `convert.py` and in `parsers.py`; the standalone `markitdown-mcp` server is **retired from the payload** (D29, ADR-011) | spec-markitdown, ADR-011 |
| **`tepochcalli_mcp` package (Phase 2 + 3.5):** `server.py` (MCPServer stdio, registry of the **7 tools**, explicit `CallToolResult` — never `ToolError`), `tools/{search,index_refresh,add_source,rag_status,convert_document,convert_base64,list_formats}.py` (handlers + edge validation), `errors.py` (`E_*` taxonomy + `internal_guard`), `budget.py` (`chars/4 + 25` estimator, 1600 ceiling), `paths.py` (B′: paths and roots inside the vault — D16/D31/D64), `summary.py` (5-key summary, ≤1400 chars), `formats.py` (catalog with no OCR), `writer.py` (idempotent atomic write — D66), `embedder.py` (`local`/`litellm`/`none` factory — D15/D59), `refresh_child.py` (child-spawn seam: all local writes run in a fresh `tepochcalli_flow refresh` child that exits, so the parent never holds the local write model — ADR-035), `convert.py` (in-process markitdown — D-b), `__main__.py` (`python -m tepochcalli_mcp` entrypoint — D17) | Communication | `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/` | spec-mcp-server, ADR-005, ADR-009 |
| **Contract tests + golden e2e (Phase 2):** `tests/e2e/test_mcp_contract.py` (wire shapes, 5 `E_*`, degraded installation, `path_filter` globs), `tests/e2e/test_mcp_journey.py` (question → tool-call → cited JSON), recorded fixture `tests/fixtures/golden_vault/` (md+PDF) | Verification | repo `tests/e2e/`, `tests/fixtures/` | CP-C, CP-D, spec-mcp-server §Testing |
| **Test and bench support (Phase 2):** `tests/support/mcp_server.py` (shared bootstrap/env helpers — R4 residue paid in T8), `tests/benchmarks/bench_search.py` (p95 <500 ms with published n and method — M2) | Verification | repo `tests/support/`, `tests/benchmarks/` | T7, T8 |
| **`tepochcalli_flow` flow (Phase 1, T2–T8; multi-root in Phase 3.5):** `app.py` (CocoIndex entrypoint, process lock + refresh with stats), `source.py` (walk of **N roots** —`00-resources/` by default— with typed skips and dedup), `parsers.py` (md/txt in UTF-8 + **markitdown** for pdf/docx/pptx/xlsx/xls + RecursiveSplitter 1536/192 bytes), `models.py` (model cache), `model_store.py` (required local snapshot), `ports.py` (read contract), `adapters/lancedb_reader.py` (ANN+FTS+RRF), `vram.py` (VRAM preflight before model load and before the ADR-034 wipe — ADR-035/036), `embedder_op.py` (custom op for FP16 dtype-at-load on CUDA under `[embedding] precision` — ADR-036) | Processing | `.tepochcalli/flow/tepochcalli_flow/` | spec-rag-engine, ADR-001, ADR-010, ADR-011 |
| **Pure domain (no I/O):** `citation.py` (per-chunk citation metadata — nullable `heading`, `doc_kind`, `offsets_ref_for`), `config.py` (`tepochcalli.toml` with fallbacks to defaults) | Processing | `.tepochcalli/flow/tepochcalli_flow/` | spec-rag-engine §Target, D13 |
| **`ChunkReader` port (T9):** 6 frozen fields + `offsets_ref` derived from `doc_kind` on read, engine-free — read contract for the MCP layer | Processing | `.tepochcalli/flow/tepochcalli_flow/ports.py` | spec-mcp-server, ADR-005 |
| **Read adapter (T9):** `adapters/lancedb_reader.py` (hybrid ANN+FTS with RRF fusion; the backend read model is released after every local write and on the `[embedding] idle_unload_seconds` TTL, then lazily reloaded — ADR-035) + `verify.py` (read-only CLI verifier, M4) | Processing | `.tepochcalli/flow/tepochcalli_flow/adapters/`, `verify.py` | ADR-002, ADR-005, ADR-035 |
| Engine state (LMDB) — D14 | Processing | `.tepochcalli/db/cocoindex/` | D14, spec-vault-structure |
| LanceDB (ANN+FTS) | Processing | `.tepochcalli/db/` | ADR-002 |
| Embeddings of the chosen model (no default) | Processing | `.tepochcalli/models/` | ADR-020, spec-embeddings |
| venv + uv bootstrap | Runtime | `.tepochcalli/venv/`, `bin/` | ADR-004 |
| External `uv` executable (downloaded, SHA-256 verified, chmodded and executed outside the vault) | Runtime (no topology change) | `application::failure::state_dir()`; `.tepochcalli/bin/uv` is a Unix symlink (Windows: `.exe` copy) | ADR-017 (refines ADR-004), spec-vault-structure |
| `tepochcalli.toml` | Config | `.tepochcalli/` root (per-file gitignored, [ADR-021](adr/adr-021-config-tepochcalli-toml.md)) | spec-embeddings |
| **Phase 1 suite (T2–T11):** `tests/unit/` + `tests/integration/` — 137 tests at T11, **164 at Phase 1 close (2026-10-23)**; `bench_delta.py` in `tests/benchmarks/` (M1, p95 over 20 cycles) | Verification | repo `tests/{unit,integration,benchmarks}/` | WORKFLOW §Phase 1, TRD §6.2 |
| **Phase 3.5 suite (T1–T16):** **670 passed + 3 `slow`**, **97 %** coverage (95 % gate); e2e contract tests of the 7 tools, B′ negatives, multi-root and documents; `bench_delta.py` re-measured (text Δ p95 **4 299 ms**, n=20 nearest-rank) | Verification | repo `tests/` | WORKFLOW §Phase 3.5 |
| **CI gate:** `.github/workflows/ci.yml` — `gitleaks` + `python` + `rust` jobs, `timeout-minutes: 10` on each job (<10 min budget) | Verification | `.github/workflows/ci.yml` — **sole gate; runs on GitHub Actions** on PR and push to develop/main (run `45316624910` green 3/3, 2026-11-24); the two provisional development workflows were removed on 2026-11-24 | D-010, CONTRIBUTING §5 |
| **Rust wizard — `uvx` channel (Phase 3 + Phase 6.5, 2026-11-19; interface being retired — **Accepted 2026-12-01**, [ADR-019](adr/adr-019-asistente-cli-consola.md)):** historical 2026-11-19: `ratatui` 0.30 + `crossterm` 0.29 with H5 menu (5 buttons with visible reason). ADR-019 (Accepted 2026-12-01) replaced it with a console CLI wizard (`dialoguer 0.12` + `indicatif` — authorized 2026-12-01, amendment of ADR-014 §4.3) with sequential blocks and cleanup between screens (2026-12-04 amendment of ADR-019), with no alternate-screen or `wait_key`, main menu V-01…V-04 with the reason in visible text and canonical `remove` (deprecated `uninstall`/`desinstall` aliases). Phases with rollback, `install`/`update`/`remove`/`config embedder` with elective `device` (`cpu`/`cuda`/`cuda:N`); **per-operation stages I/U/C/D/R + canonical `MODEL_DIR` (Amendment 2026-12-07, Accepted 2026-12-07 — [ADR-023](adr/adr-023-instalacion-por-etapas.md)/[ADR-024](adr/adr-024-update-backup-merge.md))**, replacing the F1–F8 order and the "in-process" download, with Update backup and model accumulation with no auto-GC; maturin wheel verified with local `uvx --from` (2026-11-19); the wheel includes **wizard + payload `obsidian-workspace/`** (maturin `data = "wheel-data"`, §Amendment 2026-12-01) | Distribution | repo `crates/tepochcalli/` (Phase 3 + Phase 6.5) | ADR-014, ADR-015, ADR-019 (Accepted 2026-12-01), ADR-022 (Accepted 2026-12-04), ADR-023/024 (Accepted 2026-12-07), spec-installer-wizard |
| **Materialized payload (Phase 5, 2026-11-09; revised format 2026-11-11; canonical 2026-11-12):** 15 text artifacts (5 agents with inline permissions + 9 commands + generic vault `AGENTS.md`) + 40 skills (39 from 2026-11-12 after retiring `database-lookup/`/`writing-skills/` + `latex-document-skill` 2026-12-09, `197d534`) + global 298 rules (324 until the 2026-12-29 prune; effective policy unchanged) + `00-resources/`/`10-templates/` scaffold; the MCP layer does not change | User/Agent | `obsidian-workspace/` (installable payload) | spec-payload-vault, spec-payload-{skills,permissions,agents,commands}, WORKFLOW §Phase 5, [ADR-012](adr/adr-012-formato-payload-revisado.md) |

> **Offline resilience and rollback (ADR-016/022):** the wizard performs a network preflight before the first
> write (no network ⇒ typed cancellation, zero changes) and propagates SIGINT/Ctrl+C to the model
> download, compensating via **atomic staging** and verifying that no remnants remain; it never touches notes,
> PDFs or `.obsidian/`. It changes neither the topology nor the MCP contract: it only reinforces the failure boundary
> in the Distribution layer ([PRD.md](PRD.md), [TRD.md](TRD.md) §7.1).

## Engine components (hexagonal view)

Hexagonal view of the engine as it stood after Phase 3.5: pure domain at the centre, `ports.py`
as the read contract, infrastructure adapters around it and **N roots per pass**.
**The arrows indicate dependency direction** (`imports` / `implements`) — never the reverse:
the domain does not import infrastructure and `ports.py` imports no engine (architecture
test, `tests/unit/test_architecture.py`).

```mermaid
graph TB
    subgraph DOMAIN["Domain — pure, no I/O"]
        CIT["citation.py<br/>per-chunk citation metadata — heading, doc_kind, offsets_ref_for"]
        CFG["config.py<br/>tepochcalli.toml + defaults"]
    end

    subgraph PORT["Port — read contract with no engine (T9)"]
        PRT["ports.py — ChunkReader / CitedChunk<br/>6 frozen fields, nullable heading"]
    end

    subgraph ADAPTERS["Adapters — infrastructure"]
        SRC["source.py<br/>walk of N vault roots with typed skips and dedup"]
        PAR["parsers.py<br/>md/txt + markitdown (8 formats) + RecursiveSplitter 1536/192 bytes"]
        APP["app.py<br/>multi-root CocoIndex flow — lock, refresh with stats"]
        MDL["models.py + model_store.py<br/>ChunkRow, RefreshReport, local snapshot"]
        LDR["adapters/lancedb_reader.py<br/>hybrid ANN+FTS with RRF fusion"]
        VER["verify.py<br/>read-only CLI verifier — M4"]
    end

    DB[("LanceDB<br/>.tepochcalli/db/")]
    MCP2["tepochcalli-rag — MCP layer (7 tools)"]

    CIT --> CFG
    PRT --> CFG
    SRC --> CIT
    PAR --> CIT
    APP --> SRC
    APP --> PAR
    APP --> CIT
    APP --> CFG
    APP --> MDL
    APP --> DB
    MDL -.->|row schema| DB
    LDR -.->|implements| PRT
    LDR --> DB
    VER -->|port references| PRT
    VER -->|uses the adapter| LDR
    MCP2 -.->|consumes| PRT
```

* **Write path (indexing):** `app` orchestrates `source` (walk of N roots) → `parsers` (markitdown extraction + chunking, citation derived in `citation`) → embedder → LanceDB — without going through the port.
* **`[chunking]` (beta.15):** the wizard builders emit the section with 1536/192 **bytes**; Change C3 and Delete D3 preserve a custom `[chunking]` verbatim and Update does not touch the TOML (ADR-024).
* **Read path (cited search):** the `ChunkReader` port is implemented by `lancedb_reader` and consumed by `tepochcalli-rag` (the 7 tools since Phase 3.5) and `verify` (development CLI) — the only contract crossing layers (ADR-005).
* **Composition root exception (`application` layer):** `application/installer_venv.rs` imports
  `adapters::{archive, fetch}` for the `uv` bootstrap (verified download + extraction). It is the
  sole admitted `application → adapters` seam, together with `installer.rs` and `prereqs.rs`, and
  `crates/tepochcalli/tests/int_architecture.rs` allows it via `COMPOSITION_ROOT`; the rest of
  `application/` depends only on `domain` + `ports`. Before this record the exception lived only
  in the test.

## MCP layer components (Phase 3.5)

Detail of the communication layer as it stood after Phase 3.5: the harness only sees
JSON-RPC over stdio; each handler builds the explicit `CallToolResult` with
`content[0].text` = canonical JSON (never `ToolError`, which would put free text — omen H4).
**Arrows = dependency direction** (`imports` / `consumes`), with the same rule as the
hexagonal diagram: `tepochcalli_mcp` imports the `ChunkReader` port and the flow; never the
reverse, and the server does **not** import `cocoindex` or `lancedb` (architecture test).

```mermaid
graph TB
    subgraph HARNESS["OpenCode V2 Harness — payload opencode.json"]
        OC["OpenCode V2<br/>stdio spawn of the server"]
    end

    subgraph MCPL["MCP Layer — .tepochcalli/mcp/tepochcalli_mcp/"]
        SRV["server.py<br/>stdio MCPServer · 7-tool registry"]
        TS["tools/search.py"]
        TR["tools/index_refresh.py"]
        TA["tools/rag_status.py"]
        TAD["tools/add_source.py"]
        TCD["tools/convert_document.py"]
        TCB["tools/convert_base64.py"]
        TLF["tools/list_formats.py"]
        ERR["errors.py<br/>E_* taxonomy · internal_guard"]
        BUD["budget.py<br/>chars/4 + 25 · 1600 ceiling"]
        PATHS["paths.py<br/>B′: paths and roots inside the vault"]
        SUM["summary.py + writer.py<br/>5 keys · idempotent atomic write"]
        FMT["formats.py<br/>curated catalog, no OCR"]
        EMB["embedder.py<br/>local · litellm · none"]
        CONV["convert.py<br/>in-process markitdown"]
    end

    subgraph ENGC["Processing layer — Phase 1"]
        PRT["ports.py<br/>ChunkReader / CitedChunk"]
        APP["app.py<br/>refresh with lock and stats"]
        DB[("LanceDB<br/>.tepochcalli/db/")]
    end

    RES["00-resources/"]

    OC -->|"stdio JSON-RPC"| SRV
    SRV --> TS
    SRV --> TR
    SRV --> TA
    SRV --> TAD
    SRV --> TCD
    SRV --> TCB
    SRV --> TLF
    SRV -.-> ERR
    TS --> BUD
    TS --> EMB
    TS --> PRT
    TR --> PATHS
    TR --> APP
    TA --> EMB
    TAD --> PATHS
    TAD --> CONV
    TAD --> APP
    TCD --> PATHS
    TCD --> CONV
    TCD --> SUM
    TCB --> PATHS
    TCB --> CONV
    TCB --> SUM
    TLF --> FMT
    CONV --> RES
    SUM --> RES
    PRT --> DB
    APP --> DB
```

* **Write path (`index_refresh`/`add_source`):** `app` (Phase 1) orchestrates walk → parsers →
  embedder → LanceDB — the MCP layer only invokes it and serializes its `RefreshReport` (`+roots`).
* **Read path (`search`):** query → `embedder` + `ChunkReader` port → `budget` (truncated to
  1600) → canonical JSON; no network and no LLM.
* **`rag_status` roots (beta.15):** `index.configured_roots` additively exposes the configured roots
  from `INDEXER_DIR`, alongside `available_roots`/`last_refresh_roots` (D67 intact,
  ADR-025).
* **Converter (`convert_document`/`convert_base64`/`list_formats`):** `paths` validates the
  B′ boundary (input and output inside the vault) **before** touching the disk; `convert`
  produces the Markdown in-process; `writer` writes it atomically and idempotently (D66) and
  `summary` returns **only** the 5 keys — the artifact never travels on the wire (ADR-009).
* **`file:` (D16):** `paths.py` is the only gate deciding which `file:` gets in — outside the
  vault ⇒ `VALIDATION_ERROR` before markitdown touches the disk.
* `markitdown` is an **in-process library** shared by `add_source` and the 3 converter tools;
  the standalone `markitdown-mcp` server no longer exists in the payload (ADR-011).

## Decision Index

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| [ADR-001](adr/adr-001-motor-rag-cocoindex.md) | RAG engine: CocoIndex (vs LEANN/LightRAG/RAG-Anything/PageIndex) | Accepted (partially superseded by ADR-011 — Amendment 2026-12-21) | 2026-10-21 |
| [ADR-002](adr/adr-002-lancedb-embebido.md) | Embedded LanceDB (vs pgvector/Qdrant/ChromaDB/SQLite) | Accepted | 2026-10-21 |
| [ADR-003](adr/deprecated/adr-003-distribucion-cargo-dist.md) | cargo-dist distribution + GitHub Releases (not bunx) | Deprecated (replaced by ADR-014) | 2026-10-21 |
| [ADR-004](adr/adr-004-uv-venv-aislado.md) | uv + local project venv (user with no Python) | Accepted (partially superseded by ADR-011/017 — Amendment 2026-12-21) | 2026-10-21 |
| [ADR-005](adr/adr-005-mcp-ports-adapters.md) | MCP `tepochcalli-rag` as ports/adapters layer | Accepted | 2026-10-21 |
| [ADR-006](adr/deprecated/adr-006-minilm-multilingue-default.md) | Multilingual MiniLM as default embedding (default-model choice; the wizard behaviour in §4.1 is replaced by ADR-007) | Deprecated (replaced by ADR-020) | 2026-10-21 |
| [ADR-007](adr/adr-007-seleccion-embedder-instalacion.md) | Embedder selection at installation (D7.1-D7.4 menu) | Accepted (partially superseded by ADR-020/023 — Amendment 2026-12-21) | 2026-10-21 |
| [ADR-008](adr/adr-008-transparencia-hardware-cambio-modelo.md) | Hardware transparency and atomic model swap (refines ADR-007 UX layer) | Accepted (partially superseded by ADR-023 — Amendment 2026-12-21) | 2026-10-21 |
| [ADR-009](adr/adr-009-conversor-resumen-sin-cuerpo.md) | Summary-only converter: 5-key summary, in-process markitdown, B′ boundary | Accepted | 2026-11-03 |
| [ADR-010](adr/adr-010-indice-multi-raiz-cita-vault.md) | Multi-root index declared in `INDEXER_DIR` + vault-relative `source_path` (rev. 2 2026-11-03) | Accepted | 2026-11-03 |
| [ADR-011](adr/adr-011-politica-dependencias-dos-librerias.md) | Two libraries (cocoindex + markitdown) and no-reinvention ledger | Accepted (partially superseded by ADR-029 — Amendment 2026-12-21) | 2026-11-03 |
| [ADR-012](adr/adr-012-formato-payload-revisado.md) | Revised payload format: generic AGENTS.md, inline permissions + global 298 (was 324; 2026-12-29 prune), lowercase, 40 skills | Accepted (partially superseded — Amendment 2026-12-21) | 2026-11-11 |
| [ADR-013](adr/deprecated/adr-013-distribucion-cargo-binstall.md) | Installation channel: `cargo binstall` recommended, `shell`/`powershell` as fallback (replaces the ADR-003 channel) | Deprecated (replaced by ADR-014) | 2026-11-13 |
| [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) | uvx + PyPI distribution channel (maturin bindings=bin); replaces the ADR-013 channel and declares the retirement of the ADR-003 backend | Accepted (partially superseded by ADR-019/023 — Amendment 2026-12-21) | 2026-11-19 |
| [ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) | Explicit device choice in the wizard and re-entry (`cpu`/`cuda`/`cuda:N`); refines ADR-007/008 without reopening the rejection of auto-selection | Accepted (partially superseded by ADR-020/031 — Amendment 2026-12-21) | 2026-11-19 |
| [ADR-016](adr/adr-016-resiliencia-offline-y-rollback.md) | Wizard offline resilience: preflight before the first write, typed cancellation and rollback (R-offline-1..4); the mechanism moved to atomic staging with ADR-022 and the P2 exception with ADR-023 | Accepted (partially superseded by ADR-022/023 — Amendment 2026-12-21) | 2026-11-20 |
| [ADR-017](adr/adr-017-instalacion-filesystem-agnostica.md) | Filesystem-agnostic installation: `uv` executed from `state_dir()`, vault symlink and cwd destination; refines ADR-004 §3/§4/§7 | Accepted | 2026-11-24 |
| [ADR-018](adr/deprecated/adr-018-refresco-pines-dependencias-payload.md) | Payload constraint refresh: pillow 13 (5 CRITICAL), litellm 1.110.4, soupsieve 4 and opentelemetry-api 1.45.2; refines the ADR-011 pin policy | Deprecated (replaced by ADR-029) | 2026-11-24 |
| [ADR-019](adr/adr-019-asistente-cli-consola.md) | Interface: console CLI wizard (`dialoguer 0.12` + `indicatif`, authorized by the owner on 2026-12-01; retirement of `ratatui 0.30`/`crossterm 0.29`); Ctrl+C → exit 41 at a prompt or V-18 rollback; canonical `remove` | Accepted (partially superseded by ADR-022/023/032 — Amendment 2026-12-21) | 2026-12-01 |
| [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) | Embedders: suggested catalog **with no default**, HF IDs sanitized to embedding tags + `test-embed` gate, optional API key, `huggingface_hub` 1.33.0, `%` only with a real `dry_run` total | Accepted (partially superseded by ADR-023/029 — Amendment 2026-12-21) | 2026-12-01 |
| [ADR-021](adr/adr-021-config-tepochcalli-toml.md) | Config: `.tepochcalli/tepochcalli.toml` at the runtime root (farewell `.tepochcalli/config/`), plaintext `api_key` with `600` and per-file gitignore | Accepted (partially superseded by ADR-022/024 — Amendment 2026-12-21) | 2026-12-01 |
| [ADR-022](adr/adr-022-instalacion-staging-atomico.md) | Installation with atomic staging — `.tepochcalli-staging/` at the destination, per-entry `rename`, no journal or backup; replaces the ADR-016 rollback and the ADR-012/CODE_STYLE backup rule | Accepted (partially superseded by ADR-024 — Amendment 2026-12-21) | 2026-12-04 |
| [ADR-023](adr/adr-023-instalacion-por-etapas.md) | Per-operation staged installation (I/U/C/D/R) with canonical `MODEL_DIR` in the `opencode.json` `environment` and download via the HuggingFace CLI (`uvx hf download`); replaces ADR-020 §4.6 and the ADR-008 D8.4 auto-GC; relocates F1–F8 | Accepted (partially superseded by ADR-029 — Amendment 2026-12-21) | 2026-12-07 |
| [ADR-024](adr/adr-024-update-backup-merge.md) | Update backup (`.tepochcalli-backup-<UTC>/`), Install merge with the payload winning and scope of 3 managed entries; partial replacement of ADR-022 | Accepted (partially superseded by ADR-031 — Amendment 2026-12-21) | 2026-12-07 |
| [ADR-025](adr/deprecated/adr-025-techo-rag-status-220.md) | `rag_status` token ceiling 200→220 for `config.model_dir` (short relative); measured diagnostic 205, D7.3 intact; `search` 1600 and criterion 4 ≤2000 untouched | Deprecated (replaced by ADR-030) | 2026-12-08 |
| [ADR-026](adr/adr-026-torch-por-device.md) | Torch variant according to the chosen device: `cpu`/`cu130` extras in conflict in a single lock, wizard with `--extra` per device + `--no-dev` + `UV_LINK_MODE=copy`, gate with `--device` up to `SentenceTransformer(device=...)` | Accepted (partially superseded by ADR-027/028 — Amendment 2026-12-21) | 2026-12-10 |
| [ADR-027](adr/adr-027-torch-por-compute-capability.md) | Torch variant according to the probed compute capability: `cpu`/`cu126`/`cu130` extras in pairwise conflict in a single lock (180 packages); CUDA with 5.0 ≤ CC <7.5 → `cu126`, rest of CUDA → `cu130`; supersedes only the ADR-026 device→extra mapping | Accepted (partially superseded by ADR-028/029 — Amendment 2026-12-21) | 2026-12-11 |
| [ADR-028](adr/adr-028-rocm-amd.md) | ROCm execution for AMD GPUs: fourth `rocm714` TheRock extra (`device-all`, 210 packages) in pairwise conflict; rows with `[NVIDIA]`/`[AMD]` badges and wrong vendor blocked (never selectable); `device = "cuda"` persisted via HIP; Linux only | Accepted (partially superseded by ADR-029 — Amendment 2026-12-21) | 2026-12-11 |
| [ADR-029](adr/adr-029-refresco-pins-beta20.md) | Full beta.20 pin refresh (Python+Rust+maturin, divergent torch per extra); refines ADR-011/018/020/027/028 | **Accepted** (FTR granted 2026-12-16) | 2026-12-16 |
| [ADR-030](adr/adr-030-techo-rag-status-extraction.md) | Effective `config.extraction` always present in `rag_status` (last key, TOML names, post-sanitization; loader warnings log-only); measured ceiling 220→250 (corrected diagnostic 240, +26 fragment), `search` 1600 and criterion 4 intact | **Accepted** (owner's order, beta.22 cycle) | 2026-12-17 |
| [ADR-031](adr/adr-031-migracion-toml-en-update.md) | Real `tepochcalli.toml` migration in U2: rename `api_key_env`→`env_name_api_key` + commented `[extraction]` block, conservative negatives, atomic `600` write and U1 rollback; supersedes only the U2 sentence of ADR-024 | **Accepted** (owner's order, beta.22 cycle) | 2026-12-17 |
| [ADR-032](adr/adr-032-documentation-in-english.md) | Documentation in English: all documentation translated to English (except BACKLOG.md); technical terms/identifiers unchanged | Accepted (partially superseded by ADR-033 — Amendment 2026-12-21) | 2026-12-17 |
| [ADR-033](adr/adr-033-codebase-documentation-in-english.md) | Codebase documentation in English: comments, docstrings, MCP wire texts, logs, internal CLI help and wizard/TOML template comments; replaces only the *Out of scope* clause of ADR-032 §4, with exact-allowlist TOML comment migration in Update (ADR-031 negatives intact) | **Accepted** (owner's order, beta.23 cycle) | 2026-12-17 |
| [ADR-034](adr/adr-034-model-swap-wipe-rebuild.md) | Model swap wipe-then-rebuild: on `E_MODEL_MISMATCH` the fresh `refresh --rebuild` child preflights the embedder under lock+gate, wipes only the LanceDB dataset dir and CocoIndex engine-state dir (never the lock file or `index-meta.json`), rebuilds with the breaker unarmed; strengthened postcheck, partial success returns the report, all-fail honestly empty (wire unchanged); supersedes spec-embeddings' "not emptied by hand" | **Accepted** (owner's order, beta.24 field evidence) | 2026-12-22 |
| [ADR-035](adr/adr-035-model-lifecycle-vram-y-modelo.md) | Model lifecycle and VRAM: all local writes run in a fresh `tepochcalli_flow refresh` child that exits (parent never builds the local write embedder; `litellm` stays in-process), the read model is released after every local write and on idle TTL (`[embedding] idle_unload_seconds`, default 300 s, `0` disables) with lazy reload, and a VRAM preflight before model load and before the ADR-034 wipe surfaces the one new additive wire code `E_INSUFFICIENT_VRAM`; closed log tokens + D-4 child stderr channel; item-5 arms evaluated later (adoption needs a new ADR); normative contract in [spec-model-lifecycle](../specs/spec-model-lifecycle.md) | **Accepted** (anticipated owner FTR, beta.26 cycle; weights/reserves/precision refined by ADR-036) | 2026-12-23 |
| [ADR-036](adr/adr-036-retune-vram-precision-fp16.md) | VRAM preflight retune (O2) and FP16 precision: preferred-format weights rule (duplicate formats never count) + reserves 192+512 so both field-proven models fit a clean 2 GiB card while retention still refuses (granite margin 48 MiB); `[embedding] precision` fp32 (default)\|fp16 dtype-at-load on CUDA, write+read, estimate unchanged; A5 deferred, A2/A6/A7/O3 rejected; refines ADR-035, normative contract in [spec-model-lifecycle](../specs/spec-model-lifecycle.md) §§VRAM/Precision | **Accepted** (owner CP-B26-6) | 2026-12-23 |

## Key decisions summary

1. **CocoIndex** (ADR-001) — memoized incrementalism, live-watch and zero LLM per index: the three requirements no other candidate met at once.
2. **LanceDB with no daemon** (ADR-002) — the index is files under `.tepochcalli/db/`; Obsidian and the user's cloud only see one more folder.
3. **stdio MCP = boundary** (ADR-005) — frozen `search/index_refresh/add_source` contracts; engine and store interchangeable without touching the harness.
4. **Rust one-liner distribution + second step** (ADR-013/003/004 — **inherited channel, 003/013 deprecated in favour of 6**) — the binary was installed with `cargo binstall tepochcalli` (fallback with no toolchain: `curl | sh` / `install.ps1`) and the vault was configured with `tepochcalli install`. The wizard bootstraps `uv`, which in turn installs a managed CPython: the researcher installs neither Python nor Node.
5. **Embeddings with no default** (ADR-020) — the user chooses a local HF ID or an API; floor of
   8 GB according to the measured model, $0 locally, full re-index on model change.
6. **Wizard channel: `uvx`** ([ADR-014](adr/adr-014-distribucion-uvx-pypi.md)) — PyPI wheel via maturin `bindings = "bin"` with wizard + payload `obsidian-workspace/` embedded, with no download of the Releases `tar.gz`; console CLI interface (`dialoguer` + `indicatif`, [ADR-019](adr/adr-019-asistente-cli-consola.md)) retiring the full-screen TUI, with canonical `remove`, deprecated aliases, SIGINT as the sole trigger and explicit device ([ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md)). Betas `0.1.0b11`–`0.1.0b15` were published **only on PyPI**, with no tag or GitHub Release; `tepochcalli-v*` tags with `publish.yml`/`release.yml` remain the contractual full-release path. `uv` remains the host's only prerequisite (ADR-004); Windows has no field verification (TD-52).
7. **`rag_status` ceiling: `<250`** ([ADR-030](adr/adr-030-techo-rag-status-extraction.md); the `<220` of [ADR-025](adr/deprecated/adr-025-techo-rag-status-220.md) is superseded) — publishing `config.model_dir` (ADR-023 §4.3) added ~9 tokens (200→220) and effective `config.extraction` adds 26 measured: the corrected diagnostic (with real `Problem` entries) measures 240 and the ceiling rises to 250 with a named constant (`RAG_STATUS_TOKEN_CEILING`), with no information cut. `search` (1600), criterion 4 (≤2000) and converter intact.

## Engine-migration contingency

If ADR-001 is revisited (see its triggers): the engine payload lives entirely in
`.tepochcalli/flow/`; the MCP contracts (ADR-005) remain. Documented paths:
(a) same flow, other target (pgvector/Qdrant/ChromaDB/SQLite — supported by CocoIndex);
(b) new engine (e.g. LEANN via `leann_mcp`): it would re-implement flow + read adapter,
keeping the logical db schema `{source_path, heading, char_start, char_end, text, vector}`;
(c) the `.tepochcalli/` directory is engine-neutral precisely to survive that change.
Known cost: full re-index and re-validation of the <30s/<500ms/<2000 tokens benchmarks.

## References

* [C4 model](https://c4model.com/) · [MADR](https://adr.github.io/) · OpenCode V2 docs (<https://opencode.ai/v2/docs>)
* Specs: [../specs/](../specs/) · Requirements: [BACKLOG.md](BACKLOG.md)
