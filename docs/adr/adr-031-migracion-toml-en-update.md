# ADR-031: Real `tepochcalli.toml` migration during Update

* **Status:** Accepted 2026-12-17 — express order of the owner in the beta.22 cycle (Fix 2)
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (owner; decision); subagent (drafting and implementation)
* **Consulted:** [ADR-024](adr-024-update-backup-merge.md) (U1/U2 and managed scope) ·
  [ADR-021](adr-021-config-tepochcalli-toml.md) (real TOML gitignored, `600`) ·
  [ADR-023](adr-023-instalacion-por-etapas.md) (stages I/U/C/D/R) · beta.21 field problem
  (live TOML of beta.20 after Update, with no UI warning)
* **Informed:** maintainers of `specs/spec-installer-wizard.md` (U2 row) and
  `specs/spec-embeddings.md` (rename with no alias in the loader)
* **Traceability:** Fix 2 of beta.22 (owner's order 2026-12-17); replaces only the
  U2 sentence of ADR-024 — its Accepted body is not re-edited

## 1. Context and Problem Statement

In beta.21, after an Update, the vault's **real** `tepochcalli.toml` remained beta.20's
(without `[extraction]`): only the new `.example` arrived and the UI warned about
nothing. Root cause: the payload never carries the real TOML (gitignored, ADR-021), U3
excludes it from publication (`UPDATE_EXCLUDES`) and U2 only merged `opencode.json`
("the real TOML is not touched").

The beta.20→21 drift that that exclusion left uncovered has two pieces:

* the absent `[extraction]` section — today with zero functional impact (the engine's
  defaults are identical), discoverability value;
* the rename `api_key_env` → `env_name_api_key` **with no alias in the loader** — the only
  functional drift: the old key falls back to warning + default, and if the name was
  custom (without the literal `api_key`), the source of the key is lost.

## 2. Decision Drivers

* **The real TOML belongs to the user and carries the `api_key`:** any write must be
  atomic `0600` (never a direct `fs::write`), never through a symlink, and no
  value may appear in logs or output.
* **No new dependency (R1):** the crate has no `toml`/`toml_edit`/`serde`; the
  house pattern is already the textual scan of `text.rs`/`embedder_config.rs`.
* **An Update must never break because of an old or odd TOML:** when in doubt, do not touch
  and warn; U1's rollback already covers the write error.
* **Idempotence:** a second Update neither rewrites nor re-warns (bytes and mtime
  intact if nothing changed).

## 3. Considered Options

* **Option A (chosen):** bounded textual migration in U2 inside the wizard —
  exact-token rename + commented `[extraction]` block at EOF, with conservative negatives
  and writing through the existing `write_config` seam.
* **Option B:** add a TOML parser (`toml`/`toml_edit`) — rejected: a new dependency
  for two mechanical transformations that the house textual pattern already
  resolves with tests; rewriting the file from an AST would lose comments and
  spacing (byte-for-byte traceability).
* **Option C:** `api_key_env` alias in the Python loader — rejected in this front:
  the loader contract (warning + default for an unknown key) is fixed in
  the spec and this fix does not touch Python; besides, it would leave the drift mute in the file.
* **Option D:** do not touch the TOML and warn only in the UI — rejected: a warning without
  migration leaves the functional drift (lost key source) in every vault.

## 4. Decision Outcome

**Chosen option: A**, by express order of the owner in beta.22 (Fix 2).

U2 migrates the real TOML after merging `opencode.json` (U1 already backed up both configs).
Transformations —only these two—:

* **Rename:** exact token `api_key_env` → `env_name_api_key` on an active line inside
  `[embedding]`, before the `=`, keeping indentation, value, spacing and
  trailing comment byte-for-byte. Only if an active `env_name_api_key` does not already exist in
  `[embedding]`; if both are present, neither is renamed (warning without values) and the
  extraction continues. The new key is never inserted if the old one was not there.
* **Commented `[extraction]` at EOF** if there is no `[extraction]` header — active or
  the commented marker itself from a previous migration: mirror constant block of
  `tepochcalli.toml.example` (header and 3 commented keys with the loader's defaults
  and their ranges). All commented ⇒ zero behavior change.

Present values are never overwritten, nor are `api_key`, `device` or `[chunking]` touched, nor
is the file created if it does not exist. **Conservative negatives** (verbatim body, nothing
written): non-UTF-8 or unreadable, symlink destination, no `[embedding]` header,
duplicated `[embedding]`/`[extraction]`, duplicated active
`api_key_env`/`env_name_api_key` keys, any line that is neither a `[section]` header nor a `key = …`,
or presence of `"""`/`'''`.

Writing only if the body changed, via `write_config` (tmp `0600` + atomic
rename). Write error ⇒ typed U2 error ⇒ existing rollback to U1's bytes.
No changes ⇒ nothing is written (second Update = silent no-op). Warnings only
via `emit_log`, with no interpolated values (only key/section names): rename
applied, block added, both keys present, or skip with a static reason
followed by "sync it manually with tepochcalli.toml.example" — and the Update **continues**
in the rejected case. Change/Delete (C3/D3) preserve a previous `[extraction]` verbatim
(mirror of `[chunking]`), so as not to undo the migration.

### 4.1 Confirmation

* Pure function `migrate_toml_body` + IO wrapper `migrate_live_config` in
  `application/config_migration.rs` (Tier-1: beta.20 drift, up-to-date, both keys,
  commented intact, `api_key` prefix trap, rejection table and idempotence).
* Tier-2: a full `run_update` migrates the live TOML and the U1 backup keeps the original
  bytes (mode `600`, no values in output); unrecognizable TOML ⇒ intact and
  Update green; C3 preserves a manual `[extraction]` verbatim.
* Gates: `just rust-ci` and `just md-lint` green (figures in the fix commit).

## 5. Pros and Cons of the Options

### Option A — textual migration in U2

* ✅ **Pros:** closes the functional drift (rename) and the discoverability one
  (`[extraction]`) with no new dependency; byte-for-byte where it must not touch; existing U1
  rollback; idempotent.
* ⚠️ **Cons:** textual scan with conservative negatives (a TOML with multiline arrays
  or odd quoted keys is rejected and synced by hand);
  Re-Install (I3) keeps rewriting the config from the plan — pre-existing debt,
  out of scope here.

### Option B — new TOML parser

* ✅ **Pros:** full TOML semantics.
* ⚠️ **Cons:** new dependency against R1; an AST would rewrite the file losing
  the user's order/comments/spacing.

### Option C — alias in the loader

* ✅ **Pros:** zero wizard code.
* ⚠️ **Cons:** leaves the dead key in the file forever and contradicts the
  semantics fixed in the spec (warning + default); it does not touch this Python front.

### Option D — warn only

* ✅ **Pros:** minimal code.
* ⚠️ **Cons:** the functional drift persists in every vault until the owner edits
  by hand — exactly beta.21's field failure.

## 6. Consequences

* ✅ ADR-024's U2 sentence ("without touching the TOML") is
  replaced by this decision; ADR-024's Accepted body is not re-edited.
* ✅ `specs/spec-installer-wizard.md` (U2 row + amendment) and
  `specs/spec-embeddings.md` (one sentence: the wizard migrates in Update; the loader stays
  with no alias) are amended in the same change.
* ⚠️ Re-Install rewrites the TOML from the plan (I3) and would lose a manual
  `[extraction]`: pre-existing debt candidate for TD, not resolved here.
* ⚠️ A rejected TOML requires manual sync with the `.example` (the warning says
  so); harden the textual scan only if the real TOML stops being flat.

## 7. Related Decisions

* [ADR-024](adr-024-update-backup-merge.md) (U1–U5 scope: config backup and
  merge — this decision replaces only its U2 sentence about the TOML)
* [ADR-021](adr-021-config-tepochcalli-toml.md) (real TOML gitignored per file, `600`)
* [ADR-023](adr-023-instalacion-por-etapas.md) (per-operation stages I/U/C/D/R)
* `specs/spec-installer-wizard.md` §Update (2026-12-17 amendment) ·
  `specs/spec-embeddings.md` §Structure (rename with no alias)

## 8. Compliance and Review

* **Success metrics:** an updated beta.20 vault ends up with
  `env_name_api_key` (preserved value) and a commented `[extraction]` block; a second
  Update with no writes or warnings; no value (`api_key`, variable name) in
  logs or output; unrecognizable TOMLs intact with Update green.
* **Next review date:** 2027-06-17
* **Revisit triggers:** the real TOML stops being wizard-flat (commonly used arrays, multiline
  strings); a TOML parser is authorized; Re-Install comes to preserve
  the existing config.
