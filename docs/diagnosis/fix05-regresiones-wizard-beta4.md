# Diagnosis: beta.4 wizard regressions — F6, cancellation and detection

**Issue:** local (14 empirical QA observations from the owner, 2026-11-27) — no remote issue
**Date:** 2026-11-27
**Severity:** critical
**Status:** diagnosed

---

## Summary

The empirical report of the `0.1.0-beta.4` wizard on a real TTY (`uvx tepochcalli`) concentrates 14
observations in three distinct mechanisms: (1) F6 exhausts the 300 s deadline during model
download and the real cause is flattened to `install phase failed (compensated)`, degrading to
`provider = "none"`; (2) cancellation is registered but is neither cooperative nor visible: the watcher
withdraws, the F3/F4/F5/F7 tokens are new, the refresh receives no token, Ctrl+C does not arrive as a
signal in raw mode and the sequential rollback takes minutes; (3) UI and detection regressions
(duplicated banner, ETA rewritten only on resize, `k`/`j` keys, Change Embedder panel
requiring Enter, and loss of the installation signal when deleting `.tepochcalli/` after
cancelling). The agreed scope is **two phases, all inside beta.5**: Reliability Phase A and
UI/detection Phase B. There is no new ADR: D1-D8 intact and detection semantics preserved;
only the rollback is made visible. This file is the first versioned record of the owner's text,
which until now was not in the repo.

**Evidence and limits.** The 14 observations are a transcription of the owner's report (real PTY,
beta.4). The `file:line` strings and render explanations are **inferred from static code
read-only, not reproduced on a new PTY**. The deletion durations (~4 m 21 s, 101.413
entries) are **estimates inherited from [fix03](fix03-desinstall-lento-por-venv.md), not
new measurements**; the 2–5 min to exit on cancellation and the >25 min wait are owner report.
The import atimes and the size of the `*.incomplete` blob (410.529.792 B) are evidence supplied
by the owner, not re-mixed here. No download percentage is claimed: the model is downloaded by
the Python flow (ADR-005).

<!-- markdownlint-disable MD029 -- numbering 1..14 is the owner's, not ordinal -->

## Symptoms

Owner numbering, grouped by mechanism. The literals marked «texto del dueño» are
preserved verbatim.

### Group 1 — H5 menu, banner and detection (1, 2, 10, 14)

1. **Duplicated banner.** «Tepochcalli 0.1.0-beta.4 · directorio listo para instalar · embedder:
   sin configurar [espacios] directorio listo para instalar». The notice appears twice: once
   inside the header and once in the central zone.

2. **The `📂 - [Directorio]` line is missing** at the bottom of the TUI: the menu does not show the
   vault path it is managing.

10. **After reinstalling in** `/mnt/HDDFish/Documents/Programacion/PROYECTOS/test`, the H5 menu
    shows the banner «instalada: 0.1.0-beta.4 · embedder: local (.tepochcalli/models/)» but
    **shows a directory the owner says is not correct**. Which one would be expected is not stated:
    it is recorded as an observation, not as a closed diagnosis.

14. **Owner's text:** «`uvx tepochcalli` ya no detecta el proyecto: "directorio listo para
    instalar", Update/Change Embedder/Desinstall dicen "no hay instalación aún"». The owner
    confirmed that **the third state came from cancelling, NOT from Desinstall**: it is a consequence of
    the compensation, not an execution of H8.

### Group 2 — Progress and keyboard (3, 4, 5)

3. **ETA mixed with the uv version**, read as `(x86_61-45know-linux-gnu)` where «1-45»
    was meant to be «1:45». It is only corrected on resize: then «transcurrido 16:11» appears.
    Stopwatch and ETA share a cell until a resize forces the repaint.

4. **Redundant message** «Progreso por etapas: el 100 % significa trabajo terminado.». The owner
   asks instead for `🔽 [modelo] - Huggingface:[ID] - [%]` — model, HuggingFace ID and real
   state, **with no invented percentage** (decision 2).

5. **`k`/`j` keys unnecessary** in navigation: the owner prefers `w`/`s` or simply
   removing them.

### Group 3 — F6 and installation (6, 7, 9)

6. **Owner's text (critical):** «install failed (F6) / cause: install: phase F6 failed (install
    phase failed (compensated)) / retry: tepochcalli install --resume / log:
    .../install-1795679011.log». The whole real cause is reduced to «install phase failed
    (compensated)».

7. **Cannot close instantly on cancel**: it takes 2–5 min in F6. The panel stays on the
    screen while the rollback runs with no visible progress.

9. **Cancellation out of impatience**: the owner cancelled because >25 min elapsed on the screen,
    without progress showing real work.

### Group 4 — Swap / Change Embedder (8, 11, 12, 13)

11. **Owner's text (critical):** Change Embedder does not get past the panel «Estado actual del embedder /
    model: (sin configurar) / dims: (sin dato) / ficheros en db/: 0 / tamaño de db: 0 bytes /
    rag_status: {"state":"degraded","mode":"none"}» with the legend «↑/↓/k/j/Tab = mover · Enter =
    elegir · Esc = salir». The legend invites choosing, but the panel only closes with Enter:
    there is no way to advance to the D7.1 menu from that screen.

12. **Swap cancellation at 4 min**: «Tepochcalli · Cambiando embedder (swap D8.4) / 0/6 ·
    0% / transcurrido 04:02». The counter does not advance because the first milestone depends on a panel that
    nobody closes (see 11).

13. **Forced exit**: it took >5 min to exit; the owner closed the terminal by force and had to
    restart the PC (not even kill the `uv` process). Observation 14 derives from there.

8. **Per the owner's numbering:** the cancellation error also appears on the swap
   screen (same root as 7, with `0/6` instead of the install milestones).

<!-- markdownlint-enable MD029 -->

## Root Cause

### Cause 1 — F6: the 300 s deadline kills the download and the cause is lost

> Why does F6 fail? → `GATE_TIMEOUT = 300 s`
> (`crates/tepochcalli/src/application/flow_cli.rs:26`) covers **imports + download**; the refresh,
> by contrast, has 900 s (`:27`). On the fuseblk/NTFS-3G mount imports eat ~250 s
> (atimes: `sentence_transformers/__init__.py` 01:38:31.99 → `hf_xet/__init__.py` 01:42:42.26) and
> the `*.incomplete` blob reached 410.529.792 B of ~470 MB. At exactly 300 s,
> `crates/tepochcalli/src/adapters/std_proc.rs:217-224` does `kill` + `wait` **without reading
> stdout/stderr**.
>
> Why does the panel say only «compensated»? → `flow_cli.rs:69-71` turns any
> `status != 0` into `PhaseFailed` without consulting `out.stderr`; `cli/install.rs:459` takes
> `take_gate_cause().unwrap_or_else(err.into())`, which flattens to «install phase failed
> (compensated)»; `application/embedder_config.rs:63-69,133-135` writes
    `provider = "none"` as exit-5 compensation. The user sees a «done» installation with
    degraded RAG and a context-free log.
>
> Why is it not a network or revision problem? → **ruled out**: URL/token/revision
> (`src/config/presets.toml:4,7` matches
> `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:74`; the cache resolved
> `e8f8c211…`); disk (207 G free); cancellation by token (the log would say «cancelled by user»);
> SHA256 (that route does not verify bytes: the SHA is only for F3/F4). Left behind `.model-cache-op3bu2eq/`,
> `.model-staging-mhoxuij2/` and `*.incomplete` orphans in
> `<vault>/.tepochcalli/models/`.

### Cause 2 — Cancellation: registered, not cooperative, not visible and with orphan children

> Why does closing take 2–5 min? → the `run_stages` watcher polls every 100 ms
> (`adapters/ui_ratatui.rs:260-262`), detects Esc/Ctrl+C (`:120-123`), calls `cancel.cancel()`
> at `:286` and **does `return` at `:287`**: nobody draws or reads keys until `:318`. Meanwhile,
> `work()` runs on the main thread (`cli/install_phases.rs:88-112`) and the new tokens of
> F3/F4/F5/F7 (`install_phases.rs:215,294,317,390`) are not the shared one, so the cooperative-wait
> system (`domain/cancel.rs:16-24`, `AtomicBool`) never reaches those subprocesses:
> `adapters/std_proc.rs:200` waits the 600 s timeout and `application/flow_contract.rs:125-137`
> (refresh, `cancel=None`) waits 900 s.
>
> Why doesn't Ctrl+C stop it? → raw mode (`adapters/ui_ratatui.rs:220`) disables ISIG,
> so Ctrl+C is not delivered as SIGINT; `signal-hook` is only **transitive** in
> `crates/tepochcalli/Cargo.lock:1662`, with no handler of its own. Moreover `std_proc.rs:47` builds the
> `Command` without `process_group(0)`: the kill reaches only the direct child and descendants
> inherit the pipes ⇒ orphan `uv` (observation 13).
>
> Why does closing take minutes even though it was already cancelled? → `cli/install.rs:319-321` enters
> `rollback_install`, which at `application/rollback.rs:173-178` uses sequential `remove_dir_all`
> over all of `.tepochcalli/` when it did not exist in the snapshot; `application/installer.rs:583`
> does the same with `venv/`. With 101.413 entries (fix03 estimate) that is ~4 m 21 s with no
> progress. And if Esc happens in F5/F7/F8, `work()` returns 0 and **there is not even rollback**:
> `cli/install_phases.rs` never consults `is_cancelled()` between phases (hence observation 14).

### Cause 3 — UI and detection regressions

1. **Duplicated banner, induced by fix04.** `adapters/ui.rs:197-211` injects `READY_NOTICE`
   (`domain/menu.rs:84,122`) into the header and `adapters/ui_ratatui.rs:67-72` repaints it in the
   centre. The test `crates/tepochcalli/tests/int_ui_menu.rs:83-92,145` enshrines the bug with
   `contains`, which does not check how many times it appears.
2. **ETA rewritten only on resize.** `cli/install_phases.rs:302` writes
   `uv 0.12.9 (x86_64-unknown-linux-gnu) ready` to stderr inside the alternate screen; the
   watcher redraws the same frame, the diff is empty and the cells are not rewritten, leaving
   the old mixed text visible. A resize changes `frame.area()` and forces the repaint
   (`adapters/ui_selection.rs:230-243,317-334`), at which point «transcurrido 16:11» appears.
   *Inferred from static code; not reproduced on a new PTY.*
3. **`k`/`j`.** `adapters/ui_ratatui.rs:381-385`, `adapters/ui_selection.rs:45-46,113-116` and
   `ports/ui.rs:105-108`. **Do not touch `ui_selection.rs:49`**: there `k`/`j` are text-input
   characters, not navigation.
4. **`📂` absent.** `ports/ui.rs:15-25` carries no path; `grep 📂` over `src/` and `tests/`
   gives 0 matches. The path is already available at `application/prereqs.rs:100-107` and
   `cli/home.rs:68-73`; only carrying it to the bottom render is missing.
5. **Change Embedder does not advance.** `application/swap.rs:171-172` emits a `Dialog::Notice` that
   only closes with Enter (`ports/ui.rs:248-253`), with a misleading generic legend
   (`ui_selection.rs:113-116`); the D7.1 menu is requested afterwards, at `swap.rs:341-352`. There is no gate
   blocking advancement: it is a presentation regression, not a validation preventing the swap.
6. **Detection after cancelling.** The single signal is `.tepochcalli/pyproject.toml`
   (`application/installed.rs:17-20`, `cli/home.rs:55-66`); `rollback.rs:173-178` deletes all of
   `.tepochcalli/` when it did not exist in the snapshot ⇒ `installed_version() = None` ⇒ banner
   «directorio listo para instalar» and `no hay instalación aún`. Owner decision: keep the
   semantics and make visible a message «instalación revertida tras cancelar» with the
   inspected path, with no new ADR.
7. **Illegible version.** `domain/menu.rs:109-110` classifies an unparseable installed version
   as `Outdated` ⇒ Update stays enabled (Códice fail-closed pattern). Not touched in this
   diagnosis; if changed, it goes in a spec amendment, not in loose code.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | All beta.4 users on a real TTY over fuseblk/NTFS-3G; subset for the ETA (only fixed on resize) |
| Functionality | Broken — F6 degrades with no visible cause; cancellation does not apply immediately; Change Embedder does not get past the panel |
| Data integrity | At risk for runtime state — `*.incomplete`/staging orphans remain and cancellation deletes `.tepochcalli/`; safe for notes, PDFs and `.obsidian/` |
| Reproducibility | Always for F6 and cancellation on this mount; environment-specific for the ETA and the banner; the detection pattern is deterministic after cancelling |

Main damage: the user cannot distinguish «instalación degradada», «instalación revertida» and
«sin instalación», and closes the terminal by force, leaving orphan `uv` processes. There is no
loss of research material nor touch to `.obsidian/`.

## Environment

- **Platform:** Linux; fuseblk/NTFS-3G mount of the repo (`CARGO_TARGET_DIR` pinned under `/tmp/opencode/`).
- **Version:** `0.1.0-beta.4`, branch `fix/tui-issues` @ `010012e`, clean `git status` when writing this diagnosis.
- **Configuration:** real TTY ⇒ full-screen ratatui 0.30 + crossterm 0.29, raw mode without ISIG;
  `uvx tepochcalli`; test vault `/mnt/HDDFish/Documents/Programacion/PROYECTOS/test`;
  local embedder `paraphrase-multilingual-MiniLM-L12-v2` with revision `e8f8c211…`; 207 G free.

## Proposed Solution

Scope: **Phase A and Phase B, all in beta.5**. Steps, no code. No D1-D8 decision is
reopened; no ADR is created.

### Phase A — reliability (F6, cancellation, rollback)

1. **Raise the F6 deadline from 300 s to 900 s**, like REFRESH (`flow_cli.rs:26-27`), because the
   gate covers imports + download on a slow filesystem. Separate, if possible without changing the
   contract, import time from download time so as not to repeat the same error with another
   number.
2. **Typed timeout cause with real context**: preserve the subprocess stderr before the kill
   at `std_proc.rs:217-224`, distinguish `Timeout` from `PhaseFailed` and propagate it from
   `flow_cli.rs:69-71` to the panel (`cli/install.rs:459`), without flattening to
   `install phase failed (compensated)`.
3. **Stable cache to resume partials**: reuse existing `.model-cache-*` / `*.incomplete`
   in `<vault>/.tepochcalli/models/` instead of starting from zero; the gate already uses
   `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` (`flow_cli.rs:49-58`). No new staging (it would be
   redundant with snapshot + journal + verify).
4. **The watcher keeps drawing after cancellation**: at `ui_ratatui.rs:285-287`, replace the
   `return` with a cancelled state that keeps serving the frame with the message «Cancelación
   registrada — aplicando compensación, no cierres la terminal». The main thread must see the
   compensation advance, not a frozen screen.
5. **Propagate the shared token** to F3/F4/F5/F7 (`install_phases.rs:215,294,317,390`) and to
   `spawn_refresh` (`flow_contract.rs:125-137`), including the swap branches (`swap.rs:659-660`).
   Consult `is_cancelled()` between phases (`domain/cancel.rs:16-24`) so Esc in F5/F7/F8 does
   produce rollback and not an `Ok` with the runtime half-done.
6. **SIGINT → same `CancelToken`** via `signal-hook` as a direct dependency (authorised; today
   only transitive in `Cargo.lock:1662`), with cleanup and rollback before exiting. Keep the
   canonical exit code 41: do not adopt Códice's 130.
7. **Kill the process group**, not only the direct child: `process_group(0)` when building the
   `Command` (`std_proc.rs:47`) and kill/wait of the group, so `uv` is not left orphaned.
8. **Reuse fix03's parallel primitive in the rollback** of `rollback.rs:173-178` and in
   `installer.rs:583`, and **put the rollback inside `work()`** so there is visible progress.
   Objective <5 s **conditioned** on parallel deletion dropping below that threshold: measure it with the
   `entries_removed`/`workers_used` counters from fix03 before promising it.

### Phase B — UI and detection

1. **A single `READY_NOTICE`**: leave it in the header (`ui.rs:197-211`) and remove the central
   repaint (`ui_ratatui.rs:67-72`), or invert the decision, but never emit it twice.
   Replace the `contains` of `int_ui_menu.rs:83-92,145` with an exact count of emissions.
2. **Own zone for model state**: show `🔽 [modelo] - Huggingface:[ID] - [%]`,
   where `%` is **declared real state**, never an estimated byte percentage. Remove the
   redundant 100 % message. The download is done by the Python flow (ADR-005): the wizard only
   shows what the contract hands it.
3. **Fix the ETA**: the text of `install_phases.rs:302` must not be written to the alternate
   screen; the watcher must repaint when the content changes, not only when the frame changes.
   Keep the stopwatch/ETA separation in columns (`ui_selection.rs:230-243,317-334`).
4. **Navigation**: remove `k`/`j` from the three points (`ui_ratatui.rs:381-385`,
   `ui_selection.rs:45-46,113-116`, `ports/ui.rs:105-108`) or change them to `w`/`s` as the
   owner prefers. **Do not touch `ui_selection.rs:49`** (characters in inputs) and update the
   shared legend.
5. **`📂 - [Directorio]` line** in the bottom strip: propagate the resolved path
   (`prereqs.rs:100-107`, `cli/home.rs:68-73`) to `MenuView` (`ports/ui.rs:15-25`) and
   render it; the test must check that it is the resolved path, not a literal.
6. **Change Embedder**: the status panel (`swap.rs:171-172`) must have its own exit to the
   D7.1 menu (`swap.rs:341-352`) and a legend coherent with its real keys; the `Dialog::Notice`
   of `ports/ui.rs:248-253` must not be a dead end. Milestone 1 will stop sitting at `0/6`.
7. **Visible detection without changing semantics**: keep `.tepochcalli/pyproject.toml` as the
   single signal (`installed.rs:17-20`) and the deletion of `rollback.rs:173-178`; add only the
   message «instalación revertida tras cancelar» with the inspected path when
   `installed_version()` is `None` after a cancellation. Do not create `.codice-version` at the root
   (D2/D9.1).
8. **Do not touch `domain/menu.rs:109-110` in this change**: if it is decided to alter the fail-closed on
   illegible version, it goes in a spec amendment and with the Códice pattern, not by surprise in code.

### Out of scope

No `@clack/prompts`, no exit 130, no own staging, no byte percentage, no change of
detection semantics, no new ADR, do not touch `README.md`, `LICENSE`, `opencode.json` or
`obsidian-workspace/.opencode/`. Record of both phases in `docs/BACKLOG.md` §8 by the agent that
implements the fix; this diagnosis does not edit it.

## Workarounds

> ⚠️ **WORKAROUND** (until beta.5)
>
> - For F6: wait for the deadline to expire and retry with `tepochcalli install --resume`;
>   check afterwards that `rag_status` does not say `{"state":"degraded","mode":"none"}`.
> - On cancelling: **do not close the terminal**; let the rollback finish even if it takes minutes.
>   If already closed, check whether `.tepochcalli/pyproject.toml` remains; if not, the installation
>   was reverted and must be reinstalled. Do not delete `models/` by hand: the `*.incomplete` remains
>   will be reused in Phase A.
> - For Change Embedder: press Enter on the status panel to reach the D7.1 menu.
> - Non-interactive route (`--non-interactive`) for installations without TTY: it suffers neither the watcher nor
>   raw mode, although it also offers no embedder choice.

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-11-25 | [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md) | Fixed the gate error mapping (`E_MODEL_INVALID` → real cause), but not the 300 s **deadline** nor the stderr loss on the timeout `kill`: it reappears as «compensated» in F6 |
| 2026-11-25 | [fix03](fix03-desinstall-lento-por-venv.md) | Parallelised deletion in `desinstall` (`maintenance.rs`), but the cancellation route uses `rollback.rs:173-178` / `installer.rs:583`, which keep sequential `remove_dir_all`: it reappears as slow exit on cancellation |
| 2026-11-25 | [fix04](fix04-tui-f6-solapamiento-y-eta.md) | Unified the screen owner and introduced `READY_NOTICE` in the centre: solved the F6 overlap but **induced the duplicated banner**; the watcher still does not repaint when the diff is empty ⇒ illegible ETA until resize |

Pattern of 3+ repetitions: the same symptom «F6 fails and does not say why» appears in fix02, fix04
and now fix05. The corresponding automation is not a loose new test, but a **frame-of-error contract
test**: every phase failure must produce exactly one panel with the typed cause
and its context (analogous to Códice's single-emission test).

## File:lines

Paths relative to `crates/tepochcalli/` except the Python flow one. All verified read-only
on `010012e`; three paths cited in previous analyses differ and are corrected here:
`presets.toml` lives in `src/config/`, `prereqs.rs` in `src/application/` and `Cargo.lock` in
`crates/tepochcalli/`.

| Evidence (`path:line`) | What it supports |
| --- | --- |
| `src/application/flow_cli.rs:26-28` | 300 s gate versus 900 s refresh and 120 s probe |
| `src/application/flow_cli.rs:49-58,69-71` | `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` and `PhaseFailed` without stderr |
| `src/adapters/std_proc.rs:47,190-224` | `Command` without `process_group`, wait and kill without reading output |
| `src/cli/install.rs:319-321,459` | Rollback entry and cause flattening |
| `src/application/embedder_config.rs:63-69,133-135` | Compensation to `provider = "none"` |
| `src/config/presets.toml:4,7` · `flow/…/config.py:74` | Matching `hf_id` and revision (rules out network/revision) |
| `src/adapters/ui_ratatui.rs:120-123,220,260-262,285-287,312-326` | Cancellation key, raw mode, poll, watcher `return` and final frame |
| `src/domain/cancel.rs:16-24` | Shared cooperative `CancelToken` |
| `src/cli/install_phases.rs:88-112,215,294,317,390,302` | `work()` on the main thread, new tokens, uv version on stderr |
| `src/application/flow_contract.rs:125-137` | `spawn_refresh` with `cancel=None` |
| `src/application/rollback.rs:173-178` · `src/application/installer.rs:583` | Sequential deletion in compensation |
| `src/adapters/ui.rs:197-211` · `src/domain/menu.rs:84,122` | `READY_NOTICE` injected into the header |
| `src/adapters/ui_ratatui.rs:67-72` · `tests/int_ui_menu.rs:83-92,145` | Central repaint and `contains` test |
| `src/adapters/ui_selection.rs:45-46,49,113-116,230-243,317-334` | `k`/`j`, text input, legend and ETA columns |
| `src/ports/ui.rs:15-25,105-108,248-253` | `MenuView` without path, navigation and `Dialog::Notice` Enter-only |
| `src/application/prereqs.rs:100-107` · `src/cli/home.rs:55-66,68-73` | Resolved path and detection signal |
| `src/application/swap.rs:171-172,341-352,659-660` | Initial panel, later menu and refresh without token |
| `src/application/installed.rs:17-20` · `src/domain/menu.rs:109-110` | `installed_version()` and illegible version → `Outdated` |
| `crates/tepochcalli/Cargo.lock:1662` | `signal-hook` present only transitively |
| Grep `📂` over `src/` and `tests/` | 0 matches |

## References

- [Diagnosis template](diagnosis-template.md) · [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md) · [fix03](fix03-desinstall-lento-por-venv.md) · [fix04](fix04-tui-f6-solapamiento-y-eta.md)
- [spec-installer-wizard](../../specs/spec-installer-wizard.md) · [spec-embeddings](../../specs/spec-embeddings.md) · [BACKLOG](../../docs/BACKLOG.md) §8
- [ADR-005](../../docs/adr/adr-005-mcp-ports-adapters.md) · [ADR-014](../../docs/adr/adr-014-distribucion-uvx-pypi.md) · [ADR-015](../../docs/adr/adr-015-dispositivo-inferencia-wizard.md) · [ADR-017](../../docs/adr/adr-017-instalacion-filesystem-agnostica.md)
- Five independent prior analyses of this file, all read-only; no new web source.

### Códice comparison — patterns to adopt, not code

Códice-opencode (TS/bun) already solved analogous problems. **Patterns** are adopted, not artifacts:

| Pattern in Códice | Analogy here |
| --- | --- |
| `src/cli/signalHandlers.ts:33-55` — SIGINT → best-effort cleanup → exit | Our shared `CancelToken` + rollback before exiting (Phase A, step 6) |
| `src/cli/versionContext.ts:18-22,34-47` — fail-closed detection | Keep `installed.rs:17-20` and `menu.rs:109-110` except by spec amendment |
| `tests/integration/use-cases/legacy-banner-single-source.test.ts:78-108` — counts emissions, exactly 1 | Replace the `contains` of `int_ui_menu.rs` with a banner count |
| `src/infrastructure/adapters/AtomicStager.ts:284-403` — intent marker with PID | Only as a traceability reference; do **not** reimplement staging |

**Do not adopt:** `@clack/prompts` (we have our own ratatui), `.codice-version` at the root (breaks
D2/D9.1), exit 130 (our 41 is canonical), own staging (duplicates snapshot + journal + verify),
nor byte `%` (the Python flow downloads the model, ADR-005).

## Decision log

Four owner decisions, 2026-11-27, taken before writing this diagnosis:

| # | Decision | Consequence in this diagnosis |
| --- | --- | --- |
| 1 | Scope = **two phases**, all in beta.5 | `Proposed Solution` splits into Phase A (reliability) and Phase B (UI/detection); nothing deferred to beta.6 |
| 2 | HF progress = model + HuggingFace ID + **real state**, no invented percentage | Phase B, step 2; the redundant 100 % message is removed and `%` of bytes is not estimated |
| 3 | Authorises declaring `signal-hook` a **direct** dependency (already transitive in `Cargo.lock`) | Phase A, step 6: SIGINT → `CancelToken` with prior cleanup, without requesting dependency approval |
| 4 | Detection is fixed only by making the rollback visible, **without changing its semantics and with no new ADR** | Phase B, step 7 and out of scope: keep `installed.rs:17-20` and `rollback.rs:173-178`; visible message only |
| 5 | Accepts, with Phase A execution already closed, that parallel rollback over 101.505 entries measured 12.203 / 15.285 / 15.007 ms → **median 15,0 s**, NOT <5 s; there is a visible message but no per-entry progress and compensation runs outside `work()`. Caveats T3/T4/T5/T6 declared undisguised | Median published in spec, BACKLOG, CHANGELOG and WORKFLOW as accepted risk, not as a met goal; T3: no socket polling (byte-less connection holds up to 60 s), F3 SHA sidecar without token, Windows kills only the direct child and the SIGINT handler is registered only in `install`; T4: real HF download not demonstrated (demo with `CommandRunner` doubles), no byte `%`; T5: compensation outside `work()` and with no per-entry progress; T6: banner, `k`/`j`, `📂` and Change Embedder left for 6.11 |
| 6 | After the Phase 5 correction pass (`4890a04`..`6eced13`, prior RED test, green `rust-ci`/`quality`) the three Important items are corrected (I-1 real timeout cause, I-2 `.cache/` with no remains, I-3 SIGINT with no false abort) and the two accessibility regressions (A-1/A-2 `Notice` with «Enter = continuar» and 40-column wrap), plus M-1 (`redact()` `hf_…`) and the own compensation keys | The 15,0 s median and T3/T4/T5/T6 remain as accepted risk; the visual-token caveat of the 2026-11-24 amendment is SUPERSEDED by the 2026-11-27 amendment of [spec-installer-wizard](../../specs/spec-installer-wizard.md); detail in [CHANGELOG](../../CHANGELOG.md) §`0.1.0-beta.5` |

---

## beta.6 close — 2026-11-30 (partial QA round, no deploy)

The Phase B observations end up thus in `0.1.0-beta.6` (commits `8a8e292` and `9c73cd8`);
the beta.5 diagnosis and its decisions are preserved unrewritten:

| Observation | State in beta.6 | Evidence |
| --- | --- | --- |
| A1 (Phase B, steps 1 and 5) — duplicated banner and `📂` message | **Closed** | `MenuView`/`HomeView` carry the resolved path; `📂 <ruta>` in the bottom strip, `sin instalar` in the header; no «directorio listo para instalar» placeholder. |
| A2 (Phase B, step 4) — `k`/`j` in navigation | **Closed** | Out of legend, menu, `dialog_key` and port docs; only ↑/↓/Tab; inputs intact. |
| B1 (T3, polling caveat) — sidecar without status-aware polling | **Closed in failure mode** | `probe_asset` (HEAD ~8 s) detects the 404 before the first write: exit 20 with URL, no F3 or rollback. It does not make Install work: there is no asset for beta.5/beta.6 (verified 404). |
| B2 (A-1/A-2, cancellation notice) — `Notice` with no operable exit and H11 with wait | **Closed** | `Cancel ⇒ Aborted`, watcher also with SIGINT, multi-line body with `Clear`, H11 with no key wait; dialogue resolution measured at **300,7 ms**. |

Change Embedder (Phase B, step 6) and the HF progress `%` (decision 2) remain open; the
rollback median of **15,0 s** remains ACCEPTED risk, not SLA. No new ADR: ADR-016
remains in force. Gates: green `just rust-ci` (565 tests). No tag, Release or PyPI.

---

*Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights.*
