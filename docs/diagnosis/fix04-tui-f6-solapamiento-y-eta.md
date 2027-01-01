# Diagnosis: TUI overlap in F6, illegible ETA and non-responsive screen

**Issue:** local (owner report, 2026-11-25; two read-only analysis sessions) — no remote issue
**Date:** 2026-11-25
**Severity:** high
**Status:** diagnosed

---

## Summary

New symptom (not an update of [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md)
or of [fix03](fix03-desinstall-lento-por-venv.md)): on branch `fix/tui-issues` (HEAD `bf077d3`,
clean `git status`) the wizard hangs upon reaching the F6 embedder selection because
two terminal owners paint and read the same TTY at once: the `run_stages` watcher and the `dialoguer`
prompt used by `TtyUi::select`. The visible result is a mixed screen where only
cancellation responds. On the same screen, the ETA has no own zone: it is interpolated inside
the spinner row and, in install, is not even declared (`eta: None`), so `—` is read.
The layouts are rigid, clip the headers and do not react to resize. HIGH severity: it blocks
interactive installation; there is no data loss. This diagnosis additionally records the owner's
decision on the comment policy (§Comment policy).

## Symptoms

1. **F6 mixes and does not let you choose; only cancel works.** The outer bar of seven milestones
   wraps F3..F8 with `ui.run_stages` (`crates/tepochcalli/src/cli/install_phases.rs:86-98`); F6
   is reached at `crates/tepochcalli/src/cli/install_phases.rs:340` →
   `crates/tepochcalli/src/cli/install.rs:433` →
   `crates/tepochcalli/src/application/embedder_menu.rs:129`, where
   `deps.ui.select("Embedding provider", &shown, 0)` opens the `dialoguer` prompt. The bar watcher
   keeps repainting and consuming keys; the cancellation token is shared
   (`crates/tepochcalli/src/cli/install_phases.rs:323-324`), so Esc/Ctrl+C does get through and
   arrows/Enter are split between two readers.

2. **ETA mixed with the spinner and with no value in install.**
   `crates/tepochcalli/src/adapters/ui_ratatui.rs:172-179` interpolates `spinner_frame(tick)`,
   `clock(elapsed)` and `ETA` in a single one-row `Paragraph` (`clock` at `:127-130`).
   `crates/tepochcalli/src/ports/ui.rs:27-37` defines `ProgressSpec { eta: Option<Duration> }`
   (`:36`) with no own render destination; the only producer with a value is
   `crates/tepochcalli/src/application/swap.rs:148-152`. Install declares `eta: None`
   (`crates/tepochcalli/src/cli/install_phases.rs:441-447`) and `render_progress` also
   (`crates/tepochcalli/src/adapters/ui_ratatui.rs:211-218`), so the row shows `ETA —`.

3. **Non-responsive TUI.** `render_menu` uses
   `Layout::vertical([Length(1), Min(1), Length(notice_rows), Length(3)])`
   (`crates/tepochcalli/src/adapters/ui_ratatui.rs:45-51`, minimum 8 rows); `render_stages` uses
   `[Length(1), Length(3), Length(1), Min(3))]` (`:142-148`, also minimum 8, with up to 8 detail
   lines in `Min(3)` at `:181-206`). The headers carry no `.wrap()` (`:53-55`, `:150-152`):
   they are clipped, they do not reflow. There is no `terminal.size()`, `Viewport` or size guard; resize
   is literally ignored (`:450`) and the watcher only redraws every 100 ms (`:350-374`).

4. **The agreed redesign is missing.** Today the menu is header → list → notice → contact; progress
   is header → gauge → spinner+ETA → detail; and the embedder selection is a `dialoguer` prompt,
   not a central panel. There is no central zone for messages, options,
   confirmations and selection, nor the bottom strip with the H5 menu and the contact.

## Root Cause

> Why does it happen? → Ranked from the ultimate cause to the consequences:

1. **CRITICAL — two terminal owners in F6.** `TtyUi::select` uses `dialoguer::Select`
   (`crates/tepochcalli/src/adapters/ui.rs:24-39`), which writes to stderr and reads keys with
   `console::Term::read_key`. At the same time, the `run_stages` watcher
   (`crates/tepochcalli/src/adapters/ui_ratatui.rs:344-374`: `event::read()` at `:355`, redraw
   at `:365-367` every 100 ms) repaints the full screen. `run_progress` **does** have the guard
   `has_active_progress()` (`crates/tepochcalli/src/adapters/ui_ratatui.rs:232`), but `select` does not
   have it: it is invoked from inside the active bar without yielding it. Both share the
   cancellation token (`crates/tepochcalli/src/cli/install_phases.rs:323-324`). Ultimate cause: two
   renderers and two readers of the same tty; consequence: selection is impossible, only cancellation.

2. **IMPORTANT — ETA with no render zone.** The only declared `eta`
   (`crates/tepochcalli/src/application/swap.rs:148-152`) ends up inside the spinner's `format!`
   (`crates/tepochcalli/src/adapters/ui_ratatui.rs:173-178`) and the layout is only vertical
   (`:142-148`): there is no right column separating it from the stopwatch nor room for its content.

3. **IMPORTANT — rigid layouts with no size guard.** The fixed bounds of `:45-51` and `:142-148`
   and the headers without `.wrap()` (`:53-55`, `:150-152`) assume a terminal tall and wide
   enough; without `terminal.size()`/`Viewport`, at 40x12/30x8/20x6 things clip and the Cancel row
   is left with no minimum bound.

## Impact

| Dimension | Assessment |
| ----------- | ------------ |
| Users affected | All users installing from a real TTY who want to choose an embedder |
| Functionality | Broken — F6 does not allow selecting; progress readability degraded |
| Data integrity | Safe — the purge of `embedder_gate.rs:64-66` only touches new model snapshots |
| Reproducibility | Always on TTY; never without TTY |

There is no data loss: upon `UserAborted`, `crates/tepochcalli/src/application/embedder_gate.rs:64-66`
calls `purge_partials(vault, &before)` on the previous state. CI and `--non-interactive` are not
affected: the `is_terminal` guards at `crates/tepochcalli/src/adapters/ui.rs:65`, `:74` and `:89`
let the operation run inline without opening a screen.

## Environment

- **Platform:** Linux; fuseblk/NTFS-3G mount of the repo (the `CARGO_TARGET_DIR` is pinned under `/tmp/opencode/`).
- **Version:** branch `fix/tui-issues` created from `develop` at `bf077d3`; clean `git status`; wizard `0.1.0-beta.3`.
- **Configuration:** real TTY (`stdout` and `stdin`) ⇒ full-screen ratatui 0.30 + `crossterm` 0.29; no TTY ⇒ line-based fallback. No terminal size guard.

## Proposed Solution

Decisions already taken by the owner; steps, no code:

1. **A single screen owner.** Remove `dialoguer` from F6 and render the choice as
   **ratatui frame state**, with the watcher as the sole painter and sole key reader.
   Extending the `has_active_progress()` guard to `select` is discarded: that would leave two owners.

2. **Shared three-zone layout** for `render_menu` and `render_stages`:
   - TOP: banner + progress + spinner + ETA; the ETA goes in the right column via
     `Layout::horizontal`, outside the `format!` that today mixes it with the spinner (`:173-178`).
   - CENTRE: messages, notices, options, confirmations and the embedder selection, with
     `Min`/`Flex` and a minimum bound for the Cancel row.
   - BOTTOM: H5 menu (`Install`/`Update`/`Change Embedder`/`Desinstall`/`Exit`) + contact.
   Headers with `.wrap()` or ellipsis.

3. **Banner.** `header_line` (`crates/tepochcalli/src/adapters/ui.rs:137-144`) must say
   «listo para instalar» when `installed_version()`
   (`crates/tepochcalli/src/application/installed.rs:17-20`, which reads
   `<vault>/.tepochcalli/pyproject.toml`) returns `None`, and show the installed version when
   one exists. Reuse `READY_NOTICE` (`crates/tepochcalli/src/domain/menu.rs:84`). Do not touch
   `installed_version`, `home_view`, `MenuView` or the `installed_state` state machine
   (`crates/tepochcalli/src/domain/menu.rs:100-112`).

4. **Install flow.** When 🔵 Install is chosen, the embedder selection is first in the central
   zone; after confirming, installation starts. Move **only the selection**: the
   test-embed gate stays after the venv (F5) so as not to break ADR-015. Show on screen the
   model download directory (`<vault>/.tepochcalli/models/`, computed as `HF_HOME` /
   `SENTENCE_TRANSFORMERS_HOME` in `crates/tepochcalli/src/application/flow_cli.rs:49-59`) in the
   gate title (`crates/tepochcalli/src/application/embedder_gate.rs:50`).

5. **`Ui` contract.** Add a central render operation/state and propagate it to `TtyUi`,
   `HeadlessUi`, `wait_key` and the `ScriptedUi`/`TapUi`/`StagesUi` fakes. The `eta` field already exists
   at `crates/tepochcalli/src/ports/ui.rs:36`: only its location in the render changes.

6. **Documentation and version.** Amend `specs/spec-installer-wizard.md` in the sections
   «Enmienda 2026-11-18 — flujo destino» (`:279`), «TUI full-screen y menú H5» (`:316-357`) and
   «Casos de uso destino (H6)» (`:361-367`), and add a row to `docs/BACKLOG.md` §8. No new
   ADR (reversible UX; D1-D8 intact). One-version bump to `0.1.0-beta.4` (11 files, no
   tag, Release or PyPI).

7. **Tests.** `int_ui_layout.rs` with **positional** assertions (ETA on the right, three zones)
   at 80x24/40x12/30x8/20x6; `int_ui_screen_ownership.rs` extending
   `crates/tepochcalli/tests/int_progress_spec.rs:161-184` to `select`/`input`/`panel`;
   `e2e_install_tty.rs` with a PTY helper (current e2e tests use pipes —
   `crates/tepochcalli/tests/e2e_ui.rs:121`, `:170`, `:308` — and never enter `try_init`);
   non-TTY regression (`crates/tepochcalli/tests/e2e_ui.rs:288-323`) and a test that `models/`
   appears on screen. Update the tests that today enshrine the bug:
   `crates/tepochcalli/tests/int_progress_spec.rs:73-94` (contains ETA) and `:97-128` (own row
   by first character), `crates/tepochcalli/src/adapters/ui.rs:363`, and
   `crates/tepochcalli/tests/int_ui_menu.rs:66,80` (banner literals).

## Workarounds

> ⚠️ **WORKAROUND**
> There is no way to choose an embedder on a real TTY while two screen owners exist:
> only Esc/Ctrl+C cancels. As a temporary mitigation, use the non-TTY / CI route
> (`--non-interactive`, without `is_terminal`) if the use case admits the default configuration;
> otherwise, cancel and wait for the fix. It is not a solution for the H6 target flow.

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-11-25 | [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md) | Same F6, but a silent `embed-check` failure, not terminal overlap |
| 2026-11-25 | [fix03](fix03-desinstall-lento-por-venv.md) | Same beta.3 release; slow desinstall from the venv, not the TUI |

_The three symptoms share a release, not a mechanism; there is no pattern of 3+ repetitions to automate._

## file:lines evidence

Rust paths relative to `crates/tepochcalli/src/`; test paths relative to `crates/tepochcalli/tests/`.

| Evidence (`path:line`) | What it supports |
| --- | --- |
| `ui_ratatui.rs:45-51` | Vertical menu layout (minimum 8 rows) |
| `ui_ratatui.rs:142-148` | Vertical progress layout (minimum 8 rows) |
| `ui_ratatui.rs:172-179` | Spinner + stopwatch + ETA in a single `Paragraph` |
| `ui_ratatui.rs:232` | `has_active_progress()` guard only in `run_progress` |
| `ui_ratatui.rs:344-374` | Watcher: `event::read()` and redraw every 100 ms |
| `adapters/ui.rs:24-39` | `TtyUi::select` with `dialoguer::Select` |
| `adapters/ui.rs:137-144` | `header_line` with no «listo para instalar» state |
| `install_phases.rs:86-98` | `run_stages` wraps F3..F8 |
| `install_phases.rs:323-324` | Cancellation token shared with F6 |
| `install_phases.rs:340` | Entry to F6 |
| `install_phases.rs:441-447` | Install with `eta: None` |
| `embedder_menu.rs:129` | `select("Embedding provider", …)` |
| `ports/ui.rs:27-37` | `ProgressSpec.eta` with no render destination |
| `installed.rs:17-26` | `installed_version()` reads `<vault>/.tepochcalli/pyproject.toml` |
| `domain/menu.rs:84`, `domain/menu.rs:100-112` | `READY_NOTICE` and state machine, untouched |
| `flow_cli.rs:49-59` | `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` → `models/` |
| `embedder_gate.rs:50` | Download gate title |

Complementary: `ui_ratatui.rs:127-130` (`clock`), `:150-152` and `:53-55` (headers without `.wrap()`),
`:181-206` (8 detail lines), `:211-218` (`render_progress` with `eta: None`), `:450` (resize
ignored); `application/swap.rs:148-152` (sole ETA producer); `cli/install.rs:433`;
`application/embedder_gate.rs:64-66`; `adapters/ui.rs:65,74,89` (non-TTY guards).

## Comment policy (additional observation)

The owner requested in the same ticket a **10–15 %** band of comments over the whole codebase,
with cleanup if exceeded. Reading measurement from the two analysis sessions:

| Scope | Files | Lines | Comments | Density |
| --- | --- | --- | --- | --- |
| GLOBAL | 247 | 61.900 | 4.676 | **7,55 %** |
| Rust `src` | 60 | 13.183 | 2.174 | 16,49 % (over the 15 % warning) |
| Rust `tests` | 50 | 15.953 | 1.636 | 10,26 % |
| Python `flow` | 19 | 3.581 | 79 | 2,21 % |
| Python `mcp` | 23 | 3.705 | 93 | 2,51 % |
| Python `tests` | 95 | 25.478 | 694 | 2,72 % |

Measurement command (`find`/`awk` read-only; count per line starting with `//` in Rust or
`#` in Python), which reproduces the file and line totals:

```bash
files=$(git ls-files '*.rs' '*.py' | grep -v '/\.opencode/')
echo "files=$(printf '%s\n' "$files" | wc -l) lines=$(printf '%s\n' "$files" | xargs cat | wc -l)"
printf '%s\n' "$files" | xargs awk '/^[[:space:]]*(\/\/|#)/ {n++} END {print n+0}'
```

Top-5 density in Rust `src`: `ports/net.rs` 47,37 %, `ports/payload.rs` 44,07 %,
`domain/embedder.rs` 41,03 %, `ports/host.rs` 40,82 %, `ports/ui.rs` 31,97 %.

Conclusion: the global figure (7,55 %) is **below the band**, so **no cleanup proceeds**.
Rust `src` remains as _watch_ for being above the 15 % warning, without compaction today. There is no
`just` recipe measuring this density (negative search in `Justfile`, `scripts/` and `.github/`):
**agreed action: add a measurement recipe**. Meter scope: versioned product `.rs` and `.py`;
excludes gitignored artifacts (`venv/`, `db/`, `models/`, `target/`) and the frozen payload
`.opencode/skills/**`. Declared limitations: it counts neither Python docstrings nor `/* */` blocks,
and the exact comment count varies slightly depending on how doc comments
`///`/`//!` and `#[…]` attributes are treated; the table figures are those of the analysis sessions.

## Final verification of the hotfix

Close 2026-11-25 on `fix/tui-issues`: the 7 tasks of `tasks/todo.md` are implemented and
verified. Full `just ci`, 9 segments, `EXIT=0`: 710 unit / 82 mcp-tools / 28 mcp-wire /
80 engine / 12 converter / 10 acceptance Python tests, `bench-smoke` PASS and `rust-ci` EXIT=0.
`just md-lint` 0 issues / 65 files. `just comment-density`: 7,60 % global ⇒ no compaction;
Rust `src` 16,40 % remains as _watch_ (over the 15 % warning). Demo on a real PTY via `script(1)`
and locally verified `0.1.0-beta.4` binary, with no tag, Release or PyPI.

**Accessibility limit:** the TUI uses _alternate screen_ and exposes no role/state to screen
readers; WCAG 2.1 AA/AAA conformance is not claimed. The accessible route is `--non-interactive` /
line mode. The phase 6.9 close record (with its declared limits) is at row `6.9 | Terminada` in the table of `docs/WORKFLOW.md` §2, per the protocol of the «Fases pendientes» section.

## References

- [Diagnosis template](diagnosis-template.md) · [Style guide](../../docs/CODE_STYLE.md) · [Architecture](../../docs/ARCHITECTURE.md)
- [spec-installer-wizard](../../specs/spec-installer-wizard.md) §§279, 316-357, 361-367 · [BACKLOG](../../docs/BACKLOG.md) §8
- [ADR-014](../../docs/adr/adr-014-distribucion-uvx-pypi.md) · [ADR-015](../../docs/adr/adr-015-dispositivo-inferencia-wizard.md)
- Tests: `crates/tepochcalli/tests/{int_progress_spec.rs,int_ui_menu.rs,e2e_ui.rs}` ·
  `crates/tepochcalli/src/adapters/{ui.rs,ui_ratatui.rs}` · `crates/tepochcalli/src/application/*`
- Analysis sessions (subsessions): `ses_deaf3f1c5ffe67dAYawuDiZEzc` and
  `ses_deaf3f1c4ffeMq1NwWY6GhPR8a`. There are no new web sources.

---

_Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights._
