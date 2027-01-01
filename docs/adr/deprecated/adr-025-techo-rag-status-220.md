# ADR-025: `rag_status` token ceiling 200→220 for `config.model_dir`

* **Status:** Accepted 2026-12-08 — owner's decision granted on 2026-12-08
* **Date:** 2026-12-08
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting and S1 implementation)
* **Consulted:** [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (canonical MODEL_DIR) ·
  `tasks/plan.md` §S1 + `tasks/todo.md` S1.1–S1.4 · per-state measurements 2026-12-08
  (temporary probe removed after measuring)
* **Informed:** maintainers of `specs/spec-mcp-server.md` (§Budget, Amendment 2026-12-07),
  `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/budget.py` and the token gates
  (unit/integration/e2e)
* **Traceability:** [CHANGELOG.md](../../CHANGELOG.md) (2026-12-08 row) · owner's decision
  2026-12-08 (ceiling 220 + short relative form, prior STOP with numbers)

## 1. Context and Problem Statement

The 2026-12-07 Amendment of `spec-mcp-server.md` (§Budget, §Criteria) fixed two things in
tension: publishing `MODEL_DIR` in the contract and keeping `rag_status` <200 tokens by
construction. S1 implemented the publication as `config.model_dir` in short relative form
(`.tepochcalli/models`, 20 chars) and the per-state measurement gave **205 tokens in the
diagnostic state** (healthy 157 · `none` 167 · mismatch 157 · 3 roots 174 · diagnostic 205), against
the pre-S1 baseline ≈195–196. The assert is strict (`< 200`): not even `null` would fit
(19 chars ⇒ 200). With an absolute path it was 206; the relative form saves 1 token and, above all, leaves
the cost **independent of the vault** (CI tmp dirs measure ~60 chars: in absolute form they would also push
the integration healthy state).

## 2. Decision Drivers

* **Do not falsify the contract:** neither a ceiling dressed up by a test nor a value blindly trimmed — the
  "1-letter key with null" option fits but is not "the resolved value".
* **D7.3 intact:** the tool remains cheap by design; 205 < 220 leaves margin 15 with the
  frozen shape (5 keys in `config`, cap 3 on lists).
* **Minimal scope:** only the `rag_status` ceiling; the 1600 ceiling of `search`, criterion 4
  (≤2000/query) and the converter budget are untouched.

## 3. Considered Options

* **Option A (chosen):** ceiling `<220` only for `rag_status`, with the named constant
  `RAG_STATUS_TOKEN_CEILING` in `budget.py` and updated asserts (unit/integration/e2e).
* **Option B:** remove `model_dir` from the payload — rejected: S1 and ADR-023 §4.3 require
  publishing the canonical destination where the agent sees it without indexing.
* **Option C:** publish conditionally empty/`null` — rejected: it hides the value exactly in the
  case that needs it (override outside `.tepochcalli/`) and the test would prove it in a vacuum.

## 4. Decision Outcome

**Chosen option: A**, by owner's decision 2026-12-08.

The documented and pinned ceiling of `rag_status` goes from `<200` to **`<220` tokens** (same
`budget.estimate_tokens` estimator, without touching its formula). The rest of the budgets stays
intact: `search` 1600 (`PAYLOAD_TOKEN_CEILING`), criterion 4 ≤2000, converter ~200/1600.

### 4.1 Confirmation

* `RAG_STATUS_TOKEN_CEILING = 220` in `tepochcalli_mcp/budget.py` (single source; no
  220/200 literals in asserts).
* Gates green: `test_payload_stays_under_220_tokens_in_every_state` (unit),
  `_assert_tokens_under_ceiling` (integration, 4 states), 2 wire asserts
  (e2e `test_mcp_contract`).
* Pinned measurements: healthy 157 · none 167 · mismatch 157 · 3 roots 174 · diagnostic 205.

## 5. Pros and Cons of the Options

### Option A — ceiling 220

* ✅ **Pros:** unblocks S1 without trimming information; measured margin 15; a single named number,
  traceable to this decision.
* ⚠️ **Cons:** the worst case rises from 196 to 205 real; another future field will reopen the debate.
* ⚖️ **Neutral:** the ceiling remains by construction (it depends neither on the model nor on the network).

### Option B — remove the field

* ✅ **Pros:** zero ceiling change.
* ⚠️ **Cons:** breaches S1/ADR-023 §4.3 (the agent does not see the destination without indexing).

### Option C — conditionally empty value

* ✅ **Pros:** fits in 200.
* ⚠️ **Cons:** falsifies the contract: the gate would pass in a vacuum and production would pay the same.

## 6. Consequences

* ✅ `spec-mcp-server.md` gains `## Amendment 2026-12-08 (Accepted)` + pointer in §Budget;
  the previous Accepted text is not rewritten.
* ✅ D7.3 ("cheap by design") intact: 205 < 220 with the frozen shape.
* ⚠️ If another future field brings the diagnostic close to 220, raising it again requires another ADR — the
  number is not moved in code without a decision (revisit trigger).

## 7. Related Decisions

* [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (canonical MODEL_DIR, basis of the field)
* `spec-mcp-server.md` §Budget + Amendment 2026-12-07 (ceiling <200 and "without `model_dir`",
  replaced by this ADR's 2026-12-08 Amendment)
* [CHANGELOG.md](../../CHANGELOG.md), 2026-12-08 row

## 8. Compliance and Review

* **Success metrics:** token gates green for 6 months without touching the number; no
  "expensive cited response" issue attributable to `rag_status`.
* **Next review date:** 2027-06-08
* **Revisit triggers:** a new additive field measuring ≥215 in the diagnostic state; an
  estimator change in `budget.py`.
