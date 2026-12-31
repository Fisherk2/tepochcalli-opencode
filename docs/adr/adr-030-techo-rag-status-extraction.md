# ADR-030: `rag_status` token ceiling 220→250 for `config.extraction`

* **Status:** Accepted 2026-12-17 — express order of the owner in the beta.22 cycle (Fix 3)
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting and implementation)
* **Consulted:** [ADR-025](deprecated/adr-025-techo-rag-status-220.md) §6/§8 (raising the ceiling requires a new
  ADR) · `ExtractionConfig`/`_resolve_extraction` from
  `flow/tepochcalli_flow/config.py` · Step 0 measurement of 2026-12-17 with the real
  estimator (`budget.estimate_tokens`) and real `Problem` objects (temporary probe removed
  after measuring)
* **Informed:** maintainers of `specs/spec-mcp-server.md` (§Budget, §`rag_status`),
  `tepochcalli_mcp/budget.py`, `tools/rag_status.py` and the token gates
  (unit/integration/e2e)
* **Traceability:** Fix 3 of beta.22 (owner's order 2026-12-17: `rag_status()` must
  return the effective `[extraction]` configuration); the broken pin of the diagnostic
  state is corrected in this front

## 1. Context and Problem Statement

`rag_status()` published in `config` only `path`/`model_dir`/`valid`/`problems`/
`unknown_env`: the agent could not see which extraction limits truly govern in the
vault. The loader already delivers those limits sanitized and effective
(`Config.extraction`: defaults 104857600/20000000/10000000; an out-of-range or
non-`int` value falls back to its field's default with a log warning, never raises), so
publishing them requires neither re-parsing the TOML nor touching the loader.

The cost of the new fragment was measured before fixing anything (Step 0, real estimator,
ADR-025's 5 canonical states):

| State | Base today (no fragment) | `+ config.extraction` (defaults) | `+ config.extraction` (override) |
| --- | --- | --- | --- |
| healthy | 166 | 192 (+26) | 192 (+26) |
| `none` | 177 | 203 (+26) | 203 (+26) |
| mismatch | 189 | 215 (+26) | 215 (+26) |
| 3 roots | 191 | 217 (+26) | 217 (+26) |
| diagnostic | 214 | **240 (+26)** | **240 (+26)** |

Measured override: 209715200/30000000/15000000 (9/8/8 digits, like the defaults
104857600/20000000/10000000 — that is why the cost is identical). Today's bases differ
from ADR-025's table (157/167/157/174/205) because the shape grew afterwards
(beta.15's `configured_roots` and the current `fix_hint`), not because the estimator changed.

**The diagnostic state's pin was broken and measured something else:** the test passed `str`
where the handler expects `Problem` objects (`diagnostics.py`). The handler raised
`AttributeError: 'str' object has no attribute 'blocking'` in `tools/rag_status.py`,
the shared guard translated it to `INTERNAL` (57 tokens) and the assert
`< RAG_STATUS_TOKEN_CEILING` passed measuring the error, not the diagnosis.
Reproduced in Step 0 and corrected in this front (state built with real
`Problem` objects: 214 without fragment, 240 with it).

With the fragment, the corrected diagnostic measures **240 > 220**: the current ceiling does not
fit, and ADR-025 §6/§8 requires a new ADR to raise it (this one).

## 2. Decision Drivers

* **Owner's order:** the effective `[extraction]` configuration must be visible in
  `rag_status()` — it is what the agent needs to diagnose limits without reading the
  TOML by hand.
* **Effective values, never re-parsing:** the loader-sanitized integers of
  `Config.extraction` are published (with their TOML names); the
  handler does not touch the file.
* **D7.3 intact:** the tool remains cheap by design; 240 < 250 leaves margin 10
  with the frozen shape (6 keys in `config`, always present).
* **Minimal scope:** only the `rag_status` ceiling and the new field; `search` (1600),
  criterion 4 (≤2000) and the converter are untouched. No `[chunking]` on the wire
  (not requested; it would cost ~13 more tokens).

## 3. Considered Options

* **Option A (chosen):** `config.extraction` always present as the last key of
  `config`, ceiling `<250` only for `rag_status` with the named constant
  `RAG_STATUS_TOKEN_CEILING` and updated asserts (unit/integration/e2e).
* **Option B:** do not publish the fragment — rejected: it is the owner's express order and
  the agent would lose the only surface where it sees the effective limits.
* **Option C:** publish the fragment only if `[extraction]` is written in the TOML —
  rejected: it hides the defaults exactly where they rule (vaults without the section) and makes
  the shape conditional for no need (the loader always resolves the section).

## 4. Decision Outcome

**Chosen option: A**, by express order of the owner in the beta.22 cycle.

`rag_status()` returns `config.extraction =
{"max_file_bytes": …, "max_total_chars": …, "max_output_chars": …}` as the **last**
key of the `config` block, always present, with the effective integers of
`Config.extraction` (post-sanitization; engine defaults when the section is missing or
a field is invalid). The documented and pinned ceiling of `rag_status` goes from `<220`
to **`<250` tokens** (same `budget.estimate_tokens` estimator, without touching its formula;
240 measured + margin 10, rounded to the ten). The rest of the budgets stays intact:
`search` 1600 (`PAYLOAD_TOKEN_CEILING`), criterion 4 ≤2000, converter ~200/1600.

`problems[]` does **not** change: the loader warnings for an invalid `[extraction]`
value keep living only in the log (current limitation, declared in the
spec; they are neither surfaced in `problems` nor do they invalidate `config.valid`).

### 4.1 Confirmation

* `RAG_STATUS_TOKEN_CEILING = 250` in `tepochcalli_mcp/budget.py` (single source; no
  250/220 literals in asserts — all assert against the constant).
* `config.extraction` last and always present in `tools/rag_status.py`, read from
  `Config.extraction`; no `[chunking]`.
* Gates green: `test_payload_stays_under_250_tokens_in_every_state` (unit, with the
  diagnostic corrected to real `Problem` objects + override and beta.17-with-extraction states),
  `_assert_tokens_under_ceiling` (integration), wire asserts (e2e `test_mcp_contract`)
  and `test_rag_status_beta17_budget_under_250_with_all_fields_present`.
* Pinned measurements (defaults = override): healthy 192 · none 203 · mismatch 215 ·
  3 roots 217 · diagnostic 240.

## 5. Pros and Cons of the Options

### Option A — ceiling 250 + always-present field

* ✅ **Pros:** the agent sees the effective limits without reading the TOML; measured margin 10;
  a single named number, traceable to this decision; honest diagnostic pin.
* ⚠️ **Cons:** the canonical worst case rises from 214 to 240 real; another future field
  will reopen the debate.
* ⚖️ **Neutral:** the ceiling remains by construction (it depends neither on the model nor on the network).

### Option B — do not publish the fragment

* ✅ **Pros:** zero ceiling change.
* ⚠️ **Cons:** breaches the owner's order; the limits stay invisible on the wire.

### Option C — fragment conditional on the written section

* ✅ **Pros:** in vaults without `[extraction]` the payload does not grow.
* ⚠️ **Cons:** the agent does not see the defaults that do govern; unstable shape depending on the TOML.

## 6. Consequences

* ✅ `spec-mcp-server.md` gains the beta.22 amendment (this decision) + pointer in
  §Budget; the previous Accepted text is not rewritten.
* ✅ D7.3 ("cheap by design") intact: 240 < 250 with the frozen shape.
* ⚠️ Declared current limitation: an invalid `[extraction]` is silently corrected
  to the field's default and its warning is **only** seen in the log — `problems[]` and
  `config.valid` do not reflect it (without surfacing it in this front).
* ⚠️ If another future field brings the diagnostic close to 250, raising it again requires another ADR —
  the number is not moved in code without a decision (revisit trigger).

## 7. Related Decisions

* [ADR-025](deprecated/adr-025-techo-rag-status-220.md) (ceiling 200→220; this ADR replaces it in
  the number and adds `config.extraction` — its §6/§8 is the path for this raise)
* [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (canonical `MODEL_DIR`, basis of
  `config.model_dir`)
* `spec-mcp-server.md` §Budget + §`rag_status` (current ceiling and shape)
* `spec-embeddings.md`/`spec-rag-engine.md` §Sources F5 (`[extraction]` section: ranges
  and defaults the loader sanitizes — unchanged in this front)

## 8. Compliance and Review

* **Success metrics:** token gates green for 6 months without touching the number; no
  "expensive cited response" issue attributable to `rag_status`.
* **Next review date:** 2027-06-17
* **Revisit triggers:** a new additive field measuring ≥245 in the diagnostic state;
  an estimator change in `budget.py`; surfacing the loader warnings in `problems[]`
  (today log-only) if it is decided to undertake it.
