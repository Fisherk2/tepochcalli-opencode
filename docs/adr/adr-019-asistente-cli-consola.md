# ADR-019: Console CLI assistant — the inline wizard replaces the full-screen TUI

* **Status:** Accepted 2026-12-01 — the owner granted the FTR on 2026-12-01; the interface decisions,
  dependencies (`indicatif` authorized, `ratatui`/`crossterm` retiring), the `remove` nomenclature
  with alias expiry at stable `0.1.0` and the 7-slice budget are
  **endorsed** (repo pattern: ADR-014/015 were born *Proposed* on 2026-11-18 and became
  *Accepted* on 2026-11-19)
  · **Pointer:** the closing `## Amendment 2026-12-02 (Accepted)`, `## Amendment 2026-12-04 (Accepted)` and
  `## Amendment 2026-12-04 (2) (Accepted)` prevail, the first over §4.5/§4.6 and over the
  mermaid where it says "not cancellable" (`:61`, `:113`, `:125`, `:169`, `:268`, `:288`), the second over
  §2/§4.1 where it says "no Clear / natural scroll", and the third over §4.1/§6 where it says "backup +
  journal" and over the interface language; all those passages are kept as history.
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (repo owner; order of 2026-12-01 to retire the full-screen TUI); Architect (drafting)
* **Consulted:** [ADR-015](adr-015-dispositivo-inferencia-wizard.md) §6 `:168-169` (the interface decision
  this ADR replaces) · [fix04](../diagnosis/fix04-tui-f6-solapamiento-y-eta.md) (two
  owners of the same TTY, 2026-11-25) · [fix05](../diagnosis/fix05-regresiones-wizard-beta4.md):387-388
  (B1/B2 and their closure) · `crates/tepochcalli/src/ports/ui.rs:321-364` (`Ui` port contract) ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4/§4.1 and
  [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 (new-dependency regime)
* **Informed:** wizard author (Rust, `crates/tepochcalli/`), maintainers of
  `specs/spec-installer-wizard.md`, QA of the `fix/tui-issues` branch
* **Traceability:** [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Amendment 2026-12-01
  (Accepted 2026-12-01) · docs/backlog/decisiones.md §4 (D-006 → **D-011**, Accepted 2026-12-01) ·
  docs/backlog/wizard-cli-flujo-consola.md (US-V01…US-V18 and transition graph) ·
  [SPEC.md](../../SPEC.md) "Installer" row and decision log

> **Scope note:** this ADR **REPLACES the interface decision** fixed in
> [ADR-015](adr-015-dispositivo-inferencia-wizard.md) §6 `:168-169` ("the **full-screen TUI** replacing the
> current line-based `dialoguer` (D23; docs/BACKLOG.md §4 / D-006, "e.g. `ratatui`") —
> fixed as `ratatui` + `crossterm` by owner's approval on 2026-11-19") and **D-006** of
> §4 (today `docs/backlog/decisiones.md`, where it appears replaced by **D-011**). **ADR-015 stays
> byte-identical**: an *Accepted* ADR is not re-edited; the
> substitution is recorded by this document, which is the repo's practice (ADR-007 §5 replaced only
> ADR-006 §4.1; ADR-014 replaced ADR-013's channel). ADR-015's substantive decision —elective `device`
> in the wizard preserved on re-entry— **remains intact**: what changes is
> **where and how it is painted**, not **what is asked**.

## 1. Context and Problem Statement

The full-screen TUI (`ratatui 0.30` + `crossterm 0.29`, alternate screen + `Clear` + repaint by
watcher) is the **structural cause** of the branch's QA failures: [fix04](../diagnosis/fix04-tui-f6-solapamiento-y-eta.md)
documents that "two terminal owners paint and read the same TTY at once" —the
`run_stages` watcher and `TtyUi::select`'s `dialoguer` prompt— with the result of a mixed screen
where "only cancellation responds"; and [fix05](../diagnosis/fix05-regresiones-wizard-beta4.md):388
closes B2 with a patch over the same mechanism (`Notice` with prior `Clear`, H11 with no key
wait, measured resolution 300.7 ms). The owner gave it a last chance and **retires it** (order
2026-12-01).

The architecture problem is not "it looks ugly": it is that the `Ui` port **was contaminated by its adapter**.
`ports/ui.rs` today exposes `wait_key`, `DialogKey`, `Dialog`, `DialogOutcome` and `DialogHandle`
(`:106-316`) —i.e. the key-pressed and alternate-screen mechanism— to an application layer
that what it needs is "ask, show and advance stages". The wizard contract
depends on the UI implementation.

## 2. Decision Drivers

* **A single terminal owner:** no alternate screen, no `Clear`, no repainting: what is printed stays
  in the scroll and the user keeps their history.
* **Minimal port:** the `Ui` contract must not name keys or screens; it must name questions,
  panels and progress.
* **Zero boundary rewriting:** the non-TTY path already exists and already uses `dialoguer`
  (`adapters/ui.rs:58,79,99` and `line_menu` at `:165-178`); the TUI dies **by branch omission**, not
  because the port must be rewritten.
* **Unambiguous cancellation:** a single interactive trigger (SIGINT) with distinct semantics per
  scope, and the non-cancellable rollback (V-18).
* **Intact outputs:** the ranges and codes of `domain/error.rs:89-111` (10-12 prereqs, 20-22
  network/auth, 30-32 disk, 40 internal, 41 UserAborted, 42 phase, 43-45 models, 46 Timeout) do not change.
* **Dependency regime fulfilled:** `indicatif` is **authorized by the owner on 2026-12-01**, as an
  amendment of the permission [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 granted on 2026-11-19 for
  `ratatui 0.30`/`crossterm 0.29` (linked, not re-edited): **entering** `indicatif` (bar, spinner and
  ETA), **leaving** `ratatui` and `crossterm`, **staying** `dialoguer 0.12` (already-declared direct dependency,
  `Cargo.toml:22`), `libc` and `signal-hook` — which sustain `SigintGuard` (`adapters/std_proc.rs:29-58`) and
  the process group (`process_group(0)` at `:103`, `kill_group` with `libc::kill(-pid, SIGKILL)` at
  `:124-131`), the mechanism with which the timed-out gate cuts the child and produces exit **46**.
* **Clean retirement by construction:** TTY detection uses `std::io::IsTerminal`
  (`adapters/ui.rs:9,125,134,149`), not `crossterm::terminal`: removing the crate does not touch the probe.

## 3. Considered Options

* **Option A — `dialoguer 0.12` + `indicatif` (chosen):** prompts and menus with `dialoguer` (already a
  direct dependency) and progress bars with `indicatif`; sequential blocks printed once.
* **Option B — all-in-one `inquire`:** a single library covers prompt, menu, confirmation and spinner.
* **Option C — pure stdout with no arrows:** print the question and read a line (`BufRead`), with no
  menu library.
* **Option D — keep `ratatui` with no alternate screen:** keep `ratatui` painting on the main
  screen, with no `EnterAlternateScreen` nor `Clear`.

## 4. Decision Outcome

**Chosen option: A (`dialoguer 0.12` + `indicatif`)**, because `dialoguer` is **already** the non-TTY path of
the same port (`adapters/ui.rs:58,79,99`): `select`→`Select`, `input`→`Input`,
`input_secret`→`Password`, screenless `menu`→`line_menu` (`:165-178`). By retiring the `if` of
`is_terminal()` (`adapters/ui.rs:125,134,149`) the surviving adapter is the one already
written, tested and with no alternate screen. `inquire` (B) would force rewriting four methods that
work and pinning a new library for 100% of the flow; pure stdout (C) loses the
preselection, the menu cursor and the secret's hidden echo, which are UX contract (V-05, V-12);
`ratatui` with no alternate screen (D) keeps the system's most expensive single owner —the watcher and its
event loop— to obtain what `indicatif` gives with one line.

### 4.1 Render contract (frozen)

* **Sequential blocks printed once with natural scroll:** no alternate-screen, no `Clear`,
  no repainting, no `wait_key()`. Each screen V-01…V-18 is a printed block; what precedes stays in
  the terminal history.
* **TTY detection with `std::io::IsTerminal`** (`adapters/ui.rs:9`), not with `crossterm`: retiring
  `crossterm 0.29` does not touch the probe.
* **`libc` and `signal-hook` STAY:** they sustain `SigintGuard`
  (`adapters/std_proc.rs:29-58`) and the child's process group (`process_group(0)` at `:103`,
  `kill_group` with `libc::kill(-pid, SIGKILL)` at `:124-131`). Without them F6's cancellation does not
  kill `uv`/`python`.
* **Main-menu actions:** 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit.
* **Canonical `remove` subcommand.** `uninstall` (the only one existing today, `main.rs:44`) and
  `desinstall` (historical H5 label; **never was a subcommand**) remain as deprecated aliases with a
  visible warning.
* **Ctrl+C by scope:** during an **open prompt** ⇒ aborts immediately with exit **41** and **NO rollback**
  (nothing written); during a **writing or downloading phase** (F3-F7, gate, swap, remove) ⇒ shared
  token + rollback, and **the rollback is NOT cancellable** (V-18). **There is no Cancel button nor dedicated
  abort key**: SIGINT is the sole cancellation trigger; `Esc` keeps its navigation/menu-exit
  role per screen (D-011) and `↑/↓/Tab/Enter` keep moving the selection.

```mermaid
flowchart TD
    SIG["SIGINT (Ctrl+C)"] --> SCOPE{"open prompt<br/>or writing phase?"}
    SCOPE -->|"prompt: select · input · confirm"| ABORT["immediate abort<br/>exit 41 · no rollback"]
    SCOPE -->|"phase F3-F7, gate, swap, remove"| TOK["shared CancelToken<br/>+ child kill_group"]
    TOK --> RB["Rollback V-18<br/>backup + journal"]
    RB --> VERIFY["verifies no remnants"]
    VERIFY --> HOME["main menu (V-01…V-04)"]
    RB -.->|"non-cancellable by construction"| RB

    classDef danger fill:#fee2e2,stroke:#dc2626,color:#7f1d1d
    classDef ok fill:#dcfce7,stroke:#16a34a,color:#14532d
    class ABORT,TOK danger
    class VERIFY,HOME ok
```

### 4.2 Consequences on the `Ui` port

| Element | Destination | Where it lives today |
| --- | --- | --- |
| `select` · `input` · `input_secret` · `panel` · `menu` · `run_cancellable` · `run_stages` · `ProgressSpec` · `Progress` | **SURVIVE** (signature intact) | `ports/ui.rs:32-99,321-362` |
| `wait_key` | **DIES** (2 call sites) | `ports/ui.rs:363` · `cli/home.rs:125` and `:335` · impl at `adapters/ui.rs:156` |
| `DialogKey` · `Dialog` · `DialogOutcome` · `DialogHandle` | **DIE** (Condvar handshake ≈120 lines) | `ports/ui.rs:106` · `:123` · `:153` · `:171-292` |
| `ACTIVE_DIALOG` (+ `set_active_dialog`/`active_dialog`/`has_active_dialog`) | **DIES** | `ports/ui.rs:298-316` |
| `ACTIVE_PROGRESS` (+ `set_active_progress`/`advance_active_stage`/`has_active_progress`) | **REDUCED** to a stage counter: called by whoever has no `Progress` at hand (`application/maintenance.rs:302`) | `ports/ui.rs:80-100` |
| `adapters/ui_ratatui.rs` (493 lines) · `adapters/ui_selection.rs` (405) | **DIE — 898 lines** | `wc -l` measured 2026-12-01 |
| `ports/ui.rs` (364) + `adapters/ui.rs` (468) | **REWRITTEN — 832 lines** | `wc -l` measured 2026-12-01 |

### 4.3 Gate gap this ADR requires closing

`tests/int_architecture.rs` does **not** protect the new boundary: `application_has_no_infra_imports`
(`:173`) vetoes by name `use crate::archive`, `use crate::fetch`, `use ureq`, `use tar`, `use zip`,
`use flate2` (`:186-192`) and **does not list `dialoguer`, `ratatui` nor `indicatif`**. Consequence: today
`application/` could import the console engine without any gate noticing. **This ADR requires**,
as part of its acceptance, extending `FORBIDDEN` with the interface crates (`dialoguer`,
`ratatui`, `crossterm`, `indicatif`) and with `use crate::ui_ratatui`/`use crate::ui_selection`, so that
the tool defends the boundary, not the reviewer's memory. Without that extension the ADR does not
pass from *Proposed*.

### 4.4 Confirmation — 7 vertical slices budget (Phase 6.12)

Decided by the owner on 2026-12-01: **7 slices**, each separately demonstrable and tested; no
criterion of this batch requires two phases to be seen. Slices 1-4 belong to this ADR; 5-7 are sustained by
[ADR-020](adr-020-catalogo-embedders-sin-default.md) and
[ADR-021](adr-021-config-tepochcalli-toml.md) and are listed here so the budget is single.

| # | Slice (visible capability) | Acceptance test |
| --- | --- | --- |
| 1 | The V-01…V-04 menu is answered in the console with `dialoguer` (↑/↓/Tab/Enter, no alternate screen) | `e2e_install_tty` rewritten under PTY: the menu appears, the arrow selects, `grep -rn "Clear\|EnterAlternateScreen" src` empty |
| 2 | Zero references to `ratatui`/`crossterm` **outside `Cargo.toml`**; `wait_key`/`DialogKey`/`Dialog`/`Notice`/`Clear` outside `src/` | `FORBIDDEN` gate of `tests/int_architecture.rs:186-192` extended to the interface crates and tested **RED→GREEN** (a `use dialoguer`/`use ratatui` in `application/` turns it red) |
| 3 | V-13/V-15/V-16/V-18 show bar, spinner and ETA with `indicatif` without stealing the TTY from the prompt | `int_ui_progress`/`e2e_progress_no_tty` rewritten: zero `wait_key`, the bar advances while the child writes to `stderr` |
| 4 | Ctrl+C by scope: prompt ⇒ exit **41** with no rollback; phase ⇒ V-18 rollback **non-cancellable** | `int_cancel_compartido`/`int_cancel_scopes`/`int_gate_cancel` rewritten: exit and "no remnants" asserts |
| 5 | The embedder step asks for the model (no default) and requires a 40-hex SHA `revision` | `int_embedder_menu` rewritten + `just test-engine`: non-SHA `revision` rejected before touching network (ADR-020) |
| 6 | The download reports a real total from `dry_run` and a `custom_code` is denied by default with warning and confirmation | gate test over a fixture repo with `auto_map`: interactively, without confirmation it does not load and with it a record stays in the toml; under `--non-interactive`, typed exit of band 43-45 and zero writes (ADR-020 §4.4) |
| 7 | Canonical `tepochcalli remove` (alias with warning) and `.tepochcalli/tepochcalli.toml` backed up and denied to agents | `e2e_maintenance`/`test_payload_permissions` rewritten + wheel verifier (real one absent, `.example` present) (ADR-021) |

* **When the crates are deleted (closed by the owner on 2026-12-01):** the physical deletion of
  `ratatui 0.30`/`crossterm 0.29` in `crates/tepochcalli/Cargo.toml:21,23` happens in **slice S7** of
  the Phase 6.12 plan approved on 2026-12-01, and premieres the first release built from a tree
  including S7 — declared target **`0.1.0-beta.7`**. If the phase crosses betas, the retirement commit names the
  real version. Slice 2 leaves the crate **with no references** outside `Cargo.toml`, which is what can be
  proven without touching the dependency list.
* **Where the full gate runs:** `just ci` (long suite, 20:58-45m49s) runs **at phase close**, not
  per slice (owner's rule 2026-11-23; CONTRIBUTING §5). Per slice its component recipe suffices
  (`just rust-ci`, `just test-file <pattern>`).
* **Internal amendment of this ADR (no rewriting of an *Accepted* ADR):** slice 2's initial wording
  asked for "`just ci` green without the two crates" inside the slice itself. It is corrected above:
  the criterion is the absence of references + the `FORBIDDEN` gate in RED→GREEN, and crate deletion is
  deferred to S7. The change belongs to this *Accepted 2026-12-01* document, not to ADR-014/015/016.
* **UI test rewriting:** 77 tests across the inventory's 12 targets are rewritten or retired
  (real recount `grep -c '#\[test\]'`, 2026-12-01): `int_ui_screen_ownership` (10), `int_ui_progress`
  (7), `int_ui_layout` (6), `int_ui_menu` (8), `int_progress_spec` (6), `int_failure_frame_contract` (4),
  `e2e_install_tty` (3), `e2e_progress_no_tty` (1), `int_cancel_compartido` (8), `int_cancel_scopes` (6),
  `int_embedder_menu` (16), `int_gate_cancel` (2). The ~45 render-agnostic tests survive unchanged
  (inventory estimate; the exact recount is closed by `just rust-test`).
* **Other measurable criteria:** zero references to `ratatui`/`crossterm` outside `Cargo.toml`; the wizard log
  stays outside the vault; binary output intact across the 16 codes of `domain/error.rs:89-111`.

### 4.5 Red-action nomenclature — canonical `remove` and two deprecated aliases

Decided by the owner on 2026-12-01. **It is new work, not a rename:** today only `uninstall` exists.

| argv | State today | Destination |
| --- | --- | --- |
| `tepochcalli remove` | nonexistent | **canonical from `0.1.0-beta.7`**: menu, docs and errors say **Remove** |
| `tepochcalli uninstall` | the only real one (`main.rs:44`, `UNINSTALL_SPEC` `FlagSpec` at `cli/commands.rs:38-43`) | deprecated alias through the whole `0.1.0-beta.x` series, with a warning naming `remove` and `0.1.0`; the argv falls at stable `0.1.0` |
| `desinstall` | **never was an argv**: only an H5 label in docs and wizard texts | deprecated alias with the same warning and the same expiry |

* **Expiry (decided by the owner on 2026-12-01):** `remove` is canonical **from `0.1.0-beta.7`**;
  `uninstall` and `desinstall` keep being accepted with a visible deprecation warning during **the whole
  `0.1.0-beta.x` series**, and the real argv retirement falls at stable **`0.1.0`**. The justification is recorded:
  the repo's one-version rule (binary and payload share semver, spec-installer-wizard §Versioning) and that
  **no release with `desinstall` in argv ever existed** — it was only the menu's H5 label —, so the aliases cannot expire before the stable version.
* The deprecation warning names the canonical subcommand and the retirement version (`0.1.0`).
* Associated relabeling (implementation phase, tests not named here): 10 lines in 5 files of
  `crates/tepochcalli/tests` mention `desinstall` and 61 lines mention `uninstall`; in `src/` there are
  in addition 6 panel/log texts with `Desinstall` (`grep` recount, 2026-12-01). The inventory this
  batch received spoke of ~24 asserts with `desinstall`: measured, they are 10 lines (16 counting `src/`).

### 4.6 Accepted limits of the render contract

* With no buttons, a disabled option's reason is text: it depends on the user reading the line.
* With no screen, there is no own region for banner/log: the child's output (`uv`, `python`) prints
  interleaved with progress — accepted in exchange for a single terminal owner.
* The download ETA remains no promise: `indicatif` paints the `dry_run` total, but real
  speed is the host's (declared rollback median: 15.0 s over 101.505 entries, §Amendment 2026-11-27
  of spec-installer-wizard).

## 5. Pros and Cons of the Options

### Option A — `dialoguer 0.12` + `indicatif` (chosen)

* ✅ **Pros:** `dialoguer` is already the non-TTY path and already pinned; a single terminal owner; the
  `Ui` port is left with no key vocabulary; the scroll keeps what was printed (auditable in QA).
* ⚠️ **Cons:** new `indicatif` dependency — **authorized by the owner on 2026-12-01** as an amendment
  of the permission in [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3; no three-zone layout nor "real" disabled
  buttons — the blocking reason is printed as text.
* ⚖️ **Neutral:** 832 lines rewritten and 898 dying; ~77 UI tests rewritten.

### Option B — all-in-one `inquire`

* ✅ **Pros:** a single library; good menu look with search.
* ⚠️ **Cons:** total rewriting of the non-TTY path that works today; a second prompt ecosystem
  next to `dialoguer` during migration; does not solve spinner repainting with subprocesses.
* ⚖️ **Neutral:** it violates R1 (do not add a dependency if the capability already exists in the graph).

### Option C — pure stdout with no arrows

* ✅ **Pros:** zero dependencies; total format control.
* ⚠️ **Cons:** the menu cursor, preselection and hidden secret echo (V-05,
  V-12) must be reimplemented; it reintroduces the bug of reading the wrong line when a child shares stdin.
* ⚖️ **Neutral:** the cheapest in production lines and the most expensive in own tests.

### Option D — keep `ratatui` with no alternate screen

* ✅ **Pros:** it keeps the layout and badges already written; zero new dependency.
* ⚠️ **Cons:** it leaves the watcher, the event loop and the key queue —i.e., it leaves the owner of
  B2's problem— to remove only `EnterAlternateScreen`; repainting on the main screen
  erases the user's history.
* ⚖️ **Neutral:** "last chance" already had it (fix04 → fix05 → beta.6 round).

## 6. Consequences

* ✅ **Positives:** the B2 bug class ("prompt blocked after Cancel") **stops being possible by
  construction**: there is no screen nor active dialog surviving a `Cancel`; the `dialoguer` prompt
  returns and there is no longer a second painter covering it. The `Ui` port becomes use-case
  vocabulary again. Logs and scroll coincide: what the user saw is what is in the
  terminal.
* ⚠️ **Negatives / Risks:** **SIGINT is the sole cancellation trigger** (there is no Cancel button; `Esc`
  remains per-screen navigation/exit, D-011), so V-18's contract "the rollback is not
  cancellable" rests entirely on the `SigintGuard` handler; with no buttons, a disabled button's reason
  is text and may go unnoticed; real download progress depends on
  `indicatif` and the flow's `tqdm_class` hook ([ADR-020](adr-020-catalogo-embedders-sin-default.md)).
  Retiring `ratatui`/`crossterm` breaks any PTY-frame-dependent test
  (`e2e_install_tty`).
* ⚖️ **Paradigm shifts:** the wizard stops being "an app inside the terminal" and becomes a
  command-line program again; vault UX documentation goes from describing screen zones
  to describing printed blocks (spec-installer-wizard §Amendment 2026-12-01); BACKLOG §4 and V-01…V-18
  are re-numbered by another agent with the same vocabulary.

## 7. Related Decisions

* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — **replaces its interface decision**
  (§6 `:168-169`); its `device` decision remains in force. Not re-edited.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 — **amended by the owner on 2026-12-01**: the dependency
  permission that ADR granted on 2026-11-19 to `ratatui`/`crossterm` now covers `indicatif` and authorizes
  retiring those. It is linked; ADR-014 is not re-edited.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — intact: R-offline-2 keeps requiring
  cancellation with partials cleanup; what changes is the trigger (SIGINT) and the fact that the
  rollback is non-cancellable (V-18).
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — sister of the batch: the download progress that
  `indicatif` paints comes from the flow's `tqdm_class` hook.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — sister of the batch: screens V-12/V-13 name the
  config's new path.

## 8. Compliance and Review

* **Success metrics:** the 7 slices of §4.4 each separately demonstrable; zero B1/B2-class incidents in the
  CLI wizard QA round; `grep -rn "Clear\|EnterAlternateScreen\|wait_key"
  crates/tepochcalli/src` empty; `int_architecture.rs` red if anyone imports an interface crate
  from `application/`; `just ci` green with the 898 lines out.
* **Next review date:** 2027-03-01
* **Revisit triggers:** if a zoned interface is required again (e.g. two embedders compared
  side by side) ⇒ new ADR replacing this one; if `dialoguer`/`indicatif` lose maintenance or break on Windows
  ⇒ reopen Option B; if the owner **revokes** the `indicatif` approval
  (2026-12-01) ⇒ Option C with a textual stage counter.

## Verified impact (2026-12-01)

| path:line | what it does | destination |
| --- | --- | --- |
| `crates/tepochcalli/Cargo.toml:21,23` | declares `crossterm = "0.29"` and `ratatui = "0.30"` | **retiring**: with no references since slice 2; physical deletion in **S7**, premieres `0.1.0-beta.7` |
| `crates/tepochcalli/Cargo.toml:22` | `dialoguer = "0.12"` (direct dependency already used by the non-TTY path) | stays as console engine |
| `crates/tepochcalli/Cargo.toml` | `indicatif` absent | **NEW — authorized by the owner on 2026-12-01** (amendment of ADR-014 §4.3) |
| `crates/tepochcalli/Cargo.toml` (`libc`, `signal-hook`) | sustain `SigintGuard` and `kill_group` | **STAY** |
| `crates/tepochcalli/src/adapters/ui.rs:9,125,134,149` | `std::io::IsTerminal` and the three `if`s branching TUI/line path | the `if`s die; the probe survives |
| `crates/tepochcalli/src/adapters/ui.rs:58,79,99,165-178` | `dialoguer::Select`/`Input`/`Password` and `line_menu` | canonical CLI wizard path |
| `crates/tepochcalli/src/adapters/ui.rs:156` | `fn wait_key` delegating to `ui_ratatui::wait_any_key` | dies |
| `crates/tepochcalli/src/adapters/ui_ratatui.rs` (493) | watcher, alternate screen, `Clear` at `:170`, `ClearDialogOnDrop` `:388-390` | dies whole |
| `crates/tepochcalli/src/adapters/ui_selection.rs` (405) | selection dialog over `ratatui` | dies whole |
| `crates/tepochcalli/src/ports/ui.rs:321-364` | `Ui` trait with `wait_key` at `:363` | rewritten with no key vocabulary |
| `crates/tepochcalli/src/ports/ui.rs:106,123,153,171-292,298-316` | `DialogKey`/`Dialog`/`DialogOutcome`/`DialogHandle`/`ACTIVE_DIALOG` | die |
| `crates/tepochcalli/src/ports/ui.rs:80-100` | `ACTIVE_PROGRESS` and its three helpers | reduced to a stage counter |
| `crates/tepochcalli/src/cli/home.rs:125,335` | the 2 `wait_key` call sites (the second in module tests) | die |
| `crates/tepochcalli/src/main.rs:44` | `uninstall` subcommand (dispatch to `run_uninstall_cmd`) | keeps working as a deprecated alias until `0.1.0`; canonical `remove` is born at `0.1.0-beta.7` |
| `crates/tepochcalli/src/cli/commands.rs:38-43` | `UNINSTALL_SPEC: FlagSpec` (`prefix`/`help_command` = `uninstall`) | twin `remove` spec + deprecation warning on the alias |
| `crates/tepochcalli/src/domain/error.rs:89-111` | exit-code matrix 10-46 | **INTACT** |
| `crates/tepochcalli/src/adapters/std_proc.rs:29-58,103,124-131` | `SigintGuard`, `process_group(0)`, `kill_group` | **INTACT** (they sustain V-18 rollback) |
| `crates/tepochcalli/tests/int_architecture.rs:173,186-192` | `application_has_no_infra_imports` and its `FORBIDDEN` | **extended** with the interface crates |
| `crates/tepochcalli/tests/{int_ui_screen_ownership,int_ui_progress,int_ui_layout,int_ui_menu,int_progress_spec,int_failure_frame_contract,int_cancel_compartido,int_cancel_scopes,int_embedder_menu,int_gate_cancel,e2e_install_tty,e2e_progress_no_tty}.rs` | 77 UI/progress/cancellation tests | rewritten or retired |

## Open questions

Resolved by the owner on 2026-12-01 and already integrated as a decision (not open here): the authorization of
`indicatif` with `ratatui`/`crossterm` retirement and its **deadline** (physical deletion in S7, premieres
`0.1.0-beta.7`, §4.4); the `remove` nomenclature with the two deprecated aliases **and their expiry**
(canonical `0.1.0-beta.7`, argv retirement at stable `0.1.0`, §4.5); and the **7-slice** budget
for Phase 6.12 (§4.4). Still pending:

1. **Render-agnostic test recount:** ~45 is an inventory estimate; `just rust-test` closes it in
   slice 1 (the recount of the 77 rewritten ones is measured, §4.4).
2. **Alias panel/log path:** whether the deprecation warning prints to `stdout` (usable in
   pipes) or to `stderr` (visible without polluting output), which is what the `--help` test fixes.
3. **Real retirement version if the phase crosses betas:** §4.4 declares `0.1.0-beta.7` as target; if S7
   enters after another beta, the deletion commit must rename the version (and with it, this ADR).

## Amendment 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — owner's order, recorded in C4.5 (Phase 6.12) and in
[CHANGELOG.md](../../CHANGELOG.md). **Prevails over §4.4 (row 4), §4.5, §4.6 and §4.1's mermaid** insofar as
they say "non-cancellable rollback": passages `:61`, `:113`, `:125`, `:169`, `:268` and `:288` are
kept as history and are not rewritten. No code, tag, Release or PyPI in this batch.

### V-18 — warning and forced exit during compensation

* Before `rollback_install` it prints
  `install: no cierres la terminal durante la compensación (V-18)`.
* A **second SIGINT/Esc** now allows **forced exit**
  (`register_conditional_shutdown(SIGINT, 130, …)`; `EXIT=130` demonstrated). That exit **may leave
  remnants**: it is discouraged, not prevented (risk accepted by the owner).
* The "no remnants" verification and `elapsed_ms ≤15 s` apply **only to the completed compensation**
  (**630 ms measured**). Evidence: `docs/diagnosis/c4-cancel-pty-demo.md` and the inverted test
  `rollback_permite_salida_forzada_tras_el_aviso`.

### V-05 — confirmation with no rollback

* V-05 is the **pre-execution confirmation of a task**. Leaving that screen **does nothing**:
  exit **41**, **with no rollback** and with the vault **byte-identical**.
* Embedder selection inside `run_stages` is **V-10/V-11**, not V-05: V-05 does not choose a model.

## Amendment 2026-12-04 (Accepted)

**Status: Accepted 2026-12-04** — owner's order after testing the `0.1.0-beta.7` wheel (published):
he saw the V-* screens accumulated like a log. Recorded in [CHANGELOG.md](../../CHANGELOG.md) and in
`docs/backlog/wizard-cli-flujo-consola.md` §Cross-cutting rules. **Prevails over §2 and §4.1**
("no alternate screen, no `Clear`, no repainting", "sequential blocks with natural scroll",
"what precedes stays in the terminal history") and over §5's consequence "the scroll keeps
what was printed": those passages are kept as history of the *Accepted 2026-12-01* text, are not
rewritten. No channel, MCP contract or D1-D8 change.

### Cleanup between V-* screens

* Each V-* transition erases the previous screen **before** painting the next one on the **same
  terminal**: sequence `\x1b[H\x1b[2J\x1b[3J` (home + screen + scrollback) emitted by
  `adapters/ui_screen.rs::clear_screen` and shared with the operation views V-06/V-09/V-13/
  V-15/V-16 (`adapters/ui_progress.rs`). There is no alternate-screen nor watcher repainting.
* **No-op in a pipe or with `NO_COLOR`** (`stdout.is_terminal() && stderr.is_terminal()` with no `NO_COLOR`):
  redirected output remains plain, parseable text, with no control sequences.
* **Why:** with the rule derived from pasting on 2026-12-01 each screen added to the buffer and
  the owner perceived the dialog as a log; the wizard must show only the current screen. The
  common block (header, separator, help, `📂` and footer) and the `->` selector become visible on
  every screen, including V-01/V-05 and V-18.
* **Code already delivered** on the `fix/tui-issues` branch: `df0a502` (cleanup and common block in
  V-01/V-05), `3da5616` (V-11/V-12 before V-05), `c5833a8` (V-07…V-17 and graph), `6ece9eb`
  (the menu walks the graph), `81a522c` (V-18 cleans) and `198a3f8` (compensated V-18 returns to the menu).
  This amendment is documentary only: it publishes nothing, creates no tag or GitHub Release.

## Amendment 2026-12-04 (2) (Accepted) — English interface and Esc in prompts

**Status: Accepted 2026-12-04** — owner's order after testing the `0.1.0b8` wheel, recorded in
[CHANGELOG.md](../../CHANGELOG.md) and in `docs/backlog/wizard-cli-flujo-consola.md` §Cross-cutting rules.
**Prevails over §4.1 and §6** where they name the interface language and the "backup +
journal" mechanism: the passages stay as history of the *Accepted 2026-12-01* text. No
channel, MCP contract or D1-D8 change.

### English interface

* **Everything user-visible is written in English:** screens V-01…V-18, menus, prompts,
  confirmations, bars and progress messages, errors and `--help`. It includes the texts of the
  `install`/`update`/`remove`/`config embedder` subcommands.
* **Repository documentation remains in Spanish** (specs, ADRs, docs, BACKLOG); the Spanish UI quotes
  in `docs/backlog/wizard-cli-flujo-consola.md` are **requirement gloss**, not literals.
* The language alters neither exit codes, the MCP contract nor tool names.

### Esc in text boxes

* **`Esc` in a text box** (`input` of a model ID in V-11, `secret` of an API key in V-12)
  **returns to the main menu** and **does not cancel the installation**; there are no writes.
* **`Ctrl+C` remains the global cancellation** with §4.1's semantics (prompt ⇒ exit **41**
  with no rollback; writing/downloading phase ⇒ V-18 rollback). In menus and operation views `Esc`
  keeps its per-screen role (navigation or V-18).
* The rollback mechanism this ADR names as "backup + journal" (§4.1 mermaid, §6) is
  superseded by [ADR-022](adr-022-instalacion-staging-atomico.md) (atomic staging); the SIGINT trigger
  and exit 41 do not change.

## Replacement amendment (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — owner's FTR granted on 2026-12-07 (record D-014/D-020 in
`docs/backlog/wizard-etapas-instalacion.md`). It prevails over every mention of the installation flow's **F1–F8 phases**:
the live contract becomes **per-operation stages** (I1–I5, U1–U5, C1–C3, D1–D3,
R1–R4) with UI literals in English, and **V-19 "Dependency management"** enters as the venv
gate; the canonical visual standard is `docs/backlog/wizard-cli-vistas.md` (V-01…V-19). The SIGINT trigger,
exit **41** and V-18's role are **endorsed**, with two new precisions: in Install,
V-18 **keeps the model's complete snapshot** of the run (written exception to R-offline-3), and
in Remove V-18 **promises no restore** (the menu offers "Finish removal" with the pending staging).
Substantive decisions: [ADR-023](adr-023-instalacion-por-etapas.md) and
[ADR-024](adr-024-update-backup-merge.md). This Accepted text is not re-edited.

## Amendment 2026-12-21 (beta.24 cycle) — partial supersession

Owner authorization 2026-12-21: partially outdated Accepted ADRs may be edited; original text above remains intact.

* **Superseded:** scroll-keeps-history (§2/§4.1 — screens now clean up between blocks, `crates/tepochcalli/src/ui_screen.rs`), non-cancellable rollback (§4.4r4/§4.5/§4.6), F1–F8 mentions, backup+journal mentions, and "documentation remains in Spanish" (§4) → [ADR-022](adr-022-instalacion-staging-atomico.md) (atomic staging), [ADR-023](adr-023-instalacion-por-etapas.md) (per-operation stages) and [ADR-032](adr-032-documentation-in-english.md) (documentation in English).
* **Remains in force:** the console CLI wizard (`dialoguer` + `indicatif`, no alternate screen), SIGINT → exit 41 and canonical `remove`.

---
*Format: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
