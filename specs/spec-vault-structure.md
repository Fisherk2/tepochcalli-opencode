# Spec: Vault structure and runtime isolation

* **Status:** Approved; Amended 2026-11-02 (Phase 3.5; ADR-010 Accepted 2026-11-03) — `00-resources/` goes from "only indexable root" to **default index value** · **Amended 2026-11-13** — the canonical input folder becomes `00-resources/` (lowercase) in all three layers (see §Amendment 2026-11-13) · **Amendment 2026-12-01 (Accepted 2026-12-01) — `tepochcalli.toml` at the runtime root** (§Amendment 2026-12-01) · **Amendment 2026-12-02 (Accepted) — old config with no notice** (§Amendment 2026-12-02) · **Amendment 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR`, staging and Update backup** (§Amendment 2026-12-07) · **Amendment beta.17 — contract freeze 2026-12-14** (§Amendment beta.17 — contract freeze).
* **Date:** 2026-10-21
* **Author:** Architect (/spec interview)
* **Reviewers:** Product Owner (user)
* **Traceability:** docs/BACKLOG.md (folder convention, data flow), ADR-002 (embedded db), ADR-004 (local venv), ADR-010 (multi-root index and vault-relative citation), specs/spec-rag-engine.md, specs/spec-installer-wizard.md, specs/spec-agent-workflow.md (D9.2 commands→trays map); layer **D9** (ownership zones) confirmed by the user via the question tool on 2026-10-21 — no new ADR, by explicit user decision (spec-only)

## Summary

Defines the canonical organization of the distributable vault: numbered top-level folders visible to Obsidian, dot-prefixed hidden directories (`.opencode/` for the harness, `.tepochcalli/` as the engine-neutral RAG runtime), and the non-interference rules that keep Obsidian "unaware" of the system. `00-resources/` is the **user input folder** and the **default value of `INDEXER_DIR`** (the roots the harness declares), with free nesting; any other vault directory can be indexed by asking for it in the call or declaring it in that env (ADR-010).

## Problem / Motivation

An Obsidian vault is a folder the user edits visually, syncs via git/cloud and opens with plugins. If engine artifacts (indexes, Python environment, MCP server) appear in the file view or block writes, the product destroys the tool it aims to improve.

> As a researcher, I want to install RAG capability in my vault without Obsidian showing system trash, without invasive plugins and without breaking my git sync.

## Goals and Non-Goals

### Goals

* Clear numbered-folder convention supported by the existing scaffold (`obsidian-workspace/`).
* Complete `.tepochcalli/` layout (D2) with a documented gitignore strategy.
* Observable (criterion 1) and testable non-interference rules.
* `00-resources/` with free, recursive subdivision and **default of `INDEXER_DIR`** (default index root); any vault directory indexable when the call asks for it or the env declares it (ADR-010).

### Non-Goals

* Managing the content of `.obsidian/` (user property; never touched).
* Indexing **by default** the agent trays (`01-tasks/`…`05-outputs/`) or the personal library: that is not the normal case; they are indexable if the user passes the root explicitly (ADR-010 §7, D9.1).
* Redefining the harness agents/commands (spec-agent-workflow documents them; they are not modified).

## Proposed Solution

Three ownership zones + one administrative zone (D9.1, user-confirmed decision 2026-10-21; index scope rethought by ADR-010):

* **User input** — `00-resources/`: the folder where the user deposits new material and the **default destination of `add_source`**; it is also the **default index root**. The agent writes there only via `add_source` on explicit user request (existing rule, intact).
* **Agent trays** (`01-…-05-…`): agent-workflow workspace — output trays of the 9 commands (map in specs/spec-agent-workflow.md §Commands→trays map). Cache semantics: the user may READ, EXTRACT (copy/move to their own folders) and DELETE (safe: regenerable); they must NOT deposit new files or edit in place (non-contamination: stray files break the agent-workflow conventions).
* **Personal library** (`10+`/`20+`/`30+`, user-created folders): personal organization of extracted results; not indexed by default. If the user wants to query it, they pass its path as a root (ADR-010) — no longer needs to copy the material to `00-resources/`.
* **Runtime zone** (dot prefix: `.tepochcalli/`, `.opencode/`, `.obsidian/`): administered by the wizard and the system itself; ignored by Obsidian by hidden-folder convention and excluded from git as regenerable artifacts. **Never indexed**: the `**/.*` exclusion prunes the whole subtree (see §Index roots).

## Detailed Design

### Canonical tree of the distributable vault

```text
<myvault>/                          # vault root (user)
├── 00-resources/                   # user INPUT: DEFAULT index root (free nesting)
│   └── ...                         #   e.g. lit-pediatrics/, datasets/, papers/*.pdf
├── 01-tasks/                       # agent tray — Nezahualcóyotl (/rubric, /synthesize) — not indexed by default
│   └── research/                   #   Pochteca's sub-tray (its only permitted write, D9.3)
├── 02-drafts/                      # agent tray — Tlacuilo (/draft, /update) — not indexed by default
├── 03-citations/                   # agent tray — Chilam (/cite) — not indexed by default
├── 04-review/                      # agent tray — Chilam (/validate, /review) — NEW (D9.2)
├── 05-outputs/                     # agent tray — Tlacuilo (/transform) — NEW (D9.2)
├── 10-*/ 20-*/ 30-*/               # personal library (user folders; not indexed by default)
├── .obsidian/                      # Obsidian configuration — untouchable; NEVER indexed (prunes `**/.*`)
├── .opencode/                      # harness: agents/, commands/, skills/ (existing); never indexed
├── .tepochcalli/                   # RAG runtime (D2); never indexed — see next section
├── .tepochcalli-staging/           # atomic-staging transient tree (ADR-022) — lives only during a write
├── .tepochcalli-backup-<UTC>/      # Update (U1): copy of tepochcalli.toml + opencode.json (ADR-024, Accepted 2026-12-07)
├── AGENTS.md                       # vault system prompt (MCP-first rule)
└── opencode.json                   # OpenCode V2 configuration (mcp.servers)
```

Convention note: the canonical name of the input folder — and default index root — is `00-resources/` (lowercase; amendment 2026-11-13). Until that date the specs' canonical was `00-Resources/` while the repo scaffold was already `00-resources/`, so the wizard created one folder, the index pointed to another and on a case-sensitive FS material deposited where the placeholder says **was not indexed** (same pattern as TD-8 with `01-Tasks/`); it was resolved toward lowercase. In addition, the scaffold also does NOT contain `04-review/` or `05-outputs/` (new D9.2 trays): **Action Item for /plan (Phase 5, execution)** — create both folders in the template with their owners from the §Ownership map table.

### Ownership map and permitted actions (D9.1)

| Folder | Owner | User may | Agent may |
| --- | --- | --- | --- |
| `00-resources/` | user (input; default index root) | read · extract · delete · **deposit** · edit (free nesting) | read (preferably via `search`); write ONLY via `add_source` or the converter tools, on explicit request |
| `01-tasks/` · `02-drafts/` · `03-citations/` · `04-review/` · `05-outputs/` (agent trays) | agent per command (D9.2 map in specs/spec-agent-workflow.md) | read · extract · **delete** (cache semantics: regenerable) — NOT deposit or edit in place | write only in its assigned tray; warn about foreign files (non-contamination) |
| `10+`/`20+`/`30+` (personal library) | user | everything: read · extract · delete · deposit · edit | read-only if the user asks; NEVER writes there (indexable only if the user asks) |
| `.obsidian/` · `.opencode/` · `.tepochcalli/` (runtime zone) | Obsidian / harness / wizard | do not touch (outside the daily flow) | `.tepochcalli/` only the wizard; agents never (rule 4 of spec-agent-workflow) |

### `.tepochcalli/` layout (D2)

```text
<vault>/.tepochcalli/         # RAG runtime — engine-neutral name, survives engine migrations
├── flow/                      # CocoIndex pipeline definition + engine config — source code (derived state lives in db/cocoindex/, D14)
├── mcp/                       # tepochcalli-rag server source (tepochcalli_mcp package)
├── db/                        # embedded LanceDB (tepochcalli.lance, chunks table) — ADR-002
├── models/                    # MODEL_DIR default (Amendment 2026-12-07): model cache — accumulation <slug>@<sha>/ with no auto-GC, each snapshot with its .cache/huggingface/ bookkeeping
├── venv/                      # isolated Python environment created by uv — ADR-004
├── bin/                       # `uv` entry: Unix symlink to the OS state-dir executable — ADR-004/017
├── tepochcalli.toml           # embeddings provider/model, chunk sizes and external embedder keys
│                              #   — NEVER committed (per-file gitignore, 600)
└── pyproject.toml             # pinned deps: cocoindex[lancedb,sentence-transformers],
                               #   markitdown[docx,pptx,xlsx,xls,pdf] (+ uv.lock) — ADR-011
```

ADR-017 note (2026-11-24): the real `uv` executable is downloaded, SHA-256 verified and
executed from `state_dir()` (`$XDG_STATE_HOME/tepochcalli` / `$HOME/.local/state/tepochcalli`),
outside the vault; `bin/uv` is a symlink on Unix (on Windows the `.exe` copy is kept). The public
path and the venv do not change: ADR-004 remains in force, only its physical location is refined.

### gitignore strategy

| Path | Commit? | Reason |
| --- | --- | --- |
| `.tepochcalli/venv/`, `bin/`, `db/`, `models/` | ❌ | Regenerable, heavy, platform-dependent artifacts |
| `.tepochcalli-staging*/`, `.tepochcalli-backup-*/` (vault root) | ❌ | Transient trees (ADR-022 / ADR-024): the backup copies the TOML with `api_key` — mandatory ignore |
| `.tepochcalli/tepochcalli.toml` | ❌ | May contain API keys — never to the repo or the shared private vault (docs/SECURITY.md) |
| `.tepochcalli/flow/`, `mcp/`, `pyproject.toml`, `uv.lock` | ✅ | They are versioned **source code**: the distributed vault installs them; auditable |
| `00-resources/` | ✅ (user decides) | The researcher's content; the template .gitignore does not force it |
| `.obsidian/` | ⚠️ | User custom; the wizard has no opinion |

The distributed vault's `.gitignore` template marks: `.tepochcalli/venv/`, `.tepochcalli/bin/`, `.tepochcalli/db/`, `.tepochcalli/models/`, `.tepochcalli/tepochcalli.toml` (per file; the `.example` does travel). Since §Amendment 2026-12-07 also `.tepochcalli-staging*/` and `.tepochcalli-backup-*/`: **declared implementation task of the payload** (the `obsidian-workspace/` `.gitignore` does not carry them yet; not executed in this docs wave). Update adds those 2 lines to old vaults only if missing (merge exception, P5 in docs/backlog/wizard-etapas-instalacion.md §7).

### Non-interference rules with Obsidian (criterion 1)

1. **All runtime under a dot prefix**: Obsidian does not list `.*` folders in its explorer.
2. **No plugins or JS in `.obsidian/`**: zero writes to the Obsidian config.
3. **No resident processes**: no daemon, cron or persistent filesystem watch; delta detection happens when OpenCode invokes `index_refresh()`/`add_source` (modeled in spec-rag-engine).
4. **No listening ports** (ADR-002/005): verifiable in tests with `ss -ltn` before/after.
5. **Atomic writes inside `.tepochcalli/`**: the engine never writes to the indexed vault (only `add_source` and the converter tools write to `00-resources/`, explicitly on user request and within the convention).
6. **Sync compatibility**: git-ignored artifacts generate no noisy sync diffs.
7. **Trays = agent workspace (non-contamination)**: the user depositing files inside the 01-05 trays is NOT a supported configuration (D9.1) — the agent assumes the trays are its own and must WARN if it finds foreign files (they could be consumed by mistake in the pipeline; rule replicated in spec-agent-workflow §vault AGENTS). The user interacts with the trays only by reading, extracting or deleting.

### `00-resources/`: free nesting + autodetection

* The user creates any subtree (`papers/2026/`, `datasets/raw/*.csv`); the flow's `localfs` source recurses and applies the 8-extension whitelist (spec-rag-engine §Sources) — there is no list of "known paths" to maintain.
* The wizard leaves sample placeholders (1 Markdown + 1 PDF) for the golden-vault test (SPEC.md §Testing).
* Dot subfolders (`00-resources/.privado/`) stay excluded — a rule consistent with non-interference.
* It is the **default** root, not the only one: see the next section.

### Index roots: the set declared in `INDEXER_DIR` (D32, ADR-010)

* **(a) Convention + default.** `00-resources/` is where the user leaves new material and where `add_source` writes by default. It is also the **default value of `INDEXER_DIR`** — the harness environment variable (`opencode.json` → `environment`) that declares the root set of `index_refresh()` (`roots == ["00-resources"]` when nothing else is declared): compatibility with already-written agents and prompts. The user may declare other roots (`"00-resources,03-citations"`, comma multi-value) without editing the toml or re-running the wizard (ADR-010 §4.1, amended 2026-11-03).
* **(b) Any directory indexable, by configuration only.** The user declares the set in `INDEXER_DIR`: the MCP **cannot add or remove roots** — the `directories` argument was retired on 2026-11-03 and **has no effect**: the SDK validates by signature and discards unknown keys, so the tool indexes the configured set (not an error, it is the guarantee that the wire does not change the set), because one pass declares the complete index state and a subset would purge the other roots (ADR-010 §4.1 rev. 2). There is also no `index.roots` in `tepochcalli.toml` or wizard step. Each root is validated at the MCP edge (inside the vault, exists, directory or supported file) and the resulting citation is **vault-relative** (`materiales/a.pdf`, `00-resources/nota.md`) so two same-named roots do not collide (D41).
* **(c) Dot-prefixed directories are never indexed.** Not a new list: the `**/.*` exclusion (plus `**/.git/**`) makes the connector **prune the subtree** before descending (`is_dir_included` before enqueueing) ⇒ indexing the vault root does not traverse `.tepochcalli/venv/`, `.obsidian/` or `.trash/` (ADR-010 §4.9).
* **(d) Free, recursive nesting.** Within a root there is no depth or level limit; a root may also be a **single file**.
* **(e) Atomic fail-fast.** The complete set is validated **before** walking any root: if one fails, none is indexed and the error names the bad root; a partial index nobody asked for is worse than a retry (ADR-010 §4.1).
* **(f) `MODEL_DIR` is never an indexable root** (§Amendment 2026-12-07). By default it lives under `.tepochcalli/` (pruned by rule (c)); if the user declares it absolute inside the vault but outside the runtime, it still is not indexed: the weights and bookkeeping are **engine data**, not citation material — they do not enter the 8-extension whitelist and must not be asked for in `INDEXER_DIR` (variable contract in spec-mcp-server §Configuration loading).
* **Relation to D9.1 (no contradiction).** D9.1 said "only `00-resources/` is indexable"; that convention is **rethought**: responsibility moves from the folder level to the **set declared in `INDEXER_DIR`**. `00-resources/` remains the default and the `add_source` destination (which requires it declared); the `01-…05-…` trays remain agent trays (indexable if the user declares them, not the normal case), and the personal library no longer requires copying material to `00-resources/` to query it.

## Alternatives Considered

* **Runtime in `~/Library/Application Support/` (outside the vault):** *rejected:* it breaks "vault = everything" portability and multi-vault isolation; moreover D2 decided `.tepochcalli/`.
* **Visible folder `_tepochcalli/`:** *rejected:* it dirties the Obsidian view and contradicts criterion 1.
* **Directory name per engine (`.cocoindex/`):** *rejected in D2:* the engine-neutral `.tepochcalli/` allows migrating the engine (ADR-001 revisit) without restructuring the vault.

## Trade-offs

* ✅ **Pros:** One place for all the runtime; deletable without harm; invisible to Obsidian.
* ⚠️ **Cons:** The vault weighs extra GB (venv+models — budgeted in TRD); users copying the vault between different OSes must re-run the wizard (venv not portable, ADR-004). The index may mix folders of different natures: the responsibility for choosing roots well passes to the agent (ADR-010 §6).
* ⚖️ **Neutral:** A conceptual "user zone / runtime zone" distinction appears that must be documented in the vault's AGENTS.md.

## Testing Strategy

* Criterion-1 test: open a vault with populated `00-resources` + engine running a refresh; assert: `.obsidian/` byte-identical, 0 processes listening on new ports, 0 dot-prefixed files listed in Obsidian's workspace API.
* Nesting test: fixture with 3 arbitrary levels of subfolders → all eligible indexed, all excluded absent.
* Multi-root test: with `INDEXER_DIR="materiales,documentos"`, `index_refresh()` indexes both with vault-relative `source_path`; a root that is the vault does **not** produce rows under `.tepochcalli/`, `.obsidian/` or `.trash/` (the exclusion prunes the subtree); passing `directories` ⇒ the configured set is indexed, **with no error** (the SDK discards the unknown key).
* Installation idempotency test (wizard): two runs → no duplicates or gitignore diffs.

## Security Considerations

* `config/` gitignored: the only technical justification for why keys may live in the local vault; also documented in docs/SECURITY.md.
* `db/` is never committed: avoid leaking indexed content when sharing the vault.

## Rollback / Monitoring

* Uninstall = delete `.tepochcalli/` completely (the vault returns to its pre-installation state; see spec-installer-wizard §wizard rollback).
* Integrity: `index_refresh` reports `skipped` for unreadable files (>100MB, corrupt) — an early signal of disorder in the indexed material.

## Open Questions

* Case-alias decision for the input folder — **resolved 2026-11-13** toward lowercase (see §Amendment 2026-11-13 and convention note).

## References

* docs/BACKLOG.md — vault organization section
* ADR-002 (db), ADR-004 (venv), ADR-010 (multi-root and vault-relative citation), specs/spec-rag-engine.md (source rules), specs/spec-installer-wizard.md (payload)

## Amendment 2026-11-13 — canonical `00-resources/` (lowercase)

Owner's decision (2026-11-13): the canonical name of the user input folder becomes
**`00-resources/`** in all three layers that name it. Reason: the wizard↔index divergence is
invisible on macOS/Windows (case-insensitive FS) and **silent** on Linux — the wizard created
`00-Resources/` with its 2 placeholders (D22) while the payload declared
`INDEXER_DIR="00-resources"`, so material the user wrote in the announced folder
**was not indexed** (measured and published in
[acceptance/no-interference](../docs/acceptance/no-interference.md) §7). It is the sibling of
**TD-8** (`01-Tasks/` → `01-tasks/`), resolved in the same direction.

* **D9.1 (canonical in lowercase):** `00-resources/` — user input, default index root
  and `add_source` destination. This spec's history remains as **superseded**.
* **Flow layer:** `citation.RESOURCES_DIR = "00-resources"` (and with it
  `config.DEFAULT_INDEXER_ROOTS` and the `INDEXER_DIR` fallback).
* **Payload layer:** `INDEXER_DIR = "00-resources"` (already was; no change).
* **Wizard layer:** `installer.rs: pub const RESOURCES_DIR = "00-resources"` — the materialized folder
  and the text announcing it are the same literal.
* **Cross-layer guard:** `tests/unit/test_resources_dir_canonical.py` compares the three literals
  and fails if a layer separates; a test looking at a single layer would not see this bug class.
* **Scope of the change:** the folder name, not the contract: `add_source` still requires
  the root declared in `INDEXER_DIR` and `search` still returns vault-relative `source_path`.

## Amendment 2026-12-01 — `tepochcalli.toml` at the `.tepochcalli/` root (ADR-021)

**Status: Accepted 2026-12-01** — owner's decision D-013 (docs/backlog/decisiones.md §4)
formalized in [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md); **the FTR was granted by the
owner on 2026-12-01**. A new decision, not a rehash: the layout's four layers remain those
of D2; **one path** changes and with it the gitignore strategy. It does not touch `00-resources/`, the
trays, `INDEXER_DIR` or non-interference rules 1-7.

### What changes relative to the current text

| Replaced anchor (this spec) | Before | Now |
| --- | --- | --- |
| §`.tepochcalli/` layout (D2), `config/` row (`:89-93`) | `config/` — `tepochcalli.toml` inside | the file lives at the **root** of the runtime: `.tepochcalli/tepochcalli.toml`; **`config/` disappears from the layout** |
| §gitignore strategy, `.tepochcalli/config/` row (`:105`) and template sentence (`:110`) | ignores the **directory** | ignores **per file**: `.tepochcalli/tepochcalli.toml` (repo-root `.gitignore:221-225` and payload `obsidian-workspace/.gitignore:22-26`) |
| §Ownership map (D9.1), runtime-zone row (`:77`) | `.tepochcalli/` wizard only | same, **plus** the user: the config is editable by them (reason of D-013); agents still do not write there |
| §Security Considerations, first bullet (`:162`) | "`config/` gitignored: sole technical justification" | the justification is **per file**; plaintext `api_key` requires `600` permissions and **global `deny` rule** toward agents (specified in spec-payload-permissions, outside this lot); the file additionally records the `trust_remote_code` concession ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.4), which the `deny` also covers |

### Measurable acceptance criteria

* Two successive `install` runs (and one `config embedder` re-entry) do not create or leave an empty `.tepochcalli/config/`
  in the vault.
* **No migrator** (owner's decision 2026-12-01, [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md)
  §4.3): a fixture with only `.tepochcalli/config/tepochcalli.toml` produces a typed notice naming both
  paths and asking for `uvx tepochcalli config embedder`; **zero writes**, zero deletions, the old file stays
  byte-identical and no `.tepochcalli/tepochcalli.toml` appears.
* `git check-ignore -v <vault>/.tepochcalli/tepochcalli.toml` answers with the **file** rule in
  both layers; no `.gitignore` still names `.tepochcalli/config/`.
* The real file exits the wheel staging (`git ls-files -z -- obsidian-workspace`, `Justfile:416`)
  and `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` **stays inside** — verifier in both
  directions ([ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §4.1 a).
* Remove **deletes directly, with no prior copy** ([ADR-022](../docs/adr/adr-022-instalacion-staging-atomico.md),
  Accepted 2026-12-04): renames the managed entries to `.tepochcalli-staging/` and deletes it; the
  `.tepochcalli/tepochcalli.toml` `api_key` goes with the config (the V-05 notice recommends the
  user make their own backup).

### Impact table (previous inventory → destination)

| path:line | what it does today | destination with this amendment |
| --- | --- | --- |
| `specs/spec-vault-structure.md:89-93` | D2 tree with `config/` | `tepochcalli.toml` row at the root; no `config/` |
| `specs/spec-vault-structure.md:105,110` | directory gitignore | per-file gitignore |
| `specs/spec-vault-structure.md:162` | `config/` as key justification | file + `600` + `deny` |
| `obsidian-workspace/.gitignore:22-26` | `.tepochcalli/config/` | `.tepochcalli/tepochcalli.toml` |
| `.gitignore:221-225` | idem at the repo root | idem per file |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42` | `CONFIG_RELPATH` with `config/` | new literal (sole cross-layer definition) |
| `crates/tepochcalli/src/application/embedder_config.rs:16,78,95` | sole creators of `config/` | `CONFIG_DIR` dies; `write_config`/`config_path` to the root |

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — owner's decision in C4.5 (`CHANGELOG.md`). Prevails over
the "produces a typed notice" criterion of §Amendment 2026-12-01, which is kept as history.

* **Old config: no notice**, because **there is no published stable version**. There is no migration and no
  `tepochcalli config --migrate`; the old path is not moved, not deleted and not copied.
* The canonical path remains `.tepochcalli/tepochcalli.toml` (runtime root, `600`, per-file gitignore);
  the file records the `trust_remote_code` concessions by `id`+SHA
  ([ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §Open questions).

## Amendment 2026-12-07 — `MODEL_DIR`, staging and Update backup at the root (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (owner's FTR granted on 2026-12-07) — D-015/D-017 (docs/backlog/wizard-etapas-instalacion.md §6) and
resolution P5 (§7), formalized in [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) and
[ADR-024](../docs/adr/adr-024-update-backup-merge.md). The D2 layout and non-interference rules
1-7 remain intact; the reading of `models/` and **the root's transient
trees** change, already documented in §Canonical tree and §gitignore strategy.

* `models/` becomes the **default** of `MODEL_DIR` (`opencode.json` → `environment`,
  spec-mcp-server §Configuration loading): accumulation `<slug>@<sha>/` with no auto-GC and
  `.cache/huggingface/` bookkeeping inside each snapshot (spec-embeddings §Model cache).
* Two new transient trees at the root: `.tepochcalli-staging*/` (atomic staging,
  ADR-022; more than one may remain between runs) and `.tepochcalli-backup-<UTC>/` (Update's U1,
  ADR-024: `tepochcalli.toml` + `opencode.json`).
* The 2 entries of the `obsidian-workspace/.gitignore` template and the deny `edit` rule
  `*.tepochcalli-staging*` of the payload are **declared implementation tasks** (P5):
  the payload is out of scope of this docs wave.
* `MODEL_DIR` is never an indexable root (§Index roots, rule (f)).

### Acceptance criteria (2026-12-07)

* Install + Update + Remove on a fixture: the vault's `git status` ends clean — neither staging nor
  backup stays tracked; after Update `.tepochcalli-backup-<UTC>/` exists with both files.
* `INDEXER_DIR` pointing at a `MODEL_DIR` outside `.tepochcalli/`: zero weight or
  bookkeeping rows in the index (rule (f) + 8-extension whitelist).

## Amendment beta.17 — contract freeze

**Status: freeze 2026-12-14** — owner's decision of 2026-12-14 (report
[../docs/diagnosis/fix07-beta16-field-report.md](../docs/diagnosis/fix07-beta16-field-report.md) §1-R4/R5/§6-F4.1).
Adds **a single** directory to the D2 layout, without touching the rest: the MCP's persistent log.

* **Layout:** `.tepochcalli/logs/` inside the runtime, with the `tepochcalli-rag` server's
  `tepochcalli-rag.log` file (guard traceback, progress traces and the mandatory conversion-termination
  line of [spec-markitdown](spec-markitdown.md) §Amendment beta.17). It lives under
  the dot prefix ⇒ never indexed (rule (c) of §Index roots) and never visible to Obsidian's
  daily flow.
* **Simple size-based rotation (frozen numbers):** 5 MB per file, **3 rotated copies**
  (`.1`, `.2`, `.3`) ⇒ 20 MB maximum per vault. No compression or date-based retention: the log is
  session diagnosis, not an archive.
* **Per-runtime-directory gitignore:** `.tepochcalli/logs/` enters the gitignore strategy
  as a regenerable artifact (same row as `venv/`, `db/`, `models/`); adding it to the
  `obsidian-workspace/.gitignore` template is a **declared implementation task of the payload**, not of this
  docs wave (same pattern as the §gitignore strategy note on staging/backup).
* **Outside the Update backup:** [ADR-024](../docs/adr/adr-024-update-backup-merge.md) copies only
  `tepochcalli.toml` + `opencode.json` to `.tepochcalli-backup-<UTC>/`; logs are **not** copied
  (regenerable by definition and may contain work traces, not config).
* **Secret redaction (duty):** no API key or `api_key`/`{env:VAR}` value appears
  in the log; causes and error lines are scrubbed before writing (same obligation as
  `details.cause` in [spec-mcp-server](spec-mcp-server.md) §Amendment beta.17).
* `stderr` stays as is (progress traces and errors keep going there, in addition to the
  file); `stdout` remains exclusively JSON-RPC.

### Acceptance criteria of this freeze

* After a forced MCP failure, `.tepochcalli/logs/tepochcalli-rag.log` exists, contains the
  traceback/reason and does **not** contain the configured key; the directory is gitignored and outside
  every Update backup.
