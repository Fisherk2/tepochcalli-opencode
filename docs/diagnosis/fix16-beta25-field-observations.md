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
- **Caveat:** the beta.24 diagnosis claim of "2 failed pre-fix" (`docs/diagnosis/fix15-beta24-field-observations.md:54-56`)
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
| [beta.16](fix07-beta16-field-report.md) | Parallel race / rows unchanged | early embed concurrency |
| [beta.17](fix08-beta17-field-report.md) | OpenRouter swap | provider swap failure |
| [beta.18](fix09-beta18-field-report.md) | Provider failures as corrupt PDFs / `embed_failed` | opaque classification |
| [beta.19](fix10-beta19-field-report.md) | CUDA stale torch / extra flip | device/extra mismatch |
| [beta.20](fix11-beta20-pdf-limits.md) | PDF limits | extraction bounds |
| [beta.21](fix12-beta21-field-observations.md) | Status / TOML / observability | config visibility |
| [beta.22](fix13-beta22-field-observations.md) | Opaque `INTERNAL` + CUDA over CPU torch | device gate |
| [beta.23](fix14-beta23-field-observations.md) | Install green with unusable CUDA + false partial reseal | verification gap |
| [beta.24](fix15-beta24-field-observations.md) | Infinite ~950 s rebuilds + retained rows + swallowed `embed_failed` | retention vs residue |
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
- Prior diagnoses: [beta.22](fix13-beta22-field-observations.md), [beta.23](fix14-beta23-field-observations.md),
  [beta.24](fix15-beta24-field-observations.md).
- Official docs consulted: <https://cocoindex.io/docs/programming_guide/function.md> (batching, `runner=coco.GPU`,
  `RetryWithSmallerBatch` half-split to 1), <https://cocoindex.io/docs/programming_guide/context.md>,
  <https://cocoindex.io/docs/advanced_topics/multiple_environments.md>,
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/docs/sentence_transformer/usage/efficiency.rst>,
  <https://github.com/huggingface/sentence-transformers/blob/v6.3.0/skills/train-sentence-transformers/references/troubleshooting.md>,
  <https://github.com/pytorch/pytorch/blob/v2.14.1/docs/source/notes/cuda.md>.

---

## Phase 6.14 GPU measurements — 2026-12-23 (T10)

**Environment:** NVIDIA GeForce GTX 1050, 2048 MiB, CC 6.1; NVIDIA-SMI 580.196.11,
driver 580.196.11, CUDA 13.0 (header); torch `2.14.1+cu126` (repo venv via the
`cu126` extra, ADR-027 — the dev venv's usual `cpu` extra was flipped by
`uv run --extra cu126` and flips back on the next `--extra cpu` recipe);
`cocoindex 1.4.0`, `sentence-transformers 6.3.0`. Models (field snapshots,
read-only): MPNet `sentence-transformers/paraphrase-multilingual-mpnet-base-v2`
@`4328cf26390c98c5e3c738b4460a05b95f4911f5`; granite
`ibm-granite/granite-embedding-311m-multilingual-r2`
@`44399559930365213510b1ee2eb15ded83374f0e` (both `device=cuda`, locked
`local`). Method: ONE foreground `just bench-vram` run
([bench_vram_beta26.py](../../tests/benchmarks/bench_vram_beta26.py)); real
`python -m tepochcalli_mcp` stdio parent over the golden corpus (3 files),
`nvidia-smi` sampler thread every 0.5 s (peaks are sampled maxima, n=1 window
per step); JSON at `/tmp/opencode/bench-vram-output.json`. A first driver run
aborted in its own cleanup (sampler attribute bug) after the steps executed;
its numbers are discarded as a measurement source — this run is the record.

### Snapshot inspection (before any load; `flow/vram.required_mib`, reserves 384+512)

| Snapshot | Files | Disk sum | `weights_mib` | `required_mib` | Heaviest files |
| --- | --- | --- | --- | --- | --- |
| Field MPNet | 84 | 10348 MiB | 10349 | **11245** | `tf_model.h5` 1060, `pytorch_model.bin` 1060, `model.safetensors` 1060 MiB (+ onnx/openvino copies) |
| Field granite | 63 | 3904 MiB | 3905 | **4801** | `onnx/model.onnx` 1189, `openvino_model.bin` 1188, `model.safetensors` 594 MiB |
| Minimal MPNet copy | 11 (+1_Pooling) | 1075 MiB | 1075 | **1971** | `model.safetensors` only |
| Minimal granite copy | 10 (+1_Pooling) | 628 MiB | 628 | **1524** | `model.safetensors` only |

**Finding (verbatim numbers):** the beta.26 preflight sums EVERY regular file
under the snapshot, so both field dirs — which carry onnx/openvino/tf duplicate
formats — need 11245/4801 MiB and can never load on this card, although beta.25
loaded both on it (preflight did not exist; §Symptoms). The estimator's implicit
premise is the filtered `save()`-format snapshot `model_store` publishes
(`_HEAVY_FORMAT_GLOBS` excludes those formats when IT downloads; how the field
dirs acquired them is UNVERIFIED — an unfiltered `hf download` is the likely
route). No reserve was shrunk for this run: load steps below used minimal
`save()`-format copies inside the tmp vault, field dirs only via read-only
symlink for step 2a.

### Results per step

| Step | Metric | Value |
| --- | --- | --- |
| 1 Baseline | GPU used before anything | **14 MiB** (kwin 7 MiB compute app; no `tepochcalli_mcp` alive) |
| 2a Field MPNet index | wire / wall / peak | `E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=1936 required_mib=11245`; 20938 ms; peak 58 MiB (child context only, model never loaded) |
| 2b Minimal MPNet index | wire / wall / peak | `E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=1936 required_mib=1971`; 32473 ms; peak 58 MiB — **refused by 35 MiB on a clean card** (free is 1936, not 2034: ~98 MiB is consumed before `mem_get_info` reads; mechanism UNVERIFIED) |
| 2b Search (×2) | wire / parent VRAM | `INDEX_EMPTY`, 7/5 ms; parent proc `None`, total 16 MiB (no index ⇒ no read model ever loaded; the step-3-as-written premise is false) |
| 3 Direct child, MPNet TOML | rc / verbatim line | rc=1, 13362 ms: `tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=1936 required_mib=1971` |
| 4 Hot swap MPNet→granite (same parent PID 382994) | report / wall / peak | `scanned=3 indexed=3 skipped=0 elapsed_ms=88163`, NO error (no `E_MODEL_MISMATCH`); 95124 ms; peak 766 MiB. Index was empty ⇒ normal-Δ child, **not** a mismatch-rebuild (see verdict) |
| 4 Sidecar / rows | before → after | `index-meta.json` absent → absent (wizard-owned; `refresh_child._update_sidecar_after_rebuild` writes only if it exists); `rag_status` rows 0 → 6, `model_matches_config=true`, `db_size_bytes=208281` |
| 4 Parent floor after refresh | parent proc / GPU total | `None` (no compute app) / 16 MiB — caveat: this parent had never loaded a read model yet (2b searches were `INDEX_EMPTY`), so this floors the never-loaded parent, not a released one |
| 4 Search granite | cold / warm (took_ms) | cold 14372 ms (first load in parent); warm **55 ms** (<500 ms criterion), 3 results, top `00-resources/nota_dorada.md` |
| 3b Direct child, granite resident (adaptation) | rc / parent proc / line | rc=1, 11731 ms; parent holds **686 MiB**; `tepochcalli_flow refresh: E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=1250 required_mib=1524` — the beta.25 retention scenario reproduced, now typed |
| 4b Swap back granite→MPNet (adaptation) | wire / index integrity | `mismatch_detected` logged; rebuild-child preflight refuses: `E_INSUFFICIENT_VRAM free_mib=1250 required_mib=1971`, 11999 ms; rows stay 6 (`model_matches_config=false` under MPNet TOML), sidecar still absent; TOML restored → search answers (2676 ms), rows 6, matches true. Wipe never reached (ADR-034) |
| 5 Padded granite copy (+3200 MiB sparse) | wire / numbers | `E_INSUFFICIENT_VRAM cause=out_of_memory free_mib=1858 required_mib=4724` (= 628+3200 weights, verified via `vram.required_mib` before the call); 12442 ms; peak 1308 MiB |
| 5 Index not wiped | rows / sidecar / search | rows 6 → 6, `db_size_bytes` 208281 unchanged, sidecar absent → absent; after pad removal search answers 3 results (took 2122 ms, lazy reload in parent) |
| 6 Log scan | `Discarded … embed_failed` | **0 lines** (vacuous pass; tiny corpus fits — no embed failure fabricated). Events: `refresh_child_failed` ×3 (steps 2a/2b/5, normal path), `fresh_refresh_failed` ×1 (4b, rebuild path), `mismatch_detected` ×1 (4b), `mcp_tool_error` code `E_INSUFFICIENT_VRAM` ×4; every preflight line carries `weights_mib/context_reserve_mib/activation_headroom_mib/required_mib/free_mib` |
| 7 Batch note | retry evidence | 0 `RetryWithSmallerBatch`/batch-retry lines in child logs; granite child peak during index 766 MiB total on 3 files (single-copy threshold fitting is T11's sweep, not measured here) |
| Cleanup | after / field / processes | GPU settled **14 MiB** (= baseline); field fingerprint identical before/after (`d6228de49ac3801a`, path+size+mtime_ns over the whole models dir); tmp vault removed; no `tepochcalli_mcp`/`tepochcalli_flow` processes left; `opencode serve --service` (PID 76191) never signalled |

### Verdicts

- **Hot swap:** partially proven, with a falsification. The TOML-only swap in
  the live parent landed with no restart and no `E_MODEL_MISMATCH` (step 4)
  — but because MPNet cannot index at all under the preflight (step 2b), the
  index was empty and step 4 exercised the normal-Δ child, not the
  mismatch→rebuild-success path. That path's refusal half IS proven (step 4b:
  typed `E_INSUFFICIENT_VRAM`, rows/sidecar intact, no wipe). A fitted-index
  rebuild-to-success remains undemonstrated on this card until a second
  fitting model exists; granite is the only one of the two that fits.
- **Parent retention (the beta.25 S2 mechanism):** proven typed. With the
  granite read model resident in the parent (686 MiB), a direct flow child
  refuses at preflight with numbers (free 1250 < required 1524, step 3b)
  instead of the beta.25 opaque `AcceleratorError`; via the MCP the same
  refusal surfaces as `E_INSUFFICIENT_VRAM` on both paths (4b rebuild, 5
  normal Δ). The child-owned write path kept the parent at zero compute
  apps after every refresh (step 4 floor).
- **Does-not-fit at the MCP wire:** proven deterministically three ways
  (2a field snapshot, 4b rebuild preflight, 5 padded copy), always with
  `details.cause/free_mib/required_mib`, and the previously built index was
  never wiped (rows/db_size/search unchanged, step 5).
- **S1 verdict — inner cause now known vs still inferred:** for the
  preflight-refusal class the inner cause is now KNOWN with numbers
  (closed `cause=out_of_memory` + free/required on child stderr, parent
  events and the wire). For S1's original in-pass failures (large PDFs
  discarded `embed_failed` inside a running index) the cause remains
  INFERRED: this smoke produced zero `Discarded` lines (the corpus fits a
  single granite copy), so no in-pass embed OOM was exercised. The T01
  closed-token logging would name it if it recurs in the field; this run
  neither confirms nor refutes the CUDA-OOM ranking in §S1.
- **New falsification for CP-B26-6:** as landed, the preflight estimate makes
  MPNet (1971 MiB minimal) unloadable on a clean GTX 1050 — free-at-check is
  1936 MiB, 35 MiB short — and makes both unfiltered field snapshots
  unloadable anywhere (4801/11245 MiB). Whether the constants or the
  weights rule (all-files sum vs loaded-format weights) should change is an
  owner/ADR decision at the gate; this run records the numbers, it does not
  retune silently.

---

## Phase 6.14 item-5 arms — 2026-12-23 (T11)

**Environment:** GTX 1050, 2048 MiB, CC 6.1; torch `2.14.1+cu126` (repo venv,
`cu126` extra, ADR-027), `sentence-transformers 6.3.0`, `cocoindex 1.4.0`.
Field TOML (read-only parse, secret values never recorded): `provider=local`,
`device=cuda`, `trust_remote_code=false`. Method: ONE foreground
`just bench-item5` run ([bench_item5_beta26.py](../../tests/benchmarks/bench_item5_beta26.py)),
arms sequential, one variable at a time; raw ST loads bypass the flow
preflight BY DESIGN on minimal `save()`-format copies in the tmp vault (field
dirs read-only), with `flow.vram.required_mib` reported per dir loaded.
`nvidia-smi` sampler every 0.5 s (sampled maxima; windows <0.5 s can miss →
`null` recorded, torch peaks are then authoritative); **n=1 per arm**. A first
run was discarded whole (driver bug: A6 worker `AttributeError: 'Namespace'
object has no attribute 'worker'`, both subprocesses rc=1 before any load —
no numbers taken from it; the corrected rerun below is the record, T10
precedent). JSON: `/tmp/opencode/bench-item5-output.json`. Arm corpus for
A1–A4 embed timing: 8 texts (6 synthetic + golden `.md`/`.txt`), batch 16.

### Arms (peak allocated/reserved are torch in-process; smi = sampled total)

| Arm | Resident weights / dtype | Load wall · peak alloc | Embed wall · peak alloc (smi) | Quality proxy | Failure |
| --- | --- | --- | --- | --- | --- |
| A1 granite BF16 as-is | 594.5 MiB · bf16 (config dtype honored) | 2502 ms · 604/608 | 2378 ms · 1126/1174 (1248) | baseline | none |
| A2 granite forced FP32 | 1188.9 MiB · f32 via `model_kwargs={"torch_dtype":"float32"}` (verified resident) | 2995 ms · 1215/1232 | 1247 ms · 1398/1436 (1512) | mean cosine vs A1 **0.999975** | none |
| A3 MPNet F32 raw | 1060.7 MiB · f32 | 3247 ms · 1069/1116 | 214 ms · 1102/1160 (missed window) | baseline (beta.25 behavior reproduced) | none — loads clean, actual peak alloc 1102 ≪ landed required 1971 |
| A4 MPNet F32 → `half()` | 530.3 MiB · f16 after | 4150 ms · 1069/1116; **`half()` 19 ms, transient peak 1435/1484** (+366 over the F32 load peak) | 271 ms · 572 alloc (reserved 1484 retained) | mean cosine vs A3 **1.0** (6 dp) | none |
| A4b MPNet dtype-at-load FP16 | 530.3 MiB · f16 via `torch_dtype` | 3338 ms · 545/550 (no transient) | 260 ms · 562/570 | mean cosine vs A3 **1.0** (6 dp) | none |
| A5 truncation (MPNet F32) | see methodology below | — | 128: 240 ms · 1102 (smi 1236); 512: 947 ms · 1203 (smi 1406) | ranks/recall below | none |
| A6 `expandable_segments` | subprocess MPNet F32 load+embed, same worker code | off: worker total 4843 ms; on: 3867 ms | peak alloc **1077 both**; reserved 1120 → 1086 (−34); smi 1274 → 1240 | n/a | none either side; no fragmentation OOM either side. Parent wall (incl. interpreter+torch import): 34838 vs 114470 ms — the gap is unexplained (mechanism UNVERIFIED), worker-internal times favor "on" but n=1 |
| A7 `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` | real flow CLI `refresh`, granite minimal, fresh tmp vault | rc=0, wall 67614 ms, smi peak 874; flow `elapsed_ms=38449`, `scanned=3 indexed=3 skipped=0`; preflight verbatim `weights_mib=628 … required_mib=1524 free_mib=1856` | — | vs T10 env-off (95124 ms / 766 MiB): **not strictly comparable** (T10 via MCP parent path, cold caches; A7 direct CLI, warm) — success proven, peak +108 MiB sampled is consistent with the documented per-worker context cost (mechanism UNVERIFIED here) | none |

**Measured context/activation deltas (embed peak alloc − resident weights):**
granite BF16 **+532** (long ~580-token docs, batch 16 — overstates production
chunks ~400 tokens), granite FP32 +209, MPNet@128 +41, MPNet@512 +142,
MPNet FP16 +32. Clean-card probe: `mem_get_info` free **1936** (total 1994,
consumed-before-load 58 — the same 1936 as T10's child); flow-child free at
preflight (A7) **1856** (138 consumed vs the 1994 total before any load).

### A5 truncation methodology (and its limits, stated plainly)

Corpus: 6 synthetic English docs, tokenizer-verified **580–587 tokens** each,
unique tail sentence starting after word ~300 (past token ~250); queries are
paraphrases of the tails. Ranking pool = 6 synthetic + 2 golden texts as
distractors (8 candidates); recall over the **6 queries** (n=6 — ranks
statistic only, no field-recall estimate). Results: **max_seq 128 → ranks
[1,1,2,1,1,1], recall@1 0.8333, recall@3 1.0**; **512 → ranks [2,2,3,1,1,1],
recall@1 0.5, recall@3 1.0**; cost of 512: +170 MiB smi peak, +101 MiB alloc,
+707 ms per 8-doc embed. Limits: each doc's topic/intro sentence sits at the
start (visible at 128 and keyword-overlapping the queries — leakage), and the
shared filler dilutes the tail at 512; so this micro-corpus does **not**
discriminate truncation the way intended and the negative result is likely a
design artifact. Conclusive only in the negative-cost sense: on this corpus
raising the limit bought nothing measurable (recall@1 worse) for +170 MiB.
A field-quality verdict needs a corpus without intro leakage (golden-vault
recall task, deferred).

### Retune options (computed from the arms + T10 — NOT implemented)

Weights variants: **all-files** (landed) vs **O1pref** (preferred loaded file
only: root `model.safetensors`, else `pytorch_model.bin` — the file
transformers actually loads) vs **O1sum** (sum of all safetensors/bin/pt
formats). Clean verdict vs free 1936 (child-strict 1856 noted); retention
verdict vs free **1250** (T10 step-3b: parent granite resident 686 MiB).

| Policy | Field MPNet | Field granite | Minimal MPNet | Minimal granite | Clean / retention |
| --- | --- | --- | --- | --- | --- |
| O3 landed (all-files + 384+512) | 11245 | 4801 | 1971 | 1524 | ✗/✗ · ✗/✗ · ✗ by 35/✗ · ✓/✗ |
| O1pref + 384+512 (current reserves) | 1956 | 1490 | 1956 | 1490 | ✗ by 20/✗ · ✓/✗ · ✗ by 20/✗ · ✓/✗ |
| O1sum + 384+512 (footnote variant) | 3017 | 1490 | 1956 | 1490 | ✗/✗ · ✓/✗ · ✗ by 20/✗ · ✓/✗ — double-format counting makes field MPNet unloadable; the sum variant is dead |
| **O2 proposed: O1pref + 192+512** (computed) | 1764 | 1298 | 1764 | 1298 | ✓ (also ≤1856 child-strict)/✗ · ✓/✗ by 48 (thin) · ✓/✗ · ✓/✗ by 48 |

O2 justification: context reserve 384→**192** — measured consumed-before-check
is 58 (in-process probe), 138 (1994−1856, A7 flow child), ~98 (T10 mystery);
192 covers all three with margin, 384 was the field-estimate upper end.
Activation stays **512** — the granite long-doc delta measured +532, so
cutting it (grid (192,256) → MPNet 1508 / granite 1042, but granite retention
then *passes* at 1042 ≤ 1250 and in-pass OOM risk returns via direct-CLI
bypass) trades the typed refusal for swallowed failures. Under O2 the
parent-retention refusal still triggers for both field-proven models on the
direct-child path (1250 < 1764 / 1298), and via MCP the landed
release-before-spawn already prevents that state on write paths. Note the
granite retention margin under O2 is only 48 MiB — flagged, owner's call.

### Verdicts (owner decides at CP-B26-6; nothing adopted here)

| Arm/policy | Verdict | Contract consequence if adopted | Evidence (one line) |
| --- | --- | --- | --- |
| A1 granite BF16 | keep (baseline, no action) | none | resident 594.5 MiB bf16, embed delta +532 on long docs |
| A2 granite FP32 | **reject** | none (guard = leave config dtype `auto`) | 2× weights (1188.9), smi peak 1512, cosine vs BF16 0.999975 — cost without measurable gain |
| A3 MPNet F32 raw | fact, not an option | — | loads clean (peak alloc 1102); landed estimate 1971 is what refuses it |
| A4 MPNet `half()` | adopt-candidate, **prefer A4b** | custom embedder seam (pinned CocoIndex op `ops/sentence_transformers.py:80-98` accepts only `device`/`trust_remote_code` — no dtype kwarg) + ADR; an fp16-*saved* snapshot would also fix the disk-based preflight estimate automatically | transient 1435 alloc exceeds even the F32 load peak |
| A4b MPNet dtype-at-load FP16 | **adopt-candidate** (owner ADR) | same seam consequence as A4 + proposed `[embedding] precision` key (sanitized like `[chunking]`); quality evidence is an 8-text cosine proxy (1.0 @6dp), n=8 limit stated | load alloc 545 vs 1069, no transient, embed 260 ms |
| A5 max_seq 512 | **defer** (inconclusive) | if ever adopted: max_seq policy in the same custom seam (op has no such kwarg; verified `max_seq_length` setter exists in pinned ST `base/model.py:2148`) + spec amendment; needs a leak-free corpus first | recall@1 0.5 vs 0.8333 at 128 on this corpus, +170 MiB / +707 ms |
| A6 expandable_segments | **reject** (revisit only on field fragmentation OOM) | none (env in `opencode.json` was the candidate vehicle) | alloc identical 1077, reserved −34 (noise, n=1), no OOM either side |
| A7 GPU subprocess | **reject** for 2 GiB (evidence only) | none; adoption would mean env in `opencode.json` + spec note | rc=0 but smi peak 874 > T10 env-off 766 sampled; documented per-worker context cost |
| O1pref weights rule | **adopt-candidate** (with O2) | amendment of the contractual weights rule in spec-model-lifecycle §VRAM estimate + ADR; `flow/vram.py` change by the owner-authorized task | field granite 4801→1490 at current reserves; alone still refuses MPNet by 20 |
| O2 reserves 192+512 | **adopt-candidate** (with O1) | constant values are a code change per spec, but paired with the rule change it rides the same ADR | MPNet 1764 ✓ clean (1936 and 1856) / ✗ retention; granite 1298 ✓/✗ by 48 |
| O3 landed policy | reject as policy | — | refuses a field-proven load (A3 peak 1102) and both field snapshots on any 2 GiB card |

**Recommendation (proposed, owner's decision):** adopt **O1pref + O2
(192+512)** as one ADR retune; treat **A4b** (MPNet FP16 dtype-at-load, or an
fp16-saved snapshot) as a separate adopt-candidate decision; **defer A5**
pending a leak-free recall corpus; reject A2/A6/A7 and O3. If only one lever
is taken, O1pref+O2 alone makes both field-proven models loadable on this
card exactly once (single-model residency), which is the beta.25 field shape.

### Cleanup verification

Field fingerprint unchanged (`d6228de49ac3801a` before = after, identical to
T10's — whole models dir, path+size+mtime_ns); in-run settled reading 96 MiB
is the driver's own CUDA context while alive; **post-exit `nvidia-smi` = 14 MiB**
(= T10 baseline), only `kwin` 7 MiB compute app; no `tepochcalli_mcp`/
`tepochcalli_flow`/bench processes left; tmp vaults removed; `opencode serve
--service` never touched; `flow/vram.py` untouched (`git diff` empty) — the
retune above is computed, not implemented.

## Phase 6.14 review (T13) — 2026-12-24/25

Static review (2026-12-24, `code-reviewer`, range `7d774f9..b6f25b2`): the
eight plan dimensions pass on the code as landed — additive wire contract
(`E_INSUFFICIENT_VRAM` is the only new code; key order pinned; `files[].cause`
gains the closed tokens `out_of_memory`/`device_unavailable` in the
pre-existing field), secret scrubbing on every new log path, ADR-034 boundary
(preflight before load and before wipe; wipe validates before deleting),
child-owned writes and read-model lifecycle, FP16 seam against the pinned
CocoIndex 1.4.0 op source, VRAM estimate residuals honestly bounded, layer
rules, and commit hygiene (subjects 25–52 cols, trailers 10/10, no tags).
Thresholds were CONDITIONAL (TD-105 below). Its dynamic half was blocked by
the filesystem incident recorded here; it completed on 2026-12-25 after
remount, as follows.

**FP16 smoke, real GPU — PASS.** `just bench-vram` step 8 (added by the
review): fresh tmp vault, granite minimal snapshot, `precision="fp16"`, flow
CLI refresh rc=0 in 35391 ms at 728 MiB sampled peak, counters
`scanned=3 indexed=3`, then MCP search on the same vault returned 3 results.
The inherited-protocol seam (`Fp16SentenceTransformerEmbedder`) is therefore
proven on the real engine, not only by fake-ST forwarding tests.

**Defect found by the smoke and fixed.** The same rerun's step 4 (hot swap
MPNet→granite with the MPNet read model resident) refused typed
(`E_INSUFFICIENT_VRAM free_mib=761 required_mib=1299`) instead of landing:
`_backend()` rebuilds its instance on a config change, so the
release-before-spawn in `_refresh_once` targeted the new (readerless)
instance while the old MPNet reader stayed orphaned with its CUDA allocator
pool retained (parent at 1174 MiB). Fix: `_backend()` now releases the old
instance before discarding it on a config-change rebuild (callable-guarded
for test doubles), pinned by `test_mcp_server_backend` (RED→GREEN). Rerun:
step 4 lands (parent floor 1174→78 MiB, rows 6→6, `model_matches_config`
true, cold/warm search 3 results), step 4b swap-back also lands, step 5
padded refusal still typed, step 8 still `pass=true`, field fingerprint
unchanged (`d6228de49ac3801a`), GPU settled at 14 MiB.

**Gates (2026-12-25).** `just quality`: lint, fmt-check and typecheck green;
unit stage 1174 passed with 2 failures, both the documented TD-97 litellm
`_ModuleLock` import deadlock under xdist
(`test_latency_gate_litellm_fast_probe_is_first_and_continues` and
`test_litellm_provider_builds_lite_llm_embedder_with_key_from_env`), each
verified green solo immediately after. `just md-lint`: 0 issues / 106 files.
Architecture suite: 49 passed.

**Filesystem incident (context, not phase code).** During the first T13
attempt the ntfs-3g FUSE daemon for `/dev/sda1` died mid `uv sync`
(`Transport endpoint is not connected` thereafter). The journal shows
pre-existing NTFS index corruption (`Corrupt index block signature`, inodes
498096/498705/499176) minutes after that boot — the same three torch
directories (`_functorch`, `_export`, `_higher_order_ops`) that still read
EIO after the owner's remount — with no kernel `sda` errors and no OOM. The
corrupted venv was renamed aside (`venv.bad`, orphaned in the gitignored
payload tree) and regenerated by uv; the `clean` recipe was corrected to
target the real `venv/` path (it pointed at legacy `.venv`). A Windows
`chkdsk /f` remains the owner's to schedule; until then those index blocks
stay corrupt on disk.

**Disposition.** Fixed by review: backend release-on-rebuild, bench step 8 +
192 reserves + step-5 preferred-file pad, dead `server.py` aliases,
spec-mcp-server D-FILE2 vocabulary, `clean` venv path. Deferred: TD-105
(threshold residuals). Verdict: **APPROVED after fixes** — dynamic evidence
complete, with the TD-97 flake annotation standing.
