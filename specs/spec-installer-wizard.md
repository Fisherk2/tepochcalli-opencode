# Spec: Installation wizard (atomic, versioned Rust TUI)

* **Status:** Approved (FTR Phase 3→4, 2026-10-28 — see `docs/WORKFLOW.md` §4; new debt M6/D-b/F-T20 in `docs/TECH_DEBT.md`) · **Amendment 2026-11-13** (Windows support status in v1, §Amendment D-b; installation channel `cargo binstall` first, §channel amendment) · **Amendment 2026-11-18 — target flow (Accepted 2026-11-19)** (§Amendment 2026-11-18) · **Amendment 2026-11-25 — responsive TUI and screen ownership** (§Amendment 2026-11-25) · **Amendment 2026-11-27 — F6 reliability and compensated cancellation** (§Amendment 2026-11-27) · **Amendment 2026-12-01 (Accepted) — payload embedded in the wheel** · **Amendment 2026-12-01 (Accepted 2026-12-01) — console CLI wizard** (final section) · **Amendment 2026-12-02 (Accepted) — V-18/V-05** (§Amendment 2026-12-02) · **Amendment 2026-12-02 C5.5 (Accepted) — no model preselection** · **Amendment 2026-12-04 (Accepted) — atomic staging, English UI, Esc and download size** (§Amendment 2026-12-04) · **Amendment 2026-12-04 — b10: F7 with no indexing and structural F8** · **Amendment 2026-12-07 (Accepted 2026-12-07) — per-operation stages, V-19, MODEL_DIR and leveled log** (owner's FTR granted on 2026-12-07; ADR-023/ADR-024) · **Split 2026-12-08 (S3)** — history 2026-11-13…2026-12-04 (b10) moved intact to [spec-installer-historial.md](spec-installer-historial.md) (TD-82/TD-83) · **Amendment 2026-12-08 (S3)** — Install I1–I5 (§Amendment 2026-12-08) · **Amendment 2026-12-11 (Accepted) — typed gate and CPU retry on Install** (ADR-027 §6; I5 row) · **Amendment beta.17 — contract freeze 2026-12-14** (§Amendment beta.17 — contract freeze) · **Amendment beta.18 — V-12 with no duplicated prompt and probe with progress 2026-12-15** (§Amendment beta.18) · **Amendment beta.20 — preserved effective extra, honest V-19 and stage observability** (§Amendment beta.20) · **Amendment beta.22 — V-19 by delta and sync skip on Update (Fix 1)** (§Amendment beta.22) · **Amendment 2026-12-29 — V-11 installed snapshots, C3 key preservation and honest display (Phase 6.15 S3)** (§Amendment 2026-12-29)
* **Date:** 2026-10-21
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md ("Installation wizard" section + cognitive debt 1-5), ADR-013 (installation channel), ADR-003 (cargo-dist as release backend), ADR-004 (uv/venv), ADR-007 ("Embedding provider" step D7.1 + D7.4 re-entry), ADR-008 (hardware transparency D8.1-D8.3 + atomic swap D8.4), specs/spec-vault-structure.md (payload), specs/spec-embeddings.md (menu and edge cases), docs/APPFLOW.md (journey d)

## Summary

`tepochcalli` is a Rust CLI wizard distributed with `uvx tepochcalli` (ADR-014) that materializes a
ready-to-use Obsidian vault: it installs the `obsidian-workspace/` payload **embedded in the same wheel** (§Amendment 2026-12-01; mirror of Fisherk2/codice-opencode's `template/` model), bootstraps `uv`, creates the project venv, presents the **"Embedding provider"** step (ADR-007/D7.1 five-exit menu **with no preselected model**: the user types an HF ID or chooses an API), records the embedder in `index-meta.json` **without building the index** (§Amendment 2026-12-04 b10: the harness builds it with `index_refresh`) and validates/merges the `mcp.servers` entries of `opencode.json`. Each run is atomic with rollback on failure; menu exit 5 ("Set up later") honestly degrades RAG without aborting the installation.

## Problem / Motivation

Open BACKLOG.md questions: which package manager?, must I register somewhere?, can the end user avoid installing dependencies natively? The architecture answer: the user installs neither Python nor Node nor bun; the wizard —a single binary downloaded with a one-liner— does everything inside `.tepochcalli/`.

> As a researcher with no DevOps profile, I want to run a single command, answer a few questions in a TUI and have the vault with working RAG.

## Goals and Non-Goals

### Goals

* Installation channel: **`uvx tepochcalli`** (ADR-014, §Amendment 2026-11-18); `cargo binstall`
  and the `install.sh`/`install.ps1` scripts remain as the legacy channel.
* Atomic 8-phase flow with rollback by compensation (see Detailed Design). *(Historical 2026-12-09: replaced by stages I/U/C/D/R, §Amendment 2026-12-07.)*
* Idempotency: re-running = repair/no-op, never duplicates.
* Flags `--offline` (uses local caches, no network — valid only with `models/` or API config present) and `--skip-model` (equivalent to embedder-menu exit 5: install with no provider).
* Actionable failure UX: which phase, why, what to do, where the log is.

### Non-Goals

* Automatic updates of the user's vault (the wizard is re-run; assisted upgrade = future).
* Managing Obsidian's or OpenCode's installation (only detect them; the wizard opens instructions if missing).
* RAG config editor (that is `tepochcalli.toml`, spec-embeddings).
* Managing the host binary: `uvx` manages it (§Amendment 2026-11-18); `uninstall` does not delete it.

## Proposed Solution

Rust crate `tepochcalli` (workspace with the `obsidian-workspace/` payload embedded in the **same wheel** via `[tool.maturin] data = "wheel-data"`, §Amendment 2026-12-01). Installation model mirroring codice-opencode: the repo's `obsidian-workspace/` directory IS the `template/`: it is copied to the user-chosen vault path (merging, never overwriting user files), and then the runtime phases prepare `.tepochcalli/`.

## Detailed Design

> **Historical (pre-2026-12-07):** the "8 phases F1–F8", the auto-GC swap and `--keep-previous` describe the previous contract, replaced by the **I/U/C/D/R stages** (§Amendment 2026-12-07; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../docs/adr/adr-024-update-backup-merge.md)).
> Kept as context; **not a current contract** (2026-12-09 erratum).

### Phases (atomic, with compensation)

> *F1–F8 diagram retired in beta.18 as redundant with the following table and with §Amendment 2026-12-07; the complete history lives in [spec-installer-historial.md](spec-installer-historial.md).*

Note D7: the "Embedding provider" step (phase 6) goes **between** the venv sync (phase 5) and F7 for exits 1-4; F7 only writes `index-meta.json` (the harness builds the index) and exit 5 skips it (degraded checklist). A download/validation failure in phase 6 **does not abort**: fallback to exit 5 (§Phases, row 6).

| # | Phase | Compensation on failure |
| --- | --- | --- |
| 1 | Detect prerequisites (Obsidian at standard paths per OS; `opencode` on PATH; memory/disk) | no changes; guidance on what to install |
| 2 | Select vault destination (new path or existing vault) | no changes |
| 3 | Copy payload (numbered folders, `.opencode/` with agents/commands/skills, vault `AGENTS.md`, base `opencode.json`, `00-resources/` with md+PDF samples) | delete what this run copied (marker `.tepochcalli/.install-intent`) |
| 4 | Download and verify (SHA-256) the `uv` binary; chmod and execution from the OS `state_dir()` (outside the vault); `.tepochcalli/bin/uv` = symlink on Unix; uv ensures managed CPython (the user does NOT need Python) | remove `bin/` from the vault and the state root and `.uv-stage` — never the state root (logs) |
| 5 | `uv venv .tepochcalli/venv` + `uv sync` from `pyproject.toml` (`cocoindex[lancedb,sentence-transformers,litellm]`, `markitdown[docx,pptx,xlsx,xls,pdf]` — ADR-011) | `rm -rf venv/` |
| 6 | **"Embedding provider"** step (D7.1/ADR-007 menu) with hardware-transparency rows (D8.1) and host-detection badges (D8.2): exit 1 catalog row with no preselection (e.g. `paraphrase-multilingual-MiniLM-L12-v2`, ~470MB to `models/`), exit 2 `BAAI/bge-m3` / `all-MiniLM-L6-v2` presets from `presets.toml` with estimated weight and GPU detection (warning, not blocking), exit 3 free HuggingFace ID after the **test-embed** gate (optional `HF_TOKEN` for gated), exit 4 LiteLLM API with key in `.tepochcalli/tepochcalli.toml` (gitignored), exit 5 "Set up later" | a download/validation failure **does not abort**: `rm -rf models/` partial + fallback to exit 5 (complete installation in `degraded` state) |
| 7 | Write `.tepochcalli/db/index-meta.json` with F6's `{model, dims}` (temp+rename; **skipped on exit 5**). **Does not index**: the harness does it with `index_refresh` | delete the sidecar and its `.tmp` |
| 8 | Merge `mcp.servers` into `opencode.json` (see below) and verify in Rust the MCP startup artifacts (no Python process) | restore `opencode.json`'s bytes in memory (ADR-022: no `.bak`) |

* Phase 1 cannot be "undone"; phases 3-8 create only their own artifacts → compensation is purely file-based under this run's runtime/payload paths. `.obsidian/` and prior user files are never touched (the payload merge skips existing files except managed templates).
* If phase 8 detects a previous `tepochcalli-rag` entry, it validates it (command points at the current venv) and rewrites it only if it differs, preserving the user's other servers **and the `environment` keys it does not manage**: it only imposes `TEPOCHCALLI_ROOT`, so `INDEXER_DIR` and `TEPOCHCALLI_TOP_K` (declared in the payload) survive reinstalling.
* **Initial content of `00-resources/` (D22):** phase 3 creates `00-resources/` with the exact case the flow indexes and leaves 2 placeholders — 1 `.md` and 1 valid `.pdf` parseable by markitdown — so the first `index_refresh` has material.
* **Model materialization (T6/D59, ADR-011):** F6 does not download from Rust (D25). It invokes the flow CLI `python -m tepochcalli_flow embed-check --model <id> --revision <sha>`: that command downloads with the pinned revision (from `presets.toml`, or the `sha` the HF API returns for a free id) and materializes the stable `<models>/<slug>@<sha>/` directory (`slug` = id with `/`→`__`). After the gate, the wizard **verifies** the directory exists and is non-empty **before** writing `[embedding]` (`provider`, `model`, `revision`, `device`); otherwise F6 fails and compensates to exit 5. `rag_status.embedder.model` keeps reporting the **id**. With no known SHA (API down) verification accepts any non-empty `<slug>@*` — `shortcut:` with a possible false positive if an old snapshot of the same model coexists.
* **Provider rollback semantics (D7.1):** if phase 6's download or test-embed gate fails after the retry, the wizard **falls to exit 5 instead of aborting**: the vault installs COMPLETE (all other wizard phases run), F7 does not write `index-meta.json`, RAG stays `degraded`, and the wizard shows the final re-entry checklist without writing half-config.

### Hardware transparency and host detection in the embedder step (D8.1-D8.3/ADR-008)

#### D8.1 — Requirement rows visible BEFORE selecting (zero-surprises NFR)

Each "Embedding provider" menu row —presets and free HuggingFace IDs— shows pre-choice `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status`, each number with provenance (`medido`/`estimado`/`declarado`), never an estimate as a promise. Sources, the `params × 4 bytes × 1.3` formula and metadata: specs/spec-embeddings.md §Three sources of truth; peak RSS is sampled at the test-embed gate for EVERY local path.

#### D8.2 — Host-detection sequence (on entering the step)

1. **Base probe:** total RAM + free disk via the `sysinfo` crate.
2. **GPU probe (optional):** `nvidia-smi`/`rocm-smi` probe on PATH; silent absence = no GPU, **not an error**.
3. **Per-option badge computation**, ratio = `rec_ram_gb` / available RAM:

| Badge | Criterion (testable) |
| --- | --- |
| `recommended` | the option fits with ≥50% margin (ratio ≤ 2/3 of available RAM) |
| `viable` | fits, with low margin |
| `no recomendado` | the estimated requirement exceeds available RAM, **or** `gpu_recommended` && no GPU detected |

   Canonical row for tests (4 GB host): MiniLM row (≈0.5 GB disk, ~0.9 GB est. RAM) with a badge computed by weight+hardware, no preselection; `BAAI/bge-m3` `no recomendado` (≈2.3 GB disk, ~2.9 GB est. RAM).
4. **Fallback:** if the probe fails (unreadable `/proc`, exotic platform) → `presets.toml` declared values, **with no verdict badge**, and installation continues — never a crash.

#### D8.3 — Warn, never block (locked)

The `no recomendado` badge is a warning; selection remains possible (quantization, "I know what I'm doing", tomorrow's bigger machine). It is not re-regulated: the existing row of specs/spec-embeddings.md's edge-case matrix applies ("Insufficient GPU for `BAAI/bge-m3` → warning, not blocking").

### Atomic model swap without reinstalling (D8.4/ADR-008)

> **Historical 2026-12-09:** this section's auto-GC and `--keep-previous` are no longer a
> contract; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) retires them (models
> accumulate; explicit deletion = stage D2 or Remove, §Amendment 2026-12-07). Kept as context.

State sequence of `uvx tepochcalli config embedder` when the vault already has an active embedder
(user-facing answer to "I changed my mind / chose wrong"):

1. **Show current state:** model, dims, index rows, db size (local read with `rag_status` shape).
2. **Choose a new embedder:** the same D7.1 menu with D8.1 transparency and D8.2 badges.
3. **Explicit re-index warning:** full re-index required (LanceDB cannot mix dimensions — ADR-006 §6 consequence); estimated time from the current index size; requires `--confirm` (historical D7.4 contract; the current remedy is the MCP tool `index_refresh()`, which rebuilds on mismatch — there is no wizard reindex subcommand).
4. **Download + test-embed gate** of the new model (measured RSS recorded) **→ re-index** with the new embedder. **Invariant: the old index stays intact and servable throughout the process** — CocoIndex's managed target builds new rows; the old table is **not deleted until success**.
5. **Success → atomic switch** of `config.model` + metadata; **then** (and only then) the old model's cache is deleted from `models/` (auto-GC). The `--keep-previous` flag disables deletion.
6. **Failure at any step → rollback:** config, old index and old model stay intact (zero state change); the vault never ends up half-configured. Throughout the flow, `search` only degrades for new-file indexing, **never for reads of the existing index**.

### MCP block merge/validation (phase 8, expected result)

```jsonc
{ "mcp": { "servers": {
    "tepochcalli-rag": {
      "type": "local",
      "command": [".tepochcalli/venv/bin/python", "-P", "-m", "tepochcalli_mcp"],
      "cwd": ".",
      "environment": { "TEPOCHCALLI_ROOT": ".", "MODEL_DIR": ".tepochcalli/models" },
      "disabled": false
    }
} } }
```

The sole managed entry is `tepochcalli-rag` (D19): phase 8 **does not register `mcp.servers.markitdown`** — Markdown conversion is **in-process** via `add_source` (`markitdown` library, not a standalone server), retired from the payload in `ee26073` and reinforced by `tests/unit/test_opencode_payload_registration.py` (`MANAGED_KEYS`). If the user's vault carries a previous `markitdown` entry, phase 8 deletes it. **Amendment beta.13 (2026-12-10):** the managed shape gains `"protocol": "legacy"` after `cwd` (the snippet above remains as history); the merge still touches only `tepochcalli-rag` — see [`spec-mcp-server` §Amendment 2026-12-10](spec-mcp-server.md).

The MCP command is **generated per OS** (D20): `.tepochcalli/venv/bin/python` on POSIX and `.tepochcalli/venv/Scripts/python.exe` on Windows, with `-P -m tepochcalli_mcp` in both cases (D17: `python -m` shape, never a console script; `-P` keeps the vault cwd off `sys.path`).

(Canonical snippet and justification of venv instead of `uvx`: spec-markitdown §config.)

### TUI (D23)

The wizard uses a line-based TUI with `dialoguer` (`Select` with preselected default, `Input` for text, `Confirm` for confirmations) — not full-screen `ratatui`. The TUI is **never** used without a TTY: `--non-interactive` mode is mandatory in CI and fails with a typed error if an answer is missing.

### Flags

* `--offline`: skips phases requiring network (model/wheels — the payload travels in the wheel, §Amendment 2026-12-01): requires a prior cache (`models/`, uv cache). Rule D7.3: `--offline` is valid only if cached `models/` **or** an external API config exists; if what is needed is missing, clean failure with `E_OFFLINE_NO_CACHE` naming what must be downloaded.
* `--skip-model`: non-interactively equivalent to embedder-menu exit 5 ("Set up later"): the vault installs COMPLETE (all other wizard phases run), F7 does not write `index-meta.json`, RAG stays `degraded`, and the wizard shows the final re-entry checklist without writing half-config. `search` will answer `E_NO_EMBEDDER` until re-entry completes.
* (suggested v2) `--vault <path>`, `--non-interactive` for CI.

### Re-entry and post-installation CLI surface (D7.4/ADR-007)

* `uvx tepochcalli config embedder` — reopens the "Embedding provider" menu (D7.1) over an already installed vault; writes `[embedding]` to `.tepochcalli/tepochcalli.toml`, runs the test-embed gate for free IDs, and if there is an active embedder runs the complete D8.4 atomic-swap flow (§Atomic model swap; flags `--confirm`, `--keep-previous`). *(Historical 2026-12-09: ADR-023 retires the swap/auto-GC and `--keep-previous`; today `config` = Change C1–C3.)*
* With no reindexing subcommand: after a model swap, recovery is the MCP tool `index_refresh()` from the harness (rebuilds on mismatch); the wizard is only invoked as `uvx tepochcalli …`.
* `uvx tepochcalli install [--resume]` — atomic 8-phase run (above); `--resume` reuses valid artifacts. *(Historical 2026-12-09: today these are the Install I1–I5 stages, §Amendment 2026-12-07.)*
* `uvx tepochcalli remove --vault <path>` — canonical (`0.1.0-beta.7` **declared**, not published; no `uninstall`/`desinstall` alias); `ratatui`/`crossterm` retirement completed in S7, `dialoguer 0.12` + `indicatif` remain — see §Rollback / Monitoring.
* (P2, D8.4 nice-to-have) `uvx tepochcalli models list` / `uvx tepochcalli models prune` — `models/` cache hygiene after swaps: inventory with provenance (measured/declared) and orphan-model cleanup.
* Re-entry checklist (exit 5): `uvx tepochcalli config embedder` → provider + download/API → `index_refresh()` (or re-run `uvx tepochcalli install --resume`) → `search` smoke test. The wizard prints it when a degraded installation finishes.

### Versioning and release (D5/ADR-003; channel superseded by ADR-014)

* One-version rule: the binary and the payload share semver and travel in the same wheel
  (§Amendment 2026-12-01); the tag's `tepochcalli-workspace-<ver>.tar.gz` tarball remains as
  compatibility. The legacy-channel detail (cargo-dist/binstall) lives in §channel amendment
  2026-11-13 and §Amendment 2026-11-18; ADR-003/013/014 are the source.

### Failure UX

* Final red panel with: failed phase, `status:` (exit code or "killed by a signal"), `detail:` (stderr tail, 20 lines/4 KB), retry command (`uvx tepochcalli install --resume`) and the log path opened at startup (`$XDG_STATE_HOME/tepochcalli/install-<pid>.log` or the `%LOCALAPPDATA%` equivalent; the log does NOT live in the vault).
* Exit codes: 0 ok; 10-19 prerequisites; 20-29 network; 30-39 disk/permissions; 40+ internal engine failure.

## Alternatives Considered / Trade-offs

**bunx/npm** (adds Node/bun to the host, D5), **crates.io/cargo install** (Rust toolchain, ADR-003), **bash script + pip to the host** (no isolation or rollback) and **graphical installer** (cost with no CLI benefit) rejected. Pros: one command, zero Python prerequisites, atomic/resumable, portable vault. Cons: first start with internet, multi-platform CI and a large payload in the wheel.

## Testing Strategy

* Matrix + idempotency: clean VM per platform (Ubuntu latest, macOS arm64, Windows) — acceptance "clean VM → installed vault with one command incl. deps" (Phase 3 exit, docs/WORKFLOW.md); **Windows supported with pending verification** (§Amendment D-b). `install` twice → same state, zero duplicates in `opencode.json`/`00-resources/` (SPEC.md §Testing).
* Induced failure and `--offline` with/without caches → rollback, `.bak` intact and `E_OFFLINE_NO_CACHE`
  (detail in §Amendment 2026-11-20).
* Exit 5 (and `--skip-model`): COMPLETE installation with no phase 7 + degraded checklist + `search` → `E_NO_EMBEDDER` + `rag_status` → `degraded` with `fix_hint` (ADR-007). test-embed gate with a non-embedding HF ID → rejection in phase 6, no half-config, fallback to exit 5.
* D8.1/D8.2: 4 GB host fixture → `BAAI/bge-m3` row with a `no recomendado` badge but SELECTABLE; MiniLM row with computed badge, no preselection; every number shows a `medido`/`estimado`/`declarado` label.
* D8.4 atomic swap: during the re-index a `search` resolves against the old index (servable); after success the old model is not in `models/` (it is with `--keep-previous`); a download interrupted mid-swap → zero state change (old config/index/model byte-for-byte intact). *(Historical 2026-12-09: the swap/auto-GC and `--keep-previous` are no longer a contract; ADR-023.)*

## Security Considerations

* SHA-256 verification of PyPI wheels and legacy-channel assets; by default the
  payload is not downloaded: it travels inside the wheel (§Amendment 2026-12-01). Historical: `cargo
  binstall` and `curl | sh` with the inspection caveat (docs/SECURITY.md).
* The model is downloaded from HuggingFace; uv fetches wheels from PyPI — both provenances declared in SECURITY.
* The wizard only writes the exit-4 API key (LiteLLM) to `.tepochcalli/tepochcalli.toml` (per-file gitignored) — never to logs, `opencode.json` or outside the vault; `HF_TOKEN` lives only in the download-process environment (specs/spec-embeddings.md §HF_TOKEN).

## Rollback / Monitoring

* Remove: `uvx tepochcalli remove --vault <path>` deletes `.tepochcalli/` and leaves notes (user payload is not deleted); telemetry: none by default, local logs for support only.

## Open Questions

None pending. Resolved (D21): `--resume` **deduces from present artifacts + marker `.tepochcalli/.install-state`** — it does not store phase state in `bin/.install-state`; it reuses valid artifacts and resumes from the first incomplete phase.

## History of amendments (moved 2026-12-08)

The Accepted 2026-11-13…2026-12-04 (b10) amendments live intact in [spec-installer-historial.md](spec-installer-historial.md) (TD-82/TD-83 split, S3); the current contract starts at Amendment 2026-12-07.

## Amendment 2026-12-07 — Per-operation stages (ADR-023/ADR-024, Accepted 2026-12-07)

**Status: Accepted 2026-12-07** — **owner's FTR granted on 2026-12-07**. Decisions: [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) (stages, canonical `MODEL_DIR`, HF CLI download, leveled log) and [ADR-024](../docs/adr/adr-024-update-backup-merge.md) (Update backup and Install merge — partial replacement of ADR-022). Record: [wizard-etapas-instalacion](../docs/backlog/wizard-etapas-instalacion.md) §6 (D-014…D-020 and errata) and §7 (P1–P6). Normative UI: [wizard-cli-vistas](../docs/backlog/wizard-cli-vistas.md) (V-01…V-19 and its appflow). Channel `uvx`, UI/UX, exit codes and the MCP contract **do not change**; the 8 phases F1–F8 become **per-operation stages** (internal id, English label) in V-06/V-09/V-13/V-15/V-16.

**Preamble (unnumbered, per operation):** prerequisites + destination + **R-offline-1 preflight per operation** (probes PyPI/HuggingFace per what the operation needs; the V-14/V-11 `--dry-run` probe provides live evidence) — all **before the first write**; **V-05** confirms the action (leaving V-05 ⇒ exit **41**, vault byte-identical).

### 🟦 Install — I1–I5 (V-15 → V-19 → V-15 → V-17)

| Stage · UI label | What it materializes | Compensation if it fails/cancels | Target |
| --- | --- | --- | --- |
| **I1** `install-copy-payload` · "Copying workspace files…" | Payload tree union: the payload's managed files **win** on conflict in `.tepochcalli/` and `.opencode/`, user extras survive; `opencode.json` merge by `mcp.servers.tepochcalli-rag` key — **so `MODEL_DIR` is alive before I2** (D-015, default `.tepochcalli/models`); `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` and `.obsidian/` only if absent (P1); atomic staging (ADR-022); `.install-intent`/`.install-state` markers with stage ids | discard the staging and restore the snapshot bytes | <1 min |
| **I2** `install-download-model` · "Downloading embedding model…" | Skipped if "Set up later" (V-14) or API (V-12). Child `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude "onnx/*" --exclude "openvino/*" --exclude "openvino_model.*" --exclude "*.h5" --exclude "*.onnx" --exclude "*.msgpack" --local-dir <MODEL_DIR>/<slug>@<sha>` from `state_dir()` — the host's `uvx`, not I4's pinned `uv` (D-016; replaces ADR-020 §4.6's in-process download). After the child: verify the snapshot is present and non-empty. stderr tqdm feeds the bar; the `%` comes from `--dry-run` — with no network there is no `%` (R-offline-1 already probed) | `kill_group` of the child and purge of partials (never of the complete snapshot) | <10 min/GB |
| **I3** `install-write-config` · "Writing configuration…" | **Only** `.tepochcalli/tepochcalli.toml` (`600`, ADR-021) with `provider`/`model`/`revision`/`device` (+ `trust_remote_code` if there was a concession) and the `[chunking]` section with the documented defaults `max_chunk_size = 1536` / `overlap = 192` (BYTES, spec-rag-engine §Chunking) | delete the TOML written in this run (Install still has no own backup) | <10 s |
| **V-19** gate before I4 · "Dependencies" | Lists only the old→new delta from `.tepochcalli/uv.lock` (scan of `[[package]]` with no new TOML parser; beta.22: never the whole lock; fresh Install = all `NEW`; with no readable locks, generic text); `shortcut:` per-package sizes omitted, they enter if network is authorized. "No" or `Esc` ⇒ V-18 with the P2 exception; `--non-interactive` ⇒ implicit YES with WARN (P3); `--skip-model` does **not** skip it | no pending writes: V-18 compensates I1–I3 | <3 s |
| **I4** `install-create-venv` · "Creating virtual environment…" | Bootstrap sub-step of the pinned `uv` (SHA-256, `state_dir()` + vault symlink, ADR-017) + `uv venv` with idempotent `--clear` | remove `venv/` and `bin/` from the vault and the state root, never the state root (logs) | <30 s |
| **I5** `install-dependencies` · "Installing dependencies…" | `uv sync --frozen` + import check + `test-embed` gate, which **runs here** because it requires the venv's `sentence-transformers`, after the opt-in **V‑20 gate**: default `Saltar` (not answering = do not run), duration announced from the gate budget; `--non-interactive` skips it with the `gate omitted: non-interactive` milestone; skipping is **not** a failure (`dims: null` in the meta, verification runs anyway and V‑17 warns "unverified model"); Esc at V‑20 ⇒ V‑18 rollback. Gate failure if it runs: with CUDA `device` it asks whether to retry the gate on CPU ([ADR-027](../docs/adr/adr-027-torch-por-compute-capability.md) §6) — accepting persists `device = "cpu"` (I3's writer, provider/model intact) and completes with no re-download or re-sync; declining/Esc or a second failure ⇒ `stage_failed` (V‑18 rollback, exit 45, I2 snapshot kept, which survives accumulated in any case). Closes with `index-meta.json` `{model, dims, revision}` and the ex-F8 structural verification (Rust, no Python) | delete `venv/` and `index-meta.json`; I2 snapshot kept | <6 min (gate budget `embed-check`: 1800 s, `TEPOCHCALLI_GATE_TIMEOUT_SECS` override — on cold NTFS/fuseblk startup alone can exceed the former 900 s: cold import-check 175.3 s and ML imports 269.4 s measured in beta.11) |

* **Erratum 2026-12-09 (I2 `--exclude`):** the canonical command uses **a single** `--exclude` with a comma-separated list (`EXCLUDE_GLOBS` in `application/hf_cli.rs:32`; [ADR-023 §4.4](../docs/adr/adr-023-instalacion-por-etapas.md)); the I2 row's repeated `--exclude`s are the draft's historical shape.

* **V-18 Install rule (P2):** cancellation or failure in I4/I5 —and V-19's "No"— **keeps the complete `<slug>@<sha>` snapshot**; log and panel publish `Kept: embedding model <id>@<sha> — reused on next install` and only partials are purged (express exception to R-offline-3, where "documents" = notes, PDFs and user config). `--resume`: I2 done ⇔ materialized snapshot — no re-download (`hf` skips by etag; no byte-level resumption).

### 🟩 Update — U1–U5 (V-06 → V-19 → V-06 → V-17)

| Stage · UI label | What | Compensation | Target |
| --- | --- | --- | --- |
| **U1** `update-backup-configs` · "Backing up configurations…" | `tepochcalli.toml` + `opencode.json` to `.tepochcalli-backup-<UTC>/` at the vault root — **only path with backup** (ADR-024; Install and Remove still have none) | delete the backup if the operation never overwrites the configs | <10 s |
| **U2** `update-refresh-config` · "Refreshing configuration…" | TOML: managed refresh **preserving `[embedding]` and `api_key`** (P4) + bounded migration of the real TOML (ADR-031: rename `api_key_env`→`env_name_api_key`, a commented `[extraction]` block if missing and exact allowlist translation of Spanish wizard comment lines to English, ADR-033; never overwrites values or creates the file); `tepochcalli.toml.example` regenerates only if changed versus the installed version; `opencode.json` managed merge by key | restore the 2 configs from U1 | <30 s |
| **U3** `update-copy-payload` · "Copying workspace files…" | Only `.tepochcalli/`, `.opencode/` and `opencode.json`, per file, excluding `venv`/`db`/`models`/`bin`/`tepochcalli.toml`. **Invariant: `MODEL_DIR` stays outside the `rename`** — user models are kept. `AGENTS.md` and `.gitignore` out of scope, except the 2 gitignore lines if missing (P5, ADR-024) | restore the 2 configs from U1 and discard the staging | <1 min |
| **U4** `update-create-venv` · "Updating virtual environment…" | = I4 in update mode, after the V-19 gate with its twin `--confirm` and the already formatted delta; with total skip (beta.22) it neither asks nor recreates the venv | as I4 | <30 s |
| **U5** `update-install-deps` · "Updating dependencies…" | = I5 in update mode; decides by delta/flip/I5/`venv_ok` (beta.22), not by lock byte-diff | as I5 | <5 min |

* **V-18 Update:** restores the 2 configs **only** from U1's backup.

> **Errata 2026-12-09 (Update, against the code and ADR-023/ADR-024):**
>
> * **U2 label:** the current literal is `Updating configuration…` ([ADR-023:91](../docs/adr/adr-023-instalacion-por-etapas.md), `domain/phase.rs:95`); the row above says `Refreshing configuration…` (draft history).
> * **U1 backup:** the backup is **not deleted** if the operation never overwrites the configs; `rollback_update` restores and **keeps** the directory (ADR-024 §4.1: backups are not auto-purged, the user manages them). The U1 row's compensation is superseded.
> * **U3 granularity:** the code publishes **only `.opencode/` and `.tepochcalli/`** by `rename`; `opencode.json` is merged by key in **U2**, not U3 ("3 entries" = managed surface, not three `rename`s).
> * **Amendment 2026-12-17 (Accepted, beta.22 — [ADR-031](../docs/adr/adr-031-migracion-toml-en-update.md)) — real-TOML U2 migration:** rename `api_key_env`→`env_name_api_key` in `[embedding]` + commented `[extraction]` if missing (only if changed; atomic `600` write, U1 rollback if it fails). Conservative negatives (non-UTF-8, symlink, no `[embedding]`, duplicated sections/keys, unrecognized lines, `"""`/`'''`) ⇒ intact + value-less notice via `emit_log` and Update continues; up to date ⇒ silence. C3/D3 preserve `[extraction]` verbatim; Re-Install (I3) unchanged. **Comment lines (ADR-033):** whole-line exact allowlist only — a real-TOML line exactly equal to a known Spanish wizard `[chunking]`/`[extraction]` comment line is replaced by its English equivalent (template/long `[chunking]` mirrors included); values, keys, near-misses and arbitrary user comments (Spanish or not) stay byte-identical, `api_key` is never touched or logged, and the appended `[extraction]` block is already in English.
> * **Amendment 2026-12-29 (Phase 6.15 S5b — [ADR-024](../docs/adr/adr-024-update-backup-merge.md)) — payload `permissions` on Update:** during U3 the staged payload's top-level `permissions` replaces the vault's wholesale (payload wins; a missing key is added) — the U3-granularity erratum above stands for the raw publish, but the `permissions` key merge now happens with the staged file in U3; `mcp.servers.*` (still U2) and every other user key are untouched, and Install (I1) does not propagate `permissions`.

### 🟪 Change — C1–C3 · 🟥 Delete — D1–D3 · 🔴 Remove — R1–R4

| Stage | What | Target |
| --- | --- | --- |
| **C1** `change-list-models` | `MODEL_DIR` inventory with badge `update` (already exists) or `install` (not) — same format in all three listings | <3 s |
| **C2** `change-download-model` | `hf download` of the new id, or **update to HEAD** if already in `MODEL_DIR`; the HEAD SHA is resolved with `uvx --from "huggingface_hub==1.33.0" hf models info <id> --format json`. After download, opt-in **V‑20 gate** (local only): Skip ⇒ the new config applies **unverified** and the summary warns "unverified model"; Test ⇒ the gate runs before C3 and its failure aborts without applying. **Installed pick (2026-12-29):** a V-11 row for an installed materialized snapshot skips this download and the HEAD re-pin entirely — the row's sha is reused verbatim, no download, no network; a typed ID keeps the path above (§Amendment 2026-12-29) | <10 min/GB |
| **C3** `change-write-config` | `[embedding]` of the TOML, **preserving verbatim** an existing `[chunking]` section (user values and comments; if none, I3's 1536/192 default) **and unknown `[embedding]` keys** (`precision`, an existing `trust_remote_code`; only the managed provider/model/revision/device values change); **V-17 warns** "index stale until `index_refresh`" (D-019: no re-index in the wizard) and lists `MODEL_DIR` models with their ADR-036 preferred-format weight, labelled "Weights" (never the raw directory sum) | <10 s |
| **D1** `delete-list-models` | Inventory with badge `delete` on the target model | <3 s |
| **D2** `delete-model` | **sole model deletion outside Remove:** the active `<MODEL_DIR>/<slug>@<sha>` | <2 min/GB |
| **D3** `delete-clear-config` | Leaves the affected variables empty in the TOML (if the active one was API: `api_key` + model/provider id) | <10 s |
| **R1** `remove-list-models` | `MODEL_DIR` inventory with badge `delete` | <3 s |
| **R2** `remove-harness` | Deletes `.opencode/` and `opencode.json` | <10 s |
| **R3** `remove-models` | Deletes `MODEL_DIR` and its content | <2 min/GB |
| **R4** `remove-runtime` | Deletes `.tepochcalli/` and all its content | <5 min |

* **V-18 Remove (P6):** no restore — Remove deletes directly (ADR-022); cancellation leaves the staging and the menu detects the partial state and offers **"Finish removal"**.
* **Accumulation (D-015):** models accumulate; the D8.4 §5 swap auto-GC and `--keep-previous` become obsolete (delete = D2 or Remove).

### Naming retirement

* **F1–F8 and H5–H11 stop being used in live docs** — the I/U/C/D/R stages replace them as the contract.
  Previous *Accepted* texts and frozen histories (record in `CHANGELOG.md`, "Before" columns,
  snapshots) are **not rewritten**. The code domain moves from `Phase*` to `Stage*`: new TD in
  `docs/TECH_DEBT.md` (opened by the governance agent).

### Leveled log (D-018)

| Aspect | Rule |
| --- | --- |
| Dependencies | `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` — authorized by the owner on 2026-12-07 |
| Levels | `TRACE` per entry · `DEBUG` per-file decisions and child commands · `INFO` stage start/end with `elapsed_ms` · `WARN` degraded, gates and gates (V-19) · `ERROR` typed exit |
| File | **unified** `state_dir()/run-<pid>.log` — retires `install-<pid>.log` and the `install-<unix-secs>.log` fallback |
| Screen | trail = one line per event via `bar.println`, **no ring buffer**; the verb's banner line follows the ESC notice directly, with no log placeholder line |
| Precedence | `TEPOCHCALLI_LOG` > `RUST_LOG` > per-version default: `CARGO_PKG_VERSION` contains "beta" ⇒ `DEBUG` file + trail; stable ⇒ `INFO` file / `WARN` trail |
| Secrets | redaction of `hf_…`/`sk-…` in a single `MakeWriter` throat; child stderr passes through the same redaction |

### Required testing

* Renaming of the test gates (`int_architecture.rs` and the `e2e_*`) to the stage nomenclature.
* The "no remnants" assert **admits the snapshot kept** by P2: it is named in V-17, not a leak.
* `--resume` evaluated by I stages; no-network dry-run ⇒ no `%`; U1 creates the backup and U2 keeps
  `[embedding]`; Remove cancelled mid-way ⇒ "Finish removal" in the menu.
* The `grep` vetoing `journal`/`.bak` (ADR-022) **stays current**, now allowing
  `.tepochcalli-backup` on the Update path.

* **Links:** [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) ·
  [ADR-024](../docs/adr/adr-024-update-backup-merge.md) ·
  [record §6/§7](../docs/backlog/wizard-etapas-instalacion.md) ·
  [normative views](../docs/backlog/wizard-cli-vistas.md)

## Amendment 2026-12-08 — S3 Install I1–I5 (Phase 6.13)

**Status:** S3 documentation — implements §Amendment 2026-12-07 on Install (contract pinned there; here only the S3 report). No tag, Release, PyPI or push.

* **Enum/runner:** `domain/phase.rs` moves from F1–F8 to `Stage` I/U/C/D/R (ADR-023's EN UI literals); Install walks I1→I5.
* **I1/I2:** tree union with the payload winning + merge by key (`MODEL_DIR` alive before I2; stage markers); `hf download` (S2) with tqdm to the bar, skipped with "Set up later"/API. *shortcut:* coarse exclusion probe in I2.
* **I3/V-19/I4:** writes only `tepochcalli.toml` (`600`); *shortcut:* a prior `trust_remote_code` concession is not migrated without `--trust-remote-code`. Dependencies gate (scan with no new parser; No/Esc⇒V-18; `--non-interactive`⇒YES+WARN; `--skip-model` does not skip it) + `uv`/`venv` bootstrap.
* **I5:** `uv sync --frozen` + import check + `test-embed` gate (failure ⇒ `provider = none`/`degraded`, snapshot kept); closes with `index-meta.json` and ex-F8 structural verification.
* **Flags:** `--skip-model` skips I2+embedder; `--resume` per stage; legacy `.install-state` mapped to `Stage`; V-18 keeps the snapshot (`Kept: <id>@<sha>`).
* **S3 evidence:** 323 tests on `Stage`; `rust-ci`/`quality` green over `f279382`. Update/Remove/CUDA/log intact.

## Exceptions to the visual guide (2026-12-10)

The current visual guide is `docs/backlog/wizard-cli-vistas.md` (V-01…V-20); the 2026-12-10 corrector implements it **with these declared exceptions** (new texts in English, EN equivalent of the guide):

* **UI in English (contract):** all visible strings are in English
  (`KEYS_MENU`/`KEYS_OPERATION`, menu states, prompts, stages, summary).
  The guide is in Spanish; kept by owner's decision.
* **S4 bar with no faked percentage/ETA:** the progress line is
  `{stage} · {n}/{total} · elapsed {clock} · ETA {declared|—}`. There is never
  `{percent}` nor a computed ETA: with no declared estimate `ETA —` is painted.
* **V-19 by delta (beta.22):** the gate lists only old→new changes filtered by extra (ADR-026/027/028), never the whole lock; the guide asks for "all" (`:483`).
* **Torch extra by compute capability (ADR-027):** with a known probed CC
  5.0 ≤ CC <7.5 the sync uses `--extra cu126` (the `+cu130` wheel does not compile those
  archs); CC ≥7.5, unknown or <5.0 → `cu130`; no CUDA device → `cpu`. The
  CUDA rows of V-08/V-10 show the probed CC (and "cu126 wheel" under 7.5); the
  V-19 filter discriminates the forks by extra (torch suffix,
  `nvidia-*-cu12`/`-cu13`, `cuda-toolkit`/`cuda-bindings` version, `rocm-sdk-*` subtree
  since ADR-028). Absent from the guide.
* **GPU rows by vendor with badges and blocking (ADR-028):** the probe tests
  both tools (NVIDIA and AMD) with no early return; V-08/V-10 offer
  only the detected vendor's blocks, with a badge after the token
  (`CUDA [NVIDIA]`, `ROCm [AMD]`, `cuda:N [NVIDIA]`, `rocm:N [AMD]`) and the
  probed suffix (CC/cu126 on NVIDIA, `(gfx…, rocm7.14 wheel)` on AMD). The
  wrong vendor is announced `[Blocked option]` in the body (with the detected
  GPU and its CC/gfx) and **never** enters the `Select` options.
  AMD → `--extra rocm714` (TheRock `device-all`, Linux only; persists
  `device = "cuda"` via HIP). Absent from the guide.
* **V-04 all blocked except Exit:** with a future installed version only Exit stays enabled; the guide does not block Update (`:102,112`).
* **Forced exit at V-18:** a second SIGINT during compensation can terminate the process (130, ADR-019); the guide says "no ESC until finished" (`:580`).
* **Extra `cuda:N` row** at V-08/V-10/V-14 when there is a GPU (S7), absent from the guide.
* **"Configure later" goes through Accept + V-05** (the Appflow `:586` mandates it,
  not the `:443` "straight to V-15" note).
* **ESC at V-11 returns to the menu** (does not exit): the input marks "back" and the loop returns to V-01…V-04 writing nothing.
* **No log placeholder line in the operation views:** the guide reserves a line after the ESC notice for the trail; the current render does not paint it — the verb's banner line follows the ESC notice directly.
* **ESC at V-20 during Change:** paints the honest V-18 screen (no applied
  config changes; downloaded snapshot kept in
  `MODEL_DIR`) and aborts with 41 — there is no download compensation,
  which accumulates by design (D-015).

## Amendment beta.17 — contract freeze

**Status: freeze 2026-12-14** — decisions closed by the owner on 2026-12-14 (report
[../docs/diagnosis/fix07-beta16-field-report.md](../docs/diagnosis/fix07-beta16-field-report.md) §3/§6/§7).
It only freezes the API screen **V-12** and its probe; stages I/U/C/D/R, the V-01…V-20 visual guide and the
local `test-embed` gate stay intact. Contract of the `api_base` field and of the construction:
[spec-embeddings](spec-embeddings.md) §Amendment beta.17. The guide `docs/backlog/wizard-cli-vistas.md`
is someone else's work in progress and is **not touched** in this wave: this amendment is the contractual source
until that one picks it up.

### V-12 API: three free fields, no presets

* V-12 presents **three free fields**: base URL (optional), exact model ID (mandatory) and
  key (mandatory to save). **No** selectable **presets** from any provider. As
  help, **text examples** are allowed next to the field — e.g. ID `qwen3-embedding-8b` and
  Go base `https://opencode.ai/inference/go/openai/v1` — which prefill or preselect
  nothing (ADR-020's same "no preselection" rule).
* If the base stays empty, `api_base` is **not written** to the TOML: absence = previous
  behavior (LiteLLM derives by the id prefix). If filled, it is written as-is to
  `[embedding].api_base`; the saved `model` is the ID unrewritten (the
  `openai/<id>` normalization lives only in the embedder construction, spec-embeddings §Amendment beta.17).

### On-screen validations (correctable, never silent)

* **Base:** mandatory `https`, except `http` on loopback (`localhost`, `127.0.0.1`, `::1`); no
  userinfo, no query, no fragment and **no `/embeddings` suffix** (the base is the `…/v1` level;
  the suffix is added by the call). Invalid value ⇒ error in the field and no advance.
* **ID:** exactly as the endpoint expects it — no URL and with no user-supplied `openai/`
  prefix (it is only text help; the construction tolerates an already-present prefix without duplicating it).
  An ID containing **`://`** is rejected with the **"separate base and ID"** guidance (visible text in
  English, current UI contract): what looks like a URL goes to the base field, and the rest to the ID.

### V-20-style manual probe (1 call, only if the user asks)

* Explicit "Test model" (*Test model*) action: selecting it makes **exactly 1
  real call** to `(api_base, id, key)`. With no selection there is no call at all (nor an automatic
  gate nor retries).
* **Success** ⇒ measured dimensions and latency are shown. **Executed and failed** ⇒ classified
  cause with no key leaked (same table as the wire,
  [spec-mcp-server](spec-mcp-server.md) §Amendment beta.17) and **no configuration is written**:
  it returns to V-12 to correct. **Skipped** ⇒ saving is allowed with a visible "untested"
  notice next to the summary.
* The key never travels via **argv**: it reaches the probe process via an environment variable or a
  `600` file. This probe is the API analogue of V-20's local `test-embed` gate, without
  replacing it: local keeps testing by downloading and loading the model.

### Acceptance criteria of this freeze

* `external_config` with base ⇒ TOML with `api_base` + bare `model`; with no base ⇒ TOML with no
  `api_base` key (no change with respect to beta.16).
* ID with `://`, non-loopback `http` base, with userinfo/query/fragment or ending in
  `/embeddings` ⇒ rejected on screen before writing anything.
* Probe: call counter = 0 when skipped, = 1 when requested; failure ⇒ config intact.

## Amendment beta.18 — V-12 with no duplicated prompt and probe with progress

**Status: documentation freeze 2026-12-15** — owner's beta.17 field report
([../docs/diagnosis/fix08-beta17-field-report.md](../docs/diagnosis/fix08-beta17-field-report.md)).
Refines §Amendment beta.17 (V-12 and its probe) without touching stages I/U/C/D/R or the local gate.

### D-UI1 — V-12: one prompt per field, no duplication

* The screen now **NO LONGER** paints field labels or fake "▶️ Type…" lines. Body =
  files to touch + key notice (mode `600`/gitignored) only.
* Each field is asked **ONCE**, in base→ID→key order, with the single `dialoguer`
  prompt carrying label+example+help:
  1. `Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings)`
  2. `Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)`
  3. `API Key (not shown on screen)` secret (no-echo `input_secret` prompt).
* Retries on invalid input: repaint the screen with a static ⚠️ line (no echo of what was
  typed, never of the key) and re-ask the **SAME** prompt; Esc cancels via the port as today.

### D-UI2 — V-12 sanitization (capture)

* **Base:** current `validated_api_base` rules (https except loopback http, no
  userinfo/query/fragment/`/embeddings`, no whitespace/control, port 1..65535,
  trim + no trailing `/` when saving) — no contract change, only declared current.
* **Model ID:** trim; non-empty; no interior whitespace or control; no `://`;
  no quotes, backslash or backtick; does not start with `-`; length ≤512. (Deliberate
  denylist: each provider's exact free IDs, ADR-020.)
* **Key:** trim; non-empty; no control or interior whitespace after the trim; registered
  with `note_secrets` BEFORE the probe (current); no error message contains it.
* **Declared behavior change:** empty ID/key stops aborting silently:
  a re-ask loop with ⚠️ (Esc still exits). The hand-edited-TOML Python loader is
  NOT hardened further in beta.18 except on evidenced parity.

### D-PROBE — Manual probe with V-13-style progress

* The manual probe runs inside a V-13-style operation screen via
  `ui.run_stages` (clears the view, spinner+bar, "Testing embedded model" banner/stage,
  1 milestone): initial host-only log line `POST {host}/embeddings — 1 call` (bare host
  of the validated base; no key, no userinfo, no body).
* On leaving `run_stages`, the result panel (Embedding OK dims/latency, or a ⚠️ line
  by retained cause A11y-I1/I2) is repainted clean before Accept/Cancel. `Skip`/
  unavailable stay as today. On no-TTY, `run_stages` runs in plain text with no ANSI
  (current contract, untouched).

### Acceptance criteria of this amendment

* V-12's render contains no duplicated labels or "▶️ Type…"; D-UI1's three prompts appear
  once each, in base→ID→key order.
* Empty or invalid ID/key ⇒ ⚠️ with no echo and a re-ask of the same prompt; Esc exits via the
  current port. No error contains the key.
* Probe: during the single call there is visible progress on a TTY and the log line is
  host-only; on finishing, a clean panel before Accept/Cancel; failure ⇒ config intact.

## Amendment beta.20 — Preserved effective extra, honest V-19 and stage observability

**Status: amendment beta.20 (FZ-4)** — closes beta.19 §A field gap ([../docs/diagnosis/fix10-beta19-field-report.md](../docs/diagnosis/fix10-beta19-field-report.md) §A): an Update charged 392.9 s for a deferred `cu126 → cpu` flip no previous command had synced. Owner's decisions: Update preserves the effective `extra`/`device` and `config embedder` never syncs the `venv`.

### Preserved effective extra (marker + reuse in U5)

* The wizard persists the `extra` the last sync installed —marker under `.tepochcalli/` or derived from the `torch` present in the venv— behind the planning seam `installed_extra` (new module `installed_extra.rs`; `installer_venv.rs`, 1226 lines, does not grow) and **U5 REUSES it** instead of re-deriving it from the TOML/probe.
* It re-probes vendor/CC only on Install, on an explicit embedder change, or if the marker is missing/does not match the present `torch` (mitigation: a vault moved to another GPU). With an API provider (`device=None`) the `extra` stays the already-installed one and a deferred flip is never silently charged.

### V-19 gate: the flip is announced before being charged

* If the effective `extra` differs from the desired one, V-19 announces the flip **before** charging it ("`cu126 → cpu`: the environment is reinstalled" + qualitative cost); with no flip, current text. The cost stops being discovered at U5.

### `config embedder`: TOML + marker only, never venv sync

* `config embedder` only updates `tepochcalli.toml` + marker; it **NEVER** syncs the venv (owner's decision). Verifiable invariant: the only callers of `run_deps_sync` remain Install and U5 (current stage order).

### U4/U5 stage observability

* U4/U5 record per-stage `elapsed` in the wizard log (INFO start/finish, D-018), with no time change: the orphan 122.6 s beta.19-field U4 becomes attributable in future runs.

### `uv` 0.13.16 in a separate commit

* The `uv 0.12.9 → 0.13.16` bump goes in a **separate commit**, after the rest of S-pins, with re-verification of the `UV_PROJECT_ENVIRONMENT` quirk (removing it only on evidence); it is not mixed with the relock.

### Acceptance criteria

* Vault with a cu126 venv + API embedder with no device ⇒ Update with no embedder change = 0 torch uninstalls/installs; a decided flip ⇒ announced at V-19.

## Amendment beta.22 — V‑19 by delta; U5 no-op with no dependency changes

**Status: amendment beta.22 (Fix 1)** — specifies what the V‑19 gate lists and when U5 is a no-op, within ADR-023/ADR-024. No new ADR: the UI changes neither phase nor scope (U4/U5 remain the stages); the gate's content and U5's guard change.

* **Pure delta** (`application/deps_delta.rs`): old lock + `old_extra` captured before publishing at U3 versus the new lock, filtered by extra and collapsed by PEP 503 name (duplicate: the `+` suffix wins); excludes the editable root and the root's `[package.dev-dependencies]` dev roots. *shortcut:* dev-only transitives may stay in the delta. Ordered lines `name old -> new` | `name -> NEW` | `name old -> DELETE`; with no readable old lock or no reliable extra, everything is `NEW`; with no readable new lock, generic text.
* **V‑19:** header `(N)` with N = number of changes and only those lines — never the whole lock on Update; on a fresh Install everything is `NEW`; `--non-interactive` counts the delta in the WARN; the flip announcement is kept.
* **U4/U5 skip only if ALL:** empty delta with explicit `old_extra` == destination · `derived_from_venv` == destination · I4 and I5 done · `verify_installation` green before the sync (pure FS, no subprocess) · venv not recreated in this run. With skip: no question nor `uv sync`, `.venv` intact and INFO milestone `U4 dependencies unchanged: sync skipped`. If anything fails: delta screen and sync as until now.
* **U5 decides** with `!delta.is_empty() || force_sync || !is_phase_done(I5) || !venv_ok` instead of the lock's byte-diff (the root-version line alone no longer triggers the sync).

### beta.22 acceptance criteria

* beta.20→beta.21 (only the own root version changes): empty delta, no ~144-line list nor re-sync. A changed pin ⇒ one line and sync. A decided flip ⇒ announced at V‑19 before being charged.
* **TD-92 device-usable check:** Install I5 with a skipped V-20 gate still runs a cheap torch probe on a persisted `cuda*` device (failure ⇒ typed stage failure, or the same interactive CPU retry as a gate failure); `verify_installation` and both `config embedder` writers (C3, V-08) reject a local `cuda*` device over a CPU torch extra before persisting/succeeding, with the single remedy `uvx tepochcalli config embedder` choosing a compatible device — the real-GPU cu126/cu130/ROCm runs remain TD-92 field residuals.

## Amendment 2026-12-29 — V-11 installed snapshots, C3 preservation and honest display (Phase 6.15 S3)

**Status: contract text (owner seals 2026-12-29; implemented in Phase 6.15 S3b/S3c)** — [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) and [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) Amendment 2026-12-29 prevail at the points listed; stages, `MODEL_DIR` and NO_DEFAULT intact.

* **V-10/V-11:** V-10 is the execution-mode selector (CPU/CUDA/API), V-11 the HF ID / local-model screen. V-11 lists installed materialized snapshots as `<hf-id> @ <sha7> (<weight>) [(active)]`, plus "Type a new HuggingFace ID" and "Cancel"; picking a row reuses its sha verbatim — no download, no network, no HEAD re-pin (C2 skipped for that pick); a typed ID keeps the HEAD-pin/download path. No row is preselected (`NO_DEFAULT`).
* **C3:** rewrites `[embedding]` preserving unknown keys verbatim (`precision`, existing `trust_remote_code`), like `[chunking]`/`[extraction]` (C3 row above).
* **Display:** a snapshot's weight uses the ADR-036 preferred-format rule, labelled "Weights"; a persisted `cuda*` device with no NVIDIA GPU detected is annotated unavailable ("unavailable: no NVIDIA GPU detected", display only); `gpu_probe` distinguishes "tool absent" from "probe failed".
* **Post-close review (2026-12-29) — C3 and display:** same clarification as [spec-embeddings](spec-embeddings.md) §Amendment 2026-12-29 — one base managed key list (`provider`, `model`, `revision`, `device`, `api_key`, `api_base`, `last_probe_dims`, `last_probe_latency_ms`) plus per-destination keys: API also drops `env_name_api_key`, `api_version`, `trust_remote_code` (same-provider API→API Change too), local also drops `api_version`, `env_name_api_key` and `trust_remote_code` only with fresh consent (preserved otherwise). The `cuda*` unavailable note is emitted only when no probed GPU backs the device (probed NVIDIA or AMD/ROCm GPU — ROCm persists `device = "cuda"`, ADR-028 — yields no note); no GPU probed: `ToolAbsent` keeps "unavailable: no NVIDIA GPU detected" and `Failed` reports the GPU-probe-failed text of the hardware block, never "no NVIDIA GPU detected"; display only.
* **Post-close review (2026-12-29) — Update pre-warm and staged permissions:** the best-effort `compileall` pre-warm after U5 runs only when Update published something (`written > 0`; a no-op Update spawns nothing), with its success line through `emit_log` and its failures/skips through `emit_warn` (visible at the default `tepochcalli=warn`); under the `Updating permissions` stage, a staged payload `opencode.json` missing, unparseable or without `permissions` is skipped once via `emit_warn` leaving the vault file untouched, and when Update replaces the vault permissions array it warns naming the U1 backup (`.tepochcalli-backup-*`).

## References

* Fisherk2/codice-opencode (`template/` model → installation) · uv — <https://docs.astral.sh/uv/>
* cargo-dist — <https://opensource.axo.dev/cargo-dist/> · cargo-binstall — <https://github.com/cargo-bins/cargo-binstall> · SUPPORT (`pkg-url`) — <https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md>
* ADR-003 / ADR-004 / ADR-007 (embedder step + re-entry) / ADR-008 (hardware transparency + atomic swap) / ADR-013 (`cargo binstall` channel) / ADR-016 (offline resilience) / ADR-017 (filesystem-agnostic) / ADR-019-020-021 (Accepted 2026-12-01); docs/APPFLOW.md journeys d, e and f
