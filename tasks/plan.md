# tasks/plan.md — beta.27 (Phase 6.15)

> **Phase:** 6.15 — beta.26 field fixes and 0.1.0 release prep (branch `release/v0.1.0`).
> **Source of truth:** [`docs/diagnosis/fix18-beta26-field-observations.md`](../docs/diagnosis/fix18-beta26-field-observations.md)
> (455 lines) · phase row **6.15** in [`docs/WORKFLOW.md`](../docs/WORKFLOW.md) §1 (L30), pending row §2 (L97)
> and the slice table §2 (L101–L110).
>
> **Owner seals (2026-12-29, this session):** (1) scope = **S1–S6 plus the `rag_status` device signal**
> (Item 2 optional step 3 promoted into scope); (2) the managed MCP entry fixes **`timeout.startup` and
> `timeout.catalog` = 180 000 ms** (`execution` untouched); (3) local-CUDA window **8** with down-shift
> 4/2/1 **and a measurement checkpoint on the GTX 1050**; (4) assignment **by layer** (Python / Rust /
> docs / review); (5) **no tag, no Release, no PyPI, no `just ci`** in this phase.
>
> This plan does **not** authorise execution: it decomposes, orders and verifies. The executable list
> lives in [`tasks/todo.md`](todo.md).

---

## §0 — Verified data (reconnaissance of 2026-12-29, read-only)

| Fact | Source (verified) | Consequence in this plan |
| --- | --- | --- |
| `_refresh_once` calls `_guard_device(config)` **before** `_index_mismatch()` | `mcp/tepochcalli_mcp/server.py:384-385` (guards at `:285-300`, mismatch at `:303-320`) | S1a inverts the order; a mismatch must reach the ADR-034 rebuild child |
| `EmbedderModelError` → `errors.model_invalid(...)` ⇒ `E_MODEL_INVALID` ("not materializable… run `index_refresh()`") | `mcp/tepochcalli_mcp/tools/index_refresh.py:97-101`; `errors.py:70-74` (`FIX_MODEL_INVALID`), `errors.py:305-322` | S1a stops using `E_MODEL_INVALID` for device failures |
| The child already classifies a device failure as VRAM | `flow/tepochcalli_flow/vram.py:228-268`; `errors.py:98-102` (`FIX_INSUFFICIENT_VRAM` names `device = "cpu"`) | S1a reuses `E_INSUFFICIENT_VRAM` + `cause=device_unavailable`; **no new `E_*` code** |
| `rag_status` reads `ok` when `models ⊆ {configured}`; an empty index matches vacuously | `mcp/tepochcalli_mcp/tools/rag_status.py:185-197` and the docstring at `:26-29` | S1b adds a device/all-fail signal **without** breaking the literal "rows 0 ⇒ matches true" example |
| The parent knows the child's closed cause vocabulary | `mcp/tepochcalli_mcp/refresh_child.py:74` (`_first_embed_failed_cause`), `:88` (`_child_cause_token`), `:103` (`_parse_child_vram_refusal`), `:465` (`_is_device_unsupported`) | S1b reuses the observed cause instead of a live `torch` probe (no heavy import inside a status tool) |
| Write path batches **64** chunks for every provider, `asyncio.gather` windows, no down-shift, no `empty_cache` | `flow/tepochcalli_flow/embed_batch.py:19` (`EMBED_BATCH_SIZE`), `:26-46` (`embed_texts`), `:35-41` (gather) | S2a introduces the local-CUDA window 8 + adaptive down-shift |
| Up to **4** documents in flight | `flow/tepochcalli_flow/app_chunks.py:529` (`max_inflight` default), docstring `:277-278` | S2a sets `max_inflight=1` for the local path |
| `CUBLAS_STATUS_ALLOC_FAILED` is unclassified ⇒ `cause=null` | `flow/tepochcalli_flow/config.py:448` (`_OOM_CLASS_NAMES`), `:456` (`OOM_MESSAGE_TOKENS`), `:482-496` (`_local_resource_token`), `:499+` (`provider_cause_token`) | S2b adds the token; the **wire** token stays `out_of_memory` |
| The first logged `embed_failed` line may be the unclassified one | `mcp/tepochcalli_mcp/refresh_child.py:74-77, 394-398` | S2b makes `embed_failed_cause` prefer a classified cause |
| The op's own batcher is 64 and its down-shift is composition-driven | `embed_batch.py` docstring (`ops/litellm.py:530`, `ops/sentence_transformers.py:122`); CocoIndex `RetryWithSmallerBatch` semantics (external resource §4) | S2a controls the **window** (concurrency into the batcher); a device OOM is not a composition error |
| The VRAM preflight is load-viability, not batch budget (it passed in the field) | `flow/tepochcalli_flow/vram.py:110-172` (preferred-format weights), ADR-035/036 | S2 keeps the preflight untouched (D-5) |
| The wizard UI is faithful to ADR-020/023; the menu offers no model rows | ADR-020 `:414,424,430`; ADR-023 `:90-92`; `crates/tepochcalli/src/adapters/ui_wizard.rs:41` (V-10 = CPU/CUDA/API), `:557-589` (`ask_mode`) | S3a amends the contract (append-only) before S3b implements the rows |
| `docs/backlog/wizard-cli-vistas.md` titles V-10/V-11 the other way round | `docs/backlog/wizard-cli-vistas.md:222` ("Change model - V-10", body = execution selector) vs `:251` ("CPU/CUDA - V-11", body = HF-ID prompt) | S3a reconciles the headings (the code is the truth) |
| C3 rebuilds `[embedding]` and loses unknown keys | `crates/tepochcalli/src/application/embedder_stages.rs:394-460`; `embedder_config.rs:125-142` | S3c preserves `precision` / `trust_remote_code` verbatim |
| The weight shown is the raw directory sum | `embedder_snapshots.rs:29-51` (`dir_bytes`), `:75-80` (`format_gb`); `ui_wizard.rs:213-227` (`model_fields_block`) | S3c switches to the ADR-036 preferred-format weight (parity with `vram.py:110-172`) |
| The GPU probe only looks for `nvidia-smi`/`rocm-smi` in `PATH` and conflates absent with failed | `crates/tepochcalli/src/adapters/host.rs:204-234`; `src/ports/ui.rs:122-124` | S3c distinguishes "tool absent" from "probe failed" and annotates the persisted `cuda` |
| The managed entry sets only `timeout.execution`; the merge preserves sibling `timeout` subkeys | `obsidian-workspace/opencode.json:121-123`; `crates/tepochcalli/src/application/phase8.rs:171-204` (`merge_servers`); `crates/tepochcalli/tests/int_phase_f8_mcp_merge.rs:392,414` | S4a adds `startup` + `catalog` (execution intact) and pins the merge |
| The host default is **30 s** for `startup` **and** for `catalog`; `execution` defaults to 12 h | OpenCode `packages/core/src/mcp/client.ts` (`DEFAULT_STARTUP_TIMEOUT = 30_000`, `DEFAULT_CATALOG_TIMEOUT = 30_000`, `DEFAULT_EXECUTION_TIMEOUT = 12 h`), schema `packages/schema/src/mcp.ts` (`TimeoutConfig`: startup/catalog/execution) | S4a fixes **both** 30 s defaults to 180 000 ms |
| `huggingface_hub` is imported at module scope, pulling it into the MCP boot | `flow/tepochcalli_flow/model_store.py:54` (reached from `mcp/tepochcalli_mcp/embedder.py:58`) | S4b makes the import lazy |
| No startup line exists in the MCP log | `mcp/tepochcalli_mcp/__main__.py:82` (warning), `:95` (clean exit) | S4b adds one startup line (pid, version, monotonic) |
| Update publishes 17 changed payload `.py` files with cold `.pyc`; no pre-warm | `crates/tepochcalli/src/application/update.rs:40-59` (publish scopes) | S4c adds a best-effort `compileall` after U5 |
| The global `permissions` array holds 324 rules: 0 duplicates, 0 contradictions, **26 shadowed** denies, 1 dead by glob shape | `obsidian-workspace/opencode.json` (`permissions`, global array); `tests/unit/test_payload_permissions.py:148-166` (simulator), `:273-281` (detector, inline blocks only) | S5a prunes to 298 after re-verifying each rule, fixes entry 242, extends the detector |
| Update never refreshes `permissions` | `update.rs:44-49` (scopes), `:302-305` (`refresh_managed_config`); `phase8.rs::merge_servers`; `staging.rs:270-276`; ADR-024 §4.1–4.2 | S5b merges `permissions` (payload wins) + ADR-024 amendment |
| Stale counts in the docs | `spec-payload-permissions.md:442,486` (323); `spec-payload-agents.md:465`, `spec-payload-vault.md:308,365`, `SPEC.md:123,139,146` (313) | S5c refreshes every count |
| `CHANGELOG.md` = 1 289 lines: `[Unreleased]` + 26 beta sections + footer | `CHANGELOG.md:8-20`, `:21-1266`, `:1269-1289` | S6a curates one `## [0.1.0]` section |
| The release guards require `tag == Cargo.toml == "## [version]"` | `.github/workflows/release.yml:50-56`, `publish.yml:48-53`, notes extraction `release.yml:134-138`; `scripts/pypi-publish-beta.sh:12-16` (prerelease-only regex) | S6b bumps the version to `0.1.0`; **no tag/publish in this phase** |
| Version truth lives in 8 places | `crates/tepochcalli/Cargo.toml:3`, `Cargo.lock:1010`, `obsidian-workspace/.tepochcalli/pyproject.toml:5`, payload `uv.lock:4628` (`0.1.0b26`), `THIRD-PARTY.md:111`, `CONTRIBUTING.md:3`, `Justfile:385-386`, `SPEC.md` | S6b sweeps all of them + the 4 Rust test literals |
| The relevant `just` recipes | `Justfile`: `rust-lock-refresh:291`, `payload-lock:294`, `payload-lock-check:298`, `third-party:485`, `quality:512`, `md-lint:466`, `mermaid-check:471`, `ci:529` | Gates are the recipes, never raw `uv`/`cargo`/`pytest` |
| The version consistency gate | `crates/tepochcalli/tests/int_version_consistency.rs` (compares `CARGO_PKG_VERSION` with the payload `pyproject.toml`) | S6b acceptance |
| Open technical debt carried into the phase | `docs/TECH_DEBT.md` TD-92 (GPU smoke), TD-106 (criterion-2 cold start), TD-107 (child cancellation), TD-108 (beta.26 residuals) | Explicitly out of scope (§6) |

---

## §1 — Plan decisions (frozen by this plan, not by a subagent)

- **D-1 — Contract first.** Where a contract changes (S1 wire/table, S3 wizard menu, S5 Update scope),
  the spec/ADR text lands **before** the code that depends on it. Accepted ADRs are never re-edited:
  amendments are appended as `## Amendment 2026-12-29`.
- **D-2 — The wire stays stable.** S1 and S2 introduce **no new `E_*` code and no new cause token**:
  the device refusal reuses `E_INSUFFICIENT_VRAM` with `cause=device_unavailable`, and the CUBLAS
  failure reuses the closed token `out_of_memory`. `E_MODEL_INVALID` keeps its meaning
  ("not an embedding model / corrupted snapshot").
- **D-3 — The `rag_status` device signal is *observed*, not *probed*.** The status tool must not import
  `torch` (multi-second cold cost on the field host) nor change the "empty index ⇒
  `model_matches_config: true`" literal example. The signal comes from the **last observed refresh
  outcome** (closed cause vocabulary) held in a small parent-side state; the all-fail case is detected
  by that recorded cause, never by the row count alone. The serialized payload must stay under the
  `RAG_STATUS_TOKEN_CEILING` (250, ADR-030) — measure before/after.
- **D-4 — Local-CUDA window 8 with an adaptive down-shift.** `provider=local` + `device=cuda*` ⇒
  window 8 and `max_inflight=1`; on a device OOM ⇒ `torch.cuda.empty_cache()` ⇒ halve the window
  (8→4→2→1) ⇒ retry the window ⇒ at leaf 1 the file fails with `embed_failed` + `out_of_memory`.
  The API path keeps window 64 and its current concurrency. Chunk order and the one-call-per-chunk
  token/cost invariant are preserved.
- **D-5 — The VRAM preflight stays.** It measures load viability, not batch budget; removing it would
  contradict ADR-035 §4.3 / ADR-036 §4.2 and would need a new ADR. No retune in this phase.
- **D-6 — The wizard may reuse a materialized snapshot.** V-11 offers the installed snapshots
  (`<hf-id> @ <sha7> (<weight>) [(active)]`, "Type a new HuggingFace ID", "Cancel"); a chosen row reuses
  the materialized sha **verbatim** with zero download (offline-safe). A typed ID keeps the HEAD-pin
  path. `NO_DEFAULT` stays: no row is pre-selected.
- **D-7 — C3 preserves unknown `[embedding]` keys** (`precision`, an existing `trust_remote_code`),
  exactly as `[chunking]`/`[extraction]` are preserved.
- **D-8 — The managed MCP entry carries `timeout.startup` and `timeout.catalog` = 180 000 ms**
  (`execution` = 3 600 000 ms untouched), and the wizard merge **imposes** both keys. The startup
  pre-warm is best-effort and sits **outside** the rollback compensation; no model/torch preload at
  startup (beta.16 F5.4's rejection stands).
- **D-9 — Permissions hygiene is behaviour-neutral.** Only rules proven shadowed under the repo's own
  glob simulator are removed; the intentional shell/read secret mirrors stay. Update then merges the
  payload's `permissions` array (payload wins) while every other `opencode.json` key stays untouched.
- **D-10 — `0.1.0` is prepared, not shipped.** The version truth becomes `0.1.0` and the CHANGELOG one
  curated section. **No tag, no Release, no PyPI**; the contractual `tepochcalli-v0.1.0` +
  `release.yml` path and the mandatory `just ci` (CONTRIBUTING §3.3) belong to a later, explicit order.

---

## §2 — Dependency graph and execution order

```mermaid
graph TD
    S1["S1 MCP gate order + typed device + rag_status signal"] --> S2["S2 local-CUDA window 8 + OOM classification"]
    S1 --> S4["S4 MCP startup timeout + pre-warm"]
    S2 --> S6["S6 CHANGELOG 0.1.0 + version bump"]
    S3["S3 wizard V-11 + C3 keys + honest weight"] --> S6
    S4 --> S6
    S5["S5 permissions prune + Update merge"] --> S6
    S6 --> DONE["Phase gate: quality + rust-ci + md-lint"]
```

- **Code** in S1–S5 is parallelisable across layers: S1/S2/S4-Python touch the payload `.py`;
  S3/S4-Rust/S5-Rust touch `crates/tepochcalli/`; S5 also touches the payload JSON. Disjoint files ⇒
  parallelisable, **except** where two slices touch the same file (S4's payload `opencode.json` and
  S5's payload `opencode.json` ⇒ S4 and S5 must not run concurrently on that file).
- **Doc amendments** are always **sequential per file** (one `docs-writer` at a time):
  `spec-mcp-server.md` (S1 then S4), `spec-installer-wizard.md` (S3 then S4), `spec-rag-engine.md`
  (S2), `spec-embeddings.md` (S3), ADR-020/023/024 (S3 then S5), ADR-030/034/035/036 (S1, read-only).
- **S6 is strictly last**: the CHANGELOG names the delivered slices and the version bump closes the
  one-version truth.
- **S2's field measurement (S2c) needs the GPU free** — it is an owner-side checkpoint, not a code
  dependency.

---

## §3 — Slices and calpullis

Every calpulli carries: **goal · files · acceptance criteria · verification · dependencies**, followed
by its **assignment table** (subagent · skills · tools/MCPs · external resources).

### S1 — MCP: swap/device gate order, typed device refusal and the `rag_status` device signal

#### S1a — Invert the gates and type the device refusal

**Goal.** A real index mismatch must enter the ADR-034 wipe-rebuild path; a device failure without a
mismatch must answer `E_INSUFFICIENT_VRAM` (`cause=device_unavailable`, CPU hint) instead of
`E_MODEL_INVALID`.

**Files.** `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/server.py` (`_refresh_once` `:342`,
guards `:384-385`), `.../errors.py` (`FIX_INSUFFICIENT_VRAM` `:98-102`), `.../tools/index_refresh.py`
(`:97-101`).

Acceptance criteria:

- [ ] `_index_mismatch()` is evaluated **before** `_guard_device()` in `_refresh_once`.
- [ ] mismatch + unusable `cuda*` ⇒ the ADR-034 rebuild child runs; the child answers
      `E_INSUFFICIENT_VRAM`; `E_MODEL_INVALID` never appears.
- [ ] no mismatch + unusable `cuda*` ⇒ `E_INSUFFICIENT_VRAM`, `details.cause = "device_unavailable"`,
      `fix_hint` naming `device = "cpu"`.
- [ ] The refused cause is logged (structured event; no secrets, no free text on the wire).
- [ ] `rag_status` (`E_MODEL_MISMATCH` + "run `index_refresh()`") and `index_refresh()` no longer
      contradict each other.
- [ ] The beta.26 stubs (`tests/unit/test_model_lifecycle_beta26.py:562`,
      `tests/unit/test_refresh_child_beta26.py:124`) still compile against the new order.

**Verification.** `just python-test-file swap_rebuild` · `just python-test-file mcp_tool_error` ·
`just python-typecheck`.

**Dependencies.** none (root of S1).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `mcp-builder` | `mcp-builder`, `solid`, `test-driven-development`, `error-handling-patterns` | codebase-memory-mcp (`search_graph`, `get_code_snippet`), context7 | ADR-034 §4 items 6–7; `specs/spec-mcp-server.md` §Codes; `specs/spec-model-lifecycle.md` §Error code |

#### S1b — `rag_status` device signal (owner scope addition)

**Goal.** `rag_status` must not read `ok` when the persisted device cannot run, nor after an all-fail
rebuild — while keeping the literal "empty index ⇒ `model_matches_config: true`" example.

**Files.** `.../server.py` (parent state), `.../refresh_child.py` (cause propagation),
`.../tools/rag_status.py` (precedence + additive field).

Acceptance criteria:

- [ ] A small parent-side state records the last refresh's closed cause
      (`device_unavailable`, `out_of_memory`) and is cleared on success.
- [ ] After a device-refused refresh, `rag_status` reports `degraded` with that cause and the CPU hint.
- [ ] After an all-fail rebuild, `rag_status` reports `degraded` (never `ok` with 0 rows).
- [ ] An index that never failed a refresh still reports `ok` with `model_matches_config: true`.
- [ ] The change is additive: no key is removed or renamed; the serialized payload stays **< 250
      tokens** (measure and publish the number in the test).
- [ ] No `torch` / `lancedb` / `cocoindex` import is added to the status path.

**Verification.** `just python-test-file rag_status` · token-ceiling assertion in the same test ·
`just python-typecheck`.

**Dependencies.** S1a (same module, same state seam).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `python-pro` | `solid`, `test-driven-development`, `api-and-interface-design`, `observability-and-instrumentation` | codebase-memory-mcp, context7 | ADR-030 (250-token ceiling); `specs/spec-model-lifecycle.md` §Error code; `specs/spec-mcp-server.md` §`rag_status` |

#### S1c — Contract text for S1

**Goal.** The specs must state the new order, the new code path and the new status signal.

**Files.** `specs/spec-mcp-server.md` (error-code table + gate order + `rag_status` shape),
`specs/spec-model-lifecycle.md` (note: device refusal cause + status signal).

Acceptance criteria:

- [ ] The order "mismatch → device" is written in the spec (no ambiguity).
- [ ] The code table lists `E_INSUFFICIENT_VRAM` with `cause=device_unavailable` as producible by the
      pre-index guard, and states that `E_MODEL_INVALID` never covers device failures.
- [ ] The `rag_status` signal is specified additively (field name, value domain, precedence).
- [ ] Each spec stays under 500 lines (split per CODE_STYLE if needed); `just md-lint` 0 issues.

**Verification.** `just md-lint` · `wc -l specs/spec-mcp-server.md specs/spec-model-lifecycle.md`.

**Dependencies.** S1a + S1b (the text describes the implemented behaviour).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `docs-writer` | `documentation-and-adrs`, `source-driven-development` | read, grep | ADR-030, ADR-034, ADR-035; `specs/spec-mcp-server.md`, `specs/spec-model-lifecycle.md` |

### S2 — Local-CUDA embedding batch resilience

#### S2a — Window 8 for the local CUDA path + adaptive down-shift

**Goal.** Large PDFs index on a 2 GiB CUDA card, or fail per file with a typed cause — never crash
the refresh child.

**Files.** `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/embed_batch.py`
(`EMBED_BATCH_SIZE` `:19`, `embed_texts` `:26-46`), `.../app_chunks.py` (`max_inflight` `:529`).

Acceptance criteria:

- [ ] Two named constants: local-CUDA window = **8**, API window = **64** (unchanged).
- [ ] A device OOM inside a window triggers `torch.cuda.empty_cache()` and halves the window
      (8→4→2→1); the retried window's vectors keep the original chunk order.
- [ ] At leaf 1 the file fails as `embed_failed` with cause `out_of_memory` (no crash, no hang).
- [ ] `max_inflight = 1` for the local path; the API path keeps its current concurrency.
- [ ] One embedding call per chunk (token/cost invariant unchanged); the breaker semantics are
      unchanged.

**Verification.** `just python-test-file embed_batch` (new) · `just python-test-file embed_breaker` ·
`just python-typecheck`.

**Dependencies.** none (independent of S1; shares the flow package with S2b).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `python-pro` | `solid`, `test-driven-development`, `performance-optimization`, `python-testing-patterns`, `debugging-and-error-recovery` | codebase-memory-mcp, context7 | PyTorch CUDA memory notes (`docs.pytorch.org/docs/stable/notes/cuda.html`; `torch.cuda.empty_cache` releases only *unused* cached blocks); CocoIndex `RetryWithSmallerBatch` (`…/docs/programming_guide/function.mdx`: composition failures only) |

#### S2b — Classify the CUBLAS allocation failure and fix the cause precedence

**Goal.** The 335-page case must carry a typed cause instead of `cause=null`, and the parent must log
a classified cause rather than the first unclassified line.

**Files.** `.../flow/tepochcalli_flow/config.py` (`_OOM_CLASS_NAMES` `:448`, `OOM_MESSAGE_TOKENS`
`:456`, `_local_resource_token` `:482-496`), `.../mcp/tepochcalli_mcp/refresh_child.py`
(`_first_embed_failed_cause` `:74`, `_child_cause_token` `:88`, precedence `:394-398`).

Acceptance criteria:

- [ ] `RuntimeError: CUDA error: CUBLAS_STATUS_ALLOC_FAILED …` classifies as the closed token
      `out_of_memory`; `torch.cuda.OutOfMemoryError` keeps classifying.
- [ ] The **wire** cause vocabulary does not grow (no `cublas_status_alloc_failed` on the wire).
- [ ] `embed_failed_cause` prefers a classified cause over the first unclassified `Discarded` line.
- [ ] Classification is by class name or message token — never free text.

**Verification.** `just python-test-file provider_cause` · wire cause round-trip test ·
`just python-typecheck`.

**Dependencies.** S2a (same failure path).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `python-pro` | `solid`, `test-driven-development`, `error-handling-patterns`, `python-testing-patterns` | codebase-memory-mcp, context7 | PyTorch `torch.cuda.OutOfMemoryError` (alias of `torch._C.OutOfMemoryError`); `docs.pytorch.org/docs/stable/notes/cuda.html` |

#### S2c — Field measurement on the GTX 1050 (owner checkpoint)

**Goal.** Replace the window-8 assumption with a measurement, or declare the omne honestly.

**Files.** `docs/diagnosis/fix18-beta26-field-observations.md` (addendum) — a new file only if the owner
prefers it.

Acceptance criteria:

- [ ] The GPU is free (owner) and the vault with the three large PDFs is available.
- [ ] Measured: per-file outcome (`indexed`/`embed_failed`), elapsed per document and peak VRAM, with
      window 8 and, if useful, 16 for comparison; the method and the numbers are recorded.
- [ ] If window 8 still OOMs, the down-shift (4/2/1) is the declared guarantee and the omne is written.
- [ ] If the GPU cannot be freed, the slice closes with the down-shift as the guarantee and the missing
      measurement declared — never silently.

**Verification.** field run + `just bench-smoke` (unchanged expectation).

**Dependencies.** S2a + S2b.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `performance-benchmarker` | `performance-optimization`, `observability-and-instrumentation` | shell (`just …`), codebase-memory-mcp | the field log (`tepochcalli-rag.log`, gitignored) and `docs/diagnosis/fix16-beta25-field-observations.md` |

### S3 — Wizard: Change Embedder snapshot selection, C3 key preservation, honest weight and probe

#### S3a — Contract amendments (append-only) and the backlog reconciliation

**Goal.** The wizard may offer an installed snapshot; the contract must say so before the code does it.

**Files.** `docs/adr/adr-020-catalogo-embedders-sin-default.md` (append `## Amendment 2026-12-29`),
`docs/adr/adr-023-instalacion-por-etapas.md` (same), `docs/adr/adr-036-retune-vram-precision-fp16.md`
(note only), `specs/spec-installer-wizard.md`, `specs/spec-embeddings.md`,
`docs/backlog/wizard-cli-vistas.md` (headings).

Acceptance criteria:

- [ ] ADR-020/023 amendments state: V-11 may select an **installed materialized snapshot**; `NO_DEFAULT`
      stays; the row shape is `<hf-id> @ <sha7> (<weight>) [(active)]` + "Type a new HuggingFace ID" +
      "Cancel"; the selected sha is reused **verbatim** with zero download (offline-safe); a typed ID
      keeps the HEAD-pin.
- [ ] ADR-036 gets a note (the preferred-format weight is the reference for the UI).
- [ ] `spec-installer-wizard.md` and `spec-embeddings.md` carry the same rule.
- [ ] `docs/backlog/wizard-cli-vistas.md` headings V-10/V-11 are reconciled with the code (V-10 =
      CPU/CUDA/API, V-11 = HF ID), or explicitly marked as a historical sketch.
- [ ] `docs/BACKLOG.md` (protected) is **not** touched; `just md-lint` 0 issues.

**Verification.** `just md-lint` · `wc -l` on the touched docs.

**Dependencies.** none (contract first — blocks S3b/S3c).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `docs-writer` | `documentation-and-adrs`, `api-and-interface-design`, `source-driven-development` | read, grep | ADR-020, ADR-023, ADR-036; `specs/spec-installer-wizard.md`, `specs/spec-embeddings.md` |

#### S3b — V-11 lists the installed snapshots and reuses the materialized sha

**Goal.** The user can pick a local model that is already installed, offline, with no download.

**Files.** `crates/tepochcalli/src/application/{embedder_snapshots.rs,embedder_menu.rs,embedder_flow.rs,embedder_pick.rs,embedder_stages.rs,installed.rs}`, `src/ports/ui.rs`; **do not grow**
`src/adapters/ui_wizard.rs` (1 006 lines, `>1000` band — extract instead).

Acceptance criteria:

- [ ] V-11 renders the installed materialized snapshots with sha7 + weight + `(active)`.
- [ ] Picking one spawns **no download process** and makes **no network call** (asserted in the test).
- [ ] The chosen sha is reused verbatim; no HEAD re-pin.
- [ ] A typed HF ID keeps the existing HEAD-pin/download path.
- [ ] `NO_DEFAULT`: no row is pre-selected; "Cancel" returns to the menu.
- [ ] `ui_wizard.rs` stays ≤ 1 006 lines (extract any new screen into its own module).

**Verification.** `crates/tepochcalli/tests/int_embedder_stages.rs` · `int_embedder_menu.rs` ·
`just rust-ci`.

**Dependencies.** S3a.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `solid`, `test-driven-development`, `domain-cli` | codebase-memory-mcp, vercel-grep (`searchGitHub` for `dialoguer` select patterns) | `docs.rs/dialoguer/0.12.1` (select/prompt API); ADR-020/023 amendments from S3a |

#### S3c — C3 preserves unknown `[embedding]` keys + honest weight + probe annotation

**Goal.** A Change operation must not silently drop `precision`/`trust_remote_code`, and the screen
must not contradict the hardware.

**Files.** `embedder_stages.rs` (`write_change_config` `:394-460`), `embedder_config.rs` (`local_config`
`:125-142`), `embedder_snapshots.rs` (`dir_bytes` `:29-51`, `format_gb` `:75-80`),
`src/adapters/host.rs` (`gpu_probe` `:204-234`), `src/ports/ui.rs` (`:122-124`).

Acceptance criteria:

- [ ] C3 rewrites `[embedding]` preserving unknown keys (`precision`, an existing `trust_remote_code`)
      verbatim, like `[chunking]`/`[extraction]`.
- [ ] The weight shown is the ADR-036 **preferred-format** weight (parity with
      `flow/vram.py:110-172`), labelled "Weights" with an honest unit.
- [ ] A persisted `cuda*` device with no NVIDIA GPU detected is annotated as unavailable
      ("unavailable: no NVIDIA GPU detected") instead of contradicting the hardware block.
- [ ] `gpu_probe` distinguishes "tool absent" from "probe failed".
- [ ] `ui_wizard.rs` does not grow.

**Verification.** `crates/tepochcalli/tests/int_embedder_stages.rs` · `int_embedder_menu.rs` ·
`int_architecture.rs` · `just rust-ci`.

**Dependencies.** S3a (and S3b for the shared snapshot row rendering).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `solid`, `test-driven-development`, `api-and-interface-design` | codebase-memory-mcp, context7 | ADR-036 (preferred-format weights); `flow/tepochcalli_flow/vram.py:110-172` (the reference rule) |

### S4 — The MCP survives the first OpenCode open after an update

#### S4a — Managed entry: `timeout.startup` + `timeout.catalog` = 180 000 ms

**Goal.** The host's 30 s default (startup **and** catalog) must not kill the first spawn.

**Files.** `obsidian-workspace/opencode.json` (managed entry `:110-123`),
`crates/tepochcalli/src/application/phase8.rs` (`expected_rag_entry`, `merge_servers` `:171-204`).

Acceptance criteria:

- [ ] The managed entry declares `timeout.startup = 180000` and `timeout.catalog = 180000`, keeping
      `execution = 3600000`.
- [ ] `merge_servers` **imposes** both keys on an existing vault (today the merge only preserves
      sibling subkeys).
- [ ] The payload entry and the wizard's expected entry stay in sync (the payload is the wheel source).
- [ ] `crates/tepochcalli/tests/int_phase_f8_mcp_merge.rs` pins the new behaviour.

**Verification.** `just rust-ci` · `just quality` (the payload JSON is asserted by the unit tests).

**Dependencies.** none.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `solid`, `test-driven-development`, `ci-cd-and-automation` | codebase-memory-mcp, context7 | OpenCode MCP client defaults (`packages/core/src/mcp/client.ts`: 30 s startup/catalog) and the schema (`packages/schema/src/mcp.ts`: `TimeoutConfig`) |

#### S4b — Startup log line + lazy `huggingface_hub` import

**Goal.** A first-open failure must be diagnosable from the log, and the MCP boot must not pull the
Hub library.

**Files.** `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/__main__.py` (`:82`, `:95`),
`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/model_store.py` (`:54`).

Acceptance criteria:

- [ ] One startup line (pid, version, monotonic start) is emitted before the server loop.
- [ ] Importing `tepochcalli_mcp` does not import `huggingface_hub` (nor `torch`, `cocoindex`,
      `lancedb`) — asserted in `tests/unit/test_architecture.py`.
- [ ] No model or `torch` preload at startup (beta.16 F5.4's rejection stands).
- [ ] The log line contains no secret and no free-text payload.

**Verification.** `just python-test-file architecture` · `just python-typecheck` · `just quality`.

**Dependencies.** none.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `python-pro` | `solid`, `test-driven-development`, `observability-and-instrumentation` | codebase-memory-mcp, context7 | HuggingFace Hub download guide (`github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/guides/download.md` — the lazy-import boundary) |

#### S4c — Best-effort bytecode pre-warm after Update U5

**Goal.** The first spawn must not pay a cold `.pyc` for the 17 changed payload files.

**Files.** `crates/tepochcalli/src/application/update.rs` (publish scopes `:40-59`, U-stages).

Acceptance criteria:

- [ ] After the payload is published, the wizard runs a **best-effort** `compileall` over
      `.tepochcalli/mcp` and `.tepochcalli/flow` with the venv python and `-P` (never importing
      `torch`).
- [ ] A pre-warm failure is logged and ignored — the update never fails because of it.
- [ ] The pre-warm sits **outside** the rollback compensation (documented).
- [ ] It never touches `.tepochcalli/{db,models,venv,bin}`.

**Verification.** `crates/tepochcalli/tests/e2e_update.rs` (warm `.pyc` present after an update) ·
`just rust-ci`.

**Dependencies.** S4a (same module family, same update flow).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `solid`, `ci-cd-and-automation`, `test-driven-development` | codebase-memory-mcp | `python -m compileall` semantics (stdlib); ADR-022 (staging/atomic publish) |

### S5 — Payload permissions hygiene and Update propagation

#### S5a — Prune the shadowed rules, fix the dead glob, extend the detector

**Goal.** The global array must carry no dead rules, and the detector must cover it.

**Files.** `obsidian-workspace/opencode.json` (global `permissions`, 324 entries),
`tests/unit/test_payload_permissions.py` (count `:176`, simulator `:148-166`, detector `:273-281`),
`tests/unit/test_opencode_payload_registration.py` (count `:111`).

Acceptance criteria:

- [ ] Each of the 26 candidate entries is re-verified as shadowed with the repo's own glob simulator
      **before** deletion; the intentional shell/read secret mirrors are kept.
- [ ] The dead-by-shape rule `export PATH=[^$]*` (entry 242) becomes `export PATH=*` or is removed —
      the decision is recorded in the test/commit.
- [ ] The shadow detector covers the **global array** and an effective-policy-set probe (not only the
      inline agent blocks).
- [ ] The asserted count matches the shipped array (298 if only the 26 shadowed entries go).
- [ ] The diff changes **zero** effective behaviour (asserted by the simulator before/after).

**Verification.** `just python-test-file payload_permissions` · `just python-test-file opencode_payload_registration`
· `just quality`.

**Dependencies.** none.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `python-pro` | `solid`, `test-driven-development`, `python-testing-patterns`, `security-and-hardening` | codebase-memory-mcp | `specs/spec-payload-permissions.md` (the policy intent); OpenCode permission semantics (`opencode.ai/docs/permissions`) |

#### S5b — Update merges the payload's `permissions`

**Goal.** An old vault must receive the new policy on Update.

**Files.** `crates/tepochcalli/src/application/update.rs` (scopes `:44-49`, `refresh_managed_config`
`:302-305`), `phase8.rs` (`merge_servers`), `src/application/staging.rs` (`:270-276`).

Acceptance criteria:

- [ ] Update replaces the global `permissions` array with the payload's (payload wins).
- [ ] The `mcp.servers.*` merge stays conservative (no other change).
- [ ] The user's own `agents`, `model`, `instructions` and other keys are preserved.
- [ ] ADR-024 gains an appended amendment recording the new managed scope.

**Verification.** `crates/tepochcalli/tests/e2e_update.rs` (old vault ⇒ permissions refreshed) ·
`just rust-ci`.

**Dependencies.** S5a (the payload array is final before the merge is written).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `solid`, `test-driven-development`, `security-and-hardening` | codebase-memory-mcp | ADR-024 §4.1–4.2 (the amendment target); ADR-012 (payload format) |

#### S5c — Refresh the permission counts in the specs

**Goal.** No doc may claim a count that the shipped array does not have.

**Files.** `specs/spec-payload-permissions.md` (`:442`, `:486`), `specs/spec-payload-agents.md` (`:465`),
`specs/spec-payload-vault.md` (`:308`, `:365`), `SPEC.md` (`:123`, `:139`, `:146`), plus the
ADR-012/ARCHITECTURE mentions of 324.

Acceptance criteria:

- [ ] Every count reference equals the shipped array length.
- [ ] `just md-lint` 0 issues.

**Verification.** `just md-lint` · grep for `313|323|324` in the touched specs.

**Dependencies.** S5a.

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `docs-writer` | `documentation-and-adrs` | read, grep | ADR-012; `specs/spec-payload-permissions.md` |

### S6 — Unified `0.1.0` CHANGELOG and version bump (last)

#### S6a — One curated CHANGELOG section

**Goal.** One honest, curated `## [0.1.0]` section instead of 26 beta sections.

**Files.** `CHANGELOG.md` (protected: needs the owner's authorization → CP-615-2).

Acceptance criteria:

- [ ] A single `## [0.1.0] - 2026-12-29` section (Keep a Changelog categories: Added, Changed,
      Deprecated, Removed, Fixed, Security), ≈ ≤ 150 lines.
- [ ] `[Unreleased]` and the 26 beta sections are removed; a one-line pointer to git history / PyPI
      keeps the trail.
- [ ] The guard pattern `^## \[0.1.0\]` is present (`release.yml:50-56`, `publish.yml:48-53`).
- [ ] `just md-lint` 0 issues.

**Verification.** `just md-lint` · `grep -n "^## \[0.1.0\]" CHANGELOG.md`.

**Dependencies.** S1–S5 (the content names the delivered slices).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `docs-writer` | `changelog-generate`, `documentation-and-adrs` | read, grep | `CONTRIBUTING.md` §3.3 (release protocol); ADR-001…036 (the decision log) |

#### S6b — Version truth `0.1.0` + locks + references (no tag, no publish)

**Goal.** One version everywhere, ready for a later contractual tag.

**Files.** `crates/tepochcalli/Cargo.toml:3`, `Cargo.lock:1010` (via `just rust-lock-refresh`),
`obsidian-workspace/.tepochcalli/pyproject.toml:5`, payload `uv.lock:4628` (via `just payload-lock`),
`THIRD-PARTY.md:111` (via `just third-party`), `CONTRIBUTING.md:3`, `SPEC.md`, `Justfile:385-386`, plus
the Rust test literals that embed `0.1.0-beta.26`.

Acceptance criteria:

- [ ] `0.1.0` in Cargo.toml, Cargo.lock, payload `pyproject.toml`, payload `uv.lock`, `THIRD-PARTY.md`,
      `CONTRIBUTING.md`, `SPEC.md` and the Justfile's beta recipe comment.
- [ ] `just payload-lock-check` green; `crates/tepochcalli/tests/int_version_consistency.rs` green.
- [ ] The 4 Rust test literals embedding the old version are swept.
- [ ] The beta publish recipe keeps working for future betas but no stable publish path is added.
- [ ] **No tag, no Release, no PyPI**; `just ci` is **not** run (it is mandatory once before the future
      `tepochcalli-v0.1.0` tag — CONTRIBUTING §3.3).

**Verification.** `just payload-lock-check` · `just rust-ci` · `just md-lint` · `just quality`.

**Dependencies.** S6a + every slice (one version truth).

| Subagent | Skills | Tools / MCPs | External resources |
| --- | --- | --- | --- |
| `rust-engineer` | `rust-best-practices`, `git-workflow-and-versioning`, `solid` | shell (`just rust-lock-refresh`, `just payload-lock`, `just third-party`), codebase-memory-mcp | `CONTRIBUTING.md` §2–§3.3 (branch flow, release guards); `.github/workflows/release.yml:50-56` |

---

## §4 — Checkpoints (quality gates between slices)

| Checkpoint | When | Gate |
| --- | --- | --- |
| **CP-615-1 — Contract text first** | after S1c, S3a | The specs/ADR amendments for the slices under implementation are merged; `just md-lint` 0 issues; each touched doc < 500 lines (except the `tasks/` band) |
| **CP-615-2 — Owner authorization** | before the first payload/CHANGELOG edit | The owner authorizes the edits under `obsidian-workspace/` (payload `opencode.json`, payload `.py`) and `CHANGELOG.md` / `CONTRIBUTING.md` (AGENTS.md protects them). No edit lands before this seal |
| **CP-615-3 — GPU measurement** | end of S2 | The GTX 1050 run is recorded (window 8 vs 16, per-file outcome, elapsed, peak VRAM) **or** the omne is declared with the down-shift as the guarantee |
| **CP-615-4 — Per-slice gates** | every slice | `just quality` + `just rust-ci` + `just md-lint` green; the slice's own acceptance test passes |
| **CP-615-5 — Version consistency** | before S6a | `just payload-lock-check` green and `int_version_consistency` green; no stray `0.1.0-beta.26` outside the git history |
| **CP-615-6 — Phase close** | end of S6 | `just quality`, `just rust-ci`, `just md-lint` green; one version truth; the CHANGELOG is one section; **no tag/Release/PyPI**; `just ci` recorded as a declared residual for the future stable tag |

---

## §5 — Risks and omens

| Omen | Impact | Mitigation |
| --- | --- | --- |
| The local window 8 is an unmeasured assumption | large PDFs may still OOM | CP-615-3 measures it; the 4/2/1 down-shift + `empty_cache` is the standing guarantee; the per-file failure stays typed (`embed_failed` + `out_of_memory`) |
| The `rag_status` additive field may break the 250-token ceiling (ADR-030) | the status contract breaks | measure before/after in the test; keep the field minimal (cause token + hint only) |
| `src/adapters/ui_wizard.rs` is already in the `>1000` band | the wizard module grows out of band | extract new screens into their own module; never grow the file |
| The permissions prune depends on the repo's glob semantics | a live rule could be deleted | re-verify each entry with the simulator before deleting; keep the intentional mirrors; the detector is extended to the global array |
| The bytecode pre-warm is best-effort and outside the rollback | a failed pre-warm leaves cold `.pyc` | logged and ignored by design; the startup timeout (S4a) is the real safety net |
| Editing `obsidian-workspace/` and `CHANGELOG.md` needs the owner's authorization | an unauthorized protected edit | CP-615-2 seals it before the first edit |
| The CHANGELOG rewrite is recoverable only via git | history loss | atomic commit before/with the rewrite; the beta sections stay in git history |
| Lock regeneration needs `just` and network | the version bump stalls | `just rust-lock-refresh`, `just payload-lock`, `just third-party` are the only sanctioned paths; they are not gates |
| `just ci` is not run in this phase | a late CI failure at tagging time | declared residual; CONTRIBUTING §3.3 requires it once before `tepochcalli-v0.1.0` |
| The ~59 s `E_MODEL_INVALID` and the 30 s host timeout have no instrumented trace | the root cause of the cold cost stays a hypothesis | S4b's startup line plus the S1 ordering make the next occurrence diagnosable; the measurement is an explicit residual |

---

## §6 — Out of scope (declared, not forgotten)

- Tag, GitHub Release, PyPI publication (the contractual `tepochcalli-v0.1.0` + `release.yml` path).
- `just ci` and `just coverage` (owner order only).
- Windows field verification (TD-52).
- TD-106 (criterion-2 cold start), TD-107 (child cancellation), TD-108 (beta.26 residuals), TD-92 (GPU
  smoke for other CUDA/ROCm variants).
- A VRAM preflight retune or a new ADR (D-5).
- The `rag_status` "0 rows alone" behaviour (the literal spec example is preserved; only the
  *recorded* all-fail case degrades).
- Any change to the wire keys, the cause vocabulary, `top_k` or the chunk size.

---

## §7 — Definition of done for Phase 6.15

1. S1–S6 implemented, each with its acceptance test green and its contract text merged.
2. `just quality`, `just rust-ci` and `just md-lint` green at the end of the phase.
3. One version truth (`0.1.0`) across Cargo, the payload, the locks and the docs; one curated
   `## [0.1.0]` CHANGELOG section.
4. The field artefacts recorded: the GPU measurement (or the declared omne) and the updated diagnosis.
5. No tag, no Release, no PyPI, no push — the phase leaves the tree ready for an explicit release order.
6. `tasks/todo.md` fully checked or every unchecked box carries a declared reason.

---

## §8 — External resources consulted for this plan (verified 2026-12-29)

| Resource | Why | Verified how |
| --- | --- | --- |
| OpenCode MCP client defaults — `github.com/anomalyco/opencode/blob/dev/packages/core/src/mcp/client.ts` (`DEFAULT_STARTUP_TIMEOUT = 30_000`, `DEFAULT_CATALOG_TIMEOUT = 30_000`, `DEFAULT_EXECUTION_TIMEOUT = 12 h`) | S4a sets both 30 s defaults to 180 000 ms | Context7 (`/anomalyco/opencode`) |
| OpenCode MCP schema — `github.com/anomalyco/opencode/blob/dev/packages/schema/src/mcp.ts` (`TimeoutConfig`: startup/catalog/execution; local server variant) | the `timeout.startup`/`timeout.catalog` keys exist | Context7 (`/anomalyco/opencode`) |
| OpenCode MCP docs page — `github.com/anomalyco/opencode/blob/dev/services/site/src/docs/content/mcp-servers.mdx` | the documented per-server `timeout` object | Context7 (`/anomalyco/opencode`) |
| PyTorch CUDA notes — `docs.pytorch.org/docs/stable/notes/cuda.html` (`torch.cuda.empty_cache` frees only *unused* cached blocks; `PYTORCH_CUDA_ALLOC_CONF`) | S2a down-shift and cache release | Context7 (`/pytorch/pytorch`) |
| PyTorch `torch.cuda.OutOfMemoryError` (alias of `torch._C.OutOfMemoryError`) | S2b classification | Context7 (`/pytorch/pytorch`) |
| CocoIndex `RetryWithSmallerBatch` — `github.com/cocoindex-io/cocoindex/blob/main/docs/src/content/docs/programming_guide/function.mdx` (+ `advanced_topics/concurrency_control.mdx`) | the op's own down-shift is composition-driven ⇒ the window, not the op, is our lever | Context7 (`/cocoindex-io/cocoindex`) |
| CocoIndex docs index — `cocoindex.io/docs/llms.txt` | raw-Markdown twins for the pages above | Context7 (library rules) |
| HuggingFace Hub download guide — `github.com/huggingface/huggingface_hub/blob/v1.33.0/docs/source/en/guides/download.md` | S4b lazy-import boundary | repository (AGENTS.md §R3) |
| `docs.rs/dialoguer/0.12.1` | S3b prompt/select API | HTTP fetch (page exists) |

Internal sources of truth: `docs/diagnosis/fix18-beta26-field-observations.md`, `docs/WORKFLOW.md` §1–§3,
`SPEC.md`, `specs/spec-{mcp-server,rag-engine,embeddings,installer-wizard,model-lifecycle,payload-permissions,payload-agents,payload-vault}.md`,
ADR-012/020/023/024/030/034/035/036, `docs/CODE_STYLE.md`, `docs/SECURITY.md`, `CONTRIBUTING.md`,
`AGENTS.md`, `docs/TECH_DEBT.md` (TD-92/106/107/108).
