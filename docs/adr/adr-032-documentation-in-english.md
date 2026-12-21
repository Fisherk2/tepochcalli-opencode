# ADR-032: Project documentation in English (except `docs/BACKLOG.md`)

* **Status:** Accepted — owner order, beta.23 cycle, 2026-12-17
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting and implementation)
* **Consulted:** [ADR-019](adr-019-asistente-cli-consola.md) §*English interface* (the
  language clause this ADR replaces) · [docs/CODE_STYLE.md](../CODE_STYLE.md) (language rules,
  docstrings, commits) · [AGENTS.md](../../AGENTS.md) pre-commit checklist
* **Informed:** maintainers of every `docs/`, `specs/` and `tasks/` document; the
  `CHANGELOG.md` log; future documentation batches (lots after lot 0)
* **Traceability:** owner order 2026-12-17, beta.23 cycle ("all documentation except
  BACKLOG in English"); replaces only the language clause of ADR-019 — its *Accepted*
  body is not re-edited

## 1. Context and Problem Statement

Until beta.22 the repository's documentation prose was in Spanish. That was the rule
stated in [ADR-019](adr-019-asistente-cli-consola.md):414 ("*La documentación del repo
sigue en español*") and repeated in the normative sites of `AGENTS.md`,
`docs/CODE_STYLE.md`, `SPEC.md` and `CONTRIBUTING.md`. The user-facing interface was
already in English since ADR-019; only the documentation was not.

On 2026-12-17 the owner ordered, for the beta.23 cycle, that **all documentation except
`docs/BACKLOG.md`** be in English. `docs/BACKLOG.md` is the requirements source and
remains in Spanish, exempt from this decision. The translation must not change any
decision, status, date, identifier or hash recorded in the documents it touches.

## 2. Decision Drivers

* **One documented exception, everything else in English:** a single, auditable language
  rule for documentation — "Documentation in English; technical terms/identifiers
  unchanged" — with `docs/BACKLOG.md` as the only exempt file.
* **No re-litigation:** Accepted ADRs and Approved specs keep their decisions, statuses,
  dates and hashes intact; translating them is a linguistic operation only.
* **Bounded exception to immutability:** re-editing an Accepted ADR is forbidden in
  general; this translation is a scoped, one-time exception recorded here, not a
  precedent for changing decisions without a new ADR.
* **Existing gates stay valid:** `just md-lint` and `just mermaid-check` must stay green
  per batch, and anchors to translated headings must be updated in the same change.

## 3. Considered Options

* **Option A:** Translate all project documentation to English except `docs/BACKLOG.md`,
  keeping decisions, statuses, dates, identifiers and hashes intact.
* **Option B:** Keep the documentation in Spanish and translate only new documents.
* **Option C:** Translate everything including `docs/BACKLOG.md`.

## 4. Decision Outcome

**Chosen option:** Option A, because it satisfies the owner's beta.23 order with a
single auditable rule while leaving every recorded decision untouched.

1. **All project `.md` documentation is in English** — root files, `docs/`, `specs/`,
   `tasks/`, diagnosis, acceptance, backlog fragments and `CHANGELOG.md` (new entries
   in English and a linguistic translation of the historical entries in beta.23) —
   **except `docs/BACKLOG.md`**, the requirements source, which remains in Spanish and
   exempt. The normative statement of the rule is: *Documentation in English;
   technical terms/identifiers unchanged* (`tepochcalli-rag`, `.tepochcalli/`,
   `cocoindex`, `markitdown`, tool/spec/ADR names, hashes, versions and dates).
2. **This ADR replaces only the language clause of ADR-019** ("*La documentación del
   repo sigue en español*", ADR-019:414). The rest of ADR-019 — console CLI wizard,
   screens, `remove`, exit codes — stays intact, and ADR-019 is **not** re-edited; it
   keeps its *Accepted* text as history, with this ADR as the pointer that supersedes
   its language clause.
3. **Translating Accepted ADRs, Approved specs, `CHANGELOG.md` and diagnosis documents
   is linguistic only:** decisions, statuses, dates, identifiers and hashes stay
   intact. This order is recorded here as a **bounded exception** to the
   no-re-editing rule for Accepted ADRs — future changes of decision still require a
   new ADR that replaces the previous one.
4. **Out of scope:** code comments and docstrings (brief docstrings in Spanish, per
   `docs/CODE_STYLE.md`, remain Spanish), commit subjects (commit subjects may be in
   Spanish), payload artifacts (already in English), and existing file names. The new
   rule applies to `.md` documentation only, not to comments, docstrings or commits.

### 4.1 Confirmation

* `just md-lint` and `just mermaid-check` green per batch; `CONTRIBUTING.md`, outside
  the `md-lint` globs, verified manually (grep) in lot 0.
* `wc -l` per translated file stays within ±5% of the original: translation only, no
  summarization and no omitted content; the only normative change is the language rule
  (plus the pointer to this ADR where the old rule was stated).
* Anchors (`#…`) and `§` references to headings translated in the same batch are
  updated in that batch; anchors arriving from still-Spanish files are repaired by the
  final sweep, not chased per batch.
* `git diff` on `docs/BACKLOG.md` is empty.

## 5. Pros and Cons of the Options

### Option A — Translate everything except `docs/BACKLOG.md`

* ✅ **Pros:** single language rule for all documentation; matches the already-English
  UI, payload artifacts and tool/identifier surface.
* ⚠️ **Cons:** large, purely mechanical batches; heading anchors must move with them.
* ⚖️ **Neutral:** a one-time recorded exception to ADR immutability, bounded to language.

### Option B — Translate only new documents

* ✅ **Pros:** no touch of Accepted texts.
* ⚠️ **Cons:** leaves a mixed-language corpus and contradicts the owner's order.
* ⚖️ **Neutral:** the bilingual split would grow with every new document.

### Option C — Translate `docs/BACKLOG.md` too

* ✅ **Pros:** uniform rule with zero exemptions.
* ⚠️ **Cons:** rewrites the requirements source the owner explicitly exempted.
* ⚖️ **Neutral:** would break the "verbatim, BACKLOG" traceability of citations to it.

## 6. Consequences

* ✅ **Positives:** one documentation language (English) with exact technical terms and
  identifiers unchanged; new `CHANGELOG.md` entries are written in English; the rule
  is stated identically in `AGENTS.md` (header and checklist),
  `docs/CODE_STYLE.md`, `SPEC.md` and `CONTRIBUTING.md`.
* ⚠️ **Negatives / Risks:** translated headings break `#…` anchors and `§` references
  unless updated in the same batch; the final sweep must repair anchors arriving from
  files translated in earlier batches. Mermaid labels with parentheses must stay quoted.
* ⚖️ **Neutral / Paradigm Shifts:** docstrings and commit subjects are explicitly
  *not* covered by the rule and keep their Spanish allowance; existing file names are
  not renamed, so links keep working.

## 7. Related Decisions

* [ADR-019](adr-019-asistente-cli-consola.md) — console CLI wizard; only its language
  clause (line 414) is replaced by this ADR, the rest stays intact and unre-edited.
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) — documentation policy
  background (two-library ledger); unaffected.
* Amendment discipline for D1-D8 ([AGENTS.md](../../AGENTS.md) §Architecture) — unchanged
  except for the bounded linguistic exception recorded in decision (3) of §4 above.

## 8. Compliance and Review

* **Success metrics:** every `.md` file except `docs/BACKLOG.md` is in English after
  the final sweep; `just md-lint` and `just mermaid-check` green; no broken anchor
  from the translated corpus; `docs/BACKLOG.md` untouched.
* **Next review date:** at beta.23 close, together with the final anchor sweep.
* **Revisit triggers:** a new owner order on documentation language, or a decision
  change that requires a new ADR (never an edit of an Accepted ADR outside decision (3) of §4).

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact. This authorization expressly overrides this ADR's own never-edit sentence for this note only.

* **Superseded (point 4 only):** §4 point 4's *Out of scope* (code comments/docstrings remain Spanish) → [ADR-033](adr-033-codebase-documentation-in-english.md): codebase documentation (comments, docstrings, MCP wire texts, logs, wizard/TOML template comments) is also in English.
* **Remains in force:** all `.md` documentation in English except `docs/BACKLOG.md`; technical terms/identifiers unchanged.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
