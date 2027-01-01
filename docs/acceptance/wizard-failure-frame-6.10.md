# T6 evidence — single failure frame and no-network demo (phase 6.10)

> Branch `fix/tui-issues`, HEAD `a166123` (T1+T4+T2+T3+T5 integrated), 2026-11-27.
> Test framework: `crates/tepochcalli/tests/int_failure_frame_contract.rs`.
> Everything was run in the foreground via `just`; no push, PR, tag, deploy or real HF network.

## 1. Contract: count emissions, never `contains`

The test includes the real composition of `src/cli/` (`usage`, `flags`, `report`,
`install`, `install_phases`) via `#[path]`, and a fake `Ui` that stores each
call to `panel(title, body)` in a `Vec`. `failure_frames()` counts only the
panels with the shape of a failure frame (`install failed…` or a `cause:` line), in the
same way that the Códice pattern `legacy-banner-single-source.test.ts` counts
the Legacy banner and not any warning. Thus the informational device warning
(no GPU ⇒ `Dispositivo de inferencia`) does not falsify the count.

| Scenario | Exit | Failure frames | Cause |
| --- | --- | --- | --- |
| `WizardError::Timeout` (gate expired) | 46 | 1 | `hf_xet: connection reset gate timeout tras 900 s` |
| `WizardError::UserAborted` (Esc before the gate) | 41 | 1 | `estado: cancelado por el usuario — deshaciendo los cambios aplicados` |

In both cases the cause is non-empty and different from `install phase failed
(compensated)`. The `TimeoutGate` double delivers `status = i32::MIN` with live
stderr; the `NoHf` double avoids any request to HuggingFace.

## 2. RED demonstrated by controlled mutation (no change to the deliverable)

On HEAD the two tests are born green: T1 and T2 already fixed the root cause that
fix05 diagnosed. To prove that the contract detects the regression, the
flattening of beta.4 was temporarily reintroduced in `src/cli/install.rs`
(`let context = if false && err == WizardError::Timeout { … }`) and the
filter was run:

```text
running 2 tests
test int_failure_frame_contract_timeout_emite_un_solo_frame_con_la_causa_real ... FAILED
test int_failure_frame_contract_cancelacion_emite_un_solo_frame_de_aborto ... ok
panicked at tests/int_failure_frame_contract.rs:217:
el stderr vivo del doble llega al frame: install: phase F6 failed: gate timeout tras 900 s
```

N=1 failure, exactly on the real-cause assertion. The file was restored
byte-for-byte (SHA-256 `889624805b5c4b9005689e31fcaf7e9fa409a48d9e3abea6f26edc691cb52c2b`)
and the filter returned to `2 passed`. No production modification remains.

## 3. No-network demo with doubles

* **Scenario A — timeout.** `TimeoutGate` simulates the expired-deadline verdict
  with `hf_xet: connection reset`; the panel carries that live stderr and the typed
  cause `gate timeout tras 900 s`, with exit 46.
* **Scenario A′ — correct gate.** `OkGate` returns the gate JSON and the
  snapshot is already materialized on disk: `embedder: provider=local
  paraphrase-multilingual-MiniLM-L12-v2` and zero `*.incomplete`.
* **Scenario B — Esc in F7.** A fake `Ui` fires the shared token when
  `run_cancellable` announces `Instalando F7 (índice)` and does not run the `refresh`;
  the exit is 41 with a single frame, the `TestBackend` shows
  `Cancelación registrada — aplicando compensación, no cierres la terminal`,
  the rollback deletes the runtime and `installed_version(vault) == None` enables the
  branch "instalación revertida tras cancelar — inspecciona `<vault>`" (the same
  guard that `announce_rollback` checks in `int_cancel_scopes.rs`).

Flags verified in `INSTALL_SPEC` (`src/cli/install.rs`) before using them:
`--vault`, `--payload`, `--payload-url`, `--payload-sha256`, `--non-interactive`,
`--skip-model`, `--resume`, `--offline`. The in-process demo uses its equivalents
`PayloadArgs.dir` and `RunFlags { non_interactive: true, resume: true, offline:
true }`; `--non-interactive` is additionally checked in the real binary with the regression
test `e2e_ui.rs:288-323`.

## 4. Recorded measurements

| Metric | Value | Origin |
| --- | --- | --- |
| Cancellation frame | `frame_ms=0` (≤200 ms) | `T6 demo B`, 90×3 `TestBackend` |
| Death of the child group | <250 ms (green assertion) | `cancelar_mata_el_grupo_del_hijo_y_sus_descendientes` |
| Live processes after cancelling | `ps -eo pid,comm,args` with no `uv`/`python`/`sleep` | check after the tests |
| Demo rollback (2 000 synthetic entries) | `rollback_elapsed_ms=76`, zero remnants | `T6 demo B` |
| Real rollback at 101.505 entries | **median 15,0 s** of 5 measurements | T5 calibration, accepted by the owner with a visible message; **not repeated here** |

**Declared caveat:** `<5 s` was a goal to calibrate, not a bound; the
median measured on fuseblk is 15,0 s and the owner accepted it explicitly. T6 does not
dress it up or turn it into an assertion. The **real** HF download is **not
demonstrated**: there is no reliable model in this environment and all the gate/loaders are
doubles. Progress shows model + HF ID + real state **with no invented `%`**;
the percentage format is left for phase 6.11.

## 5. Gates and regression

* Gate filters, all with `running N tests`, N≥1: `timeout_gate` (1),
  `cancel_compartido` (7), `cancel` (several; 5 in the first target),
  `rollback_tiempo` (1).
* `just rust-ci`: green (fmt + clippy + full Rust suite).
* `just quality`: green, 711 Python tests.
* Regression: `int_ui_screen_ownership` (9 tests) and
  `install_non_interactive_no_escribe_estados_de_progreso` (1 test) green.
* `just md-lint`: 0 errors in this file; the 14 errors the gate reports
  belong to `docs/diagnosis/fix05-regresiones-wizard-beta4.md`, prepared by
  the orchestrator and forbidden for T6 (reported, not touched).
* `git status --short`: from T6's work only `int_failure_frame_contract.rs` and
  this file; `docs/WORKFLOW.md`, `tasks/plan.md` and `tasks/todo.md` are
  prior modifications by the orchestrator and do NOT enter this change. No
  `venv/`, `db/`, `models/`, `.cache/` or `target/`.

## Verdict

Single-frame contract verified by counting, RED demonstrated by mutation and
restored, demo A/B with doubles and declared HF caveat. No production
changes. **GO** towards CP6.
