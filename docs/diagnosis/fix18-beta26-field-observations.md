# Close diagnosis — Field observations on beta.26 (beta.27 cycle)

> Field cycle over `0.1.0-beta.26` (owner report, 2026-12-29, Linux, GTX 1050 2048 MiB): seven
> items with verified diagnostics — first OpenCode open after `tepochcalli update` times out the
> MCP startup (P1), `index_refresh()` answers `E_MODEL_INVALID` while `rag_status` prescribes the
> mismatch rebuild (P1, latent since beta.23), the Change Embedder menu contradicts itself on
> installed models/execution/weight and loses unknown `[embedding]` keys (P1 contract gap + P2),
> three large PDFs still fail `embed_failed` OOM despite the new VRAM preflight (P1), the payload
> `permissions` array carries dead rules and Update never refreshes it (P2), the field log covers
> only the last refresh child (evidence note), and `CHANGELOG.md` needs unifying into one
> `0.1.0` section (P2 doc task). Root cause, verified file:line and proposed steps follow.

**Issue:** Owner field report — seven observations on `0.1.0-beta.26`
**Date:** 2026-12-29
**Severity:** high (four P1 items, three P2 items)
**Status:** diagnosed

---

## Summary

The beta.26 release hardened the model lifecycle (VRAM preflight, FP16 opt-in, child-owned writes,
closed-cause observability), yet the field cycle surfaces four P1 defects and three P2 items.
**Item 1 (P1):** the first OpenCode open after `tepochcalli update` fails the MCP
`tepochcalli-rag` startup with `Request timed out`; a restart connects. The server emits no
startup line, the managed `opencode.json` entry sets only `timeout.execution`, and the update
leaves 17 changed payload `.py` files with fresh mtimes (cold `.pyc`). **Item 2 (P1, latent since
`4d17c57` beta.23):** `_refresh_once` checks the CUDA device (`_guard_device`) before the index
mismatch, so a mismatch plus an unusable CUDA build returns `E_MODEL_INVALID` ("not
materializable… run `index_refresh()`") in ~59 s while `rag_status` says `E_MODEL_MISMATCH` with
`fix_hint` "Run index_refresh() to rebuild" — both sides contradict each other and the contract
(`E_INSUFFICIENT_VRAM`). **Item 3 (P1 contract gap + P2):** the Change Embedder menu faithfully
implements ADR-020/ADR-023 (V-10 is an execution-mode selector, installed models are listed
read-only), which contradicts the user's expectation; the header reads the persisted TOML
`device` while the hardware block says "VRAM: no GPU detected", the weight field sums all files
(10 851.1 MB for MPNet vs a 1102 MiB load), and C3 drops unknown `[embedding]` keys (`precision`).
**Item 4 (P1):** three large PDFs fail `embed_failed` OOM even after the preflight passes; the
preflight is load-viability, not batch budget — the write path embeds 64-window batches across up
to 4 concurrent documents, and `CUBLAS_STATUS_ALLOC_FAILED` is unclassified (`cause=null`).
**Item 5 (P2):** 26 deny rules in the global `permissions` array are shadowed by later broader
denies, one rule is dead by glob shape, spec counts are stale (323/313 vs 324), and Update never
refreshes `permissions`. **Item 6:** the surviving log contains only one refresh child run, so
Items 1–3 leave no log evidence. **Item 7 (P2):** `CHANGELOG.md` holds 26 beta sections (1,289
lines); unifying them into `## [0.1.0]` requires a version bump or the release guards break.

## Symptoms

### Item 1 — First OpenCode open after `tepochcalli update` fails the MCP startup (P1)

- First OpenCode open after `tepochcalli update`: MCP `tepochcalli-rag` status failed,
  `Request timed out`; restarting OpenCode connects.
- The MCP log (`tepochcalli-rag.log`) has no startup or heartbeat line — nothing to relate the
  timeout to.

### Item 2 — `index_refresh()` returns `E_MODEL_INVALID` where `rag_status` says `E_MODEL_MISMATCH` (P1, latent since `4d17c57` beta.23)

- After update: old index holds 44 rows from the old model; config is local with `device=cuda`;
  at that moment torch had no usable CUDA.
- `rag_status`: `degraded` / `E_MODEL_MISMATCH`, `model_matches_config: false`, `fix_hint` from
  `FIX_MODEL_MISMATCH` ("Run `index_refresh()` to rebuild with the configured model…",
  `errors.py:50-54`).
- `index_refresh()` returned `E_MODEL_INVALID` after ~59 s, with no `RefreshReport`; rows stayed
  44.

### Item 3 — Change Embedder menu contradictions (P1 contract gap + P2)

- Installed local models are listed in the header but cannot be selected.
- Header reads `Execution: CUDA` while the hardware block reads `VRAM: no GPU detected`.
- Weight line shows `10851.1 MB` for MPNet (all files in the snapshot directory).

### Item 4 — Three large PDFs fail `embed_failed` OOM despite passing the VRAM preflight (P1)

- Log `tepochcalli-rag.log`: line 2 preflight passes
  (`weights_mib=595 context_reserve_mib=192 activation_headroom_mib=512 required_mib=1299 free_mib=1936`).
- 1,032 `CUDACachingAllocator` allocation-failure lines (`total: 2091253760`, ~1.95 GiB; failed
  requests up to 758 MiB: 794820608, 744488960, 717225984, 627048448, 614465536 B).
- `335-pages.pdf`: `Discarded … embed_failed — RuntimeError: CUDA error: CUBLAS_STATUS_ALLOC_FAILED
  when calling cublasCreate(handle) cause=unclassified` (L191).
- `1313-pages.pdf` (L980) and `952-pages.pdf` (L1076): `Discarded … embed_failed — OutOfMemoryError:
  CUDA out of memory … of which 2.38 MiB is free`.
- `refresh: fin scanned=7 indexed=4 skipped=3 elapsed_ms=743432` (L1093); the child event
  `refresh_child_done` reports `rc=0` partial success (L1094).

### Item 5 — Payload `permissions` duplicates and stale spec counts (P2)

- `obsidian-workspace/opencode.json` holds 324 global rules: 0 exact duplicates, 0
  contradictions, 26 deny rules shadowed by later broader denies, 1 rule dead by glob shape.
- Counts drift in specs: tested 324, documented 323 and 313.
- Update never refreshes `permissions`, so old vaults keep old policies forever.

### Item 6 — Log examination

- The surviving `tepochcalli-rag.log` covers only the post-fix refresh child run (Item 4); no
  evidence exists for Items 1–3.

### Item 7 — Unify `CHANGELOG.md` into `0.1.0` (P2 doc task)

- `CHANGELOG.md` is 1,289 lines: `[Unreleased]` (with stale process evidence), 26 beta sections,
  footer instructions.
- Rewriting the top heading to `## [0.1.0]` without a version bump breaks the release guards.

## Root Cause

### Item 1 — Cold file imports + host 30 s startup timeout, and no startup signal in the log

- **No startup emission.** `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/__main__.py`
  logs only a warning when the persistent log cannot be opened (`:82`) and an info line on clean
  exit (`:95`); `server.py` logs only `mcp_tool_error` (`:323-339`). Nothing records the process
  start, pid, or version.
- **Heavy startup import chain.** `__main__.py:18-21` imports `tepochcalli_mcp.server`, whose
  module level (`server.py:75-108`) imports `mcp.server.mcpserver`, `tepochcalli_flow.{config,layout}`,
  `tepochcalli_mcp.{budget,convert_worker,diagnostics,embedder,formats,paths,refresh_child,summary}`,
  `backend`, `refresh_rebuild` and all 7 `tools.*`. A heavy transitive import enters here:
  `embedder.py:58` → `tepochcalli_flow.model_store.snapshot_defect` → `model_store.py:54`
  `from huggingface_hub.utils.tqdm import tqdm as hub_tqdm`.
- **Confirmed lazy** (not paid at startup): cocoindex/lancedb (`server.py:182` in `_vault_root`
  only, `app.py:62-65`, `backend.py:231`), torch (`flow/__main__.py:215`), markitdown (converter
  child), litellm (`backend.py:432`).
- **Fresh bytecode on update.** Update U3 publishes the payload via per-file `rename` (skips
  identical files) with scope `.opencode/` + `.tepochcalli/`, excluding venv/db/models/bin/toml
  (`update.rs:40-59`); no step precompiles bytecode. `git diff b2ff1b6 e3d3f29 -- obsidian-workspace`
  changes **17 payload `.py` files** between beta.25 and beta.26 ⇒ new mtimes ⇒ cold `.pyc` on
  the first spawn.
- **The host gives 30 s for startup.** Repo evidence at `fix07-beta16-field-report.md:332` ("host's
  30 s `startup`"). Measured cold costs in the repo: locked spawn+import floor 4,813.7 ms median
  (`fix17-beta26-criterion2-bench.md:76-85`); TD-38 first `index_refresh` 251 s vs 13 s warm
  (`docs/TECH_DEBT.md:107`); beta.11 cold import-check 175.3 s and ML imports 269.4 s
  (`specs/spec-installer-wizard.md:210`). No lock is held at MCP startup; `refresh.lock` is
  acquired inside `refresh_blocking` (`app.py:854`).
- **Managed config fixes only execution.** The payload managed entry
  (`obsidian-workspace/opencode.json:121-123`) sets only `"timeout": {"execution": 3600000}`;
  the merge (`phase8.rs:171-204`) preserves sibling `timeout` subkeys (pinned by
  `crates/tepochcalli/tests/int_phase_f8_mcp_merge.rs:392,414`). `spec-mcp-server.md:348` freezes
  only `timeout.execution`.

### Item 2 — Device guard runs before the mismatch check and maps to the wrong code

- **Ordering.** `server.py:384` calls `_guard_device(config)` **before** `server.py:385`
  `mismatch = _index_mismatch()`. `tools/rag_status.py:185-197` never checks the device.
- **`_guard_device`** (`server.py:285-300`): for `provider=local` and `device` starting `cuda`,
  it imports `tepochcalli_flow.__main__` and calls `_precheck_cuda_device` (`flow/__main__.py:200-235`:
  `import torch` `:215`, `torch.cuda.is_available()` `:231`), raising `EmbedderModelError(str(exc))`
  at `:300`.
- **Wrong mapping.** `tools/index_refresh.py:97-101` maps `EmbedderModelError` →
  `errors.model_invalid(cause=exc.cause)` whose message (`errors.py:305-322`) is "The embedding
  model is not materializable (failed download or not an embedding model)" and `FIX_MODEL_INVALID`
  (`errors.py:70-74`) says to run `index_refresh()`; the device text is dropped, and the log keeps
  only the code (`mcp_tool_error`, `server.py:323-339`).
- **What the reversed order would do.** `_index_mismatch()` (`server.py:303-320`) →
  `rebuild_on_mismatch` (`refresh_rebuild.py:43-186`) logs `mismatch_detected`, holds
  `write_residency`, spawns `python -P -m tepochcalli_flow refresh --rebuild` (bounded); the child
  `refresh_blocking(rebuild=True)` (`app.py:879-886`) takes the lock (`:854`), runs
  `_rebuild_preflight` (`:689-710`: `check_free_vram` `:704`, embedder build + control embed
  `:706-710`), then `_wipe_rebuild_artifacts` (`:750-796`), with the breaker unarmed. A
  device-unavailable failure in the child is `InsufficientVramError(cause="device_unavailable",
  free_mib=0, required_mib=…)` (`vram.py:228-268`, raise `:252-257`) → `E_INSUFFICIENT_VRAM` with
  `FIX_INSUFFICIENT_VRAM` naming `device = "cpu"` (`errors.py:98-102`).
- **Contract already says so.** ADR-034 §4 items 6–7 (`docs/adr/adr-034-model-swap-wipe-rebuild.md:98-104`),
  `specs/spec-mcp-server.md:226-227` and `specs/spec-model-lifecycle.md:258-281` assign
  device/VRAM failures to `E_INSUFFICIENT_VRAM`; `E_MODEL_INVALID` is only "not an embedding
  model / corrupted `MODEL_DIR` snapshot".
- **The ~59 s is not proven.** There are no per-step timing logs; candidates are the cold
  `tepochcalli_flow.app` import (`server.py:375-379`) and the cold `torch` import + CUDA init
  inside `_guard_device` on fuseblk (compare TD-38).
- **Adjacent P2 note.** `rag_status` reports `ok` whenever `models ⊆ {configured}` (`issubset`,
  `tools/rag_status.py:185`; docstring `:26-29`), so an all-fail rebuild that leaves 0 rows reads
  `ok` with an empty index while `index_refresh` answered `E_MODEL_MISMATCH`.

### Item 3 — UI faithfully implements a contract the field reads as broken

- **Contract.** ADR-020 `:414`, `:424`, `:430`: V-10 is an execution-mode selector, "the menu
  offers no models", the HF ID is always typed in V-11/V-12. ADR-023 `:90-92`: C1 lists `MODEL_DIR`
  with an update/install badge, C2 downloads a new `<slug>@<sha>` (or re-pins HEAD), C3 rewrites
  the TOML and ends. `specs/spec-installer-wizard.md:239-241`, `specs/spec-embeddings.md:340`,
  `docs/backlog/wizard-cli-vistas.md:222-262` (V-10/V-11 display only).
- **Current UI.** V-10 `ask_mode` (`ui_wizard.rs:557-589`) rows from `embedder_options.rs:23-53`
  (GPU rows probe-gated `:28-43`); installed listing read-only (`ui_wizard.rs:194-227`); picking
  requires HF metadata for a 40-hex SHA unless `--revision` is given (`embedder_estimate.rs:423-495`,
  offline failure at `:435-445`); unchanged ID skips download only when
  `snapshot_is_materialized` (`snapshots.rs:78-85`) and C2 re-pins HEAD.
- **Contradiction sources.** Header (`embedder_header`, `installed.rs:66-79`) and
  `active_execution` (`ui_wizard.rs:164-182`) read the persisted TOML `device`; the hardware block
  prints `VRAM: no GPU detected` when `facts.gpus` is empty (`ports/ui.rs:122-124`).
  `gpu_probe` (`adapters/host.rs:204-234`) only looks for `nvidia-smi`/`rocm-smi` in PATH
  (`find_tool_in`, `GPU_TIMEOUT`), conflating "no GPU" with "tool absent or failed", with no
  fallback. At runtime with persisted `cuda` and no GPU, the flow precheck raises
  `DeviceUnsupportedError` and the MCP maps it to `device_unavailable` (Item 2).
- **Weight.** `dir_bytes` (`embedder_snapshots.rs:29-51`) sums raw bytes of every file in the
  snapshot directory (`.cache/`, duplicate formats); `format_gb` (`:75-80`) divides by 1e9;
  `model_fields_block` (`ui_wizard.rs:213-227`) divides by 1e6 (`:218`) → decimal "10851.1 MB".
  ADR-036 `:29-33` measured the same MPNet snapshot at 11245 MiB all-files vs 1102 MiB F32 load.
  The flow uses preferred-format weights (`_preferred_weight_files`/`_snapshot_weights_mib`,
  `vram.py:110-172`).
- **C3 drops unknown `[embedding]` keys.** `write_change_config` (`embedder_stages.rs:394-460`)
  rebuilds `[embedding]` with `local_config` (`embedder_config.rs:125-142`: provider/model/revision/device;
  plus `trust_remote_code` only if consent is taken again, `embedder_stages.rs:454-456`), keeping
  `[chunking]` and `[extraction]` (`:457`, `:409-421`) but losing `precision` and an existing
  `trust_remote_code`.

### Item 4 — Unbounded batch windows against a 2 GiB card, and an unclassified CUBLAS error

- **Write path batches 64 chunks for every provider.** `EMBED_BATCH_SIZE=64`
  (`embed_batch.py:19`) launched in `asyncio.gather` windows (`:35-41`) with no length sort, no
  OOM down-shift and no `empty_cache`; up to 4 documents in flight (`max_inflight` default 4,
  `app_chunks.py:529`; docstring `:277-278`). The pinned op's `RetryWithSmallerBatch` halves the
  batch to 1 and re-raises; concurrent documents refill the card.
- **Regression vector.** Commit `920a410` (beta.20, `feat: embeddings por lotes en la escritura`)
  replaced the per-chunk sequential local embed with 64-windows for all providers
  (`specs/spec-rag-engine.md:452-461`, FZ-2; `:458` states the local path also goes through
  `embed_texts`). Pre-beta.20 local embedding was batch 1 sequential. beta.24/25 field reports
  already had the local large-PDF OOM; beta.26 added the preflight, FP16 opt-in, child seam and
  observability — not a batch policy.
- **Preflight is load-viability, not batch budget.** 512 MiB headroom is defensible for model
  load + control embed (granite BF16 595 MiB; FP16 opt-in does not change a BF16 model).
- **Classification gap.** `OOM_MESSAGE_TOKENS` (`config.py:456`) misses
  `CUBLAS_STATUS_ALLOC_FAILED`; the class-name set holds only `OutOfMemoryError` (`:448`), so
  `_local_resource_token` returns `None` (`:482-496`) and the 335 failure travels `cause: null`.
  The parent logs the first `Discarded … embed_failed` line (`refresh_child.py:74-77, 394-398`),
  which in `tepochcalli-rag.log:1094` is the 335 CUBLAS line, masking the two OOM ones.
- **Breaker not implicated.** `_EmbedBreaker` (`app_chunks.py:199-233`) counts consecutive failed
  files; the three failures are genuine embed failures, not breaker aborts.

### Item 5 — Shadowed rules, dead glob shapes, stale counts, and Update leaving `permissions` frozen

- **Verified policy facts** (`obsidian-workspace/opencode.json`, 1,771 lines, `permissions` at
  L149–1770, 324 entries): 0 exact duplicates, 0 contradictions under the repo simulator
  (`tests/unit/test_payload_permissions.py:148-166`). **26 deny entries** are shadowed by later
  broader denies (1-based array entries): shell 121, 130, 135, 136, 138, 139, 140, 141, 142, 143,
  151, 152, 153, 154, 155, 165, 183, 184, 185, 186, 187, 207, 267, 268; read 293, 306. Pruning
  them changes zero effective behavior under the repo's glob semantics (`_glob_to_regex`,
  `:148-153`).
- **Unguarded array.** `test_no_rule_is_shadowed` (`tests/unit/test_payload_permissions.py:273-281`)
  only inspects inline agent blocks, never the global array.
- **Dead by shape.** Entry 242 `shell deny 'export PATH=[^$]*'`: brackets are literals in the
  glob engine, and a real `export PATH=/tmp` resolves to entry 11 (`*` → `ask`), so the intended
  deny never fires.
- **Intentional mirror.** The cross-action `shell`/`read` mirror of secret paths (4 pairs) is
  intentional.
- **Stale counts.** 324 asserted at `tests/unit/test_payload_permissions.py:176` and
  `tests/unit/test_opencode_payload_registration.py:111`; 323 at
  `specs/spec-payload-permissions.md:442,486`; 313 at `specs/spec-payload-agents.md:465`,
  `specs/spec-payload-vault.md:308,365`, `SPEC.md:123,139,146`; 324 in ARCHITECTURE/ADR-012.
- **Update never touches `permissions`.** `update.rs:44-49` scopes are `.opencode/`,
  `.tepochcalli/` and the key-merged `opencode.json`; `refresh_managed_config` (`:302-305`) calls
  `merge_mcp_config`; `phase8.rs::merge_servers` (`:171-204`) merges only `mcp.servers.*`;
  `staging.rs:270-276` leaves `opencode.json` out of raw publishing (test
  `merge_publish_leaves_opencode_json_to_the_key_merge`, `staging.rs:421-422`); ADR-024 §4.1
  (`:60-78`) and §4.2 (`:91-92`) match. Zero wizard `src`/`tests` references to the JSON
  `"permissions"` field. Old vaults therefore keep their old `permissions` forever.

### Item 6 — What the log covers

- `tepochcalli-rag.log` (repo root, gitignored `*.log`) is byte-identical to the vault copy
  (`../test/.tepochcalli/logs/tepochcalli-rag.log`): sha256 `0424acd2…aff1`, 192,407 B, 1,095
  lines.
- It contains only the post-fix refresh child run, starting at L1
  `refresh: started … pid=14770 phase=preflight`; it holds no startup line, no `mismatch_detected`
  and no `mcp_tool_error`, so Items 1–3 have no log evidence. Its failure contents are described
  in Item 4.

### Item 7 — Why `CHANGELOG.md` cannot simply be rewritten

- Structure: 1,289 lines; `[Unreleased]` L8–20 (stale process evidence, e.g. L12–15); 26 beta
  sections from beta.26 (L21–52) to beta.1 (L847–1266, holding Phases 1–6 detail); footer
  "Contributing to the CHANGELOG" L1269–1289. No link-reference definitions at the bottom.
- Guards: `release.yml:50-56` (`tag == Cargo.toml version` and
  `grep -q "^## \[${version}\]" CHANGELOG.md`), `publish.yml:48-53` (same grep), release-notes
  extraction `release.yml:134-138`; the beta publish script requires a prerelease version shape
  (`scripts/pypi-publish-beta.sh:12-16`, regex `^[0-9]+\.[0-9]+\.[0-9]+-(alpha|beta|rc)\.[0-9]+$`).
- `crates/tepochcalli/Cargo.toml:3` is `0.1.0-beta.26`; writing `## [0.1.0]` without bumping the
  version breaks both guards (the tag would also have to be `tepochcalli-v0.1.0`).
- `CONTRIBUTING.md:3` names the version, and §3.3 requires a full `just ci` before releasing; a
  stable version cannot use the beta publish script.

## Impact

| Dimension | Assessment |
| ----------- | ------------ |
| Users affected | subset — every vault updated to beta.26 (Item 1), local CUDA vaults (Items 2–4), old vaults across updates (Item 5) |
| Functionality | broken on Items 1–4 (MCP first open, misleading rebuild error, menu/TOML friction, large PDFs unindexed); Items 5–7 are policy/spec/doc debt |
| Data integrity | safe — Item 2's wrong code precedes any write; Item 4 leaves rows/report honest; Item 3's C3 does lose `precision` on rewrite |
| Reproducibility | Item 1 environment-specific (cold `.pyc` + 30 s host timeout); Items 2–4 deterministic on a 2 GiB CUDA card; Items 5, 7 deterministic |

## Environment

- **Platform:** Linux, NVIDIA GTX 1050 (2048 MiB), CC 6.1, fuseblk/NTFS-3G vault.
- **Version:** `tepochcalli 0.1.0-beta.26`, branch `release/v0.1.0`, HEAD `e3d3f29` (published on
  PyPI 2026-12-26).
- **Configuration:** `provider=local`, `device=cuda`, granite
  `ibm-granite/granite-embedding-311m-multilingual-r2`; vault roots `00-resources/`; host
  `opencode serve` spawning local-stdio `tepochcalli_mcp`.

## Proposed Solution

Steps only (no code), contract-first where a contract changes.

### Item 1 — startup timeout, bytecode pre-warm, startup log (P1)

1. **Managed timeout key + spec amendment:** extend the managed entry's `timeout` with a
   `startup` value (e.g. 180000 ms) in the payload `opencode.json` and the wizard's
   `expected_rag_entry` merge (sibling subkeys already preserved, `phase8.rs:171-204`); amend
   `spec-mcp-server.md:348` (currently freezes only `timeout.execution`) and the
   `int_phase_f8_mcp_merge` pin. A merge-key extension, not a new code.
2. **Pre-warm bytecode at the end of update:** after U3/U5, compile the new `mcp` + `flow`
   bytecode (compileall or an import check over new modules) so the first spawn does not pay cold
   `.pyc`.
3. **Additive startup log line:** in `__main__.py` after logging is configured, emit pid, version
   and monotonic start (plus the first `tools/list` once served) — log-only, no wire change.
4. **Move the `huggingface_hub` import** in `model_store.py:54` inside the download helper so MCP
   boot no longer pulls `hf_hub` via `embedder.py:58`.
5. **Do not preload torch/model at startup** (beta16 F5.4's rejection stands: it would make the
   host startup timeout worse).

### Item 2 — ordering, error code, `rag_status` device signal (P1)

1. **Move `_index_mismatch()` above `_guard_device()`** in `_refresh_once` (`server.py:384-385`)
   so a real mismatch takes the ADR-034 rebuild path, whose child preflight classifies the device
   failure as `E_INSUFFICIENT_VRAM`.
2. **No-mismatch device failure:** return `E_INSUFFICIENT_VRAM` (`cause=device_unavailable`,
   `free_mib/required_mib` from the preflight) or, at minimum, keep the device cause text in
   `message`/`fix_hint`; log the refused cause (amend the `spec-mcp-server` code table to allow
   `E_INSUFFICIENT_VRAM` from the pre-index guard).
3. **Optional `rag_status` device signal:** add an additive health signal so `rag_status`
   (`tools/rag_status.py:185-197`) does not read `ok` when the persisted device cannot run, and
   does not read `ok` on a 0-row index after an all-fail rebuild (revisit the `issubset` vacuity
   in `:26-29`).
4. **Tests:** mismatch + fake torch-without-CUDA takes the rebuild path and never returns
   `E_MODEL_INVALID`; child `E_INSUFFICIENT_VRAM` propagation through the parent; ordering
   regression test.

### Item 3 — Change Embedder contract amendment (P1 contract gap + P2)

1. **Amend the contract:** ADR-020 (2026-12-03 amendment) + ADR-023 C1/C2 +
   `spec-installer-wizard`/`spec-embeddings` (+ `docs/backlog/wizard-cli-vistas.md` V-11) to
   allow an installed-snapshot row in V-11 while keeping V-10 as the execution-mode selector and
   `NO_DEFAULT` intact. Row shape: `<hf-id> @ <sha7> (<weight>) [(active)]`, plus
   "Type a new HuggingFace ID" and "Cancel".
2. **Reuse the materialized snapshot SHA verbatim** (skip the HEAD re-pin for an installed row;
   offline-safe) instead of requiring HF metadata.
3. **Annotate contradictions:** mark the execution row unavailable when the persisted device is
   `cuda*` and no NVIDIA probe exists; distinguish "tool absent" from "probe failed" in
   `gpu_probe`/`hardware_lines` (`adapters/host.rs:204-234`, `ports/ui.rs:122-124`).
4. **Weight label:** show the preferred-format weight (same rule as `vram.py:110-172`) with an
   honest unit label instead of the raw directory sum (`embedder_snapshots.rs:29-51`,
   `ui_wizard.rs:213-227`).
5. **Preserve unknown `[embedding]` keys in C3** (`precision`, existing `trust_remote_code`) as
   `[chunking]`/`[extraction]` are preserved (`embedder_stages.rs:394-460`,
   `embedder_config.rs:125-142`).
6. **Tests per CODE_STYLE tiers:** pure parser/config tests, `int_` for menu/preservation,
   `e2e_` for the installed-row pick and offline behavior.

### Item 4 — local CUDA batch policy, CUBLAS classification (P1)

1. **Local CUDA batch policy:** smaller write window for `provider=local` + `cuda*` (e.g. 8–16,
   measured on the GTX 1050), `max_inflight=1` for that path; on PyTorch OOM or CUBLAS allocation
   failure: `torch.cuda.empty_cache()`, halve the window, retry down to leaf 1, then per-file
   `embed_failed` + `out_of_memory`. Keep the 64-window for the API path (FZ-2). Amend
   `spec-rag-engine` FZ-2 (`:452-461`) for the local window/concurrency.
2. **Classification fix:** add `cublas_status_alloc_failed` to `OOM_MESSAGE_TOKENS`
   (`config.py:456`); closed token `out_of_memory` unchanged (no wire change). Parent
   `embed_failed_cause` (`refresh_child.py:394-398`) prefers a classified cause over the first
   unclassified `Discarded` line.
3. **Keep the VRAM preflight as-is** — it is not the cause here; removing it contradicts
   ADR-035 §4.3 / ADR-036 §4.2 and would need a new ADR. Optionally measure
   `expandable_segments` (A6) if fragmentation persists.
4. **Tests:** classification unit tests (CUBLAS token), adaptive-window embed test, concurrency
   split test, wire `cause` test.

### Item 5 — permissions hygiene, counts, Update merge (P2)

1. **Prune the 26 shadowed deny rules** (324 → 298), update the two test assertions
   (`test_payload_permissions.py:176`, `test_opencode_payload_registration.py:111`), fix the
   spec counts (323/313 stale refs).
2. **Fix entry 242** `export PATH=[^$]*` to a glob the engine understands, or remove it.
3. **Extend the shadow detector** to the global array plus an effective-policy-set probe.
4. **If the owner approves**, amend ADR-024 §4.1/§4.2 to merge `permissions` during Update, with
   an `int_update` test over an old vault.

### Item 6 — Evidence note

- No code change; when Item 1's startup log lands, a future first-open failure will be
  diagnosable from the log.

### Item 7 — CHANGELOG unification (P2 doc task)

1. Draft one curated `## [0.1.0] - <date>` section (Keep a Changelog categories, target ≤~150
   lines), dropping `[Unreleased]` and all 26 beta sections; optionally keep a one-line pointer
   that full detail remains in git history/tags/PyPI.
2. Decide the version bump to `0.1.0` (`crates/tepochcalli/Cargo.toml:3`, `pyproject`, locks,
   `CONTRIBUTING.md:3`, `SPEC.md` references) and the date; a stable release cannot use the beta
   publish script — it needs tag `tepochcalli-v0.1.0` + `release.yml` + full `just ci`
   (CONTRIBUTING §3.3).

## Workarounds

> ⚠️ **WORKAROUND (Items 1–2)**
> After `tepochcalli update`, open the vault once, let the MCP time out, then restart OpenCode
> (or reopen the session); the second spawn reuses warm `.pyc` and connects. For Item 2, when
> `rag_status` shows `E_MODEL_MISMATCH` and `index_refresh()` returns `E_MODEL_INVALID`, set
> `device = "cpu"` in `.tepochcalli/tepochcalli.toml` (or fix the CUDA torch build) and rerun
> `index_refresh()`; the mismatch rebuild then proceeds.
>
> ⚠️ **WORKAROUND (Item 3)**
> Keep `[embedding] precision` / `trust_remote_code` in mind: re-add them after any
> `config embedder` Change operation until C3 preserves unknown `[embedding]` keys.
>
> ⚠️ **WORKAROUND (Item 4)**
> Index large PDFs one at a time, and consider `device = "cpu"` for the huge ones on a 2 GiB
> card until the local CUDA batch policy lands.

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-12-17 | beta.22 Obs. 2–3 ([beta22](fix13-beta22-field-observations.md)) | swap error surfaced opaque `INTERNAL`; `cuda*` over CPU torch precheck; remedy prescribed a call that could not be invoked |
| 2026-12-21 | beta.23 Obs. 7 ([beta23](fix14-beta23-field-observations.md)) | `fix_hint` prescribed the very `index_refresh()` that had just failed |
| 2026-12-22 | beta.24 ([beta24](fix15-beta24-field-observations.md)) | local large-PDF `embed_failed` and fetch/reindex loop; large-PDF OOM already present |
| 2026-12-23 | beta.25 ([beta25](fix16-beta25-field-observations.md)) | GTX 1050 2 GiB large-PDF `embed_failed` OOM; preflight added in beta.26 did not change the batch budget |
| 2026-12-17 | beta.16 F5.4 ([beta16](fix07-beta16-field-report.md)) | first-open/first-search cold cost and the host 30 s `startup` timeout documented before |

_Item 1 (first open after update) and Item 4 (large-PDF OOM) repeat across cycles; the batch
policy and the startup pre-warm are candidates for automation in the release checklist (TD-92)._

## References

- Field log: `tepochcalli-rag.log` (repo root, gitignored; copy of
  `../test/.tepochcalli/logs/tepochcalli-rag.log`, 1,095 lines, sha256 `0424acd2…aff1`).
- Code — MCP: `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/{__main__.py,server.py,embedder.py,backend.py,refresh_child.py,refresh_rebuild.py,errors.py}`,
  `tools/{index_refresh.py,rag_status.py}`.
- Code — flow: `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/{__main__.py,app.py,app_chunks.py,embed_batch.py,config.py,vram.py,model_store.py}`.
- Code — wizard: `crates/tepochcalli/src/application/{update.rs,phase8.rs,staging.rs,embedder_stages.rs,embedder_config.rs,embedder_options.rs,embedder_estimate.rs,embedder_snapshots.rs,snapshots.rs,installed.rs}`,
  `src/adapters/{ui_wizard.rs,host.rs}`, `src/ports/ui.rs`,
  `crates/tepochcalli/tests/int_phase_f8_mcp_merge.rs`.
- Payload: `obsidian-workspace/opencode.json` (timeout `:121-123`, permissions `:149-1770`).
- Tests: `tests/unit/test_payload_permissions.py`, `tests/unit/test_opencode_payload_registration.py`.
- Decisions: ADR-020, ADR-023, [ADR-024](../adr/adr-024-update-backup-merge.md),
  [ADR-034](../adr/adr-034-model-swap-wipe-rebuild.md),
  [ADR-035](../adr/adr-035-model-lifecycle-vram-y-modelo.md),
  [ADR-036](../adr/adr-036-retune-vram-precision-fp16.md).
- Specs: [spec-mcp-server](../../specs/spec-mcp-server.md),
  [spec-model-lifecycle](../../specs/spec-model-lifecycle.md),
  [spec-installer-wizard](../../specs/spec-installer-wizard.md),
  [spec-embeddings](../../specs/spec-embeddings.md),
  [spec-rag-engine](../../specs/spec-rag-engine.md),
  [spec-payload-permissions](../../specs/spec-payload-permissions.md).
- Prior diagnoses: [beta.16](fix07-beta16-field-report.md), [beta.22](fix13-beta22-field-observations.md),
  [beta.23](fix14-beta23-field-observations.md), [beta.24](fix15-beta24-field-observations.md),
  [beta.25](fix16-beta25-field-observations.md), [beta.26 criterion-2 bench](fix17-beta26-criterion2-bench.md).
- Release/docs: `CHANGELOG.md`, `CONTRIBUTING.md`, `.github/workflows/{release,publish}.yml`,
  `scripts/pypi-publish-beta.sh`, [TECH_DEBT.md](../TECH_DEBT.md) (TD-38, TD-92).

## Phase 6.15 execution note (2026-12-29)

- S1–S6 implemented on `release/v0.1.0` (contract first, then per-slice commits; `0.1.0` prepared, not tagged or published). Final review fixes on top: C3 drops the other provider's known keys on Change (no stale `api_key` survives a provider switch), and the embed down-shift is gated to the local-CUDA window only (API/CPU window 64 propagates OOM immediately, as before S2).
- **S2c measurement deferred (owner decision, 2026-12-29 — hardware available later):** the GTX 1050 window 8 vs 16 measurement was **not** run; no measurement is claimed. Window 8 remains unmeasured — the shipped guarantee on 2 GiB cards is the adaptive down-shift 8→4→2→1 with `max_inflight=1` for local CUDA. Residual: record per-file outcome, elapsed per document and peak VRAM on the GTX 1050 before trusting window 8 beyond the down-shift.
- `server.py` at 940 lines sits in the pre-existing 701–1000 band (justified per CODE_STYLE: the S1 gate/state wiring lives there; the new cause state was extracted to `refresh_state.py` instead of growing a new module surface in the server).

## Phase 6.15 post-close review pass (2026-12-29)

- **Applied on `release/v0.1.0` (`d1657f0`, `4b69d11`, `e75a1d3`):** P0 `refresh_child.py` moved back under 500 (helper moved to `refresh_rebuild.py`); B1–B7 behaviour fixes — C3 known-key drops incl. API→API (base `EMBEDDING_MANAGED_KEYS` + per-destination keys), honest `cuda_unavailable_note` on failed probe/AMD, refresh cause cleared at the start of each refresh attempt, prewarm gated on `written > 0`, weight line follows the active revision, staged-permissions skip logged + stage rationale, unreachable `EmbedderModelError` guard branch removed and device text classifier anchored; R1–R15 simplifications — shared V-11 snapshot selector (`SnapshotChoice`/`materialized_snapshots`/`prompt_snapshot_choice`, one `model_dir::default_dir` fallback), shared `EMBEDDING_MANAGED_KEYS`, server refusal context/factory, `vram_cause_from_text` in flow config, `GpuProbeOutcome::from_probe` + `HostProbe` hook + `HostFacts: Default`, `config_file_kind`/`write_doc_atomic`, `format_gb` removed, `hf_id_screen` moved, `ui_wizard.rs` 840; all Phase 6.15 coverage gaps closed with tests (C3 managed-key matrix and destination drops, snapshot pick with no download, menu annotation honesty, prewarm gating + log lines, staged-permissions skip/failure, `HostFacts` probe-outcome hook, V-11 selector).
- **Size verdicts after the pass (`wc -l`):** `embedder_config.rs` 973 (701–1000 justified in header), `embedder_snapshots.rs` 588 (501–700 justified by the required Tier-1 gap tests, recorded in `d1657f0`), `embedder_stages.rs` 500 (compliant), `update.rs` 683 (501–700 justified in header), `ports/ui.rs` 973 (701–1000 justified in header), `ui_wizard.rs` 840, `ui_wizard_model.rs` 217. Python after `e75a1d3`: `refresh_child.py` 474, `server.py` 940, `embed_batch.py` 122, `refresh_rebuild.py` 240, `embedder.py` 471, `refresh_state.py` 54, `tools/rag_status.py` 283, `config.py` 981 (701–1000 band, under 1000; +11 for the shared `vram_cause_from_text`).
- **Gates at the pass (final tree, `e75a1d3` + this docs commit):** `just quality` 1283 passed (83.66 s; was 1272 at phase close — +11 tests), `just rust-ci` 872 passed / 0 failed / 4 ignored (67 suites), `just md-lint` 0 issues / 108 files.
- **Residuals unchanged:** S2c GTX 1050 measurement deferred (owner); `just ci` still mandatory once before the future `tepochcalli-v0.1.0` tag; no tag, push or PyPI.

## Phase 3 final quality gate and coverage record (2026-12-30)

- **Scope:** whole Phase 6.15 range `75e35e2..4217b96` on `release/v0.1.0` (20 implementation/review commits plus two test-infrastructure commits): `9b1e053` closed the 5 actionable residual coverage gaps (7 new tests: composition-root `server.rag_status()` → `health.cause`, real stdio MCP wire `health.cause` with CPU-only `torch` stub, real `_release_cuda_cache()` body ×3, barrier-coordinated `refresh_state` concurrency, fail-closed `just pypi-publish-beta` guard); `4217b96` added `tests/e2e/test_mcp_device_cause_wire.py` to `scripts/test-mcp-wire.sh` so `just ci` executes the new wire contract (the script enumerated four files explicitly).
- **`just ci` — GREEN on the final tree:** `python-sync` 0; `quality` (lint + `ruff format --check` + `mypy --strict` + `python-test-unit`) **1289 passed in 83.25 s**; `test-mcp-tools` **82 passed in 616 s**; `test-mcp-wire` **34 passed in 383 s**; `test-engine` **86 passed, 1 warning in 690 s** (the sole warning is third-party `FutureWarning`: `cocoindex/ops/sentence_transformers.py:216`, `get_sentence_embedding_dimension` renamed); `test-converter` **12 passed in 71 s**; `test-acceptance` **10 passed in 2 s**; `bench-smoke` OK (`1640 ms` median Δ, cold index `22197 ms`); `rust-ci` **872 passed / 0 failed / 4 ignored** across 67 suites.
- **`just coverage` — RED (external Hugging Face API outage, not a code regression):** `5 failed, 1478 passed, 1 warning, 30 errors in 1766.16 s` (exit 1). Every failure traces to `httpx2.HTTPStatusError: Client error '401 Unauthorized'` from `https://huggingface.co/api/models/paraphrase-multilingual-MiniLM-L12-v2/tree/e8f8c211226b894fcb81acc59f3b34ba3efd5f42?recursive=true&expand=false` (`{"error":"Invalid username or password."}`): the local model snapshot cannot be prepared, cascading into missing snapshot/setup errors (30) and 5 downstream indexing/refresh assertions. Reproduced with plain `curl` **without any token** (no `HF_TOKEN`/`HUGGINGFACE_HUB_TOKEN` env or cached `~/.cache/huggingface/token`), so the 401 is server-side/egress-side. All `just ci` chunks had passed on the same tree minutes before.
- **Partial coverage recorded from this instrumented run (NOT a passing gate):** combining the 114 `.coverage.*` fragments produced `Combined 88 files, skipped 26` and `coverage report -m` → **TOTAL 4632 statements, 983 missed, 1062 branches, 159 partial, 76 %** (`fail-under=95`, exit 2). Touched modules in this partial measurement: `refresh_state.py` 90 %, `server.py` 91 %, `tools/rag_status.py` 96 %, `tools/index_refresh.py` 87 %, `refresh_rebuild.py` 83 %, `embed_batch.py` 82 %, `config.py` 77 %, `embedder.py` 73 %, `refresh_child.py` 56 % (depressed by the 35 tests whose fixtures were blocked by HF 401; `flow/.../__main__.py` 21 % and `model_store.py` 49 % likewise). No full-coverage figure is claimed until `just coverage` is re-run green.
- **Verdict:** `just ci` passes; the coverage gate FAILS on an external HF 401 and must be re-run once the API returns 200 before any `tepochcalli-v0.1.0` tag or release. No tag, push, PyPI or `CHANGELOG.md`/`BACKLOG.md` edit was made.

---

### Phase 3 coverage record — root-cause correction and final green gate (2026-12-30)

The "external Hugging Face API outage" verdict above was **incomplete**: the 401 is real
(`curl` without a token returns `401 Invalid username or password` on the pinned tree endpoint),
but the cold download path that hit it was caused by **test-worker state leakage**, not by an
unavailable HF service. With the warm snapshot present in the local HF cache (`~/.cache/huggingface`),
a hermetic run never contacts that endpoint.

- **Verified root cause (file:line evidence):** production `Config.apply_model_cache_env()`
  (`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:630-631`) writes
  `os.environ["SENTENCE_TRANSFORMERS_HOME"]` and `os.environ["HF_HOME"]` directly to
  `<vault>/.tepochcalli/models`, bypassing pytest's `monkeypatch`. In-process tests driving
  `provide_resources` (`app.py:339`), `_VaultSearchBackend.cited_chunks`
  (`mcp/tepochcalli_mcp/backend.py:341`) or `build_reader`
  (`adapters/lancedb_reader.py:120`) with a `tmp_path` vault leave that value in the xdist
  worker's environment; traced live in `test_model_lifecycle_beta26.py`,
  `test_embed_breaker_beta19.py` and `test_pipeline_integration.py`. Once leaked,
  `tests/model_cache.py:53-55` trusts external `HF_HOME` and resolves a phantom cache with
  no snapshot, so `offline_env()` returns `{}` (no `HF_HUB_OFFLINE`), `_link_stable_snapshot`
  creates no snapshot symlink, and `model_store.py:374` enters the cold download ⇒ 401.
  Temporary pre/post-test env tracing reproduced the exact transition and the 35 failures
  before the fix; all diagnostics were removed afterwards.
- **Second leak of the same class:** full-suite workers also inherited `litellm` from the TD-97
  collection-time pre-import (`tests/unit/test_latency_gate_beta18.py:22`), while only three
  unit modules scrubbed `sys.modules`, making the M3(a)/M3(b) zero-LLM canaries order-dependent.
- **Fix (test infrastructure only, zero production edits, no live tests skipped or lowered
  thresholds):** `tests/conftest.py` adds an autouse fixture restoring the four model-cache
  env vars and LLM `sys.modules` entries around each test, plus `pytest_collection_finish`
  snapshotting the collection baseline; `tests/worker_isolation.py` shares the baseline helper
  with the two M3 canaries (`test_pipeline_integration.py`, `test_mcp_search.py`).
  `scripts/python-coverage.sh` now exports absolute `PYTHONPATH`, `COVERAGE_PROCESS_START`
  and `COVERAGE_FILE` (refresh children spawn with `cwd=<vault>` and previously lost their
  coverage fragments), and `tests/conftest.py` extends `convert_worker._ENV_ALLOWLIST` only
  while coverage runs so the conversion child also reports coverage.
- **Regression guards:** `tests/unit/test_suite_env_isolation.py` (polluter/victim pair: RED
  before the fixture, GREEN after) and two `refresh_lock` platform/error-branch tests
  (`tests/unit/test_refresh_lock_branches.py`) closing the genuine residual coverage gap.
- **Final `just coverage` — GREEN:** `1517 passed, 1 warning in 1720.84 s (0:28:40)`,
  `Combined 122 files, skipped 36`, `coverage report -m` →
  **TOTAL 4636 statements, 209 missed, 1062 branches, 76 partial, 95 %** (`fail_under=95`,
  exit 0). `just python-lint`, `just python-fmt-check` and `just python-typecheck` green.
  No tag, push, PyPI release or `CHANGELOG.md`/`BACKLOG.md` edit was made.

---

### Five-axis review of Phase 6.15 (`75e35e2..0de1e24`) and fixes (2026-12-30/31)

Scope: 24 commits, 96 files, +5789/−2101, reviewed on five axes (correctness, readability, architecture, security ×4 reviewers, performance ×2); every P1 was re-verified in the tree before acceptance. Verdict at `0de1e24`: **0 P0, 16 P1, ~35 P2**.

- **P1 fixed:** forged child failure line (`refresh_child` anchor); `cause=` moved ahead of the 300-char detail; `search` device failures now `E_INSUFFICIENT_VRAM` (spec table row updated); down-shift armed by an explicit `is_local_cuda` flag; `spec-rag-engine` FZ-2 beta.27 amendment (window 8 / `max_inflight=1`, down-shift, scan-level semaphore, residual S2c); stable-0.1.0 silent trail lines (`warn_event`/`emit_warn`); `opencode.json` written `0600` with `create_new` + `O_NOFOLLOW`; Update permissions replacement warned with the U1 backup; the "does not claim they have landed" statuses flipped; TD-32/100/105 figures refreshed; the three >1000 Rust test files split (all now ≤500, `int_phase_f8_mcp_merge` 593); publish/release workflow guards (main ancestor, tag checkout, conditional prerelease, no `--clobber`).
- **Owner decisions:** extend `E_INSUFFICIENT_VRAM` to `search`; warn (do not change) the wholesale permissions policy; fix all three workflow gaps; document rather than change the local-CUDA window; split the three test files.
- **Accepted / deferred as TD-109…TD-113:** module-global `refresh_state` (four test reset fixtures); `embedder_snapshots` responsibilities and no Rust/Python weight parity pin; compressed `"device=cpu"` hint and the `required_mib=0` sentinel; e2e pre-warm skip without `python3`; pre-existing 501–1000 band files without a recorded justification.
- **Rejected finding:** rejecting symlinked weight files (AB-02) — HF snapshots link to `../../blobs/` (`snapshots.rs:75-78`); only `weight_map` components are restricted to `Normal`/`CurDir` and `list_snapshots` stops following a symlinked snapshot dir.
- **Gates after the fixes (tree `7a46de3`):** `just quality` 1305 passed · `just rust-ci` 880/0/4 · `just md-lint` 0 issues / 108 files · `test-mcp-tools` 82 · `test-mcp-wire` 34 · `test-engine` 86 (+1 third-party `FutureWarning`) · `test-converter` 12 · `test-acceptance` 10 · `just coverage` **1529 passed, 1 warning in 1656.49 s; Combined 122 files, skipped 36; TOTAL 4654 statements, 210 missed, 1064 branches, 76 partial — 95 %, exit 0**. `bench-smoke` and `rust-wheel-verify` were not re-run after the fixes.

---

### Ship review of the 0.1.0 release candidate (`c4c6f49`) and corrections (2026-12-31)

Scope: release candidate 0.1.0 (delta `main..HEAD`: 255 commits, 489 files at `c4c6f49`; last release `0e27999`, `tepochcalli-v0.1.0-beta.16`). Phase 0 found no product UI (the only `.html` is a payload skill asset), so `accessibility-tester` was skipped. Specialists: code-reviewer, security-auditor, test-engineer, dependency-manager.

- **Verdicts at `c4c6f49`:** code-reviewer GO conditional (0 P0; P1-1 "publish path untested on the tree" closed by running `just bench-smoke` Δ 1723 ms + `just rust-wheel-verify` OK; P1-2 `health.cause` not stamped on the rebuild path confirmed against `specs/spec-mcp-server.md:149,488`); security GO (0 Critical/High/Medium, 3 Low: refresh-child inherited full env, `tepochcalli.toml.tmp` without `create_new`/`O_NOFOLLOW`, `uv` unpinned in `wheels.yml`); test-engineer GO (1529 = 1305+224 arithmetic exact, skips justified, no live test removed; 1 P1: workflow guards pinned by no test); dependency-manager GO (no CVE beyond the accepted pillow CVE-2026-137940 in TD-108(e); THIRD-PARTY gaps TD-73; 6 Low). P2: 8 active broken links, stale `spec-installer-wizard` clause, stale workflow headers, TECH_DEBT recount (77, not 80), `installer_venv.rs` 1235 / `config_migration.rs` 615 unrecorded, stale README rows, `venv.bad` untracked locally.
- **Owner decisions:** fix all actionable P1/P2/Low; fix both stale README lines; CHANGELOG date to 2026-12-31; fix the refresh-child env allowlist now; prepare only (no push, PR, tag or PyPI).
- **Commits `c4c6f49..7e97b25` (10):** `66a53df` rebuild cause stamped with `provider|model|device` (`refresh_state.config_stamp`, `server._config_stamp` delegates) + regression test; `fbc90fc`+`7f5f735` explicit refresh-child allowlist (base `convert_worker.env_allowlist()` + local-model/cache/config/TLS/proxy vars; `VAULT_ROOT` fixed; NO provider key vars — first regression: the API mismatch-rebuild path also spawns the child and needs `env_name_api_key`, fixed by adding only the configured name read from the vault config; caught by 3 `test_mcp_swap_rebuild_beta23` failures); `7e97b25` allows the two coverage-harness vars (`COVERAGE_PROCESS_START`, `COVERAGE_FILE` — without them subprocess fragments were lost and coverage read 94 %) + 6 branch tests; `926823a` `write_private` `create_new` + one retry and symlinked `.tepochcalli/` rejected (2 unix tests); `9e433c2` e2e pins the permissions-replacement warning text + backup path (logging-fallback env because the trail truncates at 100 cols); `ed50d1c` `wheels.yml` pins `setup-uv@07a047e` 0.13.16 and workflow headers updated; `9978774` workflow-guard test, POSIX `0700`/`0600` log asserts, explicit isolation ordering guard; `7ec9fd1` 8 active links fixed (`deprecated/` targets, `../docs/diagnosis/`), `spec-installer-wizard` clause (`emit_warn`, permissions stage, U1 backup warning), TECH_DEBT recount 70 TD / 82 rows pending, TD-113 extended, TD-114…TD-118 added, CONTRIBUTING figures; `9f581dc` README stale rows + CHANGELOG `2026-12-31`.
- **Residuals:** TD-109…TD-118; S2c (GTX 1050 window 8 vs 16) deferred; Windows TD-52; no network advisories (`pip-audit`/`cargo audit`) and no local gitleaks run; the workflow guards rest on GitHub-side settings not readable offline (fail-closed).
- **Gates (final tree `7e97b25`):** `just ci` exit 0 on `7f5f735` in **2508 s (41m48s)** — `quality` 1308 passed (339 s pytest), `test-mcp-tools` 82 (693.56 s, 700 s recipe), `test-mcp-wire` 34 (333.16 s), `test-engine` 86 +1 third-party warning (667.70 s), `test-converter` 12 (58.10 s), `test-acceptance` 10 (1.71 s), `bench-smoke` Δ 1467 ms < 10 000, `rust-ci` 882/0/4. Delta after `just ci` (`7e97b25`): `just quality` **1314 passed** (66.18 s), `just coverage` **1538 passed, 1 warning in 1899.28 s; Combined 122 files, skipped 36; TOTAL 4669 statements, 201 missed, 1066 branches, 73 partial — 95 %, exit 0** (first run read 94 % because the allowlist stripped coverage vars); `just bench-smoke` Δ 1614 ms < 10 000; `just rust-wheel-verify` OK (`tepochcalli-0.1.0`, 961 payload files = `git ls-files`, `uvx tepochcalli 0.1.0`); `just md-lint` 0 issues / 108 files. Tree clean; branch 213 commits ahead of `develop` and 265 ahead of `main`; **no push, PR, tag or PyPI**.

---

_Diagnosis created for the beta.26 field cycle (owner report, 2026-12-29). Update this file if a
fix reveals additional insights._
