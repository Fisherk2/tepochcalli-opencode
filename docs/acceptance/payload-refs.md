# Payload refs to skills and subagents (Phase 6 · T12 · TD-34)

> **Date:** 2026-11-12 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T12
> **Status:** delivered; **no commit** (the orchestrator integrates it). The payload was not touched (D-P6-1).
> **Source of truth of the debt:** `docs/TECH_DEBT.md:45` (TD-34) · scope in `specs/spec-payload-skills.md:193` and `specs/spec-payload-permissions.md:454` (D-P6-1; formerly `tasks/plan.md:448`, `tasks/plan.md:43` and `tasks/todo.md:220`).
> **Evidence hierarchy:** every figure in this document is **`measured`** in the repo with the cited command.

## Verdict

**0 orphans.** The 111 skill/subagent/agent references of the **9 commands** and the **5 primary agents**
resolve against the real inventory (40 skills, 170 agents). No name is left hanging:
today the canonical wave of 2026-11-12 has no broken reference that fails at harness runtime.

What **is** misaligned is the **documentation**, not the payload (§2): the inventory spec still asserts
41 skills and still publishes a 9×4 table that does not describe the current command bodies.

## 1. Measured real inventory

| Fact | Command | Measured value |
| --- | --- | --- |
| Skills present | `ls obsidian-workspace/.opencode/skills \| wc -l` | **40** |
| Skills with `SKILL.md` | `for d in */; do [ -f "$d/SKILL.md" ] \|\| echo MISSING: $d; done` | **40/40** (0 gaps) |
| Agents present | `ls obsidian-workspace/.opencode/agents \| wc -l` | **170** |
| Agents `mode: primary` | `grep -h '^mode:' agents/*.md \| sort \| uniq -c` | **5** |
| Agents `mode: subagent` | idem | **165** |
| Commands | `ls obsidian-workspace/.opencode/commands \| wc -l` | **9** |
| References extracted | `python3 tests/e2e/verify_payload_refs.py` | **111** (71 skill · 15 subagent · 25 agent) |

The 5 primaries are `kukulkan`, `nezahualcoyotl`, `pochteca`, `chilam` and `tlacuilo` (the only ones with `mode: primary`).

### Count discrepancy (declared, not corrected)

| Source | Says | Reality |
| --- | --- | --- |
| `specs/spec-payload-skills.md:26` | **41 dirs** (2026-11-11 amendment with `math-typesetting-guide`) | **40** |
| `specs/spec-payload-skills.md:47` | inventory list still including `database-lookup` | `database-lookup/` does not exist (`ls`) |
| `SPEC.md:114` | **40 since 2026-11-12** (retirement of `database-lookup/`) | **40** ✓ |

The spec has no amendment lowering 41 to 40 nor removing `database-lookup` from the inventory; `SPEC.md` already corrects it.
Zero references to `database-lookup` in the bodies (`grep -rn database-lookup obsidian-workspace/` = 0 lines), so
the payload is healthy: it is documentation debt.

## 2. Discrepancies with the documentation (payload intact)

### D1 — The 9×4 table assigns skills the bodies do not load (Moderate, doc/code mismatch)

| Spec row | Skill the spec assigns | What the body does |
| --- | --- | --- |
| `specs/spec-payload-skills.md:82` (`/research`) | `database-lookup` | does not exist in `skills/` and no command cites it |
| `specs/spec-payload-skills.md:82` (`/research`) | `literature-review`, `paper-2-web` | `/research` does not cite them (`commands/research.md:6-59`); `paper-2-web` only in `commands/transform.md:41` |
| `specs/spec-payload-skills.md:83` (`/validate`) | `statistical-analysis`, `statistical-power` | neither is cited in `commands/validate.md` |
| `specs/spec-payload-skills.md:86` (`/draft`) | `writing-skills` | not cited in `commands/draft.md` (nor in any other body) |
| `specs/spec-payload-skills.md:89` (`/update`) | `obsidian-cli` | not cited in `commands/update.md` (yes in `obsidian-workspace/AGENTS.md`) |

In the opposite direction it also fails: the bodies load skills the table does not credit them with
(e.g. `commands/research.md:6` loads `research-grants`; `commands/review.md:36` loads `article-writing`).
**The table is a Phase 4 artifact (2026-11-09); the bodies are the 2026-11-12 canonical wave and were not re-synchronized.**

### D2 — "Subagents: none" and "the 5 primaries carry `subagent * deny`" is false (Moderate)

`specs/spec-payload-skills.md:106` asserts two things; the payload says the opposite on the second:

| Agent | Real block | Effect |
| --- | --- | --- |
| `kukulkan` | `agents/kukulkan.md:20-22` | `subagent *` **allow** |
| `nezahualcoyotl` | `agents/nezahualcoyotl.md:38-40` | `subagent *` **deny** |
| `pochteca` | `agents/pochteca.md:26-40` | allow + 4 nominal denies (`nezahualcoyotl`, `kukulkan`, `chilam`, `tlacuilo`) |
| `chilam` | `agents/chilam.md:20-34` | allow + 4 nominal denies |
| `tlacuilo` | `agents/tlacuilo.md:20-34` | allow + 4 nominal denies |

And there are **15 real delegations** to 5 subagents (§3.2), not "none". Consistent with the bodies: each delegation
resolves against a `mode: subagent` agent and against a primary that does not have it on its denies list.

### D3 — `specs/spec-payload-skills.md:71` ("every cited skill exists in the `ls` of 40")

Today it is **true** (71/71 skill citations resolve), but it was an assertion with no mechanism checking it:
nothing in `just ci` looked at it, which is exactly TD-34. The §5 verifier turns it into a reproducible gate.

**Proposed correction (not applied, D-P6-1):** dated 2026-11-12 amendment in `specs/spec-payload-skills.md` with
(a) inventory **40** after the retirement of `database-lookup/`, with no `database-lookup` row; (b) 9×4 table regenerated
from the bodies (or demoted to "historical, non-normative"); (c) §Subagents with the 15 real delegations and the
permission split of table D2. Not a single byte of `obsidian-workspace/` is touched.

## 3. References by name

### 3.1 Cited skills (29 names: 61 citations in commands + 10 in the primaries)

| Name | File:line | Citations | Present |
| --- | --- | --- | --- |
| `article-writing` | review.md:36 | 1 | yes |
| `brainstorming` | rubric.md:9 | 1 | yes |
| `citation-management` | cite.md:17, review.md:18 | 2 | yes |
| `data-plotting` | transform.md:53 | 1 | yes |
| `doc-coauthoring` | synthesize.md:16 | 1 | yes |
| `idea-refine` | rubric.md:14 | 1 | yes |
| `interview-me` | rubric.md:8 | 1 | yes |
| `literature-search-engine` | research.md:49, update.md:26 | 2 | yes |
| `markdown-mermaid-writing` | draft.md:21, rubric.md:31 | 2 | yes |
| `math-typesetting-guide` | draft.md:21 | 1 | yes |
| `obsidian-markdown` | cite.md:28, draft.md:20, research.md:59, review.md:31, rubric.md:31, synthesize.md:26, transform.md:24, update.md:35, validate.md:49 | 9 | yes |
| `obsidian-vault` | cite.md:28, draft.md:20, research.md:59, review.md:31, rubric.md:31, synthesize.md:26, transform.md:24, update.md:35, validate.md:49 | 9 | yes |
| `osint-skills` | research.md:42, update.md:19 | 2 | yes |
| `paper-2-web` | transform.md:41 | 1 | yes |
| `pdf` | transform.md:47 | 1 | yes |
| `peer-review` | review.md:14, validate.md:34 | 2 | yes |
| `planning-and-task-breakdown` | rubric.md:27 | 1 | yes |
| `posters-generator` | transform.md:35 | 1 | yes |
| `research-grants` | research.md:6 | 1 | yes |
| `research-search-protocol` | research.md:6 | 1 | yes |
| `scholar-evaluation` | review.md:14, validate.md:6 | 2 | yes |
| `scientific-brainstorming` | rubric.md:9 | 1 | yes |
| `scientific-critical-thinking` | review.md:17 | 1 | yes |
| `scientific-problem-selection` | rubric.md:14 | 1 | yes |
| `scientific-writing` | draft.md:19, review.md:36 | 2 | yes |
| `spreadsheet-analysis` | transform.md:29 | 1 | yes |
| `tepochcalli-mcp` | cite.md:6, draft.md:9, research.md:38, review.md:9, synthesize.md:18, transform.md:59, update.md:10, update.md:15, validate.md:21, @kukulkan.md:147, @kukulkan.md:166, @nezahualcoyotl.md:143, @nezahualcoyotl.md:163, @pochteca.md:155, @pochteca.md:175, @chilam.md:147, @chilam.md:166, @tlacuilo.md:115, @tlacuilo.md:136 | 19 | yes |
| `websearch-engine` | research.md:50, update.md:27 | 2 | yes |
| `what-if-oracle` | rubric.md:38 | 1 | yes |

Column convention: with no prefix = `obsidian-workspace/.opencode/commands/`; with `@` = `.opencode/agents/`
(`@kukulkan.md:147` is `agents/kukulkan.md:147`). `tepochcalli-mcp` is the only skill the 5 primaries load
(2 citations per agent: `agents/kukulkan.md:147` and `:166`, and the equivalent in the other four).

### 3.2 Delegated subagents (5 names, 15 citations)

| Name | File:line | Citations | Present |
| --- | --- | --- | --- |
| `knowledge-synthesizer` | review.md:33 | 1 | yes |
| `obsidian-vault-writer` | cite.md:28, draft.md:20, research.md:59, review.md:31, transform.md:24, update.md:35, validate.md:49 | 7 | yes |
| `research-analyst` | research.md:27, review.md:18, validate.md:10 | 3 | yes |
| `scientific-literature-researcher` | research.md:49, update.md:26 | 2 | yes |
| `search-specialist` | research.md:38, update.md:15 | 2 | yes |

The 5 resolve to `mode: subagent` (`grep -m1 '^mode:'` over each). Zero delegations to a primary.

### 3.3 Named agents (command `agent:` and permissions `resource:`, 25 citations)

| Name | File:line | Citations | Present |
| --- | --- | --- | --- |
| `chilam` | cite.md:3, review.md:3, validate.md:3, @kukulkan.md:30, @pochteca.md:36, @tlacuilo.md:30 | 6 | yes |
| `kukulkan` | @pochteca.md:33, @chilam.md:30, @tlacuilo.md:33 | 3 | yes |
| `nezahualcoyotl` | rubric.md:3, synthesize.md:3, @kukulkan.md:24, @pochteca.md:30, @chilam.md:24, @tlacuilo.md:24 | 6 | yes |
| `pochteca` | research.md:3, @kukulkan.md:27, @chilam.md:27, @tlacuilo.md:27 | 4 | yes |
| `tlacuilo` | draft.md:3, transform.md:3, update.md:3, @kukulkan.md:33, @pochteca.md:39, @chilam.md:33 | 6 | yes |

The 9 command `agent:`s resolve to a primary (§4). The 16 citations with an `@` prefix are `resource:`s of
`action: subagent` blocks in the frontmatter: they name primaries the agent can**not** invoke, and the 5 exist.

### 3.4 Skills present and never cited by the 9 commands or the 5 primaries (11)

`consciousness-council`, `data-analysis`, `experimental-design`, `hypothesis-generation`, `image-prompt-generator`, `literature-review`, `obsidian-cli`, `statistical-analysis`, `statistical-power`, `toon`, `writing-skills`

It is not a defect: they are capabilities available on demand. Two nuances:
`obsidian-cli` is cited in `obsidian-workspace/AGENTS.md` §6 (outside this sweep's scope), and
`literature-review` · `data-analysis` · `statistical-analysis` · `statistical-power` · `writing-skills` · `experimental-design`
· `hypothesis-generation` · `image-prompt-generator` are precisely those the 9×4 table (D1) assigns to commands that do not load them.

## 4. Load per command

Each `agent:` resolves to an existing primary with `mode: primary`, and each skill is loaded **in the command that cites it**
(`Load`/`Delegate` verb on the citation's own line — verified in §3.1).

| Command | `agent:` | Skills it loads | Subagents it delegates to |
| --- | --- | --- | --- |
| `/cite` | `chilam` | `tepochcalli-mcp`, `citation-management`, `obsidian-vault`, `obsidian-markdown` | `obsidian-vault-writer` |
| `/draft` | `tlacuilo` | `tepochcalli-mcp`, `scientific-writing`, `obsidian-vault`, `obsidian-markdown`, `math-typesetting-guide`, `markdown-mermaid-writing` | `obsidian-vault-writer` |
| `/research` | `pochteca` | `research-grants`, `research-search-protocol`, `tepochcalli-mcp`, `osint-skills`, `literature-search-engine`, `websearch-engine`, `obsidian-vault`, `obsidian-markdown` | `research-analyst`, `search-specialist`, `scientific-literature-researcher`, `obsidian-vault-writer` |
| `/review` | `chilam` | `tepochcalli-mcp`, `scholar-evaluation`, `peer-review`, `scientific-critical-thinking`, `citation-management`, `obsidian-vault`, `obsidian-markdown`, `article-writing`, `scientific-writing` | `research-analyst`, `obsidian-vault-writer`, `knowledge-synthesizer` |
| `/rubric` | `nezahualcoyotl` | `interview-me`, `scientific-brainstorming`, `brainstorming`, `scientific-problem-selection`, `idea-refine`, `planning-and-task-breakdown`, `markdown-mermaid-writing`, `obsidian-vault`, `obsidian-markdown`, `what-if-oracle` | — |
| `/synthesize` | `nezahualcoyotl` | `doc-coauthoring`, `tepochcalli-mcp`, `obsidian-vault`, `obsidian-markdown` | — |
| `/transform` | `tlacuilo` | `obsidian-vault`, `obsidian-markdown`, `spreadsheet-analysis`, `posters-generator`, `paper-2-web`, `pdf`, `data-plotting`, `tepochcalli-mcp` | `obsidian-vault-writer` |
| `/update` | `tlacuilo` | `tepochcalli-mcp`, `tepochcalli-mcp`, `osint-skills`, `literature-search-engine`, `websearch-engine`, `obsidian-vault`, `obsidian-markdown` | `search-specialist`, `scientific-literature-researcher`, `obsidian-vault-writer` |
| `/validate` | `chilam` | `scholar-evaluation`, `tepochcalli-mcp`, `peer-review`, `obsidian-vault`, `obsidian-markdown` | `research-analyst`, `obsidian-vault-writer` |

Coherence observations (no finding):

* `/rubric` runs as `nezahualcoyotl`, the only primary with `subagent * deny`; that is why it **plans** the split of
  subagents (`commands/rubric.md:32`) without invoking them, and delegates none. Consistent with `agents/nezahualcoyotl.md:160`.
* `/research`, `/review`, `/validate`, `/cite`, `/draft`, `/transform`, `/update` delegate to `obsidian-vault-writer`
  (`mode: subagent`), and its primary allows it via the `subagent *` allow.
* `commands/update.md:10` and `:15` load `tepochcalli-mcp` twice in the same phase: redundant, harmless (idempotent),
  not touched.

## 5. Reusable verifier

`tests/e2e/verify_payload_refs.py` (188 lines, stdlib) — it is not a `test_*`, so the module suites (`just test-mcp-tools`/`test-mcp-wire` / `test-engine` / `test-converter`) do not collect it;
it is a CLI verifier with the same pattern as `tests/e2e/verify_payload_install.py`.

```text
python3 tests/e2e/verify_payload_refs.py            # repo payload
python3 tests/e2e/verify_payload_refs.py PATH       # installed vault (what T15 runs)
```

Extraction rules (deliberately narrow, with no dependencies):

1. a command's frontmatter `agent:` and each `action: subagent` + `resource:` pair of an agent.
2. A backtick span typed by what follows it up to the next span: "`a` + `b` skills" types **both**;
   "`x` MCP" or "`search` tool" type nothing. Fenced blocks are ignored.
3. A skill is looked up as a directory in `.opencode/skills/` (and requires `SKILL.md`); a subagent as an `.md` in
   `.opencode/agents/` with `mode: subagent`; a command `agent:` requires `mode: primary`.

### Output on the repo payload (executed)

```text
$ python3 tests/e2e/verify_payload_refs.py
0 failure(s); 111 reference(s) checked against 40 skill(s) and 170 agent(s) in /mnt/HDDFish/Documents/Programacion/PROYECTOS/14-tepochcalli-opencode/obsidian-workspace
$ echo "exit=$?"
exit=0
```

### Negative control (mutated copy at `/tmp/opencode/negctl`, payload intact)

`.opencode/` was copied to `/tmp`, `citation-managment` (typo) was written in `cite.md:17` and
`knowledge-synthesizer` was changed to `chilam` (a primary) in `review.md:33`:

```text
$ python3 tests/e2e/verify_payload_refs.py /tmp/opencode/negctl
FAIL: commands/cite.md:17 loads skill `citation-managment` - not in .opencode/skills/
FAIL: commands/review.md:33 delegates to `chilam` - mode primary, not subagent
2 failure(s); 111 reference(s) checked against 40 skill(s) and 170 agent(s) in /tmp/opencode/negctl
$ echo "exit=$?"
exit=1
```

In other words: a skill orphan **and** a delegation to a non-subagent turn the verifier red. A root with no `.opencode/` exits 2.

### Parser unit test

`tests/unit/test_payload_refs_parser.py` (57 lines, 4 cases: skill chain, tool name that is not a skill,
frontmatter/permissions, fenced block):

```text
$ cd obsidian-workspace/.tepochcalli && venv/bin/python -m pytest ../../tests/unit/test_payload_refs_parser.py -q
....                                                                     [100%]
4 passed in 0.30s
```

## 6. Read-only evidence (D-P6-1)

```text
$ git diff --stat -- obsidian-workspace | wc -l
0
$ git status --short -- obsidian-workspace | wc -l
0
```

Before and after the calpulli, `git diff --stat -- obsidian-workspace` is **empty** (0 lines, above): no writing in
`obsidian-workspace/.opencode/`, `AGENTS.md` or `opencode.json`. T12's new artifacts live outside the payload:
`tests/e2e/verify_payload_refs.py`, `tests/unit/test_payload_refs_parser.py` and this report.

## 7. What it unblocks

* **T14/T15:** the script also runs against the installed vault, so the D9 run's QA can verify
  the **materialized** payload (not just the repo's) before spending the run: `verify_payload_refs.py $VAULT`.
* **TD-34:** closed in its verifiable part — the "0 refs to nonexistent names" criterion is now a reproducible exit code
  instead of a manual `grep`.
* **Declared pending:** D1/D2 are **documentation** debt and this task does not fix them (D-P6-1). They require a dated amendment
  in `specs/spec-payload-skills.md`; until then, the 9×4 table must not be used as the source of truth for
  what each command loads — the bodies are.
