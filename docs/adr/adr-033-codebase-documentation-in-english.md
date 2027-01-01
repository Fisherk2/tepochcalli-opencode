# ADR-033: Codebase documentation in English

* **Status:** Accepted — owner order, beta.23 cycle, 2026-12-17
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting)
* **Consulted:** [ADR-032](adr-032-documentation-in-english.md) §4 point 4
  (*Out of scope*) · [ADR-031](adr-031-migracion-toml-en-update.md) (U2 TOML
  migration, conservative negatives) · [docs/CODE_STYLE.md](../CODE_STYLE.md)
  (docstrings) · [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md)
  (wire `message`/`fix_hint` text)
* **Informed:** maintainers of the Python flow/MCP, the Rust wizard and its
  tests, scripts/`Justfile`/hook comments, and the credential template
  (`tepochcalli.toml.example` and wizard-generated TOML comments)
* **Traceability:** owner clarification 2026-12-17, beta.23 cycle ("documentation"
  includes the codebase documentation): MCP wire in English, logs in English,
  credential template authorized (the AGENTS.md §Security gate is fulfilled by
  this approval, including the comment migration in existing vaults); replaces
  only point 4 of ADR-032 §4 — ADR-032 is not re-edited

## 1. Context and Problem Statement

[ADR-032](adr-032-documentation-in-english.md) put all project `.md` documentation
in English except `docs/BACKLOG.md`, and its §4 point 4 left the codebase out:
"code comments and docstrings (brief docstrings in Spanish, per
`docs/CODE_STYLE.md`, remain Spanish)". The codebase therefore kept Spanish
documentation in comments and docstrings, and also in texts that users and
agents actually receive: MCP wire strings (`message`, `fix_hint`, `GUIDE_*`
constants, validation messages, notes and tool descriptions), process logs, and
the comments the wizard/template write into `tepochcalli.toml`. The user-facing
interface has been in English since ADR-019; the codebase documentation was not.

On 2026-12-17 the owner clarified that "documentation" includes the codebase
documentation and ordered, for the beta.23 cycle, that it too be in English:
MCP wire in English, logs in English, and the credential template authorized —
including migrating the wizard-generated comments in existing vaults during
Update.

## 2. Decision Drivers

* **One rule, not two:** extend ADR-032's auditable rule ("Documentation in
  English; technical terms/identifiers unchanged") to codebase documentation,
  so `.md` prose and code documentation no longer follow different languages.
* **Language only, no contract change:** MCP codes, shapes and keys, TOML keys
  and values, log structure and identifiers stay intact; only human-readable
  text changes language.
* **User data is sacred:** the real `tepochcalli.toml` of an existing vault
  belongs to the user and carries the `api_key`; any migration must preserve
  values, keys and user lines byte-for-byte, under ADR-031's conservative
  negatives, and must never translate arbitrary user comments.
* **Credential-template gate:** modifying the credential template requires
  prior warning and the owner's approval (AGENTS.md §Security); this ADR
  records that approval for the beta.23 template change. No real credential is
  ever written by the assistant: the user fills the gaps in the gitignored
  real file.
* **Batches stay testable:** translation lands per zone, each batch gated by
  `just quality` or `just rust-ci` according to the zone it touches.

## 3. Considered Options

* **Option A:** Extend ADR-032 to the codebase documentation (comments,
  docstrings, wire texts, logs, internal CLI help and wizard/TOML template
  comments), replacing only the *Out of scope* clause of ADR-032 §4.
* **Option B:** Keep ADR-032 as the boundary (`.md` documentation in English,
  codebase documentation in Spanish).
* **Option C:** Translate literally everything — identifiers, file and test
  names, fixture data, `docs/BACKLOG.md`, payload artifacts and even arbitrary
  user comments in existing vaults.

## 4. Decision Outcome

**Chosen option:** Option A, by owner order in the beta.23 cycle ("documentation"
includes the codebase documentation).

1. **Codebase documentation is in English.** This covers: comments and
   docstrings (Python, Rust and tests); comments in scripts, the `Justfile`
   and the pre-commit hook; MCP wire texts (`message`, `fix_hint`, `GUIDE_*`
   constants, validation messages, notes and tool descriptions); process
   logs; `argparse` help of internal development CLIs; and the comments the
   wizard/template write into `tepochcalli.toml` (the template and the
   commented blocks it generates). Identifiers and technical terms stay
   unchanged, per ADR-032.
2. **This ADR replaces only point 4 (*Out of scope*) of ADR-032 §4.** The
   replacement content is points 1 and 4 below. No other clause of ADR-032 is
   re-edited or superseded by this ADR, and ADR-032's file is not touched.
3. **Update migrates existing vaults by exact allowlist.** During Update, the
   real `tepochcalli.toml` of an existing vault is updated by substituting
   only the exact comment lines generated by the wizard in Spanish for their
   English equivalents (an allowlist of known exact lines). Values, keys and
   user lines are preserved byte-for-byte, an arbitrary user comment is never
   translated, and ADR-031's conservative negatives remain in force
   (unrecognizable body ⇒ nothing written, warned, Update continues). If no
   allowlisted line is present, this rule changes nothing (idempotent).
4. **Out of scope:** identifiers and file names (including test names),
   fixture data and historical literals cited as evidence, `docs/BACKLOG.md`
   (already exempt under ADR-032), payload `.opencode/` artifacts (already in
   English), and commit subjects (the Spanish allowance of `docs/CODE_STYLE.md`
   is unchanged).

### 4.1 Confirmation

* Batches land per zone, each gated by `just quality` (Python zones) or
  `just rust-ci` (Rust zones) as appropriate; docs-only batches by
  `just md-lint` and `just mermaid-check`.
* Tests that pin literal strings are updated in the same change as the string
  they pin — never in a later batch.
* `specs/spec-mcp-server.md` is aligned with the English wire texts (it already
  anticipated English `fix_hint` wording in its examples).
* Update-migration tests pin: an exact allowlisted Spanish wizard line becomes
  its English equivalent; a user comment and all values/keys survive
  byte-for-byte; an ADR-031 negative leaves the file untouched.
* `git diff` on `docs/adr/adr-032-documentation-in-english.md` is empty.

## 5. Pros and Cons of the Options

### Option A — Extend ADR-032 to the codebase

* ✅ **Pros:** a single language rule for all documentation; wire texts, logs
  and templates finally match the already-English UI and payload.
* ⚠️ **Cons:** large mechanical batches; message text is observable, so a
  language change is a visible string change for anything matching on it.
* ⚖️ **Neutral:** the TOML allowlist becomes maintained surface: every future
  wizard-generated comment line joins it in both languages at birth.

### Option B — Keep the ADR-032 boundary

* ✅ **Pros:** zero churn in code, wire texts or existing vaults.
* ⚠️ **Cons:** a permanent mixed-language corpus and Spanish user-facing wire
  texts and logs; contradicts the owner's clarification.
* ⚖️ **Neutral:** the boundary would need re-arguing in every future batch.

### Option C — Translate literally everything

* ✅ **Pros:** superficial uniformity.
* ⚠️ **Cons:** renames break links, history and the architecture tests that
  pin names; translating user comments would rewrite user data; and it would
  override the `docs/BACKLOG.md` exemption the owner set in ADR-032.
* ⚖️ **Neutral:** maximal diff for zero additional reader benefit.

## 6. Consequences

* ✅ **Positives:** one documentation language (English) across `.md` docs,
  comments, docstrings, wire texts, logs and templates, with identifiers and
  technical terms unchanged; fresh installs get English TOML comments and
  existing vaults receive the exact-allowlist migration during Update;
  `docs/CODE_STYLE.md` is aligned in this same lot (docstrings in English,
  example translated).
* ✅ `specs/spec-mcp-server.md` stays aligned: shape, codes and `fix_hint`
  semantics are untouched — only the human-readable text changes language.
* ⚠️ **Negatives / Risks:** tests pinning literals must move in the same change
  as their string or the batch gate goes red; arbitrary Spanish comments a
  user wrote by hand in `tepochcalli.toml` deliberately remain Spanish —
  only wizard-generated lines migrate.
* ⚖️ **Neutral / Paradigm Shifts:** translation proceeds in per-zone batches
  (`just quality` / `just rust-ci` per zone); ADR-032 remains intact as
  history, with only its §4 *Out of scope* clause replaced by this ADR.

## 7. Related Decisions

* [ADR-032](adr-032-documentation-in-english.md) — project documentation in
  English (except `docs/BACKLOG.md`); only its §4 point 4 (*Out of scope*) is
  replaced here, its file is not re-edited.
* [ADR-031](adr-031-migracion-toml-en-update.md) — real `tepochcalli.toml`
  migration in U2; its conservative negatives, atomic `600` write and U1
  rollback govern the comment-line migration of point 3.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — `.tepochcalli/tepochcalli.toml`
  at the runtime root, gitignored per file, plaintext `api_key` with `600`.
* [ADR-019](adr-019-asistente-cli-consola.md) — English user interface (the
  wire/log texts now follow it); [ADR-005](adr-005-mcp-ports-adapters.md) —
  MCP contracts whose codes and shapes are unchanged.
* [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md) — wire contract
  aligned with the English texts.

## 8. Compliance and Review

* **Success metrics:** per-zone batches green (`just quality` / `just rust-ci`
  as applicable, `just md-lint` + `just mermaid-check` for docs); sweep-greps
  find no Spanish comments, docstrings, wire texts or log strings outside the
  point 4 exemptions; an updated vault shows only allowlisted wizard comment
  lines translated, user lines byte-identical; `git diff` on ADR-032 empty.
* **Next review date:** at beta.23 close, together with the final sweep.
* **Revisit triggers:** a new owner order on documentation language, or a
  wizard comment line that cannot be allowlisted exactly (which would force
  re-evaluating the Update migration mechanism, never a broader rewrite).

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
