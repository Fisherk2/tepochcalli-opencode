# C4 — demo PTY de cancelación por alcance (S4, retrabajo final 2026-12-02)

> Evidencia sobre `fix/tui-issues` con el binario de `just rust-build`. Todo en
> primer plano (`script(1)`, `timeout(1)`, emisor de `0x03` en la PTY); `ps`
> ⇒ 0 al cerrar cada demo.

## 1. V-05 (confirmación) ⇒ 41, vault byte-idéntico

V-05 es la confirmación «¿Deseas …?» de `cli/home.rs:119-127`, ANTES de
despachar; no es la selección de embedder (V-10/V-11).

```sh
V=/tmp/opencode/c4r-prompt-1796232894
mkdir -p "$V"; printf '# nota del usuario\n' > "$V/nota.md"
( sleep 1; printf '\n'; sleep 1; printf '\003' ) \
  | timeout -s KILL 20s script -qec "cd $V && /tmp/opencode/cargo-target/debug/tepochcalli" \
      /tmp/opencode/c4r-prompt2.log
```

Salida: `== V-05 — Confirmación ==` → `¿Deseas instalar Tepochcalli?` →
`== Cancelado ==` → `EXIT=41`. Contenido del vault antes y después: solo
`nota.md`. Sin `SigintGuard` en `home.rs` el mismo gesto daba 130 (evidencia
que justificó añadirlo); V-05 no se movió.

## 2. Regresión de señal tardía en `install` directo (arreglada)

`prepare_install` escribía F1/F2 y luego `run_install` soltaba el guard antes
de devolver 41: un `--resume` posterior encontraba los marcadores hechos.
Arreglo: las dos `mark_phase_done(F1/F2)` viven ahora en
`run_phases_and_rollback`, justo tras `SigintGuard::new(&cancel)`.
`resume_skip` no consulta F1/F2 (solo F3..F8), así que la semántica de resume
no cambia.

Demo (`/tmp/opencode/c4r-final-v18.log`): SIGINT en la ventana de prompt,
`EXIT=41`, `.install-state` queda con solo `F4` (marcado a mano en el fixture),
**sin F1/F2 huérfanos**. Test `cancel_tardia_despues_de_f2_no_deja_marcadores`
(RED en `/tmp/opencode/red_marcadores.log`, GREEN tras el cambio) comprueba
además que `rollback_install` sobre el snapshot retira ambos marcadores.

## 3. V-18: aviso ANTES de compensar + salida forzada

Fixture: vault con F4 marcada y payload local de 4.003 ficheros para que la
compensación dure ~100 ms.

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

* Aviso impreso **antes** de `rollback_install`: no aparece
  `rollback elapsed_ms` porque el proceso murió durante la compensación.
* `EXIT=130`: segunda señal → salida forzada, no absorbida.
* Quedaron restos reales: `.install-state` con `F1 F2 F3 F4` y ficheros del
  payload. **No se promete «sin restos» en este camino.**
* `ps` ⇒ 0 procesos.

**Hallazgo que explica `allow_forced_exit`:** `drop(SigintGuard)` no restaura
el handler por omisión; `signal-hook` conserva su handler global y descarta
SIGINT sin acción registrada (demo anterior: ráfaga → `EXIT=41` y
«rollback aplicado», `elapsed_ms=87`). `allow_forced_exit(stderr)` registra
`register_conditional_shutdown(SIGINT, 130, …)` (API segura, sin `unsafe`) al
entrar en V-18, y escribe un aviso en stderr si el registro falla, para no
prometer una salida inexistente.

## 4. Compensación COMPLETADA

`just rust-test-filter rollback_tiempo_paralelo`: 11.000 ficheros nuevos,
`wall_ms` 630 ms medidos, aserto `<= 15 s`; referencia beta.5 = 15,0 s
(mediana, no SLA). No se asume <5 s. `elapsed_ms` y `verify()` intactos;
I-3 (señal tardía no reetiqueta fallo de fase) se conserva.

## 5. Decisión C2 — `CANCEL_NOTICE`

Se reimprime por stderr desde `cancel_notice()`, antes de cada
`rollback_install` (F2 y F3..F8). ADR-019 §4.6 cede la región de pantalla, no
el aviso; disuade de interrumpir pero ya no impide la salida forzada.

## 6. Gates

```text
just rust-test-filter cancel / gate_cancel / home        → ok
just rust-test-filter cancel_tardia_despues_de_f2         → RED → GREEN
just rust-test-filter rollback_permite_salida_forzada...  → RED → GREEN
just rust-ci / just rust-test-nonet / just rust-fmt       → ok
```

`std_proc.rs`, `error.rs`, `Cargo.toml`, `tasks/*`, ADRs y specs sin diff por
mi parte; salidas 10–46 intactas; cero `ratatui`/`crossterm` en `src/`.
Sin commit.
