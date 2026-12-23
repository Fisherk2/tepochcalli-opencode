# Close diagnosis — Field observations on beta.25 (beta.26 cycle)

> Field cycle over `0.1.0-beta.25` (owner, 2026-12-23, clean install on Linux, GTX 1050 2048 MiB): four large PDFs fail
> with an opaque `embed_failed`, and a model swap cannot land — the long-lived MCP process still holds the old model
> on the GPU, so the fresh rebuild child dies CUDA-OOM in preflight. Root cause (proven vs inferred), observability
> gaps, test blind spots, owner-approved direction (A+B+C + observability) and honest workarounds follow.

**Issue:** Owner field report — clean install + swap, `0.1.0-beta.25`
**Date:** 2026-12-23
**Severity:** high (functionality broken on 2 GiB local-GPU setups; data integrity safe)
**Status:** diagnosed

---

## Summary

On a 2 GiB GPU (`GTX 1050`, CC 6.1, `provider=local`, `device=cuda`) the first clean `index_refresh()` indexed 3 of
7 scanned files and silently failed 4 large PDFs (`embed_failed`, no cause in the log or wire). Swapping the embedder
to `sentence-transformers/paraphrase-multilingual-mpnet-base-v2` via `uvx tepochcalli config embedder` without
restarting OpenCode then made every `index_refresh()` return `E_MODEL_MISMATCH`: the fresh rebuild child cannot load
the new model because the parent MCP process still holds ~1974 MiB of VRAM (old granite model + CUDA context).
Live `nvidia-smi` proved the retention; the child's preflight fails before any wipe, so ADR-034's data-safety
boundary held (rows and sidecar intact). Two distinct problems: **S2** (swap blocked; root cause proven) and **S1**
(large-PDF `embed_failed`; inner cause swallowed, CUDA OOM is inference only). **S3** names the observability gaps
that hid both.

## Symptoms

- **Clean install** (`ibm-granite/granite-embedding-311m-multilingual-r2`): before, `rag_status` showed
  `configured_roots=["00-resources"]`, `available_roots=7`, `last_refresh_roots=[]`, `health ok`. `index_refresh()`
  returned `scanned=7`, `indexed=3`, `skipped=4`, `locked=false`, `elapsed_ms=897895`; `files[]` shows 2 indexed PDFs
  (16-pages.pdf, ejemplo.pdf) and 4 `error` entries `reason="embed_failed"` (1313-pages.pdf, 952-pages.pdf,
  `libros variados/444-pages.pdf`, `software/335-pages.pdf`) with no detailed cause. After: `rows=44`,
  `model_matches_config=true`, `db_size_bytes=919785`, `last_refresh` set; no `E_*` on the wire.
- **Counts reconciliation (not a contradiction):** `00-resources/` holds 6 PDFs + `ejemplo.md` (+ `.gitkeep`,
  ignored) ⇒ `scanned=7` = 6 PDFs + `ejemplo.md`; `indexed=3` = 2 small PDFs + `ejemplo.md`; `skipped=4` = the error
  files. `files[]` lists binary documents and problem entries only, so it has 6 entries (2 indexed PDFs and 4 errors)
  and omits `ejemplo.md`.
- **Swap without restart** (`config embedder` → mpnet, TOML written; MCP left running): two `index_refresh()` calls
  → `E_MODEL_MISMATCH` (legacy alias `INDEX_STALE_MODEL`), no counters, no `files[]`; rows remain 44,
  `model_matches_config=false`, `last_refresh` and `db_size` unchanged; `rag_status` shows
  `health.state="degraded"`, `health.reason="E_MODEL_MISMATCH"`. The current `fix_hint` only points to
  `.tepochcalli/logs/tepochcalli-rag.log` and `config embedder`, without naming the parent VRAM.
- **Field log** (`tepochcalli-rag.log` at repo root, byte-identical to the vault's
  `.tepochcalli/logs/tepochcalli-rag.log`, 58 lines, read-only):
  - Lines 1–15: `refresh: started (roots: 00-resources)`; line 2 loads the granite model from
    `.tepochcalli/models/ibm-granite__…@4439…`; six PDF `extracting`/`extracted` lines (1865, 12007, 336063, 534667,
    581815, 590683 ms); line 8 is a benign PDF copy-protection warning.
  - Lines 16–51: four `Discarded <path>: embed_failed — _EmbedPhaseError: embed phase failed`, each with a traceback
    ending `app_chunks.py:476 RuntimeError: embed_failed`. All four are genuine embed-segment failures, not
    breaker-abort cascades (not "embed breaker tripped"; all four passed `breaker.check()` before extraction). Line 52:
    `refresh: fin scanned=7 indexed=3 skipped=4 elapsed_ms=897895`.
  - Lines 53–58 (two swap attempts): `mismatch_detected` (`index_models: ["ibm-granite/…"]`, `expected_model:
    "sentence-transformers/paraphrase-multilingual-mpnet-base-v2"`), `fresh_refresh_failed` (`kind="rc_nonzero"`,
    `rc=1`, `stderr_tail` ending with `tepochcalli_flow refresh: AcceleratorError("CUDA error: out of memory\nSearch
    for cudaErrorMemoryAllocation…")`), then `mcp_tool_error` (`index_refresh`, `E_MODEL_MISMATCH`).
- **Live evidence** (2026-12-23, `nvidia-smi`): GTX 1050, 2048 MiB total, 1990 used; compute apps `kwin_wayland`
  7 MiB, `Xorg` 4 MiB, and one `.tepochcalli/venv/bin/python -m tepochcalli_mcp` (PID 15088) holding **1974 MiB**
  (cwd the test vault, parent `/usr/bin/opencode serve --service`, PID 8017). Closing the OpenCode session did
  **not** kill the MCP process (still alive, 1974 MiB, 1h02m elapsed): closing a session is not a reliable
  model-release mechanism.

## Root Cause

### S2 — Swap blocked by VRAM held in the long-lived MCP parent (proven)

- First clean `index_refresh` has no mismatch (empty index), so `server.py:755-756` runs `refresh_blocking(...)`
  **in** the long-lived MCP process. The lifespan `provide_resources` (`app.py:319-344`) calls
  `builder.provide(EMBEDDER, _build_embedder(...))` (`app.py:341`); `_build_embedder` (`app.py:138-206`) builds
  `SentenceTransformerEmbedder(path, device=cuda)` (lazy); `_get_model()`
  (`cocoindex 1.4.0 ops/sentence_transformers.py:108-120`) loads granite on CUDA at the first schema/embed.
- Strong references persist for the process lifetime: `ContextProvider.provide` stores `_values[key]`
  (`cocoindex/_internal/context_keys.py:177-178`); the provider lives in the global lazy default `Environment`
  (`_internal/environment.py:443-455,455,497`); `app = coco.App(...)` is a module singleton (`app.py:638`).
  `coco.stop()` is never called in flow/mcp; `ContextProvider.aclose` only closes `_exit_stack`
  (`context_keys.py:271-272`), not `_values`, and `LazyEnvironment._shutdown_at_exit` does not stop the env
  (`environment.py:618-640`). The old `self._model`, PyTorch's CUDA caching allocator and the CUDA context stay
  resident.
- After `config embedder` (TOML-only, no restart), `_config_stamp` (`server.py:178-189`) makes `_config_snapshot`
  re-read (`:203-217`) and `_backend()` rebuild (`:220-247`), but the write embedder in the CocoIndex env is never
  re-provided (lifespan ran once). The mismatch path (`server.py:637-653`) spawns
  `[sys.executable, "-m", "tepochcalli_flow", "refresh", "--rebuild"]` (`server.py:435-541`, argv `:479-490`).
- Child: `flow/__main__.py:306-339,559-629` → `refresh_blocking(rebuild=True)` (`app.py:776-886`): lock (`:831`),
  latency gate (`:849-850`), `_rebuild_preflight` (`:857`, defined `app.py:682-699`) **before**
  `_wipe_rebuild_artifacts` (`:858`). Preflight builds the new embedder and embeds `CONTROL_PHRASE`
  (`__main__.py:45`), calling `SentenceTransformer(...).to("cuda")` via `_get_model()` **outside** the `try` that
  handles OOM in the CocoIndex op (`ops/sentence_transformers.py:144-145` vs `:145-164`). With ~74 MiB free,
  `torch.cuda.AcceleratorError("CUDA error: out of memory…")` is raised; `__main__.py:620-622` prints
  `tepochcalli_flow refresh: {exc!r}` and exits 1. The parent logs `fresh_refresh_failed` (`server.py:497-499`) and
  raises typed `E_MODEL_MISMATCH` (`server.py:652-653`).
- The wipe is never reached (preflight fails first) — correct ADR-034 behavior: rows and sidecar intact, breaker
  unarmed in rebuild (`app.py:865-867`), anti-vacío postcheck (`server.py:681-695`), ADR-034 tests. The long-lived
  server can also hold a **second** model: read path `_backend_instance` → `_reader` → `_read_embedder` → another
  `SentenceTransformerEmbedder` (`mcp/backend.py:225-244`, `mcp/embedder.py:307-330,359-382`); both cached for the
  process lifetime, impossible together on 2 GiB (esp. MPNet F32 1061 MiB). `mcp/__main__.py:87-95` blocks on
  stdio; only `BrokenResourceError`/`ClosedResourceError` exit; no idle timeout; daemon threads.

### S1 — Four large PDFs `embed_failed` (inner cause swallowed; OOM is inference)

- **Swallowed inner cause:** `app_chunks.py:278-302` wraps the whole embed segment in
  `raise _EmbedPhaseError("embed phase failed") from exc` (`:301-302`); `app.py:420-449` logs only the wrapper
  (`:443-448`), and `provider_cause_token` (`flow/config.py:413-436`) has no branch for torch/accelerator OOM →
  returns `None` → `_CoreFailure.cause=None`. The log tracebacks are the thin layer `index_file` raising
  `RuntimeError(reason)` (`app_chunks.py:446-476`), **not** the embed cause. The log does **not** prove OOM.
- **Candidate ranking (inference):** (1) **most likely** CUDA allocator failure inside `model.encode` surviving
  CocoIndex 1.4.0 `RetryWithSmallerBatch` down to leaf size 1 (or fragmentation) in the parent with one granite copy
  resident — consistent with ~74 MiB free; (2) refuted: load-time OOM (log line 2 loaded the model before
  extractions); (3) possible but invisible: any other embed-segment error, equally swallowed (no deadline/timeout
  in tepochcalli).
- **Concurrency/retry context:** four large docs overlap via `max_inflight=4` (`app_chunks.py:495-525`) with per-doc
  windows `EMBED_BATCH_SIZE=64` (`embed_batch.py:19`), up to 256 pending calls; `runner=coco.GPU` serializes batch
  bodies; `encode` micro-batches at 32. `ops/sentence_transformers.py:122-165` catches OOM inside `model.encode` and
  raises `RetryWithSmallerBatch`; `_internal/batching.py:124-156` halves recursively and at len 1 raises the
  original (`split_cause` `:86-93`); options in `_internal/function.py:1937-1963`; runner in-process by default
  (`_internal/runner.py:436-442`, opt-in `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1`, `:494-525`).

### Memory math (verified configs; allocations are estimates)

- **Granite:** `config.json` `dtype: bfloat16`, ModernBertModel, 22 layers, hidden 768,
  `max_position_embeddings: 32768`; `model.safetensors` 623,341,952 B → **~595 MiB BF16 weights** (transformers
  5.27.1 `dtype="auto"` honors config dtype: `modeling_utils.py:4205,4237-4238,811-892`;
  `configuration_utils.py:443-448`; `low_cpu_mem_usage` silently popped `modeling_utils.py:4231`).
- **MPNet:** XLM-R, 12 layers, hidden 768, `max_position_embeddings: 514`; `model.safetensors` 1,112,201,288 B →
  **~1061 MiB F32**. Its `sentence_bert_config.json` has **`max_seq_length: 128`** while chunks are ~401 tokens
  (1536 bytes / 192 overlap, chars/4 estimate) → **silent truncation of roughly two thirds of each chunk**, a
  retrieval-quality risk independent of VRAM.
- **Estimates (no in-process allocated/reserved measurement possible read-only):** granite BF16 forward ≤32, S≈400
  → ~250–500 MiB activations; CUDA context 200–400 MiB; one MPNet F32 copy alone ~1.39–1.74 GiB fits a clean 2 GiB
  card with modest margin; two MPNet copies impossible; granite BF16 + MPNet F32 in separate processes ~2.16+ GiB
  does not fit.
- **Versions:** test vault venv `cocoindex 1.4.0`, `sentence_transformers 6.3.0`, `transformers 5.27.1`,
  `torch 2.14.1+cu126`; repo venv `torch 2.15.0+cpu`. Verified: sentence-transformers 6.3.0 and CocoIndex 1.4.0
  expose no unload/close API; torch offers `empty_cache` + `mem_get_info` only; CocoIndex env context values are
  never closed by `env.close`.

### S3 — Observability gaps (minimal)

- Log `_EmbedPhaseError.__cause__` type and scrubbed detail ≤300 on the `Discarded` line (reuse `_scrub_secret`);
  add a closed local token for OOM/device in `provider_cause_token` (e.g. `out_of_memory` / `device_error`) and
  consume it.
- Child failure capture should include the `tepochcalli_flow refresh: <Exc>` line (not only the last 500-char stderr
  tail) and label phase preflight vs pass; `fresh_refresh_failed`/`fresh_refresh_done` carry a closed cause; add
  PID/phase to refresh log lines (`progress.py` has no pid/ts). `postcheck_passed.models_after` is always `[]`
  (`server.py:747`) — misleading; fix. Wire remains unchanged (no free text, no secrets).

### Test blind spots (why the suite passed)

- Real swap/rebuild tests use fake embedders on CPU: `tests/unit/test_mcp_swap_rebuild_beta23.py:32-61,38-48,707`
  (`FakeEmbedder` 8d via subprocess script; fake litellm 16d). All real-engine swap tests cross dimensions 8→16
  (`:284,800-806,829,850`), which recreates the LanceDB table and hides row retention; the `:800-806` docstring
  claim that the partial-purge test fails pre-ADR-034 is inaccurate because of that dim change.
- `_wire()` resets `_backend_instance`/`_config_cache`/`_last_refresh_roots_state` (`:76-83`) and index A is a
  one-shot subprocess (`:307-316`), so no long-lived parent-with-model state exists. The "preflight" test
  (`:850-864`) fails `embed()`, not model-load OOM. No tests reference `_rebuild_preflight`,
  `_wipe_rebuild_artifacts`, `_first_embed_failed_cause`, `embed_failed_cause`, `fresh_refresh_done`,
  `error_files`/`error_reasons`. Real CPU tests use MiniLM 384d on tiny corpora
  (`tests/integration/test_pipeline_integration.py:137-186`). No test asserts the MCP server does not retain a
  local model.
- **Caveat:** the beta.24 diagnosis claim of "2 failed pre-fix" (`docs/diagnosis/beta24-field-observations.md:54-56`)
  is questioned by static reading — flag for re-verification; do not edit beta24 here. **Systemic pattern:**
  beta.16→beta.25 each carried an embedder/swap/GPU/provider observability failure; TD-92 (real GPU verification)
  remains open across beta.22–24.

## Impact

| Dimension | Assessment |
| ----------- | ------------ |
| Users affected | subset — local provider on ≤2 GiB GPUs (and any hot-session swap) |
| Functionality | broken on those setups (swap cannot land; large docs not indexed) |
| Data integrity | safe — ADR-034 preflight fails before any wipe; rows/sidecar intact |
| Reproducibility | environment-specific (evidence: 2 GiB card + long-lived MCP process) |

## Environment

- **Platform:** Linux, NVIDIA GTX 1050 (2048 MiB), compute capability 6.1.
- **Version:** `tepochcalli 0.1.0-beta.25`, branch `release/v0.1.0`, HEAD `5cab042`.
- **Configuration:** `provider=local`, `device=cuda`; model granite
  (`ibm-granite/granite-embedding-311m-multilingual-r2`) then swapped to
  `sentence-transformers/paraphrase-multilingual-mpnet-base-v2`; vault roots `00-resources/`; parent
  `opencode serve --service` spawning local-stdio `tepochcalli_mcp`.

## Proposed Solution

Owner-approved direction — **A + B + C + observability** (steps, no code):

1. **Observability first (S3):** log `_EmbedPhaseError.__cause__` type + scrubbed detail ≤300; closed local cause
   tokens for OOM/device in `provider_cause_token`; capture the child's `tepochcalli_flow refresh: <Exc>` line and
   phase (preflight vs pass) in `fresh_refresh_failed`/`fresh_refresh_done`; PID/phase on refresh log lines; fix
   `postcheck_passed.models_after`. These observability changes are log/event-only; the wire change is the new
   typed `E_*` error in item 4.
2. **Model lifecycle — A:** route all local write refreshes (`index_refresh` normal Δ and `add_source` with local
   provider) through a fresh `tepochcalli_flow refresh` child that exits; parent never loads the local write
   embedder; reuse `_run_fresh_refresh_subprocess`/`run_refresh` JSON contract and the wizard's spawn path; pass
   ephemeral `directories` where needed; keep the API provider in-process (no GPU weight) — state as option.
3. **Model lifecycle — B + C:** before spawning an index child, release the parent read model (drop
   `_backend_instance._reader` references, `gc.collect()`, `torch.cuda.empty_cache()` only if CUDA is initialized)
   and lazy-load on next search; add `[embedding] idle_unload_seconds` with **default 300 s** (0 disables) for the
   read-model idle unload, reloading lazily; the first query after an unload or index is cold; enforce the
   single-model residency rule on small GPUs.
4. **VRAM preflight:** in the child before model load, compare `torch.cuda.mem_get_info()` against a conservative
   estimate (weights + context + worst forward) and return a **new typed `E_*` error code** for insufficient
   VRAM/OOM (to be added to the `spec-mcp-server` error table by ADR-035), with closed `details.cause` token (e.g.
   `out_of_memory` / `device_unavailable`) and an actionable `fix_hint` with free/required MiB, replacing the opaque
   `AcceleratorError`/`E_MODEL_MISMATCH` outcome; never wipe on preflight failure (ADR-034 intact).
5. **Keep CocoIndex `RetryWithSmallerBatch`** (do not reinvent halving). Optional only if measurements demand:
   custom op with `max_batch_size=16`/`encode(batch_size=16)`, and/or
   `PYTORCH_ALLOC_CONF=expandable_segments:True`. Guard granite staying BF16 (forcing fp32 doubles to ~1190 MiB);
   evaluate MPNet precision (fp16/bf16 ~530 MiB needs a custom op) and MPNet `max_seq_length=128` truncation
   (quality eval) after measurement. **CPU fallback** must be explicit/degraded, never silent; granite-311m on CPU
   likely misses search <500 ms and indexing <30 s — state tradeoffs.
6. **Contract:** ADR-035 + spec amendments (`spec-mcp-server`, `spec-rag-engine`, `spec-embeddings`) covering the
   model lifecycle, `[embedding] idle_unload_seconds` (default 300 s, sanitized), and the new `E_*` code.
7. **Tests:** same-dimension partial/all-fail retention; preflight-before-wipe ordering and wipe-guard tests
   (empty/vault-root/ancestor/equal/symlink, lock + sidecar preserved, idempotent); observability events/scrubbing;
   hot-session TOML rewrite without cache reset; structural invariant that the long-lived MCP process never loads
   or retains a local write model; empty-vault anti-vacío boundary; local-provider preflight path; GPU-gated field
   smoke in the release checklist (TD-92). Measurements with free GPU: parent CUDA context floor after unload +
   `empty_cache`; cold child load time; MPNet with parent context; single-copy batch thresholds.
8. **Document tradeoff:** first search after an index/idle unload is cold (>500 ms on the first query; the warm-up
   benchmark already excludes cold; TRD stable-index note).

## Workarounds

> ⚠️ **WORKAROUND (partial, honest)**
> Terminate the vault's `tepochcalli_mcp` process (or restart `opencode serve --service`) — not merely closing the
> OpenCode session, which left the process alive with 1974 MiB. After the process is gone, a swap to MPNet F32 can
> load alone (~1061 MiB) and rebuild. This does **not** fix S1's per-file embed failures on large PDFs / 2 GiB, nor
> the absence of unload after indexing; it is not a full fix.

## Recurrences

| Beta | Similar observation | Variation |
| --- | --- | --- |
| [beta.16](beta16-field-report.md) | Parallel race / rows unchanged | early embed concurrency |
| [beta.17](beta17-field-report.md) | OpenRouter swap | provider swap failure |
| [beta.18](beta18-field-report.md) | Provider failures as corrupt PDFs / `embed_failed` | opaque classification |
| [beta.19](beta19-field-report.md) | CUDA stale torch / extra flip | device/extra mismatch |
| [beta.20](beta20-pdf-limits.md) | PDF limits | extraction bounds |
| [beta.21](beta21-field-observations.md) | Status / TOML / observability | config visibility |
| [beta.22](beta22-field-observations.md) | Opaque `INTERNAL` + CUDA over CPU torch | device gate |
| [beta.23](beta23-field-observations.md) | Install green with unusable CUDA + false partial reseal | verification gap |
| [beta.24](beta24-field-observations.md) | Infinite ~950 s rebuilds + retained rows + swallowed `embed_failed` | retention vs residue |
| beta.25 (this) | GTX 1050 2 GiB large-PDF `embed_failed` + parent VRAM swap OOM | write-path in-parent retention |

## References

- Field log: `tepochcalli-rag.log` (repo root, gitignored; byte-identical to the vault's
  `.tepochcalli/logs/tepochcalli-rag.log`; 58 lines).
- Code: `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/{server.py,backend.py,embedder.py,__main__.py}`,
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/{app.py,app_chunks.py,__main__.py,config.py,embed_batch.py}`,
  pinned
  `site-packages/cocoindex/{ops/sentence_transformers.py,_internal/{batching.py,context_keys.py,environment.py,function.py,runner.py}}`,
  pinned `site-packages/transformers/{modeling_utils.py,configuration_utils.py}`.
- Tests: `tests/unit/test_mcp_swap_rebuild_beta23.py`, `tests/integration/test_pipeline_integration.py`; TD-92 in
  [docs/TECH_DEBT.md](../TECH_DEBT.md).
- Decisions/specs: ADR-020, ADR-021, ADR-023, [ADR-034](../adr/adr-034-model-swap-wipe-rebuild.md);
  [spec-mcp-server](../../specs/spec-mcp-server.md) and [spec-embeddings](../../specs/spec-embeddings.md) (ADR-034
  amendment).
- Prior diagnoses: [beta.22](beta22-field-observations.md), [beta.23](beta23-field-observations.md),
  [beta.24](beta24-field-observations.md).
- Official docs consulted: <https://cocoindex.io/docs/programming_guide/function.md> (batching, `runner=coco.GPU`,
  `RetryWithSmallerBatch` half-split to 1), <https://cocoindex.io/docs/programming_guide/context.md>,
  <https://cocoindex.io/docs/advanced_topics/multiple_environments.md>,
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/docs/sentence_transformer/usage/efficiency.rst>,
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/skills/train-sentence-transformers/references/troubleshooting.md>,
  <https://github.com/pytorch/pytorch/blob/v2.14.1/docs/source/notes/cuda.md>.
