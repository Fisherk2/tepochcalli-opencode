# Diagnosis: The desinstall (H8) takes ~4 m 21 s because of the sequential deletion of the venv

**Issue:** local (owner report, 2026-11-25) — no remote issue
**Date:** 2026-11-25
**Severity:** medium
**Status:** diagnosed

---

## Summary

Phase H8 (`desinstall`) removes the three scopes with `std::fs::remove_dir_all`
(`crates/tepochcalli/src/application/maintenance.rs:244`) over `.opencode/` and `.tepochcalli/`.
On this fuseblk/NTFS-3G mount, `.tepochcalli/venv` measures **2,1 G and 51.386 entries**
(45.274 files + 6.108 directories) and all of `.tepochcalli/` **101.413 entries with two venvs**;
`.opencode/` is only 11 M and 891 entries. The sequential deletion implies on the order of 150–300 k
metadata mutations amplified by the filesystem ⇒ **~4 m 21 s observed**, with the appearance
of a hang. The backup is **not** the culprit: it covers only three irreplaceable scopes
(`maintenance.rs:52-57`) and copies file by file without following symlinks (`:331-368`), on the order of
3–5 k syscalls ≈ seconds. Related to [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md)
— same beta.3 release, different root.

## Symptoms

- H8 takes ~4 m 21 s between confirmation and the panel «Desinstall completo»
  (`maintenance.rs:262-268`); there is no crash or error, only waiting.
- The directory dominating the time is `.tepochcalli/venv`: 2,1 G, 51.386 entries
  (45.274 files + 6.108 dirs); complete `.tepochcalli/`: 101.413 entries with two venvs.
- `.opencode/` is trivial by comparison: 11 M, 891 entries.
- The «Pulsa cualquier tecla» pause (`crates/tepochcalli/src/adapters/ui_ratatui.rs:349-359`) is
  human waiting, **zero FS**: it does not explain the slowness.
- The backup is created first (`maintenance.rs:220-225`) and its scope is only `.opencode/`,
  `opencode.json`, `.tepochcalli/config/` and `.tepochcalli/pyproject.toml` (`:52-57`); copying
  those files is not the bottleneck.

## Root Cause

The cause is a sequential deletion primitive over a tree with tens of thousands of entries
on a filesystem where each metadata mutation is expensive.

> Why does it take minutes if the backup is small? → `remove_dir_all` at `maintenance.rs:244`
> walks and unlinks entries one by one; with 101.413 entries in `.tepochcalli/` (two venvs)
> that gives ~150–300 k sequential mutations amplified by fuseblk/NTFS-3G, versus the
> 3–5 k syscalls of the backup `copy_tree` (`:331-368`, without following symlinks).
>
> Why is not backing up the venv not enough? → it already is the case: `UNINSTALL_BACKUP_SCOPES`
> (`maintenance.rs:52-57`) excludes `venv/`, `db/`, `models/` and `bin/` because they are regenerable and
> because copying them can exhaust the disk (comment `:48-51`). The cost is entirely in the
> **deletion**, not in the copy. Reducing the backup would also be unsafe: `config/` may contain
> API key and its `.gitignore` `"*"` with 0700/0600 permissions (`:301-303`) is untouchable.
>
> Why does it look hung? → because the only visible work is the start panel and the
> final one (`:262-268`); between them there is no progress per entry, and the H11 pause
> (`ui_ratatui.rs:349-359`) is only subsequent human interaction, not disk activity.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | all (those running `desinstall` on this mount) |
| Functionality | degraded (finishes correctly, but with minutes of waiting) |
| Data integrity | safe (backup before deleting, 3 exact scopes, rollback by named backup) |
| Reproducibility | environment-specific (fuseblk/NTFS-3G; on a native filesystem the cost is much lower) |

There is no loss of notes or of `.obsidian/`: the scopes are fixed
(`UNINSTALL_SCOPES`, `maintenance.rs:47`) and the backup is created before touching anything (`:220-225`).
The real risk is operational: the user interrupts a half-done deletion believing it hung.

## Environment

- **Platform:** fuseblk/NTFS-3G mount (same filesystem limit documented for `cargo` in
  AGENTS.md); owner measurement 2026-11-25.
- **Version:** branch `fix/wizard`, beta.3 release (2026-11-25).
- **Configuration:** `.tepochcalli/venv` 2,1 G / 51.386 entries; `.tepochcalli/` 101.413
  entries (two venvs); `.opencode/` 11 M / 891 entries; backup with 4 scopes
  (`maintenance.rs:52-57`).

## Proposed Solution

1. **Replace the deletion primitive.** Replace `std::fs::remove_dir_all` at
   `crates/tepochcalli/src/application/maintenance.rs:244` with an *fd-relative* deletion helper
   with bounded parallelism (N=8 via `std::thread::scope`), **with no new
   dependencies**.
2. **Safe traversal.** Use `DirEntry::file_type()` (which does not follow symlinks), delete the files
   and do `remove_dir` *bottom-up*; keep the scope→type distinction of `maintenance.rs:238-245`
   so a corrupt `.tepochcalli` as a file fails typed and deletes nothing else.
3. **Reuse the existing taxonomy.** Apply `map_fs` (`maintenance.rs:277-283`) for ENOSPC
   → `DiskFull` and the rest → `PermissionDenied`, and keep the `NotFound` tolerance
   (`:248`) for entries that disappear during the traversal.
4. **Native Windows code intact.** Under `#[cfg(windows)]` keep
   `std::fs::remove_dir_all`: the change targets the behaviour of the fuseblk/NTFS-3G mount,
   not Windows semantics.
5. **Do not touch security or the contract.** Preserve the backup before deleting
   (`:220-225`), the 3 exact scopes (`:47`), cancellation per entry (`:227`), the panels and
   rollback by named backup (`:231-234`), and the backup's 0700/0600 privacy + `.gitignore` `"*"`
   (`:301-303`). The `.gitignore` with `"*\n"` is untouchable: `config/` may hold an
   API key.
6. **Measure A/B before accepting.** Add deterministic counters `entries_removed` and
   `workers_used` and compare the helper's time against `remove_dir_all` on the same vault;
   `strace` **is not installed** in this environment, so the evidence must be counters and
   a stopwatch, not syscall traces.

**Current tests that must stay green** (none measure deletion performance):

| Test | Covers |
| --- | --- |
| `int_uninstall_backup.rs::partial_desinstall_names_the_backup_dir:13-62` | named backup after partial deletion |
| `e2e_maintenance.rs::uninstall_removes_the_three_scopes_and_keeps_the_notes:480-559` | the 3 scopes; notes intact |
| `e2e_maintenance.rs::uninstall_backup_dir_is_private_to_the_user:563-584` | backup privacy |
| `e2e_maintenance.rs::uninstall_without_scopes_is_noop_ok:587-604` | no scopes ⇒ noop |
| `e2e_maintenance.rs::second_uninstall_is_a_noop:607-625` | second desinstall idempotent |

**ADR: not necessary.** It is an implementation detail (deletion primitive and parallelism), with no
MCP contract or D1-D8 decision change; Accepted ADRs are not re-edited. Record in
`docs/BACKLOG.md` §8.

## Workarounds

> ⚠️ **WORKAROUND** (until the fix is applied)
>
> Let H8 finish: the process is doing FS work, not hung. Do not interrupt midway,
> because a partial deletion leaves the payload incomplete and the panel reports the named backup
> (`maintenance.rs:227-237`); in that case repeat the desinstall (second pass noop,
> `e2e_maintenance.rs:607-625`). Do not replace the deletion with a manual `rm -rf`: the repo rule
> requires `just clean` for bounded deletions and the backup must be created first
> (`maintenance.rs:220-225`).

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-11-25 | Slow H8 in `desinstall` | ~4 m 21 s from `remove_dir_all` over 101.413 entries on fuseblk/NTFS-3G |

**Third symptom of the same beta.3 release; the two gate error failures and F6 have a different root
and are in [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md).**

## References

- Deletion and scopes: `crates/tepochcalli/src/application/maintenance.rs:47,52-57,220-245,262-268`
- Backup `copy_tree` and privacy: `crates/tepochcalli/src/application/maintenance.rs:277-303,331-368`
- TUI pause: `crates/tepochcalli/src/adapters/ui_ratatui.rs:349-359`
- Venv measurement (owner report, 2026-11-25): `obsidian-workspace/.tepochcalli/venv` — 2,1 G, 51.386 entries
- Desinstall tests: `crates/tepochcalli/tests/int_uninstall_backup.rs`, `crates/tepochcalli/tests/e2e_maintenance.rs`
- Sibling diagnosis (same beta.3 release, different root): [fix02-wizard-gate-modelinvalid-y-f6-silencioso.md](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md)

---

**Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights.**
