# ADR-012: Revised payload format (post-Phase 5)

* **Status:** Accepted
* **Date:** 2026-11-11
* **Decision Makers:** Repo owner (product decision in the 9 commits)
* **Consulted:** Architect (calpulli docs, Phase 5)
* **Informed:** Vault team / agents
* **Traceability:** commits `baf2993`..`1c4a90b` (9 revisions, 2026-11-10); [SPEC.md](../../SPEC.md); specs `spec-payload-{vault,skills,permissions,agents}.md`; [ADR-005](adr-005-mcp-ports-adapters.md), [ADR-007](adr-007-seleccion-embedder-instalacion.md), [ADR-010](adr-010-indice-multi-raiz-cita-vault.md)

## 1. Context and Problem Statement

Phase 5 closed 2026-11-09 with the payload materialized per the blueprint: permissions as the
single source in `spec-payload-permissions.md` (D-P4-2: no global array of 313 rules in
`opencode.json`), the vault's methodological `AGENTS.md` in English (7 sections, 74 lines,
MCP-first rule included), a freeze of 40 skills (D-P5-1) and a scaffold with `00-Resources/`.
The owner reviewed the installed payload and ordered 9 atomic revisions (`baf2993`,
`b4cc8ff`, `e58102f`, `3dd3901`, `2e59d4a`, `38f0248`, `1ce44ca`, `1dc350d`, `1c4a90b`),
already committed, that change the ongoing canonical format without reopening the engine (D1-D6
intact). This ADR consolidates them so specs and docs describe the real payload
again. No external source: the decisions come from the owner's commit messages
(highest product authority); where there is no source it is marked explicitly.

## 2. Decision Drivers

* Permissions **tested against destructive commands** take precedence over single-source purity.
* The vault's `AGENTS.md` must govern **any Obsidian vault**, independent of the harness.
* Naming in **lowercase** throughout the vault (`AGENTS.md` §2 of the payload).
* Skill 41 (`math-typesetting-guide`) is an authorized expansion outside freeze D-P5-1.

## 3. Considered Options

* **Option A:** Adopt the revised format as ongoing canonical (amend specs, supersede what clashes).
* **Option B:** Keep the Phase 5 blueprint and revert the 9 revisions.
* **Option C:** Undocumented coexistence (payload and specs silently diverge).

## 4. Decision Outcome

**Chosen option:** Option A, because the 9 revisions are an explicit owner decision already
sealed in atomic commits; reverting them (B) would disobey product and not documenting them
(C) would break the "specs before code" rule.

### Revision (a) — the vault's `AGENTS.md`: generic harness-agnostic guide

`baf2993` replaces the methodological `AGENTS.md` (MCP-first/RAG, 7 sections) with a generic
guide in English (§1-9 + references): vault principles, lowercase naming,
frontmatter, templates in `10-templates/`, operation rules and a notes workflow.
It references the `obsidian-markdown`, `obsidian-vault`, `math-typesetting-guide`,
`markdown-mermaid-writing` skills and delegates CLI to the `obsidian-vault-writer` subagent with the `obsidian-cli` skill.
The MCP-first rule **stops living in the `AGENTS.md`** and lives only in the
system prompts of the 5 agents (consequence for TD-6/TD-14, see §6).

### Revision (b) — inline permissions per agent + broad global anti-destructive

The 5 commits `b4cc8ff`..`38f0248` inscribe verified inline permissions in each
`.opencode/agents/*.md` and retire the single-source comment to
`spec-payload-permissions.md`: nezahualcóyotl (edit bounded to `01-tasks`, web deny,
subagent deny, shell anti-redirection); pochteca (edit only `01-tasks/research`, subagent
allow with nominal denies, web allow); chilam (edit `03-citations` + `04-review`, web
allow); tlacuilo (global edit allow, web allow); kukulkán (global edit ask, web allow).
`1ce44ca` adds the global `permissions` block of **313 rules** against destructive commands
(subagent ask, `external_directory` deny with allows to caches/toolchains/tmp,
shell ask with per-command granularity). **Reverts D-P4-2/D-P5-4** (remove the global array):
with a global array + inline blocks, the effective policy is again the
concatenation `global ++ block` (last-match-wins); the inline blocks were verified
against that global, not against the empty one.

### Revision (c) — lowercase `00-resources/` + `10-templates/` scaffold

`1dc350d` renames `00-Resources/` → `00-resources/` and adds `10-templates/.gitkeep`;
`1ce44ca` changes `INDEXER_DIR` to `00-resources`. The contract fallback (`["00-Resources"]`
when the variable is absent, ADR-010 §4.1) **does not change in this wave**: it is a code default, not the
payload's. On Linux both paths are different directories (case-sensitive); the installer
must materialize the exact case of `INDEXER_DIR` (neighbor of TD-8).

**Update 2026-11-13:** the code fallback also becomes `00-resources` (lowercase) —
see [spec-vault-structure](../../specs/spec-vault-structure.md) §Amendment 2026-11-13. This passage is
kept as a record of the 2026-11-11 revision.

### Revision (d) — skill 41 `math-typesetting-guide`

`1c4a90b` adds the `math-typesetting-guide` skill (LaTeX reference, invoked from §3
of the payload's `AGENTS.md`). **Replaces freeze D-P5-1**: the inventory goes from 40 to
**41 dirs**; the <60 goal remains met (41 < 60).

### 4.1 Confirmation

* `ls obsidian-workspace/.opencode/skills | wc -l` ⇒ 41; `ls obsidian-workspace/00-resources` and `10-templates/` exist.
* `python3 -c` over `obsidian-workspace/opencode.json` ⇒ `len(permissions) == 313`, `INDEXER_DIR == "00-resources"`.
* Grep: zero `single source; never duplicated here` in `.opencode/agents/`; zero `00-Resources` in `obsidian-workspace/` (tracked).

## 5. Pros and Cons of the Options

### Option A — Revised format (chosen)

* ✅ **Pros:** coherent payload and specs; permissions verified against the real global; vault reusable with no harness.
* ⚠️ **Cons:** two permission sources per agent (global ++ inline) — auditing requires simulating the merge; single-source drift assumed.
* ⚖️ **Neutral:** the Phase 4/5 blueprint stays as history, not as current.

### Option B — Revert the 9 revisions

* ✅ **Pros:** intact blueprint, single source.
* ⚠️ **Cons:** disobeys an explicit owner decision; loses tested permissions.
* Rejected: the owner already sealed the format.

### Option C — Do not document

* ✅ **Pros:** zero work.
* ⚠️ **Cons:** specs describe a payload that does not exist; future gates (TD-31) would verify against fiction.
* Rejected: violates "specs before code".

## 6. Consequences

* ✅ **Positives:** clear, greppable canonical format; 41 < 60 met; `INDEXER_DIR` in lowercase coherent with the vault guide.
* ⚠️ **Negatives / Risks:** the `global ++ inline` merge reintroduces the D-P4-2 risk (a global `allow` widens silently) — mitigated because the inline blocks were verified against that global; if the global changes, re-verify. TD-6/TD-14: their "MCP-first in the `AGENTS.md`" evidence is now **out of date** — the rule lives in the prompts (see TECH_DEBT). TD-7: freeze 40 broken, becomes 41. TD-8: extends to the case of `00-resources` vs the `00-Resources` fallback.
* ⚖️ **Neutral / Paradigm Shifts:** D-P4-2, D-P5-1 (freeze 40) and D-P5-4 become **SUPERSEDED** by this ADR; ADR-005/007/010 and D1-D6 are **not reopened** (engine intact).

## 7. Related Decisions

* [ADR-005](adr-005-mcp-ports-adapters.md) — MCP boundary intact; no `<server>_<tool>` rules per agent (D-P4-3 stands).
* [ADR-007](adr-007-seleccion-embedder-instalacion.md) — embedder menu intact.
* [ADR-010](adr-010-indice-multi-raiz-cita-vault.md) — code `00-Resources` fallback intact; the payload declares `00-resources`.
* Supersede: D-P4-2, D-P5-1, D-P5-4 (Phase 4/5 blueprint decisions).

## 8. Compliance and Review

* **Success metrics:** amended specs describe the real payload (grep §4.1 green); TD-31 runs against the revised format.
* **Next review date:** 2027-05-11
* **Revisit triggers:** change of the global array without inline re-verification; new root rename; skill 42+.

## Amendment 2026-12-04 (Accepted) — atomic staging replaces backup

**Status: Accepted 2026-12-04** — owner's order; substantive decision:
[ADR-022](adr-022-instalacion-staging-atomico.md). The **mandatory-backup-before-overwriting/removing** rule
that was attributed to this ADR (and lived in `docs/CODE_STYLE.md` §Payload-specific rules)
becomes **replaced**: Update and Remove publish via atomic staging
(`.tepochcalli-staging/` → validate → `rename`) and do **not** journal or back up beforehand. The payload format, the permissions and the scope of Update/Remove (§4.1) do not change.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (counts only):** §4.1's "41 skills" → **40 skills** (`specs/spec-payload-skills.md`: 39 after the 2026-11-12 retirements + `latex-document-skill` 2026-12-09) and "313 rules" → **324 rules** (`specs/spec-payload-permissions.md`).
* **Remains in force:** (a) the generic vault `AGENTS.md`, (b) inline per-agent permissions — count aside — plus the global array, and (c) lowercase naming and the numbered folders.

---
*Template based on [MADR v4.0](https://adr.github.io/madr/) and [Nygard's ADR format](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions).*
