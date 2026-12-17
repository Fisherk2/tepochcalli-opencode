# C4 — PTY demo of scoped cancellation (S4, final rework 2026-12-02)

> Evidence on `fix/tui-issues` with the binary from `just rust-build`. All in
> the foreground (`script(1)`, `timeout(1)`, emitter of `0x03` on the PTY); `ps`
> ⇒ 0 when closing each demo.

## 1. V-05 (confirmation) ⇒ 41, byte-identical vault

V-05 is the «¿Deseas …?» confirmation of `cli/home.rs:119-127`, BEFORE
dispatching; it is not the embedder selection (V-10/V-11).

```sh
V=/tmp/opencode/c4r-prompt-1796232894
mkdir -p "$V"; printf '# nota del usuario\n' > "$V/nota.md"
( sleep 1; printf '\n'; sleep 1; printf '\003' ) \
  | timeout -s KILL 20s script -qec "cd $V && /tmp/opencode/cargo-target/debug/tepochcalli" \
      /tmp/opencode/c4r-prompt2.log
```

Output: `== V-05 — Confirmación ==` → `¿Deseas instalar Tepochcalli?` →
`== Cancelado ==` → `EXIT=41`. Vault content before and after: only
`nota.md`. Without `SigintGuard` in `home.rs` the same gesture gave 130 (evidence
that justified adding it); V-05 was not moved.

## 2. Late-signal regression in direct `install` (fixed)

`prepare_install` wrote F1/F2 and then `run_install` released the guard before
returning 41: a later `--resume` found the markers done.
Fix: the two `mark_phase_done(F1/F2)` now live in
`run_phases_and_rollback`, just after `SigintGuard::new(&cancel)`.
`resume_skip` does not consult F1/F2 (only F3..F8), so the resume semantics
do not change.

Demo (`/tmp/opencode/c4r-final-v18.log`): SIGINT in the prompt window,
`EXIT=41`, `.install-state` remains with only `F4` (marked by hand in the fixture),
**without orphan F1/F2**. Test `cancel_tardia_despues_de_f2_no_deja_marcadores`
(RED in `/tmp/opencode/red_marcadores.log`, GREEN after the change) also checks
that `rollback_install` over the snapshot removes both markers.

## 3. V-18: notice BEFORE compensating + forced exit

Fixture: vault with F4 marked and a local payload of 4.003 files so that the
compensation lasts ~100 ms.

```sh
P=/tmp/opencode/c4r-mini-1796234914
V=/tmp/opencode/c4r-final-v18b-1796237275
mkdir -p "$V/.tepochcalli"; printf 'F4\n' > "$V/.tepochcalli/.install-state"
printf '# nota del usuario\n' > "$V/nota.md"
LOG=/tmp/opencode/c4r-final-v18b.log
( sleep 1.5; for i in $(seq 1 500); do printf '\003'; sleep 0.005; done ) \
  | timeout -s KILL 30s script -qec \
      "/tmp/opencode/cargo-target/debug/tepochcalli install --vault $V \
       --resume --non-interactive --skip-model --offline --payload $P" "$LOG"
echo "EXIT=$?"
```

```text
== install failed (F4) ==
install: no cierres la terminal durante la compensación (V-18)
EXIT=130
```

* Notice printed **before** `rollback_install`: `rollback elapsed_ms` does not appear
  because the process died during the compensation.
* `EXIT=130`: second signal → forced exit, not absorbed.
* Real remains were left: `.install-state` with `F1 F2 F3 F4` and payload files.
  **«sin restos» is not promised on this path.**
* `ps` ⇒ 0 processes.

**Finding explaining `allow_forced_exit`:** `drop(SigintGuard)` does not restore
the default handler; `signal-hook` keeps its global handler and discards
SIGINT with no registered action (previous demo: burst → `EXIT=41` and
«rollback aplicado», `elapsed_ms=87`). `allow_forced_exit(stderr)` registers
`register_conditional_shutdown(SIGINT, 130, …)` (safe API, no `unsafe`) upon
entering V-18, and writes a notice to stderr if the registration fails, so as not to
promise a nonexistent exit.

## 4. COMPLETED compensation

`just rust-test-filter rollback_tiempo_paralelo`: 11.000 new files,
`wall_ms` 630 ms measured, assertion `<= 15 s`; beta.5 reference = 15,0 s
(median, not SLA). <5 s is not assumed. `elapsed_ms` and `verify()` intact;
I-3 (late signal does not relabel a phase failure) is preserved.

## 5. Decision C2 — `CANCEL_NOTICE`

Reprinted to stderr from `cancel_notice()`, before each
`rollback_install` (F2 and F3..F8). ADR-019 §4.6 cedes the screen region, not
the notice; it dissuades from interrupting but no longer prevents forced exit.

## 6. Gates

```text
just rust-test-filter cancel / gate_cancel / home        → ok
just rust-test-filter cancel_tardia_despues_de_f2         → RED → GREEN
just rust-test-filter rollback_permite_salida_forzada...  → RED → GREEN
just rust-ci / just rust-test-nonet / just rust-fmt       → ok
```

`std_proc.rs`, `error.rs`, `Cargo.toml`, `tasks/*`, ADRs and specs unchanged by
me; outputs 10–46 intact; zero `ratatui`/`crossterm` in `src/`.
No commit.
