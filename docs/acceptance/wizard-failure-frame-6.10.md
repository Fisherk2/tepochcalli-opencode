# Evidencia T6 — frame de fallo único y demo sin red (fase 6.10)

> Rama `fix/tui-issues`, HEAD `a166123` (T1+T4+T2+T3+T5 integrados), 2026-11-27.
> Framework de prueba: `crates/tepochcalli/tests/int_failure_frame_contract.rs`.
> Todo se ejecutó en primer plano vía `just`; sin push, PR, tag, deploy ni red HF real.

## 1. Contrato: contar emisiones, nunca `contains`

El test incluye la composición real de `src/cli/` (`usage`, `flags`, `report`,
`install`, `install_phases`) mediante `#[path]`, y un `Ui` falso que guarda cada
llamada a `panel(title, body)` en un `Vec`. `failure_frames()` cuenta solo los
paneles con forma de frame de fallo (`install failed…` o línea `cause:`), del
mismo modo que el patrón de Códice `legacy-banner-single-source.test.ts` cuenta
el banner Legacy y no cualquier aviso. Así el aviso informativo de dispositivo
(no GPU ⇒ `Dispositivo de inferencia`) no falsea la cuenta.

| Escenario | Salida | Frames de fallo | Causa |
| --- | --- | --- | --- |
| `WizardError::Timeout` (gate vencido) | 46 | 1 | `hf_xet: connection reset gate timeout tras 900 s` |
| `WizardError::UserAborted` (Esc antes del gate) | 41 | 1 | `estado: cancelado por el usuario — deshaciendo los cambios aplicados` |

En ambos casos la causa es no vacía y distinta de `install phase failed
(compensated)`. El doble `TimeoutGate` entrega `status = i32::MIN` con stderr
vivo; el doble `NoHf` evita cualquier petición a HuggingFace.

## 2. RED demostrado por mutación controlada (sin cambio en el entregable)

Sobre HEAD los dos tests nacen verdes: T1 y T2 ya corrigieron la causa raíz que
fix05 diagnosticó. Para probar que el contrato detecta la regresión se
reintrodujo temporalmente el aplanamiento de beta.4 en `src/cli/install.rs`
(`let context = if false && err == WizardError::Timeout { … }`) y se ejecutó el
filtro:

```text
running 2 tests
test int_failure_frame_contract_timeout_emite_un_solo_frame_con_la_causa_real ... FAILED
test int_failure_frame_contract_cancelacion_emite_un_solo_frame_de_aborto ... ok
panicked at tests/int_failure_frame_contract.rs:217:
el stderr vivo del doble llega al frame: install: phase F6 failed: gate timeout tras 900 s
```

N=1 fallo, exactamente en la aserción de causa real. El fichero se restauró
byte-a-byte (SHA-256 `889624805b5c4b9005689e31fcaf7e9fa409a48d9e3abea6f26edc691cb52c2b`)
y el filtro volvió a `2 passed`. No queda ninguna modificación de producción.

## 3. Demo sin red con dobles

* **Escenario A — timeout.** `TimeoutGate` simula el veredicto de plazo vencido
  con `hf_xet: connection reset`; el panel lleva ese stderr vivo y la causa
  tipada `gate timeout tras 900 s`, con salida 46.
* **Escenario A′ — gate correcto.** `OkGate` devuelve el JSON del gate y el
  snapshot ya está materializado en disco: `embedder: provider=local
  paraphrase-multilingual-MiniLM-L12-v2` y cero `*.incomplete`.
* **Escenario B — Esc en F7.** Un `Ui` falso dispara el token compartido cuando
  `run_cancellable` anuncia `Instalando F7 (índice)` y no ejecuta el `refresh`;
  la salida es 41 con un único frame, el `TestBackend` muestra
  `Cancelación registrada — aplicando compensación, no cierres la terminal`,
  el rollback borra el runtime y `installed_version(vault) == None` habilita la
  rama «instalación revertida tras cancelar — inspecciona `<vault>`» (la misma
  guarda que `announce_rollback` comprueba en `int_cancel_scopes.rs`).

Flags verificados en `INSTALL_SPEC` (`src/cli/install.rs`) antes de usarlos:
`--vault`, `--payload`, `--payload-url`, `--payload-sha256`, `--non-interactive`,
`--skip-model`, `--resume`, `--offline`. La demo en proceso usa sus equivalentes
`PayloadArgs.dir` y `RunFlags { non_interactive: true, resume: true, offline:
true }`; `--non-interactive` se comprueba además en el binario real con el test
de regresión `e2e_ui.rs:288-323`.

## 4. Mediciones registradas

| Métrica | Valor | Origen |
| --- | --- | --- |
| Frame de cancelación | `frame_ms=0` (≤200 ms) | `T6 demo B`, `TestBackend` de 90×3 |
| Muerte del grupo del hijo | <250 ms (aserción verde) | `cancelar_mata_el_grupo_del_hijo_y_sus_descendientes` |
| Procesos vivos tras cancelar | `ps -eo pid,comm,args` sin `uv`/`python`/`sleep` | comprobación posterior a los tests |
| Rollback de la demo (2 000 entradas sintéticas) | `rollback_elapsed_ms=76`, cero restos | `T6 demo B` |
| Rollback real a 101.505 entradas | **mediana 15,0 s** de 5 mediciones | calibración de T5, aceptada por el dueño con mensaje visible; **no repetida aquí** |

**Salvedad declarada:** `<5 s` era un objetivo a calibrar, no una cota; la
mediana medida en fuseblk es 15,0 s y el dueño la aceptó explícitamente. T6 no
la maquilla ni la convierte en aserto. La descarga HF **real no está
demostrada**: no hay modelo fiable en este entorno y todos los gate/loader son
dobles. El progreso muestra modelo + HF ID + estado real **sin `%` inventado**;
el formato con porcentaje queda para la fase 6.11.

## 5. Gates y regresión

* Filtros del gate, todos con `running N tests`, N≥1: `timeout_gate` (1),
  `cancel_compartido` (7), `cancel` (varios; 5 en el primer target),
  `rollback_tiempo` (1).
* `just rust-ci`: verde (fmt + clippy + suite Rust completa).
* `just quality`: verde, 711 tests Python.
* Regresión: `int_ui_screen_ownership` (9 tests) y
  `install_non_interactive_no_escribe_estados_de_progreso` (1 test) en verde.
* `just md-lint`: 0 errores en este fichero; los 14 errores que reporta el gate
  pertenecen a `docs/diagnosis/fix05-regresiones-wizard-beta4.md`, preparado por
  el orquestador y prohibido para T6 (se reporta, no se toca).
* `git status --short`: del trabajo de T6 solo `int_failure_frame_contract.rs` y
  este fichero; `docs/WORKFLOW.md`, `tasks/plan.md` y `tasks/todo.md` son
  modificaciones previas del orquestador y NO entran en este cambio. Sin
  `venv/`, `db/`, `models/`, `.cache/` ni `target/`.

## Veredicto

Contrato de un solo frame verificado con conteo, RED demostrado por mutación y
restaurado, demo A/B con dobles y salvedad HF declarada. Sin cambios de
producción. **GO** hacia CP6.
