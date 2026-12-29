# Spec: Permissions of the payload's 5 agents (OpenCode V2)

* **Status:** Approved (BLUEPRINT APPROVED 2026-11-09 — gate granted by owner freeze: 40 definitive skills, `cf17f31`/`2e62e60`) · **Amended 2026-11-11** ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md): inline blocks + global 313 rules; D-P4-2 SUPERSEDED — see §Amendment 2026-11-11 at the end) · **Amended 2026-11-12** (alignment with the global block — see §Amendment 2026-11-12) · **Amendment 2026-12-01 (Accepted 2026-12-01) — `deny` on `.tepochcalli/tepochcalli.toml`** (ADR-021/TD-75, application in S7) · **Amendment 2026-12-02 (Accepted) — `deny` in force** (§Amendment 2026-12-02) · **Amendment 2026-12-03 (owner order) — `shell` mirror of the TOML** (§Amendment 2026-12-03)
* **Phase:** Phase 4 (design) — sister spec of [specs/spec-payload-vault.md](spec-payload-vault.md) (D-P4-4/D-P4-11); Phase 5 executes literally
* **Date:** 2026-11-04
* **Author:** Architect (calpulli T4, Phase 4)
* **Reviewers:** Product Owner (user)
* **Traceability:** [specs/spec-payload-vault.md](spec-payload-vault.md) (§Format rules and §Semantics of `permissions`, verified at v2.1.2 on 2026-11-04), [specs/spec-payload-skills.md](spec-payload-skills.md) (§Invocation table 9×4 — fixes what each command edits), [specs/spec-agent-workflow.md](spec-agent-workflow.md) (D9.2 trays, D9.3 Pochteca deviation), [docs/BACKLOG.md](../docs/BACKLOG.md) (Primary Agents table), [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md)

## Summary

This spec owns the payload's **security boundary**: the frontmatter and the
`permissions` block of the 5 primary agents (`.opencode/agents/{kukulkan,nezahualcoyotl,pochteca,chilam,tlacuilo}.md`).
The bodies (system prompts) live in [specs/spec-payload-agents.md](spec-payload-agents.md) (T5); here
only the header and the write surface are fixed (nothing is written into `obsidian-workspace/` in this phase).

## Detailed Design

## Per-agent permission blueprint (YAML; body ≤60 lines per file, English — D-P4-6)

The five files share the same frontmatter contract: `description` quoted in
English with the "Name - Role" pattern (D-P4-8), explicit `mode: primary` and **no `model`** (it lives in
`opencode.json`, §Merge note). The filename is the agent ID; `default_agent` in
`opencode.json` must resolve to `kukulkan` (visible, no `hidden`) — unaccented names:

| File | Literal `description` |
| --- | --- |
| `kukulkan.md` · `nezahualcoyotl.md` · `pochteca.md` · `chilam.md` · `tlacuilo.md` | `"Kukulkan - Supreme Orchestrator"` · `"Nezahualcoyotl - The Architect"` · `"Pochteca - The Explorer"` · `"Chilam - The Auditor"` · `"Tlacuilo - The Engineer"` |

Each body (system prompt, English, ≤60 lines) includes: UH persona (1-2 lines); purpose in the
workflow with its exact tray; MCP-first (`search` on `tepochcalli-rag` before raw reads of
`00-resources/`, `index_refresh()` when freshness is doubtful, on any `E_*` → `rag_status()` +
`fix_hint`, not the raw error); non-contamination (WARN if user files sit in trays 01-05);
citation `source_path » heading (chars x–y)`; clause "the vault AGENTS.md governs and is editable".

**Order = policy.** Rules resolve by last-match-wins ([§Semantics of `permissions`](spec-payload-vault.md#semantics-of-permissions) in the blueprint):
broad rule first, specific exception LAST. A broad `deny` ahead of a narrow `allow`
is not enough — the `allow` must be the last rule matching the resource. Each block
reintroduces the hygiene that today lives in the global array of 313 rules (§Merge note, D-P4-2) so
that deleting it reopens nothing: `external_directory` deny (vault boundary, evaluated before
`read`/`edit`) and the secret-read denials — `*.env` and `*.env.*` were already in the
array; `.tepochcalli/config/**` was not, and is added here because that is where the engine keys live.
They are necessary because `read * allow` comes after the base policy's `ask` for `.env`.

**Pochteca** (`/research`; documented deviation from the UH — D9.3) — `"Pochteca - The Explorer"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: edit
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: webfetch
    resource: "*"
    effect: allow
  - action: websearch
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "01-tasks/research/**"
    effect: allow
```

The design's only write surface: `01-tasks/research/**` — every note with mandatory frontmatter
{agent, timestamp, fuentes, método}. The rest of the vault: denied because the `edit *`
deny comes first and the exception comes last.

**Nezahualcóyotl** (`/rubric`, `/synthesize`) — `"Nezahualcoyotl - The Architect"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: edit
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: webfetch
    resource: "*"
    effect: deny
  - action: websearch
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "01-tasks/**"
    effect: allow
  - action: edit
    resource: "01-tasks/research/**"
    effect: deny
```

The `research/**` deny goes AFTER the allow (last-match): its tray is the `01-tasks/` root
(rubrics, plans, outlines); the evidence sub-tray is Pochteca's alone. No web (UH).

**Chilam** (`/validate`, `/cite`, `/review`) — `"Chilam - The Auditor"`:

```yaml
permissions:                    # current literal: obsidian-workspace/.opencode/agents/chilam.md
  - {action: external_directory, resource: "*", effect: deny}
  - {action: edit,      resource: "*", effect: deny}
  - {action: subagent,  resource: "*", effect: deny}
  - {action: shell,     resource: "*", effect: deny}
  - {action: webfetch,  resource: "*", effect: deny}
  - {action: websearch, resource: "*", effect: deny}
  - {action: read,      resource: "*", effect: allow}           # house actions of the auditor
  - {action: glob,      resource: "*", effect: allow}
  - {action: grep,      resource: "*", effect: allow}
  - {action: skill,     resource: "*", effect: allow}
  - {action: question,  resource: "*", effect: allow}
  - {action: todowrite, resource: "*", effect: allow}
  - {action: lsp,       resource: "*", effect: allow}
  - {action: read, resource: "*.env",     effect: deny}         # SUPERSEDED 2026-11-12 (lives in the global)
  - {action: read, resource: "*.env.*",   effect: deny}         # same
  - {action: read, resource: ".tepochcalli/config/**", effect: deny}  # same
  - {action: edit, resource: "03-citations/**", effect: allow}  # its two trays
  - {action: edit, resource: "04-review/**",    effect: allow}
```

Audits what was collected, does not research new sources (traceability: web denied); reports in
`04-review/` with frontmatter {command, agent, target_doc, verdict}.

**Tlacuilo** (`/draft`, `/transform`, `/update`) — deny-list (UH: "exclusive permissions to
create/overwrite the final files") — `"Tlacuilo - The Engineer"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: webfetch
    resource: "*"
    effect: deny
  - action: websearch
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "*"
    effect: allow
  - action: edit
    resource: ".obsidian/**"
    effect: deny
  - action: edit
    resource: ".opencode/**"
    effect: deny
  - action: edit
    resource: ".tepochcalli/**"
    effect: deny
  - action: edit
    resource: "00-resources/**"
    effect: deny
  - action: edit
    resource: "01-tasks/**"
    effect: deny
  - action: edit
    resource: "03-citations/**"
    effect: deny
  - action: edit
    resource: "04-review/**"
    effect: deny
  - action: edit
    resource: ".git/**"
    effect: deny
  - action: edit
    resource: "AGENTS.md"
    effect: deny
  - action: edit
    resource: "opencode.json"
    effect: deny
  - action: edit
    resource: "tepochcalli.toml"
    effect: deny
```

Its effective surfaces: `02-drafts/`, `05-outputs/` and the finals the user requests in their
folders (10+). No web browsing (UH); shell deny (exports are done by the skills). The
deny list goes ENTIRELY behind `edit * allow`: moving one line changes the policy. The last four
denies protect vault governance (`.git/`, `AGENTS.md`, `opencode.json`,
`tepochcalli.toml`): without them, `edit * allow` would let Tlacuilo rewrite the file that says
it governs his prompt or the harness config.

**Kukulkán** (default_agent; orchestrator — verify that the name matches
`default_agent: "kukulkan"` in `opencode.json`, unaccented `kukulkan.md` file) —
`"Kukulkan - Supreme Orchestrator"`:

```yaml
permissions:                    # current literal: obsidian-workspace/.opencode/agents/kukulkan.md
  - {action: external_directory, resource: "*", effect: deny}   # vault boundary
  - {action: edit,      resource: "*", effect: deny}            # its output is analysis/routing
  - {action: subagent,  resource: "*", effect: deny}            # ~165 Códice subagents: inert
  - {action: shell,     resource: "*", effect: deny}
  - {action: webfetch,  resource: "*", effect: deny}            # does not research: it routes
  - {action: websearch, resource: "*", effect: deny}
  - {action: read,      resource: "*", effect: allow}           # house actions of the orchestrator
  - {action: glob,      resource: "*", effect: allow}
  - {action: grep,      resource: "*", effect: allow}
  - {action: skill,     resource: "*", effect: allow}
  - {action: question,  resource: "*", effect: allow}
  - {action: todowrite, resource: "*", effect: allow}
  - {action: lsp,       resource: "*", effect: allow}
  - {action: read, resource: "*.env",     effect: deny}         # SUPERSEDED 2026-11-12 (lives in the global)
  - {action: read, resource: "*.env.*",   effect: deny}         # same
  - {action: read, resource: ".tepochcalli/config/**", effect: deny}  # same
```

Routing by commands, not spawns: `subagent * deny` leaves the ~165 Códice subagents cataloged
but NOT invocable (the files are KEPT by user decision; purity of the research
session). Edit deny: its output is analysis/routing/status. No web: it does not research.

## Merge note with `opencode.json` (verification in Phase 5, no duplication)

* **D-P4-2 — Phase 5 removes the global `permissions` array of 313 rules** from
  `obsidian-workspace/opencode.json`. Reason (merge order): "Lower-priority configuration is
  loaded first, global rules are appended next, and **agent rules are appended last**" and "Agent
  rules are appended after global rules; **they do not replace the global array**"
  ([permissions.mdx](https://github.com/anomalyco/opencode/blob/v2.1.2/services/www/src/docs/content/permissions.mdx)).
  Each agent's effective policy is the concatenation `313 globals ++ agent block`, not
  the block alone: any global `allow` the block does not redeclare remains the effective
  effect and widens the agent's surface silently. That is why the array is deleted and the two
  groups it provided and the block needs —`external_directory` deny and the secret-read
  denials— are declared INSIDE each block (§Permission blueprint). With the array there are
  two sources and order decides; without it, the block is the complete, auditable policy.
* `permissions` ONLY in the agent `.md` files: the `agents` block of `opencode.json` carries no
  permission arrays (today: `model`, `color`, `request`, `steps`).
* `model` (and `steps`/`color`) stay ONLY in the `agents` of `opencode.json`; they are not duplicated in
  the `.md` frontmatter. One place per field.
* `default_agent` must resolve to `kukulkan`: real file `kukulkan.md` (unaccented), visible
  agent (no `hidden`) and `mode: primary`.
* `mcp.servers` for `tepochcalli-rag`: the wizard adds them (phase 8, spec-installer-wizard
  §Merge) — the payload does NOT preload them.
* **Deliberate divergence from `agent_example.md` (D-P4-8):** the guide uses `subagent * allow` and
  then denies by name; the 5 primaries use `subagent * deny` with no exception. Reason: the guide
  is a general development template that delegates to a specialist catalog, while this
  payload is a closed 5-role methodology in which no command needs a subagent
  ([spec-payload-skills](spec-payload-skills.md) §Invocation table: "none" in the 9 rows).
  The ~165 subagents of the Códice pack stay cataloged but inert (D9). From the guide only the
  FORM is copied (`action`/`resource`/`effect` block, house actions, `description` "Name - Role"), not the
  policy.
* **No per-agent `<server>_<tool>` rules (D-P4-3):** which MCP tool each role uses is fixed by the
  system prompt, not `permissions`. Accepted risk, with its blast radius, in spec-payload-vault §Trade-offs.

## Verification (last-match-wins simulation)

Simulation executed on 2026-11-04 with the interpreter of §Semantics of `permissions` (glob `*` crosses
`/`, `?` = one character, no match ⇒ `ask`): **42 probes, 42/42 expected == actual**. Key cases per
agent — Pochteca (9): `edit 01-tasks/research/x.md` allow, `edit 02-drafts/x.md` deny · Nezahualcóyotl
(6): `edit 01-tasks/research/x.md` deny, `edit 01-tasks/plan.md` allow · Chilam (6): `edit 03-citations/x.md`
allow, `edit 02-drafts/x.md` deny · Tlacuilo (15): `edit 05-outputs/x.csv` allow; deny on `00-resources/x.md`,
`AGENTS.md`, `opencode.json`, `.git/config` · Kukulkán (6): any `edit` deny. Secret reads across
the 5: `.env`, `sub/.env`, `.env.local`, `config/.env`, `secrets.env` → `deny`; no dead rules. (The
`read .tepochcalli/config/tepochcalli.toml` probe was **SUPERSEDED** by §Amendment 2026-11-12: it was `deny`
in the Phase 4 design and `allow` in the real payload.)

## Amendment 2026-11-11 — revised format ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md))

The blocks above remain as the **historical Phase 4 design**: the real payload (`b4cc8ff`..`1ce44ca`)
carries **verified per-agent inline permissions** (edit bounded per tray, web/subagent/shell per role)
and an anti-destructive **global array of 313 rules** in `opencode.json`. **D-P4-2 SUPERSEDED**: the effective
policy is again `global ++ block` (last-match-wins) and the blocks were verified against that global;
the §Merge note reads inverted — if the global changes, re-verify the 5 blocks. D-P4-3 intact.

## Amendment 2026-11-12 — the secret policy lives in the global block

**Owner decision (2026-11-12).** Phase 6 aligns spec and tests to the **current payload**: the secret policy lives in the `permissions` array of `obsidian-workspace/opencode.json` (313 rules); **the payload is not touched** (D-P6-1).

**Measured fact.** `grep '"action": "read"'` over the 5 `.opencode/agents/*.md` = **0** `read` rules; the global has **41** (indices 272–312).

**Effective semantics: `global ++ agent`.** Global rules load first and the
agent's are **appended last** (they do not replace it); the last matching one wins. A global `deny`
is **not reopened** because the 5 blocks declare no `read` rule: the only `read` that
matches any path is the global `* allow` (1506) or a later, more specific `deny`.

**Global `read` rules (literal, `opencode.json:line`).**

```text
1506 `*` allow · 1512 `*.env` deny · 1517 `*.env.*` deny · 1522 `*.env.example` allow
1527 `.npmrc` · 1532 `*.pem` · 1537 `*.key` · 1542 `*.p12` · 1547 `*.pfx` · 1552 `credentials.json`
1557 `*x-session-cookies*` · 1562 `.cargo/credentials` · 1567 `service-account*.json` · 1572 `.ssh/id_*`
1577 `.ssh/config` · 1582 `.aws/credentials` · 1587 `.kube/config` · 1592 `.netrc` · 1597 `.pgpass`
1602 `.git-credentials` · 1607 `.s3cfg` · 1612 `.config/gh/hosts.yml` · 1617 `.docker/config.json`
1622 `*.gpg` · 1627 `*.ovpn` · 1632 `*.mobileprovision` · 1637 `*id_rsa*` · 1642 `*id_ed25519*`
1647 `*id_ecdsa*` · 1652 `*.envrc*` · 1657 `**/.npmrc` · 1662 `credentials.json*` · 1667 `**/credentials.json`
1672 `**/service-account*.json` · 1677 `**/.aws/credentials` · 1682 `**/.kube/config` · 1687 `**/.netrc`
1692 `**/.pgpass` · 1697 `**/.git-credentials` · 1702 `**/.cargo/credentials` · 1707 `*docker/config.json*`
(all deny except 1506 allow and 1522 allow)
```

**Real secret coverage.** With `read * allow` (1506) always matching, the `read`
effect **never** falls to the `ask` default: either a later `deny` covers it, or it stays `allow`.

| Path | Effect | Deciding rule |
| --- | --- | --- |
| `.env`, `.env.local`, `sub/.env`, `config/.env`, `secrets.env` | deny | `*.env` / `*.env.*` (1512/1517) |
| `.env.example` | allow | last exception `*.env.example` (1522) |
| `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.gpg`, `*.ovpn`, `*.mobileprovision`, `*.envrc*`, `credentials.json*`, `service-account*.json`, `*x-session-cookies*`, `id_rsa`/`id_ed25519`/`id_ecdsa` | deny | listing (1527–1662) |
| `.ssh/*`, `.aws/credentials`, `.kube/config`, `.netrc`, `.pgpass`, `.git-credentials`, `.s3cfg`, `.cargo/credentials`, `.docker/config.json`, `.config/gh/hosts.yml` | deny | listing (1562–1712) |
| **`.tepochcalli/config/**`** (e.g. `tepochcalli.toml`) | **allow — GAP** | no specific rule ⇒ `* allow` (1506) |

**SUPERSEDED.** The inline rules `read *.env deny`, `read *.env.* deny` and `read .tepochcalli/config/** deny` of the §Blueprints and the §Verification probes that used them are **SUPERSEDED** by this amendment. The Phase 4 design is kept as history; the current policy is the one above (same pattern as [ADR-012](../docs/adr/adr-012-formato-payload-revisado.md)).

**Declared GAP: `.tepochcalli/config/**` ⇒ `allow`.** The global does not include that path and the last matching `read` is `* allow` (1506) — **not** `ask`, as believed before measuring. Consequence: an agent can read `tepochcalli.toml` (embedder keys) with no confirmation. Closing it requires **one new global rule** (`{action: read, resource: ".tepochcalli/config/**", effect: deny}`) after `read * allow` and before `*.env.example`: a payload change, not authorized in Phase 6. The test declares it a GAP (`test_tepochcalli_config_is_a_declared_gap`), not a failure.

## Amendment 2026-12-01 — `deny` on `.tepochcalli/tepochcalli.toml` (ADR-021, **Accepted 2026-12-01**)

**Status: Accepted 2026-12-01** — the owner ordered on 2026-12-01 to **specify and apply** the rule in
slice **S7** of the Phase 6.12 plan; the FTR was granted by the owner on 2026-12-01. Underlying decision:
[ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §4.1 c (the user config moves to
`.tepochcalli/tepochcalli.toml` and may carry a plaintext `api_key` with `600` permissions). Associated debt:
**TD-75** (`docs/TECH_DEBT.md:97`).

**Why the §Amendment 2026-11-12 GAP stops being harmless.** While the key could live only in
`{env:VAR}`, reading `.tepochcalli/config/**` was a hygiene GAP. With a plaintext `api_key` in the file,
`read * allow` (1506) lets the 5 agents read the provider credential and expose it in an
LLM context. Measured (2026-12-01): 313 global rules (`grep -c '"action"'` over the file), 41 of
them `read`, and **0** rules in the 5 `.opencode/agents/*.md` naming `.tepochcalli` or
`tepochcalli.toml` ⇒ the global decides. The rule is specified here; **the edit of
`obsidian-workspace/opencode.json` happens in S7** — this batch does not touch the payload.

### Canonical rule (global `permissions` block of `obsidian-workspace/opencode.json`)

```jsonc
{ "action": "read", "resource": ".tepochcalli/tepochcalli.toml", "effect": "deny" }
{ "action": "read", "resource": ".tepochcalli-backup-*/**/tepochcalli.toml", "effect": "deny" }
{ "action": "read", "resource": ".tepochcalli/tepochcalli.toml.example", "effect": "allow" }
```

| Requirement | Verifiable detail |
| --- | --- |
| Position | after `read * allow` (1506) and next to `*.env`/`*.env.*` (1512/1517); the `.example` exception **after** the `deny` — last-match-wins decides, not intent |
| Exact anchoring | literal file path, no extension globs: `*.toml` would catch `pyproject.toml` and `.tepochcalli/tepochcalli.toml.example` (a tracked template that **travels in the wheel**) |
| Backup coverage | the Remove backup lives inside the vault as `.tepochcalli-backup-<stamp>/` (`maintenance.rs:61`) and holds the config with the key: without the second rule, the `deny` is evaded with `read .tepochcalli-backup-*/…` |
| `shell` mirror (2026-12-03) | 5 new rules after `* ./.env.example allow` and before `* .npmrc`: `* .tepochcalli/tepochcalli.toml` deny, `* ./.tepochcalli/tepochcalli.toml` deny, `* .tepochcalli-backup-*/**/tepochcalli.toml` deny, `* .tepochcalli/tepochcalli.toml.example` allow, `* ./.tepochcalli/tepochcalli.toml.example` allow; the allows go behind the denies so last-match-wins keeps the tracked template readable |
| Count | 313 global rules (measured `grep -c '"action"' obsidian-workspace/opencode.json` = 313) become **316** with S7's 3 `read` rules, **321** with the 5 `shell` rules ordered on 2026-12-03 and **323** with the 2 runtime `edit` rules (`*.tepochcalli/*` and `*.tepochcalli-backup-*`, 2026-12-03); the blueprint freeze and the 313 listing stay documented in [spec-payload-vault](spec-payload-vault.md) and §Amendment 2026-11-12; **current shipped count (2026-12-29): 298 global rules** — 324 minus 26 shadowed, effective-policy set unchanged |
| Global `edit` limit (2026-12-03) | V2 appends agent rules **after** the globals: `kukulkan` leaves them at `ask` and `chilam`/`tlacuilo` at `allow` with their inline `edit *`, so the global deny only protects `pochteca` and `nezahualcoyotl`. Owner decision 2026-12-03: do not touch agents; the hole stays pinned by `test_tepochcalli_runtime_edit_policy_is_pinned` |
| Test | `tests/unit/test_payload_permissions.py:51,206-208`: `GAP_READ_PATH` changes to `.tepochcalli/tepochcalli.toml` and `test_tepochcalli_config_is_a_declared_gap` (assert `allow`) becomes assert `deny` + a probe of the `.example` asserting `allow` and another of the backup asserting `deny` |

### Measurable acceptance criteria (S7)

* Last-match-wins simulation (same as §Verification): `read .tepochcalli/tepochcalli.toml` ⇒ **deny**
  across the 5 agents; `read .tepochcalli/tepochcalli.toml.example` ⇒ **allow**; `read
  .tepochcalli-backup-20261201-101500/tepochcalli.toml` ⇒ **deny**; `read pyproject.toml` and `read
  .tepochcalli/pyproject.toml` ⇒ no effect change (the rule does not touch them).
* Zero changes in the other blocks: the payload's 5 inline blocks declare no `read` (measured: 0), so the
  global decides; adding the rule reopens no existing `allow`.
* The JSON stays valid after insertion (same payload-test guard) and `docs/SECURITY.md` comes to
  name the file, not the `config/` directory.

### Impact table (previous inventory → destination)

| path:line | what it does today | destination with this amendment |
| --- | --- | --- |
| `obsidian-workspace/opencode.json:1506` | global `read *` allow (last matching rule for the config path) | + 3 new rules after it: config deny, backup deny, `.example` allow |
| `obsidian-workspace/opencode.json:1512,1517,1522` | `*.env` / `*.env.*` deny, `*.env.example` allow | pattern replicated (anchored to the path, not the extension) |
| `tests/unit/test_payload_permissions.py:51,206-208` | `GAP_READ_PATH = ".tepochcalli/config/tepochcalli.toml"` + assert `allow` (declared GAP) | new path + assert `deny`; probes of the `.example` and the backup |
| `crates/tepochcalli/src/application/maintenance.rs:61` | `BACKUP_PREFIX = ".tepochcalli-backup-"` inside the vault | justifies the backup rule (the key survives Remove in that folder) |
| `docs/TECH_DEBT.md:97` | TD-75: permission GAP over the config with `api_key` | closed in S7 with this rule and its test |

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — owner decision in C4.5 (`CHANGELOG.md`). The rule of
§Amendment 2026-12-01 **remains in force**: `read` with `effect: deny` on
**`.tepochcalli/tepochcalli.toml`** (runtime root), plus the backup `deny` and the `.example`
`allow`, applied in **S7**; the GAP is not reopened nor is `config/` returned to.

* The `trust_remote_code` record **by `id`+SHA** changes none of these three rules: the config keeps
  carrying a plaintext `api_key` with `600` and stays unreadable to the 5 agents.
* Old config: **no warning**, no migration and no `tepochcalli config --migrate` (ADR-021
  §Open Questions); the old path gets no new rule.

## Amendment 2026-12-03 — `shell` mirror of the TOML (owner order)

**Owner order 2026-12-03:** extend the 3 `read` rules of §Amendment 2026-12-01 to the
`shell` surface, because an agent can evade the read `deny` with `cat` or other terminal
commands. 5 rules are inserted in the global block of `obsidian-workspace/opencode.json` behind
`* ./.env.example allow` and before `* .npmrc` (same pattern as the `.env` block): deny of the path,
deny of `./`, deny of the `.tepochcalli-backup-*` backup, and the two allows of the tracked `.example` at
the end so last-match-wins keeps it readable. Total: **323** global rules (the 321 of
`shell` plus the 2 runtime `edit` rules, 2026-12-03); no changes to the inline blocks, the MCP
block or the existing probes (current shipped total, 2026-12-29: **298** global rules — 324 minus 26 shadowed, effective-policy set unchanged). Coverage:
`tests/unit/test_payload_permissions.py::test_tepochcalli_config_is_denied_via_shell` (5 agents) and
`::test_tepochcalli_runtime_edit_policy_is_pinned` (5 agents, with the inline `edit` limit
stated).
