# ADR-017: Filesystem-agnostic installation — executables in the OS state dir and vault by current directory

* **Status:** Accepted 2026-11-24 (owner's order)
* **Date:** 2026-11-24
* **Age:** 2026-11-24 (decision in force since the owner's order)
* **Decision Makers:** Fisherk2 (repo owner; order of 2026-11-24); Architect (drafting)
* **Consulted:** codice-opencode invariant `InstallUseCaseBase.ts:59-105`, `AtomicStager.ts:452-550`, `ADR-011:30`, `symlinks.ts:17-21` (<https://github.com/Fisherk2/codice-opencode/tree/main/src>); [ADR-004](adr-004-uv-venv-aislado.md) §3/§4/§7 (uv + local venv), [ADR-003](deprecated/adr-003-distribucion-cargo-dist.md) (release backend), [ADR-014](adr-014-distribucion-uvx-pypi.md) (`uvx` channel)
* **Informed:** author of the wizard (Rust, `crates/tepochcalli/`), maintainers of `specs/spec-installer-wizard.md` and `specs/spec-vault-structure.md`, vault users
* **Traceability:** [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-11-24; [spec-vault-structure](../../specs/spec-vault-structure.md) §Layout of `.tepochcalli/` (D2); [CHANGELOG.md](../../CHANGELOG.md) (2026-11-24 row)

> **Scope note:** this ADR **REFINES** the physical location described in [ADR-004](adr-004-uv-venv-aislado.md)
> §3 ("uv with project venv" option), §4 (bootstrapping of `uv` in `.tepochcalli/bin/`) and §7
> (relationship with ADR-003), and relates to ADR-003/ADR-014. **ADR-004's substantive decision
> (uv + local venv, user with no Python on the host) remains intact**, as does the `uvx` channel.
> ADR-003, ADR-004 and ADR-014 stay **byte-identical**; *Accepted* ADRs are not re-edited.

## 1. Context and Problem Statement

The repo's development mount is fuseblk/NTFS-3G: `chmod` over vault files is a
no-op and executing a binary from the vault fails with `Permission denied (os error 13)` (the same
limit that forced pinning `CARGO_TARGET_DIR` under `/tmp/opencode/`). ADR-004 §3/§4 places the
`uv` binary in `<vault>/.tepochcalli/bin/` and executes it from there; that location is not filesystem-agnostic.

There are two additional forces in the preparation of `0.1.0-beta.2`:

1. `resolve_vault_dir` asked the user for the destination even though the process already ran inside the
   destination vault; the TUI added friction to an operation deducible from the cwd.
2. Phases F3/F4/F5/F7 did not show the already existing indeterminate bar (`Ui::run_cancellable`),
   while F6 and the mirror are interactive prompts that must be kept.

## 2. Decision Drivers

* **Filesystem-agnostic:** the vault may reside on NTFS-3G/fuseblk with no execute-bit requirement.
* **Zero contract change:** `Phase4Report.uv`, F5, `resume.rs` and the runtime path of
  `opencode.json` keep pointing to `.tepochcalli/bin/uv` / `.tepochcalli/venv/`.
* **Zero new dependency:** reuse `state_dir()` (already used by failure logs), the
  existing SHA-256 verifier and the `Ui::run_cancellable` bar.
* **Friction-free UX:** the default destination is the current directory; `--vault <dir>` still
  wins; the F6/mirror interactive prompts are untouched.
* **No-loss rollback:** F4 compensation must not delete the state root, because the logs
  live there.

## 3. Considered Options

* **Executables in the OS state root + symbolic link in the vault (chosen):** `uv` is
  downloaded, verified with SHA-256, made executable and executed from
  `application::failure::state_dir()`; `<vault>/.tepochcalli/bin/uv` is a Unix symlink to the real binary
  (on Windows the `.exe` copy is kept).
* **Execute `uv` from `.tepochcalli/bin/` with `chmod +x` (ADR-004 status quo):** rejected —
  on the NTFS-3G mount the bit does not stick and execution fails.
* **Copy `uv` to the vault with no execute bit and execute it via an intermediate loader:**
  rejected — it adds a new layer with no benefit over the symlink and breaks Codice's invariant.
* **Require `--vault` always:** rejected — the user already inside the destination vault must not
  repeat the path.

## 4. Decision Outcome

**Chosen option: executables in the OS state root + symlink in the vault**, because it satisfies the
invariant drawn from codice-opencode: *"executables live in the runner/cache root outside the
destination; the destination receives only data files and symlinks — an execute bit inside the
destination is never required"* (`InstallUseCaseBase.ts:59-105`, `AtomicStager.ts:452-550`,
`ADR-011:30`, `symlinks.ts:17-21`). Landing in Tepochcalli:

* `application::failure::state_dir()` — `$XDG_STATE_HOME/tepochcalli` or
  `$HOME/.local/state/tepochcalli` on POSIX; `%LOCALAPPDATA%/tepochcalli` on Windows — houses the
  verified, chmodded and executed `uv`; with no `HOME`/XDG it falls to `std::env::temp_dir()`
  (**not guaranteed exec-capable**: declared limitation, not a promise).
* `<vault>/.tepochcalli/bin/uv` is a **Unix symlink** to that binary (`std::os::unix::fs::symlink`
  in `application/installer.rs`); on Windows the `.exe` copy is kept. The public path remains
  the same: `Phase4Report.uv`, F5, `resume.rs` and `opencode.json` do not change.
* `compensate_phase4` removes `bin/` from the vault, `bin/` from the state root and `.uv-stage`, **never the state
  root** (logs). It touches neither `models/`, `db/` nor `config/`.
* `resolve_vault_dir` does not ask: no `--vault` or blank value ⇒ absolute `current_dir()`;
  `--vault <dir>` still wins. Help: `vault directory (default: current directory)`.
* F3/F4/F5/F7 use the existing indeterminate bar (`Ui::run_cancellable`), with the destination vault
  in the title; F6/mirror remain interactive prompts; status lines stay out of the
  alternate screen.

### 4.1 Confirmation

Real installation over the fuseblk/NTFS-3G mount: **exit 0**, F4+F5 green and
`venv/bin/python` → CPython 3.12.14. Code citations (no documentary changes to it):
`application/prereqs.rs:97-107` (cwd), `application/installer.rs:167-173, 184-193, 387-402,
444-456` (symlink, report and compensation), `application/failure.rs:11-36` (`state_dir()`),
`cli/usage.rs:34,49,61,72,86` (help), `cli/install_phases.rs:150,244,266,316` (bars).

## 5. Pros and Cons of the Options

### Executables in the state root + symlink (chosen)

* ✅ **Pros:** the vault receives only data and a link; installs on NTFS-3G with no `chmod`; reuses
  `state_dir()` and the already existing SHA-256; MCP contract and public paths intact.
* ⚠️ **Cons:** the real executable stays outside the vault (it does not travel with it); the symlink needs an
  exec-capable state root; on Windows an `.exe` copy is kept by an already existing branch.
* ⚖️ **Neutral:** the `.tepochcalli/bin/` directory stays visible and gitignored as before.

### `chmod` inside the vault

* ✅ **Pros:** a single self-contained tree.
* ⚠️ **Cons:** `Permission denied` on the repo's real mount; contradicts Codice's invariant.
* ⚖️ **Neutral:** —

### Intermediate loader / mandatory `--vault`

* ✅ **Pros:** they do not move the executable (loader) / they make the destination explicit (`--vault`).
* ⚠️ **Cons:** a new execution layer; or unnecessary friction when the cwd already is the vault.
* ⚖️ **Neutral:** —

## 6. Consequences

* ✅ **Positives:** filesystem-agnostic installation verified on the problematic mount; H6 keeps
  showing progress and destination without asking extra; F4 rollback does not destroy logs.
* ⚠️ **Negatives / Risks:** if `HOME` and `XDG_STATE_HOME` are undefined, `state_dir()` falls to
  `temp_dir()`, with no execution guarantee; a vault copied to another machine needs a `uv`
  re-bootstrap (already so with the venv, ADR-004 §6).
* ⚠️ **Declared limitation (visual-only cancellation):** on F3/F4/F5/F7 the `Ui::run_cancellable` bar
  uses a new `CancelToken`, but those phases' APIs accept no token: Esc/Ctrl+C cancels the
  screen and marks the token without stopping the subprocesses, so the work continues and the phase may
  complete. The cancellation that does stop the work remains on F6 (model download,
  `embedder_gate.rs`) and on update/uninstall/reindex; widening it requires widening the phase APIs and
  is deferred.
* ⚖️ **Neutral:** it changes neither channel (`uvx`, ADR-014), nor release backend (ADR-003), nor pinned venv nor
  the `tepochcalli-rag` contracts; the four-layer topology stays intact.

## 7. Related Decisions

* [ADR-004](adr-004-uv-venv-aislado.md) §3/§4/§7 — **refined in the physical location**, not replaced.
* [ADR-003](deprecated/adr-003-distribucion-cargo-dist.md) / [ADR-014](adr-014-distribucion-uvx-pypi.md) —
  release backend/channel; the `uv` asset remains the published one verified by SHA-256.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — preflight, cancellation and rollback of
  H6/H7/H9; this decision shares its compensation discipline without widening its scope.

## 8. Compliance and Review

* **Success metrics:** `install` over fuseblk/NTFS-3G with exit 0, F4+F5 green and `uv --version`
  executed from the state root; `venv/bin/python` reports CPython 3.12.x; no destination prompts
  when the cwd is the vault; F3/F4/F5/F7 with bar and F6/mirror interactive untouched.
* **Next review date:** 2027-05-24
* **Revisit triggers:** an OS with no executable state root (fallback to `temp_dir()`), a change of the
  `uvx` channel moving the executable into the vault, or a change of the `Phase4Report.uv` contract.
* **Evidence:** `medido` on the development mount (exit 0, F4+F5, CPython 3.12.14).

---
*Based on [MADR v4.0](https://adr.github.io/madr/), as in [adr-template.md](adr-template.md).*
