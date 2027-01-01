# ADR-024: Update backup, Install merge with payload winning and scope of 3 managed entries (partial replacement of ADR-022; replaces the H7 backup exception in CODE_STYLE)

* **Status:** Accepted 2026-12-07 — owner's FTR granted on 2026-12-07
* **Date:** 2026-12-07
* **Decision Makers:** Fisherk2 (owner; answers Q3/Q4/P1/P4/P5 of the questionnaire
  2026-12-07); docs-writer (drafting)
* **Consulted:** [wizard-etapas-instalacion](../backlog/wizard-etapas-instalacion.md) §5–§7 ·
  [ADR-022](adr-022-instalacion-staging-atomico.md) (atomic staging, base replaced in
  part) · [ADR-023](adr-023-instalacion-por-etapas.md) (sister: stages I/U/C/D/R) ·
  [ADR-012](adr-012-formato-payload-revisado.md) (Update/Remove exception in
  `docs/CODE_STYLE.md` §Payload-specific rules) ·
  [Códice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
* **Informed:** wizard author (Rust), maintainers of `specs/spec-installer-wizard.md`,
  `specs/spec-vault-structure.md`, `docs/CODE_STYLE.md`, `docs/SECURITY.md`, payload
  `obsidian-workspace/` (implementation task: template `.gitignore` + `edit` deny rule)
* **Traceability:** [CHANGELOG.md](../../CHANGELOG.md) (2026-12-07 row) · `docs/backlog/decisiones.md`
  D-017 · 2026-12-07 amendments (Accepted) of `spec-installer-wizard` and `spec-vault-structure`

> **Scope note:** this ADR is a **partial replacement** of
> [ADR-022](adr-022-instalacion-staging-atomico.md), limited to the **Update** path: it reintroduces an
> **explicit backup** of the two configs before overwriting them and rewrites its verification criterion
> "grep without `tepochcalli-backup`". **Atomic staging** remains the publication mechanism of
> Install/Update/Remove; **Install and Remove gain no backup**; journal and `.bak` remain vetoed.
> It also **replaces the H7 backup/scope exception** that `docs/CODE_STYLE.md`
> §Payload-specific rules has carried since the 2026-12-04 revision. ADR-022 stays `Accepted` and
> is **not re-edited**: it receives a "Replacement amendment (2026-12-07, Accepted)" paragraph at the
> end.

## 1. Context and Problem Statement

ADR-022 left Update without a safety net: it overwrites `.opencode/`, `.tepochcalli/`,
`.gitignore`, `opencode.json` and `AGENTS.md` with no prior copy, and Install applies the same mechanism with
an ambiguous merge rule between "conservative merge" (Q3) and "overwrite per entry" (D-017, P1). The owner
tested the betas and ordered on 2026-12-07 (U1 of the new stages): backup of `tepochcalli.toml` +
`opencode.json` at the vault root, Update scope reduced to the **3 managed entries** —
`AGENTS.md` and `.gitignore` leave the scope — and Install's merge rule decided without ambiguity.

## 2. Decision Drivers

* **Cheap reversibility where the cost is high:** the two configs are small (<10 s to copy) and
  are the only thing the user cannot regenerate (the `api_key` lives in the TOML, ADR-021).
* **Do not reopen all of ADR-022:** atomic staging eliminated the journal and the Remove backup for
  good reasons; what returns is a backup **bounded to Update and to 2 files**, not the old mechanism.
* **Atomicity:** the payload tree union must be published via ADR-022's staging, not by
  in-place copy.

## 3. Considered Options

* **Option A (chosen):** backup only in Update (U1) of `tepochcalli.toml` + `opencode.json`; Install
  and Remove with no backup of their own; Install merge = tree union with the payload winning on conflict.
* **Option B:** universal backup in all three operations — rejected: it contradicts ADR-022's economy
  (Install starts from a vault with no installation; Remove would duplicate GBs just to delete).
* **Option C:** skip-if-exists in Install (the user wins) — rejected by P1: it leaves the vault with
  an old payload after a failed `opencode.json` Update.

## 4. Decision Outcome

**Chosen option: A** (owner's answers Q3/Q4/P1/P4/P5, 2026-12-07).

### 4.1 Update — U1 backup and scope

* **U1 (`Backing up configurations…`):** copies `.tepochcalli/tepochcalli.toml` + `opencode.json` to
  **`.tepochcalli-backup-<UTC>/`** at the **vault root**, gitignored. The nested-TOML read `deny` rules
  already exist in the payload (order 2026-12-03: deny of
  `.tepochcalli-backup-*/**/`); the pending task is the `edit` deny rule over
  `*.tepochcalli-staging*` and the template `.gitignore` lines (TD-84).
* **U2 (`Updating configuration…`):** **managed TOML refresh**: keeps the user's `[embedding]` and
  `api_key`; updates `tepochcalli.toml.example` in the vault only if the payload's
  changed (the payload does not carry the real TOML, only `.example`). In `opencode.json`, key-by-key merge
  limited to `mcp.servers.tepochcalli-rag`.
* **U3 (`Copying workspace files…`):** scope = **only `.tepochcalli/`, `.opencode/` and
  `opencode.json`**. `AGENTS.md` and `.gitignore` stay **outside** Update's scope. **Single
  `.gitignore` exception:** U3 adds the `.tepochcalli-staging*/` and `.tepochcalli-backup-*/`
  lines **only if missing** (P5: old vaults do not accumulate git clutter). `MODEL_DIR` is **never**
  touched (keeps the user's models, D-015).
* **U4/U5:** venv and dependencies updated (V-19 gate; [ADR-023](adr-023-instalacion-por-etapas.md) §4.1).
* **Update rollback (V-18):** restores **ONLY** the 2 configs from the U1 backup; the rest is
  discarded by deleting the staging (ADR-022 mechanism intact).

### 4.2 Install — tree union, payload winning

* The **3 managed entries** (`{.tepochcalli/}`, `{.opencode/}`, `{opencode.json}`) are published by
  **atomic staging** (ADR-022); inside them the rule is **tree union**: on an exact-path conflict
  **the payload file wins**; the **user's extras survive** (own skills,
  `models/`, `db/`, any file with no counterpart in the payload).
* **Union mechanics:** the per-entry `rename` is whole only where the destination directory does not
  exist; over an already-existing directory the tree is NOT renamed in bulk (that would empty
  `MODEL_DIR`/`db/`/`venv/` with the rename): it is walked entry by entry and each payload file
  is published with `.tmp` + `rename` (ADR-022 mechanism for single-file writes). Since the payload
  carries no `models/`, `db/` or `venv/` (gitignored), nothing at the destination without a counterpart is touched.
* `opencode.json`: **key-by-key merge**, only `mcp.servers.tepochcalli-rag`; the user's other keys are
  preserved byte-for-byte (current CODE_STYLE rule).
* `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` and `.obsidian/`: **never overwritten**; they are
  created only if absent.
* **Install and Remove with no backup of their own:** intact staging is the only net; V-05 keeps the warning
  "make a backup of your vault".

### 4.3 Rewritten verification of ADR-022

ADR-022 §5's criterion `grep -rn "journal\|\.bak\|tepochcalli-backup" crates/tepochcalli/src`
**became obsolete in its third alternative** and is rewritten:

* **Allowed:** `tepochcalli-backup` **only** in the **update** code path (U1 backup creation
  and rollback restoration).
* **Still vetoed:** `journal` and `.bak` — zero references outside historical text.
* Verification test: run two Updates ⇒ one new `.tepochcalli-backup-<UTC>/` directory per
  run (old ones are not purged: the user manages them); cancel Update ⇒ the 2 configs
  restored byte-for-byte from the backup and the staging deleted.

## 5. Consequences

* ✅ **Positives:** losing `api_key`/config in Update stops being unrecoverable; Update's scope
  matches what the user sees listed in V-06; the Install merge stops being
  ambiguous (P1 closed); the user's `AGENTS.md` survives updates.
* ⚠️ **Negatives / risks:** the backup is never purged on its own (disk; mitigated: it is 2 text
  files); `.tepochcalli-backup-<UTC>/` contains the `api_key` — it requires the payload denies already
  existing and the new ones (TD-84); the "payload wins on conflict" rule overwrites user edits
  inside `.tepochcalli/`/`.opencode/` (documented in V-05 as part of the change summary).
* ⚖️ **Implementation tasks (non-documentation, owner's order 2026-12-07, executed in the code wave):** payload
  `.gitignore` template with the 2 lines; `edit` deny rule
  `*.tepochcalli-staging*`; plural `MODEL_DIR` in `opencode.json` (ADR-023 §4.3). Recorded as
  TD-84 in `docs/TECH_DEBT.md`. `docs/CODE_STYLE.md` §Payload-specific rules received the
  scope correction with the owner's FTR granted on 2026-12-07.

## 6. Related Decisions

* [ADR-022](adr-022-instalacion-staging-atomico.md) — **partial replacement** (Update path only): its
  staging, `.tmp`+`rename`, direct Remove and journal/`.bak` vetoes remain; pointer amendment at
  the end of the file.
* [ADR-023](adr-023-instalacion-por-etapas.md) — defines stages I1–I5/U1–U5 and `MODEL_DIR` that this
  ADR respects (U3 never touches `MODEL_DIR`).
* [ADR-021](adr-021-config-tepochcalli-toml.md) — the plaintext `api_key` is the reason for the U1 backup; its
  per-file gitignore extends to the backup (existing denies).
* [ADR-012](adr-012-formato-payload-revisado.md) / `docs/CODE_STYLE.md` — the H7 scope exception
  (2026-12-04) is replaced by §4.1.

## 7. Compliance and Review

* **Success metrics:** a cancelled Update restores the 2 configs byte-for-byte; a full Update lists in
  V-17 the backup directory; Install over a vault with user extras deletes no extra and
  the payload wins on conflict paths; `grep journal|\.bak` stays empty; no Update touches
  `AGENTS.md` unless the `.gitignore` is missing one of the 2 lines.
* **Next review date:** close of the 2026-12 code wave (wave FTR granted by the owner on
  2026-12-07).
* **Revisit triggers:** if accumulated backups generate support ⇒ retention policy (keep last
  N) in a new ADR; if Install needs a backup (the owner does not ask for it) ⇒ reopen §4.2.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (U2 sentence only):** §4.1 U2's "the payload does not carry the real TOML… TOML untouched" → [ADR-031](adr-031-migracion-toml-en-update.md): U2 migrates the real `tepochcalli.toml` (`api_key_env` → `env_name_api_key` + commented `[extraction]` block, atomic `600` write, U1 rollback).
* **Remains in force:** U1 backup, the 3 managed entries (`.opencode/`, `.tepochcalli/`, `opencode.json`), the Install tree union with the payload winning, and the Update rollback scope.

## Amendment 2026-12-29 — Update propagates the payload `permissions` (Phase 6.15 S5b)

**Status: amendment (owner seals 2026-12-29; Phase 6.15 S5b implements it — this text does not claim it has landed)** — append-only: the Accepted body above is not re-edited. It prevails over §4.1 U2's "`opencode.json`, key-by-key merge limited to `mcp.servers.tepochcalli-rag`" at the single point below; the U1 backup, the 3 managed entries, the Install tree union and the Update rollback scope remain in force.

* **Payload `permissions` win wholesale on Update:** during U3 publication the wizard reads the staged payload `opencode.json` (the payload of that run, whatever its source) and replaces the vault's top-level `permissions` with the payload's value as one array — array semantics, no per-rule merge; a vault without the key gains it. Rationale: without this propagation an installed vault keeps the `permissions` it was installed with forever, so payload policy fixes (S5a: 26 shadowed rules pruned, 324 → 298, and the dead `export PATH` glob corrected) never reach installed vaults. The propagation runs inside the guarded region, so the U1 backup still restores both configs byte-for-byte on failure or cancellation; an unparseable vault file keeps today's typed failure (no new recovery).
* **Everything else untouched:** the user's other top-level keys and unrelated `mcp.servers.*` entries are preserved exactly as before, and the managed entry — imposed timeouts included — is still merged by U2. A payload without a `permissions` key leaves the vault's array untouched (the raw payload file was never consumed as JSON before this amendment).
* **Install unchanged:** the shared I1 merge (`merge_mcp_config`) does not propagate `permissions` — a first Install over a pre-existing user `opencode.json` keeps the user's array; only Update propagates. Config/embedder re-entry writes only the TOML and never merges `opencode.json`.

## Amendment 2026-12-30 (status + notice) — S5b landed; Update warns on the wholesale replacement

**Status: note only** — the 2026-12-29 amendment is implemented (`f3632c3`, `469a387`); its "does not claim it has landed" wording is superseded. The 2026-12-30 review added a visible warning (default log level) naming the U1 backup when an Update replaces the vault `permissions` array. No decision changed.

---
*Format: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
