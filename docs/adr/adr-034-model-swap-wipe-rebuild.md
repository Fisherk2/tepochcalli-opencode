# ADR-034: Model swap wipes and rebuilds the derived index from scratch

* **Status:** Accepted — owner order, 2026-12-22, on beta.24 field evidence
* **Date:** 2026-12-22
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting)
* **Consulted:** [ADR-020](adr-020-catalogo-embedders-sin-default.md) (no
  default embedder, mismatch on swap) · [ADR-023](adr-023-instalacion-por-etapas.md)
  (`MODEL_DIR`, change ending at the TOML write) ·
  [ADR-005](adr-005-mcp-ports-adapters.md) (MCP boundary, wire unchanged) ·
  [specs/spec-embeddings.md](../../specs/spec-embeddings.md) §Model-swap
  procedure · [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md)
  §`index_refresh` and `E_MODEL_MISMATCH` ·
  [specs/spec-rag-engine.md](../../specs/spec-rag-engine.md) §Rollback /
  Monitoring
* **Informed:** maintainers of the flow (`tepochcalli_flow`), the MCP server
  (`tepochcalli-rag`) and the Rust wizard; users who swap embedders with
  `uvx tepochcalli config embedder`
* **Traceability:** owner order 2026-12-22 (beta.24 field evidence, before
  code lands): when `index_refresh()` meets `E_MODEL_MISMATCH` it must
  rebuild the whole vault from scratch with the configured model — never
  stop short, never leave old-model rows. Supersedes at its point the
  sentence "the table is not emptied by hand"
  ([spec-embeddings.md](../../specs/spec-embeddings.md) §Model-swap
  procedure); that spec file is not otherwise re-edited by this ADR

## 1. Context and Problem Statement

The beta.24 field log proves the child-delta path is not a rebuild. On
mismatch the server spawns a fresh flow subprocess; the child exits `rc=0`
with `indexed=0`/`skipped=5`: per-file `embed_failed` entries are swallowed
by the engine lifespan exception handler (failure isolation in
`tepochcalli_flow/app.py`), the previously declared LanceDB rows are
retained untouched, and the embed breaker aborts the files it never
attempted. The mismatch therefore survives the "rebuild".

beta.23 assumed *child delta ≡ rebuild*, which is false under per-file
failure: a delta that fails on every file changes nothing. beta.24 added
an honest postcheck (re-read the index models after the child) but no
purge, so it can only report the mismatch again — the retry loop spins
(~950 s) forever with the index still holding `[granite, mpnet]` against
a configured `granite`. A mixed-model index is already degraded and
unusable (`E_MODEL_MISMATCH` refuses to cross dimensions in `search`), so
keeping it "just in case" buys nothing.

## 2. Decision Drivers

* **Never stop short, never leave old-model rows** (owner order): after a
  swap the index must contain only rows embedded with the configured
  model, or be honestly empty — never a silent residue of the old model.
* **The wipe must be provably safe to start:** deleting derived artifacts
  is cheap only if the configured embedder is shown to work first;
  otherwise a broken config destroys a still-describable old index for
  nothing.
* **Derived data only:** the LanceDB dataset and the CocoIndex engine
  state are rebuildable from the vault roots (spec-rag-engine §Rollback /
  Monitoring already promises this for manual deletion); user notes,
  PDFs and `.obsidian/` are never touched.
* **Wire unchanged:** no new tool, code or shape crosses the MCP boundary
  (ADR-005); the change is internal to the flow child and the server
  postcheck.
* **Truthful per-file reporting:** in rebuild mode every file gets a
  genuine attempt, so `files[]` describes real outcomes instead of
  breaker-aborted placeholders.

## 3. Considered Options

* **Option A (chosen):** Wipe-then-rebuild inside the flow child, driven
  by a new internal `refresh --rebuild` flag that only the mismatch
  subprocess passes.
* **Option B:** Delete only the foreign-model rows through a new LanceDB
  seam in the flow.
* **Option C:** Force a full pass / bypass the memo on mismatch.
* **Option D:** Keep retrying the delta until the postcheck passes.
* **Option E:** Swap in a freshly created table and atomically rename it
  over the old one.

## 4. Decision Outcome

**Chosen option:** Option A, by owner order on 2026-12-22.

1. **Internal flag, child only.** The flow CLI gains an additive internal
   flag, `refresh --rebuild`. Only the MCP mismatch subprocess passes it.
   The wire, the tool contracts and the wizard refresh are unchanged.
2. **Preflight before anything is deleted.** After the process lock is
   held and the latency gate has passed, the child preflights the
   embedder — build it and run one control embed — before deleting
   anything. Preflight failure leaves the old index intact.
3. **Wipe exactly the two derived artifacts.** The LanceDB dataset dir
   (`.tepochcalli/db/tepochcalli.lance`, `DB_RELPATH`) and the CocoIndex
   engine-state dir (`.tepochcalli/db/cocoindex/`,
   `ENGINE_STATE_RELPATH`, with the `$COCOINDEX_DB` precedence as in
   code). Never the process-lock file (`.tepochcalli/db/refresh.lock`)
   and never the `index-meta.json` sidecar.
4. **Breaker not armed in rebuild mode.** Every file gets a genuine
   attempt; `files[]` stays truthful.
5. **Server postcheck strengthened.** Pass iff there is no mismatch
   **and** not (`scanned > 0` and `indexed == 0`).
6. **Partial success is success.** `indexed > 0` with problem entries in
   `files[]` returns the refresh report; no foreign rows can exist by
   construction, because the table was wiped.
7. **All-fail is honestly empty.** Zero indexed over `scanned > 0`
   returns typed `E_MODEL_MISMATCH` naming the pre-wipe models; the
   index stays empty, the sidecar and roots are untouched, and the
   first `embed_failed` cause is logged server-side (never on the wire).
8. **Normal paths unchanged.** The delta `index_refresh()` and the
   wizard refresh do not pass `--rebuild` and behave as today.

### 4.1 Confirmation

* Preflight failure (embedder cannot be built or the control embed
  fails) ⇒ old index byte-intact, no deletion attempted.
* Successful swap ⇒ every row in the index carries the configured model;
  dimension changes produce a fresh table from the new embedder's
  schema, with no mixing.
* All-fail rebuild ⇒ typed `E_MODEL_MISMATCH`, empty index, sidecar and
  roots unmoved, first `embed_failed` cause in the server log only.
* Partial rebuild (`indexed > 0`) ⇒ refresh report returned, `files[]`
  problems preserved, zero foreign rows.
* Normal delta and wizard refresh ⇒ no `--rebuild` passed, behaviour
  unchanged (regression-pinned when the implementation lands).

## 5. Pros and Cons of the Options

### Option A — Wipe-then-rebuild in the child

* ✅ **Pros:** guarantees by construction that no old-model row survives;
  reuses the documented "delete `.tepochcalli/db/` and rebuild" promise;
  preflight protects the old index when the new embedder is broken.
* ⚠️ **Cons:** once the wipe happens, a failed swap leaves an empty
  index instead of the old one (accepted — see §6).
* ⚖️ **Neutral:** one more internal CLI flag, reachable only from the
  mismatch subprocess.

### Option B — Delete foreign rows via a new LanceDB seam

* ✅ **Pros:** surgical; keeps same-model rows.
* ⚠️ **Cons:** leaves the old-dimension schema in place (a dimension
  change still breaks), and an all-fail pass degenerates into a vacuous
  empty pass that looks like success.
* ⚖️ **Neutral:** new flow↔LanceDB delete surface to maintain.

### Option C — Force-full / memo bypass

* ✅ **Pros:** no deletion at all.
* ⚠️ **Cons:** changes nothing — the memo already misses on a model
  change, and files whose embed fails still retain their old rows.
* ⚖️ **Neutral:** the current beta.24 loop, renamed.

### Option D — Retry loop

* ✅ **Pros:** zero new mechanism.
* ⚠️ **Cons:** deterministic failure loop (~950 s of retries, as measured
  in the field) that can never converge while retained rows mismatch.
* ⚖️ **Neutral:** none — rejected on the field evidence.

### Option E — Fresh-table swap

* ✅ **Pros:** old table survives until the new one is ready.
* ⚠️ **Cons:** the same wipe in effect (the old table is discarded
  either way) with more plumbing: two tables, a rename seam, and
  reader-visible intermediate states.
* ⚖️ **Neutral:** rejected as complexity without benefit over Option A.

## 6. Consequences

* ✅ **Positives:** a model swap either rebuilds the whole vault with
  the configured model or fails honestly empty; dimension changes
  (e.g. 384 → 4096) become non-issues, because the fresh table is
  created from the new embedder's schema; no mixed-model index can be
  served.
* ✅ A crash mid-rebuild leaves only new-model rows (one consistent
  pass); the flock releases with the process and the next delta resumes
  from there.
* ⚠️ **Negatives / Risks — explicit tradeoff, accepted by owner order:**
  a failed swap (after a successful preflight) no longer leaves the old
  index servable. A mixed/stale index is already degraded and unusable
  (`E_MODEL_MISMATCH`), so nothing usable is lost; instead the index is
  honestly empty until a later refresh succeeds.
* ⚖️ **Neutral / Paradigm Shifts:** [spec-embeddings.md](../../specs/spec-embeddings.md)
  §Model-swap procedure's "the table is not emptied by hand" sentence
  (line 223) and its companion claim that the old index stays servable
  during the re-index are superseded by this ADR; the procedure there
  now reads wipe-then-rebuild with a pointer here. The MCP wire
  (shapes, codes, `fix_hint` semantics) is unchanged.

## 7. Related Decisions

* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — embedders with
  no default; `E_MODEL_MISMATCH` protects the crossing until refresh.
* [ADR-023](adr-023-instalacion-por-etapas.md) — `MODEL_DIR` and the
  change ending at the TOML write (no wizard re-index).
* [ADR-005](adr-005-mcp-ports-adapters.md) — MCP boundary; this decision
  changes no wire contract.
* [ADR-002](adr-002-lancedb-embebido.md) — embedded LanceDB as derived,
  deletable state.
* [specs/spec-embeddings.md](../../specs/spec-embeddings.md) §Model-swap
  procedure (amended by this ADR) ·
  [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md) (mismatch
  semantics) · [specs/spec-rag-engine.md](../../specs/spec-rag-engine.md)
  §Rollback / Monitoring (manual-deletion promise this automates).

## 8. Compliance and Review

* **Success metrics:** the §4.1 confirmation checks pass in the
  implementation change; a beta.24-class field log (config ≠ index
  models, every embed failing) ends in one typed `E_MODEL_MISMATCH`
  with an honestly empty index instead of a ~950 s retry loop;
  `just quality` / `just ci` green per the touched layers.
* **Next review date:** at the close of the implementation cycle that
  lands `refresh --rebuild`.
* **Revisit triggers:** a future engine that can atomically swap tables
  without a wipe, or a LanceDB schema migration path that keeps
  dimensions negotiable in place.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
