# Diagnosis: The `embed-check` gate flattens load failures to `E_MODEL_INVALID` and F6 silences them

**Issue:** local (owner report, 2026-11-25) — no remote issue
**Date:** 2026-11-25
**Severity:** high
**Status:** diagnosed

---

## Summary

Two wizard error failures (A: installation, B: swap) share a single root: the flow's `embed-check` gate
flattens **any** load/download exception to
`{"ok":false,"error_code":"E_MODEL_INVALID","detail":…}`
(`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:111-136`, docstring `:116-120`),
and the Rust side `parse_gate` reads only `ok/model/dims/rss`, discards `detail` and `error_code`
(`crates/tepochcalli/src/application/flow_contract.rs:82-88`) and maps `Some(false)` to
`WizardError::ModelInvalid` (`:93-98`), whose `Display` is `not an embedding model`
(`crates/tepochcalli/src/domain/error.rs:39-41`). That code is reserved by
`specs/spec-embeddings.md:153` and `docs/adr/adr-008-transparencia-hardware-cambio-modelo.md:50`
for the **tag pre-filter of route 3** (free HuggingFace ID), not for presets. In B, the
`device` chosen by presence of `nvidia-smi`/`rocm-smi` is written to the config **before** the
gate and the gate inherits it, so a CUDA load failure is reported as «modelo inválido».
In A, the same gate fails in F6 and the degraded branch does not invoke `report_failure`, so there is no
panel or log. Related to [fix03](fix03-desinstall-lento-por-venv.md) — same beta.3 release.

## Symptoms

| | A — installation (F6) | B — embedder swap |
| --- | --- | --- |
| What the user sees | The prompt returns with no error panel; after ~2 m 29 s of apparent pause | Panel «install failed / not an embedding model» |
| What the logs write | Nothing: `cli/report.rs:69-81` is the only writer of panel/log and is not called here | Panel with the `Display` of `ModelInvalid` (`cli/commands.rs:164-165`) |
| Subsequent state | `model: (sin configurar)`, `dims: (sin dato)`, `db/: 0` (`swap.rs:127-134`, `phase7.rs:55-65`) | `abort_swap` returns the previous bytes (`application/swap.rs:169-174`) |

- The hypothesis «missing `--confirm`» is **ruled out**: `crates/tepochcalli/src/cli/home.rs:160,192-198`
  pushes `--confirm`.
- The ~2 m 29 s is not a crash: it is the `wait_key` of H11
  (`crates/tepochcalli/src/adapters/ui_ratatui.rs:349-359`); the process ends with exit 0
  (`crates/tepochcalli/src/application/install_phases.rs:375`).
- In A, `cli/install.rs:437-452` only reports `UserAborted`/`Internal`/`OfflineNoCache`; for the
  rest, `:453-460` compensates to `none_config`, marks F6 *done*, writes a `writeln!` to stderr and
  returns `Ok(configure_later)` **without** `report_failure`. `none_config` writes only
  `provider = "none"` (`crates/tepochcalli/src/application/embedder_config.rs:63-69`), hence the
  «sin configurar / sin dato / 0» state.
- In B: `application/swap.rs:327-330`, `PresetDefault` branch → `pending_local` **without** HF
  pre-filter; `choose_device` (`:343-358`) offers `cuda` only by presence of
  `nvidia-smi`/`rocm-smi` (`adapters/host.rs:114-131`, `embedder_options.rs:65-92`);
  `swap.rs:156-168` writes the config with `device=cuda` BEFORE the gate; the gate receives no
  `--device` (`flow_contract.rs:47-61`) and inherits the device from the config ⇒ CUDA load fails ⇒
  false `E_MODEL_INVALID` ⇒ `abort_swap` (`:169-174`).

## Root Cause

The shared root is the **loss of the error cause at the gate boundary**: the flow
turns every load/download failure into a code that means something else and the wizard discards
the only field (`detail`) that could distinguish them.

> Why is a CUDA failure called «not an embedding model»? → `cmd_embed_check`
> (`__main__.py:111-136`) catches `Exception` without discriminating and returns `ERROR_MODEL_INVALID`
> with the truncated `detail`; `parse_gate` (`flow_contract.rs:82-98`) ignores `detail`/`error_code` and
> `gate_verdict` maps every `ok:false` to `ModelInvalid`, in reality reserved for
> the tag pre-filter of route 3 (`specs/spec-embeddings.md:153`, ADR-008:50). The real `detail` dies in the
> parsing.
>
> Why does CUDA appear if the user chose a preset? → `swap.rs:327-330` does not apply the
> HF pre-filter to the preset, `choose_device` (`:343-358`) infers `cuda` from the presence of
> `nvidia-smi`/`rocm-smi`, and `swap.rs:156-168` writes `device=cuda` to the config before the gate.
> Since `spawn_gate` does not pass `--device` (`flow_contract.rs:55-60`) and `build_embedder_for_model`
> reads the live config (`__main__.py:74-85`), the gate inherits exactly the device that makes it
> fail.
>
> Why does failure A leave no trace? → `run_f6_or_degraded` (`cli/install.rs:437-460`) treats
> `ModelInvalid` as a degradable error: compensates to `none_config`, marks the phase *done* and returns
> `Ok(configure_later)`; the only producer of panel/log is `report_failure` (`cli/report.rs:69-81`),
> which is not invoked on that branch. The silence is a consequence of the wrong mapping, not an independent
> bug.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | subset (those using presets on hosts with `nvidia-smi`/`rocm-smi`, and those who fail F6 on load) |
| Functionality | broken on swap (aborts); degraded on install (leaves the RAG with no embedder and no warning) |
| Data integrity | safe (swap reverts the snapshot; install compensates to `provider = "none"` with no index) |
| Reproducibility | always in the environment with inferred CUDA device; environment-specific for the rest |

The silent degradation is the main damage: the user believes the installation finished well and
discovers later `db/: 0`. B's panel, although misleading, at least exposes the failure.

## Environment

- **Platform:** Rust TUI wizard (`ratatui` 0.30 + `crossterm` 0.29) on fuseblk/NTFS-3G mount.
- **Version:** branch `fix/wizard`, beta.3 release (2026-11-25).
- **Configuration:** preset route on swap with `PresetDefault` → `pending_local`
  (`application/swap.rs:327-330`); `embedding.device=cuda` written to config before the gate
  (`swap.rs:156-168`); gate without `--device` (`flow_contract.rs:55-60`).

## Proposed Solution

Four steps, without touching H5 or `process::exit`, and keeping the degraded exit-0 policy:

1. **Separate the causes in the flow.** In
   `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:111-136`, distinguish
   «tags no-embedding» (which remains `E_MODEL_INVALID`) from «fallo de carga/descarga» (new
   error code), keeping the real `detail` instead of the fixed text; update the docstring
   `:116-120` and the `shortcut` that today justifies it.
2. **Propagate the error in the wizard.** In `crates/tepochcalli/src/application/flow_contract.rs:82-98`,
   keep and propagate `detail` (and `error_code`), and map `ok:false` to `ModelInvalid` **only**
   for route 3 (free HF ID) and to `PhaseFailed` for presets, in accordance with
   `specs/spec-embeddings.md:153` and ADR-008:50.
3. **Break the device→gate contamination.** Pass an explicit `--device` to `embed-check`:
   add it in `spawn_gate` (`flow_contract.rs:47-61`) and accept it in the CLI
   (`__main__.py:147-153`), so the gate does not inherit the live config's `embedding.device`
   (`__main__.py:74-85`) written in `swap.rs:156-168`.
4. **Make failure A visible.** In `cli/install.rs::run_f6_or_degraded`, invoke `report_failure`
   for every error except `UserAborted`, keeping the degraded exit-0 policy and the checklist
   before `wait_key` (`cli/report.rs:69-81`, `adapters/ui_ratatui.rs:349-359`).

**Coverage that today does not detect the failure** (to be added with the fix):

| Test | Gap |
| --- | --- |
| `int_swap_commit.rs::swap_preserves_a_hand_written_device:274-319` | the fake gate always returns ok |
| `int_swap_run.rs::swap_rejected_gate_rolls_back_to_zero_state:242-262` | pins `ok:false` → `ModelInvalid` as correct |
| `embedder_gate.rs::gate_false_is_model_invalid_and_garbage_is_phase_failed:261-271` | pins the wrong mapping as correct |
| `e2e_install_atomicity.rs::f6_failure_compensates_to_degraded_path5:266-299` | calls `compensate_phase6` directly, does not assert panel/log |
| `e2e_failure_panel.rs:51-73` | covers `UserAborted`, which is reported |

**ADR: not necessary.** There is no contract or D1-D8 decision change: it is a correction of facts
that contradict `specs/spec-embeddings.md:153` and ADR-008:50; Accepted ADRs are not re-edited. Record
in `docs/BACKLOG.md` §8.

## Workarounds

> ⚠️ **WORKAROUND** (until the fix is applied)
>
> - In B: use the wizard re-entry to choose `device=cpu` explicitly (device choice
>   is explicit and re-enterable, ADR-015) instead of the `cuda` inferred by
>   `embedder_options.rs:65-92`.
> - In A: repeat the configuration via the `HuggingFaceId` route, which is the only one that captures
>   `ModelInvalid` with retry (`embedder_menu.rs:137-144`); the preset route (`:134-145`) does not
>   retry. Check afterwards that `db/` has entries again (`swap.rs:127-134`).

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-11-25 | B: swap with preset and `device=cuda` | Panel «install failed / not an embedding model»; `--confirm` present |
| 2026-11-25 | A: installation F6 with the same gate | No panel or log; degraded to `provider = "none"` and exit 0 |

**Both variants of the same beta.3 release; see [fix03](fix03-desinstall-lento-por-venv.md) for the
third symptom of the release (slow H8), of a different root.**

## References

- Flow gate and live-config reading: `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:74-85,111-136,147-153`
- Gate parsing and spawn: `crates/tepochcalli/src/application/flow_contract.rs:47-61,82-98`
- `Display` of `ModelInvalid`: `crates/tepochcalli/src/domain/error.rs:39-41`
- Swap (device, config before the gate, abort): `crates/tepochcalli/src/application/swap.rs:127-134,156-174,327-330,343-358`
- CUDA inference: `crates/tepochcalli/src/adapters/host.rs:114-131`, `crates/tepochcalli/src/application/embedder_options.rs:65-92`
- F6 menu and degraded branch: `crates/tepochcalli/src/cli/embedder_menu.rs:134-145,161-169`, `crates/tepochcalli/src/cli/install.rs:437-460`
- Panel/log and pause: `crates/tepochcalli/src/cli/report.rs:69-81`, `crates/tepochcalli/src/cli/commands.rs:164-165`, `crates/tepochcalli/src/adapters/ui_ratatui.rs:349-359`
- Reservation of the code: [specs/spec-embeddings.md:153](../../specs/spec-embeddings.md), [docs/adr/adr-008-transparencia-hardware-cambio-modelo.md:50](../adr/adr-008-transparencia-hardware-cambio-modelo.md)
- Sibling diagnosis (same beta.3 release): [fix03-desinstall-lento-por-venv.md](fix03-desinstall-lento-por-venv.md)

---

**Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights.**
