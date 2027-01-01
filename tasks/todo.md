# tasks/todo.md — beta.27 (Phase 6.15)

> **Phase:** 6.15 — beta.26 field fixes and 0.1.0 release prep (branch `release/v0.1.0`).
> **Plan:** [`tasks/plan.md`](plan.md) §3 (calpullis S1–S6) · **Source:**
> [`docs/diagnosis/fix18-beta26-field-observations.md`](../docs/diagnosis/fix18-beta26-field-observations.md).
> **Owner seals (2026-12-29):** scope = S1–S6 **+ the `rag_status` device signal** · `timeout.startup` and
> `timeout.catalog` = 180 000 ms · local-CUDA window **8** with down-shift 4/2/1 **and a GTX 1050
> measurement checkpoint** · assignment **by layer** · **no tag, no Release, no PyPI, no `just ci`**.
>
> **Standing rules:** Justfile-first (`just …`, never raw `uv`/`pytest`/`cargo`) · nothing in the
> background (`&`, `nohup`, `disown` forbidden) · atomic commits ≤ 72 columns with the
> `Co-Authored-By: Tlaloc <dev@fisherk2.com>` trailer (owner choice 2026-12-29) · an *Accepted* ADR is never re-edited
> (append `## Amendment 2026-12-29`) · documentation in English · never read/grep under `venv/`,
> `venv.bad/`, `db/`, `models/`, `crates/tepochcalli/target/`, `wheel-data/` · never access `.env` ·
> never stage `tepochcalli-rag.log` (gitignored) · **no push, no tag, no Release, no PyPI** ·
> `just ci`/`just coverage` only by explicit owner order.
>
> **Parallelism:** S1/S2 (Python) · S3/S4-Rust/S5-Rust (Rust) may run concurrently **except** on the
> payload `opencode.json` (S4a and S5a are serial there) and **except** for doc amendments, which are
> sequential per file (one `docs-writer` at a time). **S6 is strictly last.**

---

## CP-615-1 — Contract text first

- [x] **S1c** (`docs-writer`): `spec-mcp-server.md` (gate order, `E_INSUFFICIENT_VRAM` from the guard,
      `rag_status` signal) + `spec-model-lifecycle.md` note.
- [x] **S3a** (`docs-writer`): ADR-020 + ADR-023 appended `## Amendment 2026-12-29`; ADR-036 note;
      `spec-installer-wizard.md`; `spec-embeddings.md`; reconcile the V-10/V-11 headings in
      `docs/backlog/wizard-cli-vistas.md`.
- [x] **S5c** (`docs-writer`): refresh the permission counts (324 → the shipped length) in
      `spec-payload-permissions.md`, `spec-payload-agents.md`, `spec-payload-vault.md`, `SPEC.md`.
- [ ] **Gate:** `just md-lint` 0 issues · every touched doc under its CODE_STYLE band ·
      `docs/BACKLOG.md` untouched.

## CP-615-2 — Owner authorization (blocks every protected edit)

- [x] Owner seal for editing `obsidian-workspace/` (payload `opencode.json`, payload `.py`) —
      AGENTS.md requires explicit authorization. (Granted 2026-12-29, "Ejecuta plan PHASE 6.15".)
- [x] Owner seal for `CHANGELOG.md` and `CONTRIBUTING.md`. (Granted 2026-12-29.)
- [x] Owner seal for the `docs/backlog/` heading reconciliation (not the protected `docs/BACKLOG.md`).
      (Granted 2026-12-29.)

---

## S1 — MCP: gate order, typed device refusal, `rag_status` signal

- [x] **S1a** (`mcp-builder`): `_index_mismatch()` before `_guard_device()` in `_refresh_once`;
      no-mismatch device failure → `E_INSUFFICIENT_VRAM` + `cause=device_unavailable` + CPU hint;
      refused cause logged; `E_MODEL_INVALID` no longer covers device failures.
- [x] **S1b** (`python-pro`): parent-side "last refresh cause" state; `rag_status` precedence
      (device/all-fail → `degraded`); the "empty index ⇒ `matches: true`" example preserved;
      additive field only; **< 250 tokens**; no `torch` import in the status path.
- [x] **S1c** (`docs-writer`): the spec text of S1a/S1b (see CP-615-1).
- [x] **Tests:** mismatch + fake torch-without-CUDA takes the rebuild path (never `E_MODEL_INVALID`);
      no-mismatch device failure → `E_INSUFFICIENT_VRAM`; `rag_status` degraded after a device refusal;
      empty-but-healthy index stays `ok`; the beta.26 stubs still compile.
- [x] **Gate:** `just python-test-file swap_rebuild` · `just python-test-file mcp_tool_error` ·
      `just python-test-file rag_status` · `just python-typecheck` · `just quality`.

## S2 — Local-CUDA embedding batch resilience

- [x] **S2a** (`python-pro`): local-CUDA window **8** (API stays 64); OOM → `empty_cache()` → halve
      8→4→2→1 → retry → leaf 1 = `embed_failed` + `out_of_memory`; chunk order preserved;
      `max_inflight=1` for local; one call per chunk.
- [x] **S2b** (`python-pro`): `CUBLAS_STATUS_ALLOC_FAILED` classifies as `out_of_memory` (wire token
      unchanged); `embed_failed_cause` prefers a classified cause.
- [ ] **S2c** (`performance-benchmarker`): GTX 1050 measurement recorded — per-file outcome, elapsed
      per document, peak VRAM, window 8 vs 16; or the omne declared with the down-shift as guarantee.
      (DEFERRED by owner 2026-12-29, "available later" — residual recorded at phase close; window 8 unmeasured.)
- [x] **Tests:** down-shift + `empty_cache` + order; token classification; local vs API window and
      concurrency; wire `cause` round-trip; breaker unchanged.
- [x] **Gate:** `just python-test-file embed_batch` · `just python-test-file embed_breaker` ·
      `just python-test-file provider_cause` · `just python-typecheck` · `just quality`.

**CP-615-3 — GPU measurement** · the S2c record exists, or the omne is declared in writing. (Deferred by owner 2026-12-29; down-shift 8→4→2→1 is the guarantee until measured.)

## S3 — Wizard: snapshot selection, C3 keys, honest weight and probe

- [x] **S3a** (`docs-writer`): the ADR-020/023 amendments, the ADR-036 note, the two specs and the
      backlog reconciliation (see CP-615-1).
- [x] **S3b** (`rust-engineer`): V-11 lists the installed snapshots (`<hf-id> @ <sha7> (<weight>)
      [(active)]`); a picked row reuses the materialized sha verbatim — **no download, no network**;
      typed ID keeps the HEAD-pin; `NO_DEFAULT`; `ui_wizard.rs` does not grow (extract instead).
- [x] **S3c** (`rust-engineer`): C3 preserves unknown `[embedding]` keys (`precision`,
      `trust_remote_code`); weight = ADR-036 preferred-format rule, labelled "Weights"; persisted
      `cuda*` with no NVIDIA GPU annotated as unavailable; `gpu_probe` distinguishes "tool absent"
      from "probe failed".
- [x] **Tests:** `int_embedder_stages.rs` (snapshot pick spawns no download; TOML keys preserved) ·
      `int_embedder_menu.rs` (rows, NO_DEFAULT, annotation) · `int_architecture.rs`.
- [x] **Gate:** `just rust-ci` · `just md-lint`.

## S4 — The MCP survives the first OpenCode open

- [x] **S4a** (`rust-engineer`): managed entry `timeout.startup = 180000` + `timeout.catalog = 180000`
      (`execution = 3600000` intact); `merge_servers` imposes both; `int_phase_f8_mcp_merge.rs` pinned.
- [x] **S4b** (`python-pro`): one startup line (pid, version, monotonic); lazy `huggingface_hub` import
      in `model_store.py:54`; no model/torch preload at startup.
- [x] **S4c** (`rust-engineer`): best-effort `compileall` over `.tepochcalli/{mcp,flow}` after U5
      (`-P`, never importing torch); failure logged and ignored; outside the rollback compensation.
- [x] **Tests:** merge startup/catalog test · warm-`.pyc` test after an update ·
      `test_architecture.py` asserts no `huggingface_hub`/`torch`/`cocoindex`/`lancedb` on the MCP import.
- [x] **Gate:** `just rust-ci` · `just python-test-file architecture` · `just quality` ·
      `just md-lint`.

## S5 — Permissions hygiene and Update propagation

- [x] **S5a** (`python-pro`): 26 shadowed rules pruned **after** re-verifying each with the repo
      simulator; the intentional shell/read secret mirrors kept; `export PATH=[^$]*` fixed or removed
      (decision recorded); the detector extended to the global array + effective-policy-set probe; the
      asserted count updated in both tests.
- [x] **S5b** (`rust-engineer`): Update merges the payload's `permissions` (payload wins);
      `mcp.servers.*` and the user's own keys untouched; ADR-024 appended amendment.
- [x] **S5c** (`docs-writer`): the counts (see CP-615-1). (Rechecked 2026-12-29 post-prune: 298 current-state in all 4 files.)
- [x] **Tests:** dead-rule shape check · shadow detector over the global array · `e2e_update.rs`
      (old vault ⇒ `permissions` refreshed).
- [x] **Gate:** `just python-test-file payload_permissions` ·
      `just python-test-file opencode_payload_registration` · `just rust-ci` · `just quality` ·
      `just md-lint`.

## S6 — Unified `0.1.0` CHANGELOG and version bump (last)

- [x] **S6a** (`docs-writer`): one curated `## [0.1.0] - 2026-12-29` section (Keep a Changelog
      categories, ≤ ~150 lines); `[Unreleased]` + the 26 beta sections dropped with a one-line pointer
      to git history / PyPI; the guard pattern `^## \[0.1.0\]` present.
- [x] **S6b** (`rust-engineer`): `0.1.0` in `Cargo.toml`, `Cargo.lock` (`just rust-lock-refresh`),
      payload `pyproject.toml`, payload `uv.lock` (`just payload-lock`), `THIRD-PARTY.md`
      (`just third-party`), `CONTRIBUTING.md:3`, `SPEC.md`, `Justfile:385-386`; the 4 Rust test literals
      swept. **No tag, no Release, no PyPI.**
- [x] **Tests:** `just payload-lock-check` · `int_version_consistency` (via `just rust-ci`) ·
      `just md-lint`.

**CP-615-5 — Version consistency** · `just payload-lock-check` green · `int_version_consistency`
green · no stray `0.1.0-beta.26` outside the git history.

---

## CP-615-6 — Phase close

- [x] `just quality` · `just rust-ci` · `just md-lint` green. (Close 2026-12-29: 1272 passed; 854 passed/0 failed; 0 issues.)
- [x] One version truth (`0.1.0`) across Cargo, the payload, the locks and the docs.
- [x] One curated `## [0.1.0]` CHANGELOG section.
- [x] The diagnosis carries the field artefacts (GPU measurement or the declared omne). (S2c deferred by owner: omne recorded in diagnosis execution note; no measurement claimed.)
- [x] No tag, no Release, no PyPI, no push.
- [x] Review: `code-reviewer` over the phase diff (correctness, readability, architecture, security,
      tests) — verdict REQUEST CHANGES; 1 Important (C3 cross-provider) + D-4 gating fixed (`b91e736`, `2b86801`); gates re-run green after fixes.
- [ ] **Declared residual:** `just ci` is mandatory once before the future contractual
      `tepochcalli-v0.1.0` tag (`CONTRIBUTING.md` §3.3) — not run in this phase.
- [x] Atomic commits (one logical decision each) on `release/v0.1.0`; the tree left clean and ready
      for an explicit release order.
