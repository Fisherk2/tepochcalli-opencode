# ADR-022: Installation with atomic staging — no journal or prior backup

* **Status:** Accepted 2026-12-04
* **Date:** 2026-12-04
* **Decision Makers:** Fisherk2 (repo owner; **order of 2026-12-04** after testing the `0.1.0b8` wheel); Architect (drafting)
* **Consulted:** [Códice ADR-003 — Atomic File Operations via Staging + Rename](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md) (reference pattern) · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) (R-offline-1..4) · [ADR-012](adr-012-formato-payload-revisado.md) (Update/Remove exception) · [ADR-019](adr-019-asistente-cli-consola.md) (interface and cancellation) · [ADR-021](adr-021-config-tepochcalli-toml.md) (Remove backup) · [spec-installer-wizard](../../specs/spec-installer-wizard.md)
* **Informed:** wizard author (Rust, `crates/tepochcalli/`), maintainers of `specs/spec-installer-wizard.md`, `docs/CODE_STYLE.md` and `docs/SECURITY.md`, QA of the `fix/tui-issues` branch
* **Traceability:** [CHANGELOG.md](../../CHANGELOG.md) (2026-12-04 rows of wave b9) · docs/WORKFLOW.md §2 (wave b9) · [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-12-04 · `docs/backlog/wizard-cli-flujo-consola.md` §US-V06/V15/V16/V18

> **Scope note:** this ADR **REPLACES the rollback mechanism** that
> [ADR-016](adr-016-resiliencia-offline-y-rollback.md) §2.2/§2.3/§5 delegated to the journal and to the
> named backup of H7/H8, and the "mandatory backup before overwriting/removing" rule that
> [ADR-012](adr-012-formato-payload-revisado.md) and `docs/CODE_STYLE.md` §Payload-specific rules
> had carried since 2026-11-18. `Accepted` ADRs are **not re-edited**: ADR-016, ADR-012,
> ADR-019 and ADR-021 receive a replacement amendment at the end of their own text. The **network
> preflight** (R-offline-1), the **typed cancellation** (R-offline-2, exit 41) and the boundary with `degraded`
> mode (R-offline-4) remain in force unchanged.

## 1. Context

H7 (Update) and H8 (Remove) today use **journal + named backup**: before overwriting or removing each
managed file (`.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`, `AGENTS.md`), the
wizard copies its content, records the operation in a journal and, if something fails or the user
cancels, replays the compensations in reverse order. The mechanism is correct, but costly:

1. **Full copy before deleting or overwriting:** H8 duplicates the managed tree (including
   `.tepochcalli/venv/`) only to delete it afterwards; in practice the operation exceeds a minute
   (owner's observation, **pending measurement** with milestones).
2. **Partial state:** an interruption mid-copy leaves `.bak`, markers and a journal that
   must be reconciled; rollback is a second operation with its own failure modes.
3. **Two mechanisms for the same end:** the overwrite journal and the named backup
   (`.tepochcalli-backup-<ts>/`) coexist with the swap snapshot, multiplying the paths
   that must be tested.

The owner tested `0.1.0b8` and ordered on 2026-12-04 to replace it with the pattern already used by
**Códice** ([ADR-003](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)):
staging at the destination → validate → atomic `rename` → delete staging on cancellation/error.

## 2. Decision

Atomic staging is adopted as the **sole** publication and rollback mechanism of the wizard:

* **Staging on the same filesystem:** `.tepochcalli-staging/` at the vault root (the destination), so that
  the `rename` does not cross filesystem boundaries.
* **Install and Update:** the new tree of each managed entry is materialized and **validated in full**
  in the staging; afterwards it is published with **atomic `rename` per entry**. Single-file writes
  use `<file>.tmp` + `rename`. The destination is not touched until validation
  passes.
* **Remove:** **deletes directly, with no prior copy.** It renames the managed entries into the staging
  (O(1) operation per entry, no data duplication) and deletes the staging. If cancelled, the staging
  remains to be deleted on the next run.
* **No journal or backup:** the overwrite journal, the per-file `.bak` and the
  named backup `.tepochcalli-backup-<ts>/` disappear. The staging **is deleted at the start** of each operation,
  in case it was left over from a previous cancellation.
* **Cancellation and error:** the staging is deleted and the destination stays **intact**; cancellation remains
  typed with exit **41** (SIGINT/Ctrl+C, [ADR-019](adr-019-asistente-cli-consola.md)). There is no
  recovery from H8's named backup because it no longer exists.
* **Staging security:** while it exists, the staging contains the same material as the destination,
  including `.tepochcalli/tepochcalli.toml` with the `api_key`; the payload's `deny` rules must
  cover `.tepochcalli-staging/**` just as they cover the live config.

### 2.1 Honest atomicity limit

The `rename` is atomic **per entry**, not a global vault commit: if the process dies between
two `rename` calls, the already-published entries are the new **complete** ones and the rest remains the
old one. There is never a half entry. The operation resumes by rerunning the wizard (the
leftover staging is deleted at the start).

## 3. Alternatives

* **Option A — staging + `rename` (chosen):** a single publication operation, rollback =
  delete the staging, zero state to reconcile. It is the pattern already proven in Códice.
* **Option B — keep journal + named backup:** rejected by the owner on 2026-12-04: full
  copy before deleting (H8 > 1 min), partial state and two mechanisms to maintain.
* **Option C — in-place overwrite with backup:** rejected: backup restoration is not
  atomic and leaves windows of mixed state.
* **Option D — patching with Git:** rejected: it requires Git and a repository in the user's vault.
* **Option E — staging of the whole vault:** rejected: the vault root cannot be renamed over and
  it would duplicate the entire vault (including the user's notes and PDFs), not only the managed part.

## 4. Consequences

* ✅ **Positives:** H8 stops copying before deleting; rollback is "delete the staging"; a
  cancellation leaves no state to reconcile; the journal, the `.bak` and the named backup
  disappear (less code and fewer compensation tests).
* ⚠️ **Negatives / risks:** **2× space during the operation** is needed for Install/Update
  (Remove does not duplicate, only renames); the `rename` requires the same filesystem (mitigated by creating the
  staging at the destination); recovery from H8's named backup is lost —the V-05 warning
  ("make a backup of your vault") remains the user's safety net—; atomicity is
  per entry (§2.1).
* ⚖️ **Neutral:** it changes neither the `uvx` channel, nor the 8 phases, nor the exit codes, nor the
  MCP contract; the network preflight and ADR-016's typed cancellation stay the same.

## 5. Implementation/Verification

**Evidence: `declared`** (owner's order 2026-12-04); it becomes `measured` with the implementation:

* **Cancellation in Update:** SIGINT mid-way → byte-identical destination, only
  `.tepochcalli-staging/` remains (deleted on the next run), exit 41.
* **Cancellation in Remove:** idem; the pending staging is deleted at the start of the
  next run and neither `AGENTS.md` nor `00-resources/` is touched.
* **No remnants of the old mechanism:** `grep -rn "journal\|\.bak\|tepochcalli-backup" crates/tepochcalli/src`
  empty (except the warning to the user to make their own backup).
* **Publication:** a published entry is complete; never half. `rename` within the same
  filesystem verified on Linux; Windows remains `declared` until its run.
* **Performance:** milestones and logs per subphase in H6/H7/H8 and in the model download; target
  ≤15 min for the recommended model (4.06 GB repo), **pending measurement**.

## 6. Related Decisions

* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — **amendment 2026-12-04**: rollback via
  journal/backup is delegated here; R-offline-1/2/4 intact. Not re-edited.
* [ADR-012](adr-012-formato-payload-revisado.md) — **amendment 2026-12-04**: the mandatory-backup rule
  attributed to it is replaced by staging; the payload format does not change.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — **amendment 2026-12-04**: the Remove backup that
  preserved the `api_key` disappears; the config is deleted with the rest of `.tepochcalli/`.
* [ADR-019](adr-019-asistente-cli-consola.md) — the SIGINT/exit 41 trigger and the interface do not
  change; its mentions of the "backup + journal" mechanism are superseded by this ADR.
* `docs/CODE_STYLE.md` §Payload-specific rules and `docs/SECURITY.md` — updated in the
  same batch.

## 7. Compliance and Review

* **Success metrics:** cancelling Update/Remove does not leave the destination half-done; `grep` with no journal/`.bak`
  in `src/`; H8 with no prior copy.
* **Next review date:** 2027-03-04
* **Revisit triggers:** if the `rename` fails across filesystems on a real host, or if recovery after a Remove is required
  (⇒ new ADR with explicit user opt-in backup).

## Replacement amendment (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — owner's FTR granted on 2026-12-07 (record D-017 in
`docs/backlog/wizard-etapas-instalacion.md`). **Partial replacement limited to the Update path**: U1 creates
`.tepochcalli-backup-<UTC>/` at the vault root with `tepochcalli.toml` + `opencode.json` before
overwriting them (it reintroduces a **bounded** backup, not the journal + `.bak` mechanism of H7/H8) and Update's
rollback restores only those 2 files. **Install and Remove remain without their own backup**; atomic staging,
`.tmp` + `rename`, direct Remove and the journal/`.bak` vetoes remain **in force**.
The §5 verification criterion ("grep without `tepochcalli-backup` in `src/`") is **rewritten**: the
string is allowed in the update code path; `journal`/`.bak` remain vetoed. In addition, the
Install R-offline-3 verification gains the written exception of
[ADR-023](adr-023-instalacion-por-etapas.md) §4.6 (V-18 keeps the model's full snapshot;
it only purges partials). Substantive decisions: [ADR-024](adr-024-update-backup-merge.md) and ADR-023.
This Accepted text is not re-edited.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded (Update path only):** §2's universal "No journal or backup" and §5's grep criterion (no `tepochcalli-backup` in `src/`) → [ADR-024](adr-024-update-backup-merge.md): Update U1 makes a bounded backup of the 2 configs (`.tepochcalli-backup-<UTC>/`; rollback restores only those 2 files).
* **Remains in force:** atomic staging (`.tepochcalli-staging/` → validate → `rename`) as the sole publication mechanism, direct Remove, and the journal/`.bak` vetoes.

---
*Format based on [MADR v4.0](https://adr.github.io/madr/), like [adr-template.md](adr-template.md).*
