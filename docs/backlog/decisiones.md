# Decisions — §4 (D-001…D-020) and modules annex

> Index and sources: [docs/BACKLOG.md](../BACKLOG.md). Rows D-001…D-010 are not rewritten:
> they remain as history. D-011/D-012/D-013 are owner decisions of 2026-12-01,
> formalized in ADR-019/ADR-020/ADR-021 (**Accepted 2026-12-01**, FTR granted by the owner).
> D-014…D-020 are owner decisions of 2026-12-07 (“per-operation stages” wave,
> [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md)), formalized in
> [ADR-023](../adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../adr/adr-024-update-backup-merge.md)
> **Accepted 2026-12-07** (owner FTR granted on 2026-12-07).

## 4. Decisions, options and alternatives

| ID | Decision | Options considered | Chosen option | Rationale | Replaces [decision ID] |
| ---- | --------- | ------------------- | -------------- | ---------- | ----------------------- |
| D-001 | RAG engine choice | CocoIndex; LEANN; LightRAG; RAG-Anything; PageIndex | CocoIndex | Engine already built, easy to install and documented; no need to build a RAG from scratch. | none |
| D-002 | Embedding vector store | LanceDB; ChromaDB; pgvector | Embedded LanceDB (ADR-002) | Embedded vector base, without interfering with Obsidian. | none |
| D-003 | Markdown converter via MCP | markitdown via MCP; anydoc as fallback | markitdown + MCP guide in `obsidian-workspace/opencode.json` | The user wants to convert resources to markdown; the MCP does the conversion. | none |
| D-004 | Converter boundary (Fisherk2, 2026-10-30) | Only `00-resources/`; full vault; external directories | **B′ — boundary = the full vault, nothing outside** | Inside the vault; outside ⇒ `VALIDATION_ERROR` (D16 style). Amendment in spec-markitdown/spec-mcp-server (Phase 3.5). | Extends D16 to the OUTPUT |
| D-005 | Installer distribution channel (Fisherk2, 2026-11-18) | bunx; pnpm; cargo binstall/cargo-dist; `uvx` | Single channel `uvx tepochcalli` (maturin `bindings = "bin"`, spec-installer-wizard); refresh `uvx --refresh tepochcalli` | ADR-014 Accepted 2026-11-19; operational channel with wheels on PyPI (0.1.0b1/b2). | cargo binstall/cargo-dist (ADR-013/ADR-003) |
| D-006 | Wizard interface | line-based `dialoguer` (D23); full-screen TUI with buttons (`ratatui`) | Full-screen TUI (dependency) | Blocks as disabled buttons with a visible reason; future spec/ADR amendment. | D23 (line-based `dialoguer`) |
| D-007 | Installed canonical version | `Cargo.toml = 0.1.0-beta.1`; `.tepochcalli/pyproject.toml = 0.1.0` | `.tepochcalli/pyproject.toml` (wizard-managed by `uvx`) | Semver comparison; aligned to `0.1.0` on 2026-11-19 (closes TD-45). | none (divergence aligned) |
| D-008 | Target scope of `Update`/`Desinstall` (H7/H8) | Current scope (F3 does not overwrite; uninstall only `.tepochcalli/`); target with warning and backup | `Update` overwrites `.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`, `AGENTS.md`; `Desinstall` removes `.opencode/`, `.tepochcalli/`, `opencode.json` | Extends the current scope; future amendment (preamble, spec-installer-wizard). | Current scope (F3/uninstall) |
| D-009 | Offline resilience and cancellable rollback (H6/H7/H9; Fisherk2 2026-11-20, ADR-016) | Cancel with rollback; degraded mode; resumable partial installation | **Cancel with rollback** (R-offline-1..4) | No network or cancellation ⇒ intact workspace, no half-finished model; degraded only at runtime. **Pointer 2026-12-04:** the rollback mechanism is the **atomic staging** of [ADR-022](../adr/adr-022-instalacion-staging-atomico.md) (no journal or backup); preflight, typed cancellation and the `degraded` boundary remain in force. | none |
| D-010 | Branch flow and beta.1 CI/CD gate (Fisherk2 2026-11-23) | PR→`develop`→CI→squash; trunk-based; gitflow `release/*`; `just ci` in CI | PR→`develop`→CI <10 min→squash; promotion to `main` by PR; `just ci` local only (`ci.yml`) | Single contributor ⇒ linear history; Actions charges by time; full suite before releasing. | none |
| D-011 | Wizard interface: console CLI with inline prompts (Fisherk2, 2026-12-01) | Full-screen TUI (`ratatui 0.30`/`crossterm 0.29`, D-006); inline CLI (`dialoguer 0.12` + `indicatif`) | **Console CLI**: sequential blocks with cleanup between screens (`\x1b[H\x1b[2J\x1b[3J`, same terminal, no alternate-screen or key wait), ↑/↓/Tab/Enter in menus, **Esc** ⇒ main menu (in text boxes and operation views ⇒ V-18), Ctrl+C ⇒ exit 41 at a prompt / rollback if it writes or downloads | [ADR-019](../adr/adr-019-asistente-cli-consola.md) Accepted 2026-12-01 + amendments 2026-12-02/04: V-18 warns and admits forced exit, V-05 exits 41 with no rollback, **UI in English**, Esc in text boxes ⇒ menu | D-006 (full-screen TUI) |
| D-012 | Embedders with no default + agnostic download (Fisherk2, 2026-12-01) | Preselected MiniLM (`presets.toml`, ADR-006 §4.1/D7.1); suggested catalog with no preselection | **No default model**: the user types the HuggingFace ID or chooses an API; catalog only suggestive; `huggingface_hub` 1.33.0 download **with no cross-process resume**, `%` by `dry_run=True` (never the preset's `size_mb`) | [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md) Accepted 2026-12-01; R-019/R-020; the Mistral/Qwen examples are only prompt suggestions (`test-embed` gate) | ADR-006 §4.1 / D7.1 (default in US-H9) |
| D-013 | Config at the runtime root (Fisherk2, 2026-12-01) | `.tepochcalli/config/tepochcalli.toml` (D2 layout); `.tepochcalli/tepochcalli.toml` | `tepochcalli.toml` at the root of `.tepochcalli/`; `api_key` in plaintext with `600` permissions, gitignored per file; models in `.tepochcalli/models/` | [ADR-021](../adr/adr-021-config-tepochcalli-toml.md) Accepted 2026-12-01 | `.tepochcalli/config/` (D2 layout) |
| D-014 | Per-operation stages of the CLI wizard (Fisherk2, 2026-12-07) | keep F1–F8 relabelled; I/U/C/D/R stages with UI literals in English | **Install** I1–I5 (`Copying workspace files…` → `Downloading embedding model…` → `Writing configuration…` → `Creating virtual environment…` → `Installing dependencies…`); **Update** U1–U5 (`Backing up configurations…` / `Updating configuration…` / `Copying workspace files…` / `Updating virtual environment…` / `Updating dependencies…`); **Change** C1–C3 (`Scanning installed models…` / `Downloading embedding model…` / `Writing configuration…`); **Delete** D1–D3 (`Scanning installed models…` / `Deleting embedding model…` / `Clearing configuration…`); **Remove** R1–R4 (`Scanning installed models…` / `Removing harness files…` / `Removing embedding models…` / `Removing runtime files…`) | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) Accepted 2026-12-07; V-01…V-19 intact; `--non-interactive` accepts V-19 with WARN, `--skip-model` skips I2 | F1–F8 order and part of D-012 |
| D-015 | Canonical `MODEL_DIR` (Fisherk2, 2026-12-07) | code literal `.tepochcalli/models/`; variable in `tepochcalli.toml`; variable in the `environment` of `opencode.json` | `MODEL_DIR` lives in `opencode.json → mcp.servers["tepochcalli-rag"].environment`; default **`.tepochcalli/models`** (plural); relative to the vault or absolute inside (B′: escape ⇒ `VALIDATION_ERROR`); read by wizard, MCP and flow; layout `<MODEL_DIR>/<slug>@<sha>/` | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.3 Accepted 2026-12-07 (TD-84 corrected in implementation) | none (resurrects the dead variable of `opencode.json`) |
| D-016 | Model download via the HuggingFace CLI (Fisherk2, 2026-12-07) | keep in-process `snapshot_download`; subprocess `hf download` via `uvx` | `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack --local-dir <MODEL_DIR>/<slug>@<sha>` from `state_dir()`; stderr tqdm ⇒ bar; total by `--dry-run` (no network ⇒ no `%`); no cross-process resume | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.4 Accepted 2026-12-07; erratum: the `huggingface_hub[cli]` extra does not exist in v1.33.0 | D-012 in its download vehicle (ADR-020 §4.3/§4.6) |
| D-017 | Update backup, Install merge with the payload winning and scope of 3 managed entries (Fisherk2, 2026-12-07) | universal backup; no backup (ADR-022 in full); backup bounded to Update | U1 copies `tepochcalli.toml`+`opencode.json` to `.tepochcalli-backup-<UTC>/` (gitignored) before overwriting them; Update only `.tepochcalli/`+`.opencode/`+`opencode.json` (AGENTS.md/.gitignore out, except the 2 staging/backup lines only if missing); Install = tree union with the payload winning and user extras surviving; no backup in Install/Remove; `MODEL_DIR` never touched | [ADR-024](../adr/adr-024-update-backup-merge.md) Accepted 2026-12-07; partial replacement of ADR-022 | ADR-022 §2 (Update only) and D-008 |
| D-018 | Syslog-style leveled log (Fisherk2, 2026-12-07) | flat `install-<pid>.log` (b10); `tracing` stack with file+trail layers | `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` (**authorized by the owner**): file in `state_dir()/tepochcalli/`, trail `[HH:MM:SS.mmm LEVEL stage]`, betas ⇒ DEBUG / stables ⇒ WARN, `RUST_LOG`/`TEPOCHCALLI_LOG` override, `hf_`/`sk-` scrub in file and trail | No ADR (reversible observability); contract in `specs/spec-installer-wizard.md` §Amendment 2026-12-07 | none (deps approved 2026-12-07) |
| D-019 | Model accumulation: retirement of the D8.4 auto-GC (Fisherk2, 2026-12-07) | post-swap auto-GC with `--keep-previous`; accumulation with no GC | Models **accumulate** in `MODEL_DIR`; `Delete model` (D2) and `Remove` (R3) are the only deletion paths; `--keep-previous` **dies**; V-17 lists models and warns “stale index until `index_refresh`” (`E_MODEL_MISMATCH` in force) | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.5 Accepted 2026-12-07; retirement of `embedder_gc.rs` (TD-85) | D8.4 §5 of ADR-008 (auto-GC) |
| D-020 | Normative views V-01…V-19 and death of the snapshot (Fisherk2, 2026-12-07) | keep the frozen 2026-12-01 snapshot as guide; name the views file the visual norm | **`docs/backlog/wizard-cli-vistas.md` (V-01…V-19) is the definitive visual norm** (V-19 included); the owner's 2026-12-01 snapshot is **DELETED** (Q7) and its reference is retired; `wizard-cli-flujo-consola.md` and `docs/APPFLOW.md` are corrected to the views | [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md) §6 D-020/Q7; refs in [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.1 | snapshot `wizard-cli-instantanea-dueno-2026-12-01.md` (deleted) |

Old rows not rewritten: D-006 remains **replaced by D-011** (`Replaces` column) and
D-005/D-007/D-008/D-009 remain in force, adapted to the console keyboard. **D-011…D-013 are
Accepted 2026-12-01** and **D-014…D-020 Accepted 2026-12-07** (owner FTR; the wave's ADRs:
[ADR-023](../adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../adr/adr-024-update-backup-merge.md)).
D-016/D-017/D-019 replace **parts** of D-012/ADR-020, ADR-022/D-008 and D8.4 §5, always with
a pointer amendment at the end of the affected Accepted ADR (none is re-edited).

### Annex — Mapping of Codice modules to Rust (requirement, not implemented)

Organization requirement (not implemented, R-016) that maps `cli/`, `application/`, `domain/` and `adapters/`, separating the common from the project-specific.

| Responsibility | Reference in Codice | Destination in Rust |
| :-------------- | :------------------- | :-------------- |
| Version detection (`.tepochcalli/pyproject.toml`) | `versionContext.ts` | `cli/` context |
| Semver comparator | `VersionComparator.ts` | `domain/` service |
| `update` use case | `application/` use case | `application/` |
| Full-screen TUI with button states | `ClackPromptsAdapter.ts` | `adapters/` |
| Release/latest version client | `GitHubRestClient.ts` | `adapters/` |

**Difference specific to Tepochcalli:** the wizard manages embeddings (selection, installation and swap in `.tepochcalli/models/`, or API key), with no equivalent in Codice; it goes in `application/` + `adapters/`.

> **Materialized as a requirement (2026-12-01):** the annex remains in force with the real module names
> in `crates/tepochcalli/src/` — `cli/`, `application/`, `domain/`, `adapters/`
> (verified in the checkout of the `fix/tui-issues` branch; `config/` and `ports/` also coexist).
> Its consumption by the console flow is declared in
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md) §Declared dependencies. The “Full-screen TUI
> with button states” row is re-read for the 2026-12-01 flow as “CLI prompts with
> option states” (D-011 replaces the interface; the `adapters/` location of the prompts
> adapter does not change).
