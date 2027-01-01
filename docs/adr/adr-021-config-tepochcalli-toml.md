# ADR-021: User config at the runtime root — `.tepochcalli/tepochcalli.toml` and farewell `config/`

* **Status:** Accepted 2026-12-01 — the owner granted the FTR on 2026-12-01; the location and the
  key regime (D-013) are **endorsed**, including the record of the `trust_remote_code` grant that
  [ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4 requires (pattern: ADR-014/015 were born
  *Proposed* on 2026-11-18 and became *Accepted* on 2026-11-19)
  · **Pointer:** the closing `## Amendment 2026-12-02 (Accepted) — C7 closure` at the end endorses the per-file gitignore,
  the global `deny` and the **no migration or warning** of the old path, without rewriting
  §4.1/§4.3.
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (owner; order 2026-12-01 and decision D-013 in
  docs/backlog/decisiones.md); Architect (drafting)
* **Consulted:** `crates/tepochcalli/src/application/embedder_config.rs:16,78,95` (sole creators of
  `config/`) · `Justfile:416,492-494` (wheel staging and guards) ·
  `crates/tepochcalli/src/application/maintenance.rs:54-59,275,310,324` ·
  `tests/unit/test_payload_permissions.py:50-51,206` and `obsidian-workspace/opencode.json:1506` ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) (payload) · docs/SECURITY.md §artifact table ·
  [ADR-012](adr-012-formato-payload-revisado.md) (payload format)
* **Informed:** maintainers of `specs/spec-vault-structure.md`, `specs/spec-embeddings.md`,
  `specs/spec-mcp-server.md`; author of `specs/spec-payload-permissions.md` (global `deny` rule — that
  file is NOT touched by this batch)
* **Traceability:** [spec-vault-structure](../../specs/spec-vault-structure.md) §Amendment 2026-12-01 ·
  [spec-embeddings](../../specs/spec-embeddings.md) §Amendment 2026-12-01 ·
  [spec-mcp-server](../../specs/spec-mcp-server.md) §Amendment 2026-12-01 ·
  [ADR-019](adr-019-asistente-cli-consola.md) and [ADR-020](adr-020-catalogo-embedders-sin-default.md)
  (sisters of the same batch) · docs/backlog/decisiones.md §4 (D-013)

> **Scope note:** this ADR **REPLACES the location** of `tepochcalli.toml` within the D2 layout
> of [spec-vault-structure](../../specs/spec-vault-structure.md) and the Structure (config/) section of
> `tepochcalli.toml` in [spec-embeddings](../../specs/spec-embeddings.md). It **does not reopen**
> any of the D1-D8 decisions: the TOML content (`[embedding]`, `[chunking]`), its role as sole
> config and `provider`/`model`/`revision`/`device`/`api_key` are those of ADR-007/ADR-015/ADR-020.
> `Accepted` ADRs untouched; the root `AGENTS.md`, SPEC.md and `docs/SECURITY.md` already reference the new
> path by another agent.

## 1. Context and Problem Statement

`tepochcalli.toml` holds the configuration the owner wants to **see and edit** —provider, model,
`revision`, `device` and, in API mode, the **provider key** (`api_key` in plaintext, explicit
decision D-013)— and it lives at `<vault>/.tepochcalli/config/tepochcalli.toml`. A subdirectory with a
single file adds depth without adding meaning: V-12 has to say "your secret stays in
[directory where the config is]" and the honest answer today is a two-level path inside a
hidden folder.

Verified in the tree (2026-12-01): **`config/` housed only that file**. The only creators of the
directory are `application/embedder_config.rs:16` (the `CONFIG_DIR = "config"` constant), `:78`
(`create_dir_all`) and `:95` (`config_path`); in the Python layer the path is fixed by
`flow/tepochcalli_flow/config.py:42` (`CONFIG_RELPATH`). The appearance of `"config"` in
`mcp/tepochcalli_mcp/tools/rag_status.py:161` is a **JSON field** of the report (`config.path` equals
`CONFIG_RELPATH.as_posix()`), not a directory path.

Moving the path, however, touches four surfaces that today **trust it**: PyPI wheel packaging, the
Remove backup, the vault permission model and the credential template. Each
is closed below with a verifiable requirement.

## 2. Decision Drivers

* **Visibility and editability:** the user opens `.tepochcalli/` (they already know it from `models/`, `db/`) and
  sees their config; no digging into a subdirectory.
* **One path, three layers:** the same literal is consumed by the wizard (Rust), the flow and the MCP (Python) —
  it must remain a single constant per layer, verifiable cross-layer.
* **No leak to PyPI:** the wheel staging is `git ls-files -z -- obsidian-workspace` (`Justfile:416`);
  whatever stops being ignored **travels published**.
* **No loss of the key:** Remove backs up the irreplaceable; if the path changes and the scope does not,
  the key is left without a copy (and without a warning).
* **No reading by agents:** today `read * allow` (`obsidian-workspace/opencode.json:1506`) lets
  the 5 agents read the file — a declared GAP while there was no secret; with `api_key` in plaintext it
  stops being harmless.
* **Zero redesign:** neither TOML keys nor semantics change; where it lives changes.

## 3. Considered Options

* **Option A — leave it in `config/` and reinforce the gitignore:** zero movement, more depth.
* **Option B — move to `.tepochcalli/tepochcalli.toml` and keep an empty `config/`:** compatibility with
  installed vaults.
* **Option C — move to `.tepochcalli/tepochcalli.toml` and remove `config/` from the layout (chosen).**

## 4. Decision Outcome

**Chosen option: C**, because `config/` is not a container with semantics: it housed only this file.
Keeping it (B) would leave an empty directory that Obsidian shows as residue (the comment in
`embedder_config.rs:74` itself already complains about seeing config-dir residue in the vault) and would force maintaining
two valid paths; A does not solve the problem that motivated the change.

### 4.1 Verifiable requirements closing the risks

| # | Risk | Verifiable requirement (gate) |
| --- | --- | --- |
| a | **Leak to PyPI** (the staging is `git ls-files -z -- obsidian-workspace`, `Justfile:416`) | The wheel recipe's `forbidden` guard (`Justfile:492-494`) compares with **`grep -qF` (substring)**, so a naive `.tepochcalli/tepochcalli.toml` rule would also catch `tepochcalli.toml.example` — which is **legitimate, tracked and travels** in the wheel. Required: **exact path anchoring** (full-entry match `<prefix>/.tepochcalli/tepochcalli.toml`, not substring) and **a verifier proving both things**: that the real path is absent from the wheel **and** that `tepochcalli.toml.example` is still present. A gate that only fails when it finds something cannot detect over-exclusion. |
| b | **Remove backup** | `UNINSTALL_BACKUP_SCOPES` (`maintenance.rs:54-59`) today includes `.tepochcalli/config`; it now includes `.tepochcalli/tepochcalli.toml` (the directory no longer exists). Likewise the three "contains `.tepochcalli/config/`, possible API key" messages (`maintenance.rs:275,310,324`) and the CLI one (`commands.rs:289`). Required: a test that installs, writes a dummy key, runs Remove and **asserts the backup contains the file with the key** and that the panel text names the new path. |
| c | **Vault permissions** | `tests/unit/test_payload_permissions.py:50-51,206-208` document as a **declared GAP** that the 5 agents read the config via the global `read * allow` rule (`obsidian-workspace/opencode.json:1506`). With `api_key` in plaintext that is no longer harmless. **Closed as a specification on 2026-12-01:** the `deny` over `.tepochcalli/tepochcalli.toml`, its sister for the `.tepochcalli-backup-*/**/tepochcalli.toml` backup (which copies the key, `maintenance.rs:61`) and the `tepochcalli.toml.example` exception are written in [spec-payload-permissions](../../specs/spec-payload-permissions.md) §Amendment 2026-12-01 (Accepted 2026-12-01), with the test assert change. **Real application in S7**, authorized by the owner on 2026-12-01 (closes **TD-75**, `docs/TECH_DEBT.md:97`). |
| d | **Credential template** | `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` today instructs `mkdir -p config && cp … config/tepochcalli.toml` and documents `api_key` in plaintext: **it becomes obsolete**. Authorized by the owner on 2026-12-01 only to **SPECIFY** its rewrite (not to edit the payload in this batch). New-template requirements: copy to `.tepochcalli/tepochcalli.toml` (no `mkdir`), `chmod 600`/`icacls`-equivalent warning, and a reminder that **the real file is never committed**. Changing the template activates AGENTS.md's `## Security` gate (warning + approval). |
| e | **Permissions and ignoring** | The real file is written with private permissions (`set_user_private`, already used today in `embedder_config.rs:81` via `application/installer.rs:310`) ⇒ `600` on Unix; on Windows, the current ACL equivalent. The gitignore goes from **directory** to **per-file** in both layers: root `.gitignore:221-225` and payload `obsidian-workspace/.gitignore:22-26` (the `.tepochcalli/config/` rule is replaced by `.tepochcalli/tepochcalli.toml`). |
| f | **Visible MCP contract** | `rag_status.config.path` literally returns `CONFIG_RELPATH.as_posix()` (`tools/rag_status.py:159-162`); changing the constant changes the wire response. Required: updated contract test for the `path` field and updated spec (see amendment in spec-mcp-server). |

| g | **Record of `trust_remote_code`** | The TOML also becomes the record of the third-party code grant ([ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4, decided on 2026-12-01): `[embedding] trust_remote_code = true` is written **only** after warning + explicit confirmation, always with a 40-hex SHA `revision`. Required: the `config embedder` re-entry and `rag_status` **report** the flag (never assume it), and the vault's `deny` rule (c) covers the whole file — the flag is not a secret, but its presence explains to the user why the model loads foreign code. |

### 4.2 Confirmation

* **Demonstrable within the 7-slice budget of
  [ADR-019](adr-019-asistente-cli-consola.md) §4.4:** this ADR occupies **slice 7** (config at the root
  and canonical `remove`) and provides the Python half of **slice 6** (the `trust_remote_code` record
  lives in this file). Separately demonstrable internal cuts: (1) constant and writing with `600`;
  (2) flow/MCP reading (new `rag_status.config.path`, `search` intact); (3) Remove/rollback
  (backup and messages); (4) wheel guards and per-file gitignore; (5) payload `deny` rule with
  its permission test.
* **Measurable criteria:** zero uses of the old path **as a config write or read destination** — the old path
  is named only in §4.3 as history, **with no warning** (Amendment 2026-12-02); the wheel verifier
  proves the real file's absence **and** the `.example`'s presence; `git check-ignore -v
  <vault>/.tepochcalli/tepochcalli.toml` answers with the file rule in both layers; no
  `.gitignore` keeps ignoring `.tepochcalli/config/`; two successive installations do not leave an empty `config/`
  in the vault; the permission test asserts `deny` on the config and the backup, `allow` on the `.example`.

### 4.3 No migration of vaults with `config/` — decided by the owner on 2026-12-01

There is no `tepochcalli config --migrate` nor automatic movement of the file. If
`.tepochcalli/config/tepochcalli.toml` exists and `.tepochcalli/tepochcalli.toml` does **not** exist, the wizard:

1. **detects** the old path and **warns** with a typed panel (names both paths and that the config does not
   move on its own);
2. **asks for re-entry** at `tepochcalli config embedder` to write the config at the root;
3. **does not write, delete or copy** the old file: the vault stays exactly as it was, with no
   new `.tepochcalli/tepochcalli.toml` and no touched `config/`.

Declared reason: moving a file that may contain `api_key` without user intervention mixes two
responsibilities (path and credential) in an unauditable step; with `0.1.0-beta` under way, the warning with
re-entry is cheaper than a migrator that must be maintained and tested.

Acceptance criterion (S7): fixture with only the old path ⇒ the wizard ends with the typed warning, **zero
writes** and the old file byte-identical; fixture with both ⇒ uses the new one and does not write the old one;
fixture with neither ⇒ normal F6 behavior (V-11/V-12 write the root with `600`).

> **Amendment 2026-12-02 (Accepted) — prevails over step 1 and over the acceptance criterion of
> this §4.3:** owner's decision: **no warning** about old config, because **no stable version is
> published**. There is no migration nor `tepochcalli config --migrate`; the text above asking for
> "warn / typed warning" remains as history and is not applied. The check that follows is only that
> the old file stays byte-identical and the new path is not written.

## 5. Pros and Cons of the Options

### Option C — move and remove `config/` (chosen)

* ✅ **Pros:** the user sees their config; a single path per layer; a directory with no additional content
  disappears; the per-file gitignore is narrower than the directory one.
* ⚠️ **Cons:** it breaks compatibility with already-installed vaults holding `config/tepochcalli.toml`
  (requires migration or reading both paths for one version); it touches the MCP contract boundary
  (`rag_status.config.path`) and the payload permission policy.
* ⚖️ **Neutral:** the key becomes plaintext on a more visible path: the `deny` (c) stops being
  optional.

### Option A — leave it and reinforce the gitignore

* ✅ **Pros:** zero code or contract changes; zero leak risk from forgetting a path.
* ⚠️ **Cons:** it does not solve the motivation (visibility); a `config/` with one file remains
  depth without semantics.
* ⚖️ **Neutral:** it is the status quo; it keeps the permission GAP equally harmless (with no plaintext key it does not
  bother, with a key it does).

### Option B — move and keep `config/`

* ✅ **Pros:** tolerance for old vaults without rewriting the reader.
* ⚠️ **Cons:** two valid paths indefinitely (the worst property for an idempotent installer) and
  an empty directory visible in Obsidian.
* ⚖️ **Neutral:** tolerance can be achieved with a one-off migration (C + reading the old path
  once), without keeping the layout.

## 6. Consequences

* ✅ **Positives:** the embedder config is editable without knowing the internal layout; the D2 layout is
  simplified to `flow/ mcp/ db/ models/ venv/ bin/ + pyproject.toml + tepochcalli.toml`; gitignore and
  backup come to name files, not containers, which is what really matters for a key.
* ⚠️ **Negatives / Risks:** **moving the path without updating the wheel's `forbidden` guard publishes the
  user's key to PyPI** (this ADR's hard risk; mitigated by requirement a, which requires a
  two-way verifier); installed vaults with `config/` are left with an orphaned file
  until migration; the MCP contract changes one field value (additive in form, not in type); the payload's
  `deny` rule opens a change in `obsidian-workspace/opencode.json` outside this batch's scope.
* ⚖️ **Paradigm shifts:** `.tepochcalli/` stops having a separate "config" zone: the regenerable
  (`venv/`, `db/`, `models/`, `bin/`) and the irreplaceable (`tepochcalli.toml`) are distinguished per-file
  and not per-folder — which is how Remove's backup already treats them (D-008).

## 7. Related Decisions

* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — sister: defines **which** keys are in the file
  (mandatory SHA `revision`, `trust_remote_code` decided on 2026-12-01 with its record, plaintext `api_key`).
* [ADR-019](adr-019-asistente-cli-consola.md) — sister: V-12/V-13 show the new path in the console.
* [ADR-012](adr-012-formato-payload-revisado.md) — payload format where the credential template
  and the permission rules live.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) — channel packaging the payload: guard (a) lives in its
  `Justfile` recipe.
* [ADR-004](adr-004-uv-venv-aislado.md) / [ADR-017](adr-017-instalacion-filesystem-agnostica.md) —
  intact: `.tepochcalli/venv/` and `bin/uv` do not change place.
* docs/SECURITY.md — another agent updates its artifact table (`config/` → `tepochcalli.toml`).

## 8. Compliance and Review

* **Success metrics:** 0 installations leaving `config/` in the vault; 0 keys in the published wheel tree
  (verifier with positive and negative case); `rag_status.config.path` = `.tepochcalli/tepochcalli.toml`
  in the contract tests; `api_key` reading **denied** to the 5 agents by global rule.
* **Next review date:** 2027-03-01
* **Revisit triggers:** if the TOML accumulates a second secrets section (e.g. a persisted `HF_TOKEN`) ⇒
  reopen whether a separate credential file applies; if HF/uv require a second runtime config file
  ⇒ return to Option B with explicit rules; if migration of old vaults proves
  frequent ⇒ add `tepochcalli config --migrate`.

## Verified impact (2026-12-01)

Surfaces enumerated as **impact**; nothing is implemented in this batch (zero code).

| path:line | what it does | destination |
| --- | --- | --- |
| `crates/tepochcalli/src/application/embedder_config.rs:16` | `const CONFIG_DIR: &str = "config"` | dies (there is no directory any more) |
| `crates/tepochcalli/src/application/embedder_config.rs:78` | `create_dir_all(vault/.tepochcalli/config)` in `write_config` | writes directly into `.tepochcalli/` |
| `crates/tepochcalli/src/application/embedder_config.rs:81` | `set_user_private(&tmp)` (defined in `application/installer.rs:310`) | stays: the `600` mechanism |
| `crates/tepochcalli/src/application/embedder_config.rs:95` | `config_path()` = `<vault>/.tepochcalli/config/tepochcalli.toml` | new path; remains the single source |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42,205` | `CONFIG_RELPATH` and its use in `load_config` | new literal; **sole** cross-layer definition |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/server.py:72,310` | imports `CONFIG_RELPATH`; uses it in `config_valid()` | no code change (uses the constant) |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/tools/rag_status.py:159-162` | `"config": {"path": CONFIG_RELPATH.as_posix(), …}` | wire value changes (contract test + spec) |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/tools/rag_status.py:161` | the JSON `config` field (not a path) | stays as documentation that `config/` was not a dependency |
| `crates/tepochcalli/src/application/rollback.rs:198,218,321,340-343` | snapshot/restore of the file and asserts with the old path | new path in the journal and the asserts |
| `crates/tepochcalli/src/cli/install_phases.rs:629-631` | F6 fixture creating `.tepochcalli/config/` | rewritten fixture |
| `crates/tepochcalli/src/application/maintenance.rs:54-59,275,310,324` | `UNINSTALL_BACKUP_SCOPES` + 3 "possible API key" messages | scope and texts with the new path |
| `crates/tepochcalli/src/cli/commands.rs:289` | backup warning in `uninstall`/`remove` | text with the new path |
| `Justfile:416` | staging `git ls-files -z -- obsidian-workspace` | unchanged (that is why the guard matters) |
| `Justfile:492-494` | `forbidden` loop with `grep -qF` (substring) | exact anchoring + positive/negative case |
| `.gitignore:221-225` | ignores `obsidian-workspace/.tepochcalli/config/` | **per-file** rule |
| `obsidian-workspace/.gitignore:22-26` | ignores `.tepochcalli/config/` in the vault | **per-file** rule |
| `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` | tracked template: `mkdir -p config && cp …` and `api_key` | specified rewrite (§4.1 d) |
| `obsidian-workspace/opencode.json:1506` | global `read * allow` (decides on the config) | + config `deny`, backup `deny`, `.example` `allow` — specified in spec-payload-permissions §Amendment 2026-12-01, applied in S7 |
| `docs/TECH_DEBT.md:97` | **TD-75**: permission GAP on the config with `api_key` | closes with that rule and its assert change (S7) |
| `specs/spec-payload-permissions.md` §Amendment 2026-12-01 | documented only the GAP (`allow`) | specifies the 3 global-array rules (config, backup, `.example`) and its test — application in S7 |
| `tests/unit/test_payload_permissions.py:50-51,206-208` | declared GAP (`allow`, not `ask`) | becomes `deny` + `.example` and backup probes |
| `crates/tepochcalli/tests/{int_rollback_integrity,int_phase_f8_mcp_merge,e2e_failure_panel,e2e_install_atomicity,e2e_maintenance,e2e_desinstall_large_venv,int_failure_frame_contract,int_swap_external}.rs` | 15 occurrences of the path + 12 uses of `config_path()` (27 sites, 8 files) | rewritten with the new path |
| `tests/{e2e/verify_payload_install.py,unit/test_config.py,unit/test_mcp_rag_status_handler.py,integration/test_mcp_rag_status.py,unit/test_payload_permissions.py}` | 5 Python test files reference the path | rewritten with the new path |

## Open questions — resolved by the owner

Resolved by the owner on 2026-12-01/02; **no open question remains**. Already integrated
as a decision: the `.tepochcalli/tepochcalli.toml` path with plaintext `api_key`, `600` and per-file gitignore
(D-013), the `trust_remote_code` record in this file
([ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4) and the vault's `deny` rule, specified in
[spec-payload-permissions](../../specs/spec-payload-permissions.md) §Amendment 2026-12-01 and applied in
S7 (closes TD-75). The owner closes the remaining two:

1. **Form of the `trust_remote_code` record:** **record by `id`+SHA** (e.g.
   `[embedding.concesiones]`), **not a single boolean**, so the grant **is not inherited between
   models** in a swap with `--keep-previous`. **Denial by omission** and **blocking under
   `--non-interactive`** remain intact.
2. **Old config:** **no warning**, because **no stable version is published**. There is no migration
   nor `tepochcalli config --migrate`; this corrects §4.3's original wording, which did ask to warn
   (see §4.3's `Amendment 2026-12-02 (Accepted)`, which prevails).

## Amendment 2026-12-02 (Accepted) — C7 closure

**Status: Accepted 2026-12-02** — owner's order recorded in [CHANGELOG.md](../../CHANGELOG.md) (C7) and in
`docs/WORKFLOW.md` §Phase 6.12. The Accepted 2026-12-01 text stays intact: this amendment only
endorses three already-decided points and closes them in S7.

* **Per-file gitignore:** the real `.tepochcalli/tepochcalli.toml` path is ignored in both layers
  (repo root and payload) and **does not travel** in the wheel (`git ls-files -z -- obsidian-workspace`);
  the tracked `tepochcalli.toml.example` **does travel** — bidirectional verifier. `600` permissions
  on Unix (ACL equivalent on Windows).
* **Global `deny`:** the vault's 5 agents have config reading **denied**, and of its
  backup copy; the `.example` stays allowed (spec-payload-permissions §Amendment 2026-12-01;
  closes TD-75).
* **No migration or warning:** `.tepochcalli/config/` is not moved, deleted or copied; there is no
  `config --migrate`. Since no stable version is published, §4.3's text asking to
  "warn" stays as history: its inline amendment and §"Open questions — resolved" prevail.
* `0.1.0-beta.7` is **declared target only**: no tag, Release, PyPI or push.

## Amendment 2026-12-04 (Accepted) — Remove with no config backup

**Status: Accepted 2026-12-04** — owner's order; substantive decision:
[ADR-022](adr-022-instalacion-staging-atomico.md). The **Remove backup** this decision requested
so as not to lose the `api_key` (`UNINSTALL_BACKUP_SCOPES`, §b of the impact plan) **disappears**:
Remove deletes directly, with no prior copy, and the config goes with the rest of `.tepochcalli/`. The
`.tepochcalli/tepochcalli.toml` location, the `600` permissions, the per-file gitignore and the payload's `deny` rules
remain in force; the `deny` rules must additionally cover
`.tepochcalli-staging/**` while it exists.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** §4.1b's Remove-backup of the config (2026-12-04 amendment: Remove deletes directly, no prior copy) and §4.3's operative warn-panel → [ADR-022](adr-022-instalacion-staging-atomico.md) and [ADR-024](adr-024-update-backup-merge.md) U1 (only Update backs up `tepochcalli.toml` + `opencode.json` before overwriting).
* **Remains in force:** `.tepochcalli/tepochcalli.toml` at the runtime root, plaintext `api_key` with `600` permissions and the per-file gitignore.

---
*Format: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
