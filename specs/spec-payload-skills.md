# Spec: Payload skills — definitive inventory and invocation table

* **Status:** Approved (BLUEPRINT APPROVED 2026-11-09 — gate granted by owner freeze: 40 definitive skills, `cf17f31`/`2e62e60`) · **Amended 2026-11-11** ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md): 41 skills with `math-typesetting-guide`; D-P5-1 SUPERSEDED) · **Amended 2026-11-12** (real inventory **39** after removing `database-lookup/` in `c815eb0` and `writing-skills/` in `e785072`; 9×4 table and subagent sentence **SUPERSEDED** by §Amendment 2026-11-12, generated from the bodies) · **Amended 2026-12-09** (inventory **40** with `latex-document-skill`, `197d534`; its 81 `examples/` previews removed in `8f298a9`; the body's "39" counts are historical)
* **Phase:** Phase 4 (design) — Phase 5 verifies, does not execute cuts
* **Date:** 2026-11-09 (freezes the inventory; rev. 2026-11-04 SUPERSEDED, see §Historical)
* **Author:** Architect (calpulli T2b, Phase 4)
* **Reviewers:** Product Owner (user)
* **Traceability:** [specs/spec-payload-vault.md](spec-payload-vault.md) (blueprint; the §Invocation table 9×4 is T3), [specs/spec-agent-workflow.md](spec-agent-workflow.md) (Annex A — audit of 208 skills, 2026-10-21), [specs/spec-vault-structure.md](spec-vault-structure.md) (D9.1 zones), [docs/TECH_DEBT.md](../docs/TECH_DEBT.md) TD-7 and TD-22, [docs/BACKLOG.md](../docs/BACKLOG.md) (research areas; the source does not number them), [docs/WORKFLOW.md](../docs/WORKFLOW.md) Phase 4 and Phase 5

## Summary

This spec owns three payload things: the **definitive skills inventory**
(**39 dirs as of 2026-11-12**; 40 in the 2026-11-09 freeze), the **command→tools invocation
table (9×4)** — moved here
from [specs/spec-payload-vault.md](spec-payload-vault.md) in T3 (D-P4-4) — and the
**sample inventory** the installer produces (D-P4-7).

**Frozen 2026-11-09 (owner decision):** `obsidian-workspace/.opencode/skills/` became
**definitive with 40 dirs**. Verdicts: **KEEP 40/40, REMOVE 0, CONSOLIDATE 0,
INSTALL-GAP 0**. Phase 5 **verified presence (40 present, 0 removals)** and executed
no trimming matrix. The 17-row matrix of rev. 2026-11-04 is **SUPERSEDED**
and is kept only as collapsed history (§Historical) — **do not execute**.

**Amendment 2026-11-11 ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md)):** the
owner authorized skill 41 (`math-typesetting-guide`, commit `1c4a90b`, invoked from §3
of the payload `AGENTS.md`). D-P5-1 (freeze 40) is **SUPERSEDED**; the inventory became
**41 dirs**, the <60 goal still met (41 < 60).

**Amendment 2026-11-12 — SUPERSEDED of the two paragraphs above:** `database-lookup/`
(`c815eb0`) and `writing-skills/` (`e785072`) were removed, and the inventory stands at
**39 real dirs** (`ls | wc -l`). The <60 goal is still met (39 < 60). See
§Amendment 2026-11-12 and E1, which is the **current** inventory.

Not owned here: the bodies of commands, agents and the vault `AGENTS.md` (blueprint
spec). **Nothing is written into `obsidian-workspace/` in this phase.**

## Definitive inventory (2026-11-09)

```bash
# measurement date: 2026-11-09 (40); amendment 2026-11-11: 41 with math-typesetting-guide
# current 2026-11-12: 39 (removals database-lookup/ and writing-skills/ — §Amendment E1)
ls obsidian-workspace/.opencode/skills | wc -l                    # 39
find obsidian-workspace/.opencode/agents -name '*.md' | wc -l    # 170
find obsidian-workspace/.opencode/commands -name '*.md' | wc -l  # 9
ls obsidian-workspace/00-resources | wc -l                        # 0 (installation samples: see below)
wc -c obsidian-workspace/.opencode/skills/tepochcalli-mcp/SKILL.md # 13098 (body in English)
```

* **0 cited-but-nonexistent skills**: every command and agent reference resolves against the `ls`.
* **Coverage 39/39** (2026-11-12): the 39 are cited or available for the 9×4 table; none falls in a sweep.
* **39 current names**, alphabetical order — the list below is the historical 40/41 inventory
  with the two removals struck through (§Amendment E1 is the good list):

article-writing · brainstorming · citation-management · consciousness-council ·
data-analysis · data-plotting · ~~database-lookup~~ (removed in `c815eb0`) ·
doc-coauthoring · experimental-design ·
hypothesis-generation · idea-refine · image-prompt-generator · interview-me ·
literature-review · literature-search-engine · markdown-mermaid-writing ·
math-typesetting-guide · obsidian-cli ·
obsidian-markdown · obsidian-vault · osint-skills · paper-2-web · pdf · peer-review ·
planning-and-task-breakdown · posters-generator · research-grants ·
research-search-protocol · scholar-evaluation · scientific-brainstorming ·
scientific-critical-thinking · scientific-problem-selection · scientific-writing ·
spreadsheet-analysis · statistical-analysis · statistical-power · tepochcalli-mcp ·
toon · websearch-engine · what-if-oracle · ~~writing-skills~~ (removed in `e785072`)

### Verdicts (one bucket: 39)

| Bucket | Dirs | What they are |
| --- | --- | --- |
| KEEP (definitive) | **39** — see §Amendment E1; the "+1 ⇒ 41" of the 2026-11-11 amendment and the freeze's 40 are **SUPERSEDED** | those of the E1 inventory; no cut, no merge, no install |
| REMOVE | 0 | frozen: no removal in Phase 5 |
| CONSOLIDATE | 0 | frozen: no merge in Phase 5 |
| INSTALL-GAP | 0 | v1 installs no new skill |

## Per-command invocation table (9×4)

`9×4` = **9 rows** (one per command) × **4 content columns** (concrete skills,
native tools, MCPs to execute and allowed subagents); the first column only
labels the command with its stub `agent:`. Every cited skill exists in the 39-`ls`;
where the previous rev. cited a skill that no longer exists, it is replaced by the
equivalent of the 39 or declared a **GAP**. The 7 tool names are copied verbatim from
`obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/server.py` (`@server.tool()`):
`search`, `index_refresh`, `add_source`, `convert_document`, `convert_base64`,
`list_formats`, `rag_status`. The native names are the V2 vocabulary of
[specs/spec-payload-vault.md](spec-payload-vault.md) §V2 action vocabulary.

> **SUPERSEDED 2026-11-12.** The table below is the **Phase 4 design (2026-11-09)** and does not
> describe the current bodies: it assigns skills no command loads and omits those it does
> (see §Amendment E2, which replaces it). Kept as history. **Do not use it as the source of
> truth for what each command loads: the bodies are.**

| Command | Concrete skills (current 39 inventory) | Native tools | MCPs to execute | Allowed subagents |
| --- | --- | --- | --- | --- |
| `/rubric` (agent: `nezahualcoyotl`) | scientific-problem-selection, experimental-design, planning-and-task-breakdown | read · glob · grep · question · todowrite (the rubric is a task list) | `tepochcalli-rag`: search (size the corpus) · index_refresh (if freshness is doubtful) · rag_status on `E_*` | none |
| `/research` (agent: `pochteca`) | literature-search-engine, research-search-protocol, literature-review, paper-2-web, websearch-engine, osint-skills, database-lookup, tepochcalli-mcp | webfetch · websearch · read · edit `01-tasks/research/**` | `tepochcalli-rag`: search · index_refresh · add_source (external ingest; markitdown **in-process**) · rag_status | none |
| `/validate` (agent: `chilam`) | scholar-evaluation, scientific-critical-thinking, statistical-analysis, statistical-power | read · glob · grep · edit `04-review/**` | `tepochcalli-rag`: search (cross-check against the corpus) · index_refresh (if freshness is doubtful) · rag_status | none |
| `/synthesize` (agent: `nezahualcoyotl`) | idea-refine, scientific-brainstorming, hypothesis-generation, markdown-mermaid-writing | read · glob · grep · edit `01-tasks/**` | `tepochcalli-rag`: search · index_refresh (if freshness is doubtful) · rag_status | none |
| `/cite` (agent: `chilam`) | citation-management, paper-2-web | read · glob · grep · edit `03-citations/**` | `tepochcalli-rag`: rag_status; search ONLY if the user requests re-traceability (the provenance gate operates on the `/research` evidence, no network) | none |
| `/draft` (agent: `tlacuilo`) | scientific-writing, article-writing, writing-skills, doc-coauthoring, obsidian-markdown, markdown-mermaid-writing | read · edit `02-drafts/**` | `tepochcalli-rag`: search · index_refresh (if freshness is doubtful) · rag_status | none |
| `/review` (agent: `chilam`) | peer-review, writing-skills, scholar-evaluation | read · glob · grep · edit `04-review/**` | `tepochcalli-rag`: search · index_refresh (if freshness is doubtful) · rag_status | none |
| `/transform` (agent: `tlacuilo`) | spreadsheet-analysis, data-analysis, data-plotting, posters-generator, pdf, image-prompt-generator, markdown-mermaid-writing (mindmap), tepochcalli-mcp | read `02-drafts/**` · edit `05-outputs/**` | `tepochcalli-rag`: search · rag_status · convert_document · convert_base64 · list_formats; `anydoc`: fallback disabled — only if the converter fails with an out-of-catalog format and with the user's permission | none |
| `/update` (agent: `tlacuilo`) | obsidian-markdown, obsidian-cli, obsidian-vault, scientific-writing, tepochcalli-mcp | read · glob · grep · edit `02-drafts/**` | `tepochcalli-rag`: search · index_refresh (if there is new ingest) · add_source only if the user asks · rag_status | none |

* **The 3 converter tools belong to `/transform` (and only there):** a vault document
  is indexed **as-is** with `index_refresh`; `convert_document`/`convert_base64` produce a
  readable on-disk `.md` and `/transform` is the only command that delivers artifacts to
  `05-outputs/`; `list_formats` is the catalog to check before promising a format. `/research` does not
  need them: it ingests with `add_source`, which converts in the same call.
* **`excel` and `jupyter` = GAP, not usable tools:** still `disabled: true` in `opencode.json`;
  the Excel path is the `spreadsheet-analysis` skill. Jupyter, R, Graphviz, PlantUML and manuscript
  LaTeX have no skill in the current inventory: `/transform` declares them pending
  for Phase 5 without inventing names.
* **`venue-templates` = declared GAP:** no venue-template skill among the 39; `/cite`
  uses `citation-management` + `paper-2-web`.
* **`officecli` is not cited** as a skill or an MCP: it is a wizard binary (TD-22, feature 0.2.0).
* **MCP permissions:** the per-agent `<server>_<tool>` mapping is from T4
  ([specs/spec-payload-vault.md](spec-payload-vault.md) §permissions); this table only states
  which tool each command executes.
* **Subagents:** **none** in the 9 rows — the 5 primaries carry `subagent * deny`; if a
  command needed a helper, it would be documented beforehand as a blueprint amendment.
  **SUPERSEDED 2026-11-12:** false at both ends — only `nezahualcoyotl` denies
  `subagent *` and there are **15 real delegations**; see §Amendment E3.

## Coverage and the <60 goal

Inventory coverage: **39/39** (2026-11-12; every skill in the `ls` is kept;
0 orphans outside the table because the freeze requires no exhaustive citation).

The goal of fewer than 60 base-payload skills (metric inherited from
[docs/WORKFLOW.md](../docs/WORKFLOW.md) Phase 5 and from TD-7) is **MET: 39 < 60**
(40 at the 2026-11-09 freeze + `math-typesetting-guide` 2026-11-11 − `database-lookup/`
removed 2026-11-12 − `writing-skills/` removed 2026-11-12, [ADR-012](../docs/adr/adr-012-formato-payload-revisado.md),
`c815eb0` and `e785072`).
**No cut or consolidation is executed in Phase 5** — the inventory is already
below the threshold by owner decision (2026-11-09).

**TD-22 note (OfficeCLI, 0.2.0) — no contradiction:** TD-22 governs the **0.2.0 feature**;
if OfficeCLI came in, its task would then remove the office skills it touches. In v1
the 39 stay.

**Explicit decision (kept): 0 new skills for the opendraft protocol.** The
inherited gates (provenance, claim check, compilation gate) are workflow
invariants and live in the bodies of `/research`, `/validate` and `/cite`, never in a skill
(a skill is opportunistic; a command body always executes). `citation-management`
(KEEP bucket) covers the DOI→BibTeX/dedupe/metadata-validation mechanics; the protocol
complements it from the command, does not duplicate it. (Origin: analysis of
federicodeponte/opendraft, 2026-10-28.)

## Payload sample inventory

`00-resources/` is **empty** in the repo: the golden-vault samples are created by the
installer at installation time. Everything in this table lives in the `tepochcalli` crate,
not in the payload.

| Artifact | Path / constant | Current state | Target | Phase 5 action |
| --- | --- | --- | --- | --- |
| Note name | `crates/tepochcalli/src/application/installer.rs:46` `PLACEHOLDER_MD_NAME` | value `ejemplo.md` | **no change** (owner decision 2026-11-04) | none |
| PDF name | `installer.rs:47` `PLACEHOLDER_PDF_NAME` | value `ejemplo.pdf` | **no change** (owner decision 2026-11-04) | none |
| Note body | `installer.rs:49-53` `PLACEHOLDER_MD_BODY` | Spanish: starts with `# Ejemplo` | **no change** (owner decision 2026-11-04) | none |
| PDF bytes | `installer.rs:58` `EJEMPLO_PDF` = `include_bytes!` of `crates/tepochcalli/assets/ejemplo.pdf` | valid **592-byte** PDF; its only line is `Hola tepochcalli` | **no change** (owner decision 2026-11-04) | none |
| PDF generator | comment on `EJEMPLO_PDF` (installer.rs:55-57) cites `gen_ejemplo_pdf.py` | **the script does not exist in the repo** (0 results) | **no change** (owner decision 2026-11-04) | none; the comment stays as it is |
| Tray folder | `obsidian-workspace/01-Tasks/` | exists with 3 zero-byte files; `01-tasks/` does **not** exist | `01-tasks/` (D9.1 lowercase convention) | rename the folder in the payload; do not create it |

**Case risk (TD-8 neighbor):** on case-insensitive systems (macOS, Windows)
a `create_dir_all` with `01-tasks` **silently adopts** `01-Tasks/`; on Linux both
coexist. Phase 5 must **rename**, not create, and verify with `ls` after install.

## Open Questions

* None open. The freeze and the samples (unchanged) stay as they are by
  owner decision (2026-11-09); the historical matrix is SUPERSEDED. The
  2026-11-11 amendment (inventory at 41) and the freeze's 40 are **SUPERSEDED** by the
  2026-11-12 amendment: **39 real dirs** after the removals of `database-lookup/` (`c815eb0`) and
  `writing-skills/` (`e785072`) (§Amendment E1).

## References

* [specs/spec-payload-vault.md](spec-payload-vault.md) — blueprint of agents, permissions and `AGENTS.md`; pointer to this spec for the 9×4 table (D-P4-4)
* [specs/spec-agent-workflow.md](spec-agent-workflow.md) — Annex A: audit of 208 skills (2026-10-21) and actionable gaps
* [docs/TECH_DEBT.md](../docs/TECH_DEBT.md) — TD-7 (bloated skills) and TD-22 (OfficeCLI 0.2.0)
* [docs/BACKLOG.md](../docs/BACKLOG.md) — requested research areas (unnumbered in the source)
* [docs/WORKFLOW.md](../docs/WORKFLOW.md) — Phase 4 (design) and Phase 5 (payload + 40 verification, 39 today)
* [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) — layers and contracts the payload must respect
* `crates/tepochcalli/src/application/installer.rs` (installer samples) and `crates/tepochcalli/assets/ejemplo.pdf`
* [AGENTS.md](../AGENTS.md) — R1/R2 (do not reinvent, zero assumption) and per-file line thresholds

## Amendment 2026-11-12 — real inventory 39 and real delegations

**Origin.** `T12` audit ([docs/acceptance/payload-refs.md](../docs/acceptance/payload-refs.md),
commit `bdb2da8`): **0 orphan references** in the payload and **3 documentation defects**
in this spec. Owner order (2026-11-12): **the spec aligns to the payload**, not the reverse.
**The payload is not touched** (D-P6-1, `obsidian-workspace/` frozen).

**Evidence hierarchy.** Every figure and every line of this amendment is **`measured`** on
2026-11-12 over `obsidian-workspace/.opencode/`; the command **bodies** are the source
of truth for what each command loads. Path convention: `commands/<x>.md:line` =
`obsidian-workspace/.opencode/commands/`, `agents/<x>.md:line` =
`obsidian-workspace/.opencode/agents/`.

### E1 — Real inventory: **39** (`database-lookup/` and `writing-skills/` removed)

| Fact | Measured value | How it was measured |
| --- | --- | --- |
| Skill dirs present | **39** | `ls obsidian-workspace/.opencode/skills \| wc -l` |
| With `SKILL.md` | 39/39 (0 gaps) | `for d in skills/*/; do [ -f "$d/SKILL.md" ] \|\| echo MISSING: $d; done` → no output |
| Removed dirs | `database-lookup/` and `writing-skills/` (neither exists) | `ls …/skills/database-lookup …/skills/writing-skills` → *No such file or directory* |
| Commits and date of the removals | `c815eb0` (2026-11-12, `chore(skill-database-lookup): retira skill superada por cadena EN`) and `e785072` (2026-11-12, `chore(skills): retira writing-skills del payload`, owner order) | `git log --oneline -1 <sha>` |
| References to the removed names in the payload | **0** | `grep -rn 'database-lookup\|writing-skills' obsidian-workspace/.opencode` and `python3 tests/e2e/verify_payload_refs.py` → `0 failure(s); 111 reference(s) checked against 39 skill(s)` |
| <60 goal | met: **39 < 60** | — |

Current inventory (the blocks are read **down the columns**: 1–10, 11–20, 21–30, 31–39; the fourth
block ends at 9):

| # | Skill | # | Skill | # | Skill | # | Skill |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | `article-writing` | 11 | `image-prompt-generator` | 21 | `paper-2-web` | 31 | `scientific-problem-selection` |
| 2 | `brainstorming` | 12 | `interview-me` | 22 | `pdf` | 32 | `scientific-writing` |
| 3 | `citation-management` | 13 | `literature-review` | 23 | `peer-review` | 33 | `spreadsheet-analysis` |
| 4 | `consciousness-council` | 14 | `literature-search-engine` | 24 | `planning-and-task-breakdown` | 34 | `statistical-analysis` |
| 5 | `data-analysis` | 15 | `markdown-mermaid-writing` | 25 | `posters-generator` | 35 | `statistical-power` |
| 6 | `data-plotting` | 16 | `math-typesetting-guide` | 26 | `research-grants` | 36 | `tepochcalli-mcp` |
| 7 | `doc-coauthoring` | 17 | `obsidian-cli` | 27 | `research-search-protocol` | 37 | `toon` |
| 8 | `experimental-design` | 18 | `obsidian-markdown` | 28 | `scholar-evaluation` | 38 | `websearch-engine` |
| 9 | `hypothesis-generation` | 19 | `obsidian-vault` | 29 | `scientific-brainstorming` | 39 | `what-if-oracle` |
| 10 | `idea-refine` | 20 | `osint-skills` | 30 | `scientific-critical-thinking` | — | — |

**SUPERSEDED by E1:** the 2026-11-11 amendment paragraph and the closing of §Summary, the
`# 41` of the measurement block, the 41-name list (with `database-lookup`), the
KEEP row of §Verdicts, the `41 < 60` coverage of §Coverage and the Open Question. The
historical design is kept; only which figure is current changes.

### E2 — Invocation table regenerated from the bodies

**Regenerated, not degraded:** it fits the budget (9 measured rows) and is the only
way for the table to stop lying; degrading it to history would leave the reader with no current
table.

Skills and subagents are a **literal quotation of the body**. The historical fourth column
("native tools") is **not re-derived**: the bodies do not declare it —they only cite
`question`— and it comes from each agent's `permissions` (`agents/*.md`); its current
source is [specs/spec-payload-permissions.md](spec-payload-permissions.md). The MCP's **7 tool
names** are those of the contract (`search`, `index_refresh`, `add_source`,
`convert_document`, `convert_base64`, `list_formats`, `rag_status`); the table notes the
**first** mention of each tool the body **names** (and the second when it changes phase).

| Command (`agent:`) | Skills loaded — `commands/<x>.md:line` | Named `tepochcalli-rag` MCP | Delegated subagents |
| --- | --- | --- | --- |
| `/rubric` (`nezahualcoyotl`) | `interview-me` :8 · `brainstorming` + `scientific-brainstorming` :9 · `idea-refine` + `scientific-problem-selection` :14 · `planning-and-task-breakdown` :27 · `obsidian-markdown` + `obsidian-vault` + `markdown-mermaid-writing` :31 · `what-if-oracle` :38 — **10** | `search` :47 · `rag_status` :48 | **none** (0 `Delegate` in the body) |
| `/research` (`pochteca`) | `research-search-protocol` + `research-grants` :6 · `tepochcalli-mcp` :38 · `osint-skills` :42 · `literature-search-engine` :49 · `websearch-engine` :50 · `obsidian-markdown` + `obsidian-vault` + `citation-management` :59 — **9** | `search` :38 · `websearch`/`webfetch` + «ingest sources with `tepochcalli-rag`» :40 · `index_refresh` :69 · `rag_status` :70 | `research-analyst` :27 · `search-specialist` :38 · `scientific-literature-researcher` :49 · `obsidian-vault-writer` :59 — **4** |
| `/validate` (`chilam`) | `scholar-evaluation` :6 · `tepochcalli-mcp` :21 · `peer-review` :34 · `obsidian-markdown` + `obsidian-vault` :49 — **5** | `search` :25, :64 · `rag_status` :63 · `index_refresh` :64 | `research-analyst` :10 · `obsidian-vault-writer` :49 — **2** |
| `/synthesize` (`nezahualcoyotl`) | `doc-coauthoring` :16 · `tepochcalli-mcp` :18 · `obsidian-markdown` + `obsidian-vault` :26 — **4** | `search` :10 · `index_refresh` :10 · `rag_status` :36 | **none** (0 `Delegate`) |
| `/cite` (`chilam`) | `tepochcalli-mcp` :6 · `citation-management` :17 · `obsidian-markdown` + `obsidian-vault` :28 — **4** | `rag_status` :37 | `obsidian-vault-writer` :28 — **1** |
| `/draft` (`tlacuilo`) | `tepochcalli-mcp` :9 · `scientific-writing` :19 · `obsidian-markdown` + `obsidian-vault` :20 · `markdown-mermaid-writing` + `math-typesetting-guide` :21 — **6** | `search` :9, :31 · `index_refresh` :9, :31 · `rag_status` :9, :30 | `obsidian-vault-writer` :20 — **1** |
| `/review` (`chilam`) | `tepochcalli-mcp` :9 · `peer-review` + `scholar-evaluation` :14 · `scientific-critical-thinking` :17 · `citation-management` :18 · `obsidian-markdown` + `obsidian-vault` :31 · `scientific-writing` + `article-writing` :36 — **9** | `search` :9, :46 · `index_refresh` :9, :46 · `rag_status` :47 | `research-analyst` :18 · `obsidian-vault-writer` :31 · `knowledge-synthesizer` :33 — **3** |
| `/transform` (`tlacuilo`) | `obsidian-markdown` + `obsidian-vault` :24 · `spreadsheet-analysis` :29 · `posters-generator` :35 · `paper-2-web` :41 · `pdf` :47 · `data-plotting` :53 · `tepochcalli-mcp` :59 — **8** | `list_formats` :59 · `convert_document` + `convert_base64` :61 · `search` :73 | `obsidian-vault-writer` :24 — **1** |
| `/update` (`tlacuilo`) | `tepochcalli-mcp` :10 (repeated at :15, harmless) · `osint-skills` :19 · `literature-search-engine` :26 · `websearch-engine` :27 · `obsidian-markdown` + `obsidian-vault` :35 — **6** | `index_refresh` :10 · `add_source` :10 · `search` :15 · `websearch`/`webfetch` :17 · `rag_status` :48 | `search-specialist` :15 · `scientific-literature-researcher` :26 · `obsidian-vault-writer` :35 — **3** |

**Reconciliation check:** 10 + 9 + 5 + 4 + 4 + 6 + 9 + 8 + 6 = **61** skill loads across the 9
bodies, and the **39** E1 names resolve (the T12 verifier gives 0 orphans over
111 references). The spec stops assigning
`database-lookup`, `literature-review`, `paper-2-web` (in `/research`), `statistical-analysis`
and `statistical-power` (in `/validate`), `writing-skills` (in `/draft`) and `obsidian-cli`
(in `/update`), and stops omitting `research-grants` (`commands/research.md:6`) and
`article-writing` (`commands/review.md:36`).

### E3 — Real delegations and the `subagent` split

`grep -c 'Delegate'` over the 9 bodies = **17** occurrences of the verb: **15 name a
subagent** (table below) and **2** delegate generically to "appropriate/appropriated
specialist subagents" (`commands/research.md:36`, `commands/update.md:14`). The 5 target
names resolve to `mode: subagent` (`grep -m1 '^mode:' agents/<x>.md`).

| # | Command | Subagent | `path:line` |
| --- | --- | --- | --- |
| 1 | `/cite` | `obsidian-vault-writer` | `commands/cite.md:28` |
| 2 | `/draft` | `obsidian-vault-writer` | `commands/draft.md:20` |
| 3 | `/research` | `research-analyst` | `commands/research.md:27` |
| 4 | `/research` | `search-specialist` | `commands/research.md:38` |
| 5 | `/research` | `scientific-literature-researcher` | `commands/research.md:49` |
| 6 | `/research` | `obsidian-vault-writer` | `commands/research.md:59` |
| 7 | `/review` | `research-analyst` | `commands/review.md:18` |
| 8 | `/review` | `obsidian-vault-writer` | `commands/review.md:31` |
| 9 | `/review` | `knowledge-synthesizer` | `commands/review.md:33` |
| 10 | `/transform` | `obsidian-vault-writer` | `commands/transform.md:24` |
| 11 | `/update` | `search-specialist` | `commands/update.md:15` |
| 12 | `/update` | `scientific-literature-researcher` | `commands/update.md:26` |
| 13 | `/update` | `obsidian-vault-writer` | `commands/update.md:35` |
| 14 | `/validate` | `research-analyst` | `commands/validate.md:10` |
| 15 | `/validate` | `obsidian-vault-writer` | `commands/validate.md:49` |

Real `subagent` split across the 5 primaries (frontmatter `permissions` block):

| Agent | Block | `subagent *` | Named denies |
| --- | --- | --- | --- |
| `kukulkan` | `agents/kukulkan.md:20-34` | **allow** | `nezahualcoyotl`, `pochteca`, `chilam`, `tlacuilo` |
| `nezahualcoyotl` | `agents/nezahualcoyotl.md:38-40` | **deny** | — |
| `pochteca` | `agents/pochteca.md:26-40` | **allow** | `nezahualcoyotl`, `kukulkan`, `chilam`, `tlacuilo` |
| `chilam` | `agents/chilam.md:20-34` | **allow** | `nezahualcoyotl`, `pochteca`, `kukulkan`, `tlacuilo` |
| `tlacuilo` | `agents/tlacuilo.md:20-34` | **allow** | `nezahualcoyotl`, `pochteca`, `chilam`, `kukulkan` |

**Declared risk: 4 of 5 primaries can delegate to any subagent.** The named
denies only block **the other 4 primaries**: they do not bound the catalog of **165**
`mode: subagent` agents (`grep -h '^mode:' agents/*.md | sort | uniq -c` → 5 primary /
165 subagent; `ls agents | wc -l` = 170). That is, `kukulkan`,
`pochteca`, `chilam` and `tlacuilo` can invoke any of the 165 with no name
restriction, even though the bodies name only 5. `nezahualcoyotl` is the only sealed one, and is
coherent with the bodies: `/rubric` and `/synthesize` do not delegate and `agents/nezahualcoyotl.md:160`
says so in prose ("NEVER delegate to subagents").

### E4 — What is **not** touched

* **The payload stays frozen** (D-P6-1): not one byte of `obsidian-workspace/`. This
  amendment is documentary; the payload was already coherent (0 orphans, 15 delegations
  resolved).
* **Closing the `subagent * allow`** of the 4 primaries requires a **payload change** (editing
  the 4 `permissions` blocks) or a **new ADR** replacing the policy — not this
  amendment, which only states the measured fact.
* **The fourth "native tools" column** keeps living in
  [specs/spec-payload-permissions.md](spec-payload-permissions.md); it is neither duplicated nor
  re-derived here.
* **The verifier** `tests/e2e/verify_payload_refs.py` (T12) is the reproducible gate for
  this: it turns red on a skill orphan and a delegation to a non-subagent. It does not replace
  this spec; it checks it.

## Amendment 2026-12-09 — inventory 40 (+ `latex-document-skill`)

* **Current inventory: 40** (`ls obsidian-workspace/.opencode/skills | wc -l` = 40). The 40th is
  `latex-document-skill` (`197d534`, owner decision): LaTeX→PDF with 116 files and 8.2 MB;
  `scripts/`, `references/` and `assets/templates/` are runtime, while `examples/`
  (81 previews, 11.6 MB) was removed in `8f298a9` for not being so and for the wheel's 20 MiB ceiling.
* **The body's "39" counts are historical** (2026-11-12): the 9×4 table, coverage and
  sweep are not regenerated because the new skill is cited by no command or agent; the gate
  remains `tests/e2e/verify_payload_refs.py` (SKILL.md present, 0 orphans).
* **Declared, unproven license:** the skill's `README.md` says MIT but ships no `LICENSE` of
  its own and upstream publishes none; it remains an open publication risk in
  `CHANGELOG.md` (2026-12-09), not a settled fact.
