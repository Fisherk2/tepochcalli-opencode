# tasks/todo.md — beta.26

> **Phase:** 6.14 (beta.26) — model lifecycle, hot-session swap and observable failures.
> **Plan:** [`tasks/plan.md`](plan.md) §Phase 6.14 (beta.26).
> **Source:** [`docs/diagnosis/beta25-field-observations.md`](../docs/diagnosis/beta25-field-observations.md).
> **Owner seals:** W1–W7 complete · `E_INSUFFICIENT_VRAM` · item-5 evaluation complete · branch `release/v0.1.0`.
> **Standing rules:** Justfile-first (`just …`, never raw `uv`/`pytest`/`cargo`) · nothing in the background ·
> atomic commits ≤72 columns + `Co-Authored-By` trailer · an *Accepted* ADR is never re-edited ·
> **no push, no tag, no Release, no PyPI** in this phase · `just ci`/`just coverage` only by owner order ·
> the root `tepochcalli-rag.log` is never staged.

* [x] T00 Contract first: ADR-035 (**Accepted** — owner FTR anticipado en sesión, 2026-12-23) +
      `specs/spec-model-lifecycle.md` (new) + pointer rows in
      `spec-mcp-server` / `spec-rag-engine` / `spec-embeddings` + `ARCHITECTURE.md` decision row

**CP-B26-1 ⛔** · [x] ADR-035 + 4 spec files, `wc -l` `<500` ×4 · [x] `just md-lint` 0 issues ·
[x] owner FTR anticipado (ADR-035 *Accepted*; `E_INSUFFICIENT_VRAM`; TTL 300 s; the spec split) ·
[x] documentary commit `docs: contrato de la fase 6.14 (ADR-035 aceptado)`

* [x] T01 (W1 flow) `provider_cause_token` + `out_of_memory` / `device_unavailable` · inner cause type +
      scrubbed detail ≤300 on the `Discarded` line · pid + phase in `progress.py` · `_EmbedPhaseError`
      exposes the cause
* [x] T02 (W1 MCP) `fresh_refresh_failed` / `fresh_refresh_done` + `phase` + `pid` + `first_cause` +
      `cause` · `postcheck_passed.models_after` real (not `[]`) · no key, no free text

**CP-B26-2** · [x] `just python-test-file embed_breaker` · [x] `just python-test-file swap_rebuild` ·
[x] `just python-test-file mcp_tool_error` · [x] `just python-typecheck` · [x] wire unchanged ·
[x] commit `fix: causa interna del fallo de embed en el log`

* [x] T03 (W2 flow) new `flow/vram.py` (`required_mib` + `check_free_vram` + `InsufficientVramError`) ·
      the preflight BEFORE the wipe (ADR-034 intact) · also before the normal Δ child loads the model ·
      CPU / `litellm` untouched
* [x] T04 (W2 MCP) `errors.py` → `E_INSUFFICIENT_VRAM` (key order pinned) · the child closed-token channel ·
      the mapping on both paths · the fix_hint names the remedy · `rag_status` `<250` intact

**CP-B26-3** · [x] `just python-test-file vram` · [x] `just python-test-file mcp_errors` ·
[x] `just test-mcp-wire` · [x] the preflight-before-wipe ordering asserted · [x] `just python-typecheck` ·
[x] commit `feat: preflight de VRAM y E_INSUFFICIENT_VRAM`

* [x] T05 (W3) the local write refreshes run in a fresh child (Δ + `add_source` local) · the parent
      releases the read model before the spawn · `litellm` stays in-process · the counters/`locked`/
      `files[]` contract unchanged · `flow refresh --root` optional (the no-arg wizard invocation still
      works, **no Rust change**) · `mcp/refresh_child.py` extracted · `wc -l mcp/server.py` `<1000`
* [x] T06 (W4) the release seam (reader + op refs + `gc.collect()` + `empty_cache()` only if CUDA is
      initialised) · release after every local write · lazy reload on the next `search` ·
      `[embedding] idle_unload_seconds` (default 300 s, `0` disables, sanitised) · the single-model
      residency rule · the `shortcut:` comment of D-7

**CP-B26-4** · [x] `just test-mcp-tools` (82) · [x] `just test-engine` (80 passed; the 6 failures are the
pre-existing ADR-033 Spanish-string baseline — same names before/after, repair queued at T07) ·
[x] `just test-mcp-wire` (33) · [x] `wc -l mcp/server.py` `<1000` (994) ·
[x] the parent holds no write model · [x] `just python-typecheck` ·
[x] commit `feat: el hijo es dueno de las escrituras locales`

* [x] T07 (W5) the harness is corrected first (same dimension ⇒ the table is not recreated; TD-98) ·
      preflight-before-wipe · the wipe guards · the same-dim retention (partial / all-fail) · the empty
      anti-vacío boundary · the hot-session swap without cache reset · the TTL (300 / 0) · the
      observability events + scrubbing · the `E_INSUFFICIENT_VRAM` shape · no `slow`
      (+ hallazgo B3: el wipe validaba intercalado con el borrado; ahora valida todo antes de borrar)
* [x] T08 (W5) the structural invariant: the MCP never reaches the local write embedder in the parent ·
      at most the read model, released before a write child · `test_architecture.py` stays green

**CP-B26-5** · [x] `just python-test-unit` (1142 passed; unico rojo = flake TD-97 documentado:
`test_latency_gate_litellm_fast_probe…` deadlock de import litellm en paralelo, verde en solo) ·
[x] `just quality` (lint/fmt/typecheck verdes; mismo flake TD-97 en su etapa unit) ·
[x] `just md-lint` (0 issues) ·
[x] commit `test: guardas del ciclo de vida del modelo (beta.26)`

* [x] T09 ⛔ **owner**: terminate PID 15088 (or restart `opencode serve --service`) · confirm
      `nvidia-smi` ≈20 MiB · confirm no `tepochcalli_mcp` process remains
      (resolucion 2026-12-23: servicio liberado por el owner; medido 14 MiB, sin `tepochcalli_mcp`)
* [x] T10 (W7) the context floor after the release + `empty_cache` · the cold child load time · MPNet with
      the parent's context · the batch thresholds · a hot-session swap that lands · no swallowed
      `embed_failed` · `E_INSUFFICIENT_VRAM` when the model does not fit · the index **not** wiped
      (falsificacion clave: el preflight aterrizado rechaza MPNet en limpio por 35 MiB)
* [x] T11 (W7 item 5) granite BF16 (baseline) · granite fp32 (rejected, recorded) · MPNet F32 vs **fp16**
      · the truncation quality (128 vs a raised limit, recall@k on the golden fixture) ·
      `PYTORCH_ALLOC_CONF=expandable_segments:True` · `COCOINDEX_RUN_GPU_IN_SUBPROCESS=1` · the verdict
      table (adopt / reject / defer) · no implicit adoption

**CP-B26-6 ⛔** · [x] the GPU was free during the measurements · [x] the measurements are recorded in the
diagnosis · [x] the verdict table · [x] **owner decision**: adoptar O2 (retune) + FP16 A4b; diferir A5;
rechazar A2/A6/A7/O3 ·
[x] commit `docs: mediciones de la fase 6.14 en la GPU real`

* [x] T12 (W6) ADR-035 → *Accepted* (owner FTR) · `spec-model-lifecycle.md` with the measured constants ·
      the 3 pointers · `ARCHITECTURE.md` (decision index + inventory) · `WORKFLOW.md` (6.14 closure) ·
      `TECH_DEBT.md` (new rows **and the header counts**) · the diagnosis (S1 verdict) ·
      `CHANGELOG.md` **only with the owner's authorisation** (autorizado en sesion) ·
      `tepochcalli.toml.example` **only with the owner's approval** (sin respuesta: intacta, TD-104)

**CP-B26-7 ⛔** · [x] `just md-lint` 0 · [x] `just quality` green (CP-B26-5: lint/fmt/typecheck verdes;
unico rojo = flake TD-97 documentado) · [x] `wc -l` of every touched `.md` ·
[x] the TECH_DEBT counts are consistent (awk: 57/69 pending, 43/51 completed) · [x] CHANGELOG authorised ·
[x] **no push, no tag, no Release, no PyPI** ·
[x] commit `docs: cierra la fase 6.14`

* [x] T13 the phase review (correctness, safety, contract, thresholds, commit hygiene) attached; the
      findings fixed or deferred with a TECH_DEBT row
      (revision estatica 2026-12-24 + smoke FP16 real y gates 2026-12-25 tras remontaje;
      defecto `_backend()` release-on-rebuild encontrado por el bench y arreglado con test;
      diferido TD-105)

**CP-B26-8** · [x] review attached (diagnostico §T13) · [x] findings fixed (backend release, bench
step 8/reservas/step-5, alias muertos, linea D-FILE2, ruta `venv` en `clean`) or deferred (TD-105) ·
[x] `just quality` (lint/fmt/typecheck verdes; unit 1174 passed, 2 rojos = flake TD-97, verdes en solo) ·
[x] `just md-lint` 0 · [x] smoke FP16 `pass=true` + swap en caliente aterriza tras el arreglo
