# ADR-019: Asistente CLI de consola — el wizard inline sustituye la TUI full-screen

* **Status:** Accepted 2026-12-01 — el FTR lo concedió el dueño el 2026-12-01; las decisiones de
  interfaz, dependencias (`indicatif` autorizada, `ratatui`/`crossterm` en retiro), nomenclatura
  `remove` con caducidad de alias en `0.1.0` estable y el presupuesto de 7 tajadas quedan
  **refrendadas** (patrón del repo: ADR-014/015 nacieron *Proposed* el 2026-11-18 y quedaron
  *Accepted* el 2026-11-19)
  · **Puntero:** las `## Enmienda 2026-12-02 (Accepted)`, `## Enmienda 2026-12-04 (Accepted)` y
  `## Enmienda 2026-12-04 (2) (Accepted)` al final prevalecen, la primera sobre §4.5/§4.6 y sobre el
  mermaid donde dice «no cancelable» (`:61`, `:113`, `:125`, `:169`, `:268`, `:288`), la segunda sobre
  §2/§4.1 donde dice «sin Clear / scroll natural», y la tercera sobre §4.1/§6 donde dice «backup +
  journal» y sobre el idioma de la interfaz; todos esos pasajes se conservan como historial.
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (dueño del repo; orden de 2026-12-01 de retirar la TUI full-screen); Arquitecto (redacción)
* **Consulted:** [ADR-015](adr-015-dispositivo-inferencia-wizard.md) §6 `:168-169` (la decisión de
  interfaz que este ADR reemplaza) · [fix04](../diagnosis/fix04-tui-f6-solapamiento-y-eta.md) (dos
  dueños del mismo TTY, 2026-11-25) · [fix05](../diagnosis/fix05-regresiones-wizard-beta4.md):387-388
  (B1/B2 y su cierre) · `crates/tepochcalli/src/ports/ui.rs:321-364` (contrato del puerto `Ui`) ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4/§4.1 y
  [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 (régimen de dependencias nuevas)
* **Informed:** autor del wizard (Rust, `crates/tepochcalli/`), mantenedores de
  `specs/spec-installer-wizard.md`, QA de la rama `fix/tui-issues`
* **Traceability:** [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Enmienda 2026-12-01
  (Accepted 2026-12-01) · docs/backlog/decisiones.md §4 (D-006 → **D-011**, Accepted 2026-12-01) ·
  docs/backlog/wizard-cli-flujo-consola.md (US-V01…US-V18 y grafo de transiciones) ·
  [SPEC.md](../../SPEC.md) fila «Instalador» y log de decisiones

> **Nota de alcance:** este ADR **REEMPLAZA la decisión de interfaz** fijada en
> [ADR-015](adr-015-dispositivo-inferencia-wizard.md) §6 `:168-169` («la **TUI full-screen** que
> reemplaza al `dialoguer` line-based actual (D23; docs/BACKLOG.md §4 / D-006, «p. ej. `ratatui`») —
> fijada como `ratatui` + `crossterm` por aprobación del dueño el 2026-11-19») y la **D-006** de
> §4 (hoy `docs/backlog/decisiones.md`, donde figura sustituida por **D-011**). **ADR-015 queda
> byte-idéntico**: no se re-edita un ADR *Accepted*; la
> sustitución la registra este documento, que es la práctica del repo (ADR-007 §5 reemplazó solo
> ADR-006 §4.1; ADR-014 sustituyó el canal de ADR-013). La decisión de fondo de ADR-015 —`device`
> electivo en el wizard y preservado en la re-entrada— **permanece intacta**: lo que cambia es
> **dónde y cómo se pinta**, no **qué se pregunta**.

## 1. Context and Problem Statement

La TUI full-screen (`ratatui 0.30` + `crossterm 0.29`, alternate screen + `Clear` + repintado por
watcher) es la **causa estructural** de los fallos de QA de la rama: [fix04](../diagnosis/fix04-tui-f6-solapamiento-y-eta.md)
documenta que «dos dueños de terminal pintan y leen el mismo TTY a la vez» —el watcher de
`run_stages` y el prompt de `dialoguer` de `TtyUi::select`— con el resultado de una pantalla mezclada
donde «solo la cancelación responde»; y [fix05](../diagnosis/fix05-regresiones-wizard-beta4.md):388
cierra B2 con un parche sobre el mismo mecanismo (`Notice` con `Clear` previo, H11 sin espera de
tecla, resolución medida en 300,7 ms). El dueño le dio última oportunidad y **la retira** (orden
2026-12-01).

El problema de arquitectura no es «se ve feo»: es que el puerto `Ui` **se contaminó de su adaptador**.
`ports/ui.rs` expone hoy `wait_key`, `DialogKey`, `Dialog`, `DialogOutcome` y `DialogHandle`
(`:106-316`) —es decir, el mecanismo de tecla pulsada y de pantalla alternativa— a una capa de
aplicación que lo que necesita es «preguntar, mostrar y avanzar etapas». El contrato del wizard
depende de la implementación de la UI.

## 2. Decision Drivers

* **Un solo dueño del terminal:** sin alternate screen, sin `Clear`, sin repintado: lo impreso queda
  en el scroll y el usuario conserva su historial.
* **Puerto mínimo:** el contrato `Ui` no debe nombrar teclas ni pantallas; debe nombrar preguntas,
  paneles y progreso.
* **Cero reescritura de la frontera:** la ruta no-TTY ya existe y ya usa `dialoguer`
  (`adapters/ui.rs:58,79,99` y `line_menu` en `:165-178`); la TUI muere **por omisión de ramas**, no
  porque haya que reescribir el puerto.
* **Cancelación sin ambigüedad:** un solo disparador interactivo (SIGINT) con semántica distinta por
  alcance, y el rollback no cancelable (V-18).
* **Salidas intactas:** los rangos y códigos de `domain/error.rs:89-111` (10-12 prereqs, 20-22
  red/auth, 30-32 disco, 40 internal, 41 UserAborted, 42 phase, 43-45 modelos, 46 Timeout) no cambian.
* **Régimen de dependencias cumplido:** `indicatif` queda **autorizada por el dueño el 2026-12-01**, en
  enmienda del permiso que [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 dio el 2026-11-19 para
  `ratatui 0.30`/`crossterm 0.29` (se enlaza, no se re-edita): **entran** `indicatif` (barra, spinner y
  ETA), **salen** `ratatui` y `crossterm`, **siguen** `dialoguer 0.12` (dependencia directa ya declarada,
  `Cargo.toml:22`), `libc` y `signal-hook` — que sostienen `SigintGuard` (`adapters/std_proc.rs:29-58`) y
  el grupo de proceso (`process_group(0)` en `:103`, `kill_group` con `libc::kill(-pid, SIGKILL)` en
  `:124-131`), el mecanismo con el que el gate agotado corta al hijo y produce la salida **46**.
* **Retiro limpio por construcción:** la detección de TTY usa `std::io::IsTerminal`
  (`adapters/ui.rs:9,125,134,149`), no `crossterm::terminal`: quitar el crate no toca la sonda.

## 3. Considered Options

* **Option A — `dialoguer 0.12` + `indicatif` (elegida):** prompts y menús con `dialoguer` (ya
  dependencia directa) y barras de progreso con `indicatif`; bloques secuenciales impresos una vez.
* **Option B — `inquire` todo-en-uno:** una sola librería cubre prompt, menú, confirmación y spinner.
* **Option C — stdout puro sin flechas:** imprimir la pregunta y leer una línea (`BufRead`), sin
  librería de menú.
* **Option D — mantener `ratatui` sin alternate screen:** seguir con `ratatui` pintando en la pantalla
  principal, sin `EnterAlternateScreen` ni `Clear`.

## 4. Decision Outcome

**Chosen option: A (`dialoguer 0.12` + `indicatif`)**, porque `dialoguer` es **ya** la ruta no-TTY del
mismo puerto (`adapters/ui.rs:58,79,99`): `select`→`Select`, `input`→`Input`,
`input_secret`→`Password`, `menu` sin pantalla→`line_menu` (`:165-178`). Al retirar el `if` de
`is_terminal()` (`adapters/ui.rs:125,134,149`) el adaptador que sobrevive es el que ya estaba
escrito, probado y sin pantalla alternativa. `inquire` (B) obligaría a reescribir cuatro métodos que
funcionan y a pinear una librería nueva para el 100 % del flujo; stdout puro (C) pierde la
preselección, el cursor de menú y el eco oculto del secreto, que son contrato de UX (V-05, V-12);
`ratatui` sin alternate screen (D) conserva el dueño único más caro del sistema —el watcher y su
loop de eventos— para obtener lo que `indicatif` da con una línea.

### 4.1 Contrato de render (congelado)

* **Bloques secuenciales impresos una vez con scroll natural:** sin alternate-screen, sin `Clear`,
  sin repintado, sin `wait_key()`. Cada pantalla V-01…V-18 es un bloque impreso; lo anterior queda en
  el historial del terminal.
* **Detección de TTY con `std::io::IsTerminal`** (`adapters/ui.rs:9`), no con `crossterm`: el retiro
  de `crossterm 0.29` no toca la sonda.
* **`libc` y `signal-hook` SE QUEDAN:** sostienen `SigintGuard`
  (`adapters/std_proc.rs:29-58`) y el grupo de proceso del hijo (`process_group(0)` en `:103`,
  `kill_group` con `libc::kill(-pid, SIGKILL)` en `:124-131`). Sin ellos la cancelación de F6 no
  mata a `uv`/`python`.
* **Acciones del menú principal:** 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit.
* **Subcomando canónico `remove`.** `uninstall` (el único que existe hoy, `main.rs:44`) y
  `desinstall` (etiqueta histórica de H5; **nunca fue subcomando**) quedan como alias deprecados con
  aviso visible.
* **Ctrl+C por alcance:** durante un **prompt abierto** ⇒ aborta ya con exit **41** y **SIN rollback**
  (nada escrito); durante una **fase que escribe o descarga** (F3-F7, gate, swap, remove) ⇒ token
  compartido + rollback, y **el rollback NO es cancelable** (V-18). **No hay botón Cancel ni tecla
  dedicada de abortar**: SIGINT es el único disparador de cancelación; `Esc` conserva su papel de
  navegación/salida de menú según pantalla (D-011) y `↑/↓/Tab/Enter` siguen moviendo la selección.

```mermaid
flowchart TD
    SIG["SIGINT (Ctrl+C)"] --> SCOPE{"¿prompt abierto<br/>o fase que escribe?"}
    SCOPE -->|"prompt: select · input · confirm"| ABORT["abort inmediato<br/>exit 41 · sin rollback"]
    SCOPE -->|"fase F3-F7, gate, swap, remove"| TOK["CancelToken compartido<br/>+ kill_group del hijo"]
    TOK --> RB["Rollback V-18<br/>backup + journal"]
    RB --> VERIFY["verifica sin restos"]
    VERIFY --> HOME["menú principal (V-01…V-04)"]
    RB -.->|"no cancelable por construcción"| RB

    classDef danger fill:#fee2e2,stroke:#dc2626,color:#7f1d1d
    classDef ok fill:#dcfce7,stroke:#16a34a,color:#14532d
    class ABORT,TOK danger
    class VERIFY,HOME ok
```

### 4.2 Consecuencias sobre el puerto `Ui`

| Elemento | Destino | Dónde vive hoy |
| --- | --- | --- |
| `select` · `input` · `input_secret` · `panel` · `menu` · `run_cancellable` · `run_stages` · `ProgressSpec` · `Progress` | **SOBREVIVEN** (firma intacta) | `ports/ui.rs:32-99,321-362` |
| `wait_key` | **MUERE** (2 call sites) | `ports/ui.rs:363` · `cli/home.rs:125` y `:335` · impl en `adapters/ui.rs:156` |
| `DialogKey` · `Dialog` · `DialogOutcome` · `DialogHandle` | **MUEREN** (handshake Condvar ≈120 líneas) | `ports/ui.rs:106` · `:123` · `:153` · `:171-292` |
| `ACTIVE_DIALOG` (+ `set_active_dialog`/`active_dialog`/`has_active_dialog`) | **MUERE** | `ports/ui.rs:298-316` |
| `ACTIVE_PROGRESS` (+ `set_active_progress`/`advance_active_stage`/`has_active_progress`) | **SE REDUCE** a contador de etapas: lo llama quien no tiene el `Progress` a mano (`application/maintenance.rs:302`) | `ports/ui.rs:80-100` |
| `adapters/ui_ratatui.rs` (493 líneas) · `adapters/ui_selection.rs` (405) | **MUEREN — 898 líneas** | `wc -l` medido 2026-12-01 |
| `ports/ui.rs` (364) + `adapters/ui.rs` (468) | **SE REESCRIBEN — 832 líneas** | `wc -l` medido 2026-12-01 |

### 4.3 Brecha de gate que este ADR exige cerrar

`tests/int_architecture.rs` **no** protege la nueva frontera: `application_has_no_infra_imports`
(`:173`) veta por nombre `use crate::archive`, `use crate::fetch`, `use ureq`, `use tar`, `use zip`,
`use flate2` (`:186-192`) y **no lista `dialoguer`, `ratatui` ni `indicatif`**. Consecuencia: hoy el
`application/` podría importar el motor de consola sin que ningún gate lo note. **Este ADR exige**,
como parte de su aceptación, extender `FORBIDDEN` con los crates de interfaz (`dialoguer`,
`ratatui`, `crossterm`, `indicatif`) y con `use crate::ui_ratatui`/`use crate::ui_selection`, para
que la frontera la defienda la herramienta y no la memoria del revisor. Sin esa extensión el ADR no
pasa de *Proposed*.

### 4.4 Confirmation — presupuesto de 7 tajadas verticales (Phase 6.12)

Decidido por el dueño el 2026-12-01: **7 tajadas**, cada una demoable y probada por separado; ningún
criterio de este lote exige dos fases para verse. Las tajadas 1-4 pertenecen a este ADR; las 5-7 las
sostienen
[ADR-020](adr-020-catalogo-embedders-sin-default.md) y
[ADR-021](adr-021-config-tepochcalli-toml.md) y se listan aquí para que el presupuesto sea único.

| # | Tajada (capacidad visible) | Prueba de aceptación |
| --- | --- | --- |
| 1 | El menú V-01…V-04 se responde en consola con `dialoguer` (↑/↓/Tab/Enter, sin pantalla alternativa) | `e2e_install_tty` reescrito bajo PTY: el menú aparece, la flecha selecciona, `grep -rn "Clear\|EnterAlternateScreen" src` vacío |
| 2 | Cero referencias a `ratatui`/`crossterm` **fuera de `Cargo.toml`**; `wait_key`/`DialogKey`/`Dialog`/`Notice`/`Clear` fuera de `src/` | gate `FORBIDDEN` de `tests/int_architecture.rs:186-192` extendido a los crates de interfaz y probado **RED→GREEN** (un `use dialoguer`/`use ratatui` en `application/` lo pone rojo) |
| 3 | V-13/V-15/V-16/V-18 muestran barra, spinner y ETA con `indicatif` sin robarle el TTY al prompt | `int_ui_progress`/`e2e_progress_no_tty` reescritos: cero `wait_key`, la barra avanza mientras el hijo escribe a `stderr` |
| 4 | Ctrl+C por alcance: prompt ⇒ exit **41** sin rollback; fase ⇒ rollback V-18 **no cancelable** | `int_cancel_compartido`/`int_cancel_scopes`/`int_gate_cancel` reescritos: assert de salida y de «sin restos» |
| 5 | El paso embedder pregunta el modelo (sin default) y exige `revision` SHA de 40 hex | `int_embedder_menu` reescrito + `just test-engine`: `revision` no-SHA rechazado antes de tocar red (ADR-020) |
| 6 | La descarga informa total real desde `dry_run` y un `custom_code` se deniega por omisión con advertencia y confirmación | test del gate sobre un repo fixture con `auto_map`: en interactivo, sin confirmación no carga y con ella queda constancia en el toml; en `--non-interactive`, salida tipada de la banda 43-45 y cero escritos (ADR-020 §4.4) |
| 7 | `tepochcalli remove` canónico (alias con aviso) y `.tepochcalli/tepochcalli.toml` respaldado y negado a los agentes | `e2e_maintenance`/`test_payload_permissions` reescritos + verificador de la rueda (ausente el real, presente el `.example`) (ADR-021) |

* **Cuándo se borran los crates (cerrado por el dueño el 2026-12-01):** el borrado físico de
  `ratatui 0.30`/`crossterm 0.29` en `crates/tepochcalli/Cargo.toml:21,23` ocurre en la **tajada S7** del
  plan Phase 6.12 aprobado el 2026-12-01, y estrena la primera release construida desde un árbol que
  incluya S7 — target declarado **`0.1.0-beta.7`**. Si la fase cruza betas, el commit de retiro nombra la
  versión real. La tajada 2 deja el crate **sin referencias** fuera de `Cargo.toml`, que es lo que se
  puede probar sin tocar la lista de dependencias.
* **Dónde corre el gate completo:** `just ci` (suite larga, 20:58-45m49s) se corre **al cierre de la
  fase**, no por tajada (regla del dueño 2026-11-23; CONTRIBUTING §5). Por tajada basta su receta
  componentea (`just rust-ci`, `just test-file <patrón>`).
* **Enmienda interna de este ADR (no reescritura de un ADR *Accepted*):** la redacción inicial de la
  tajada 2 pedía «`just ci` verde sin los dos crates» dentro de la propia tajada. Queda corregida arriba:
  el criterio es la ausencia de referencias + el gate `FORBIDDEN` en RED→GREEN, y el borrado del crate se
  aplaza a S7. El cambio es de este documento *Accepted 2026-12-01*, no de ADR-014/015/016.
* **Reescritura de tests UI:** 77 tests en los 12 targets del inventario quedan reescritos o retirados
  (recuento real `grep -c '#\[test\]'`, 2026-12-01): `int_ui_screen_ownership` (10), `int_ui_progress`
  (7), `int_ui_layout` (6), `int_ui_menu` (8), `int_progress_spec` (6), `int_failure_frame_contract` (4),
  `e2e_install_tty` (3), `e2e_progress_no_tty` (1), `int_cancel_compartido` (8), `int_cancel_scopes` (6),
  `int_embedder_menu` (16), `int_gate_cancel` (2). Sobreviven sin cambio los ~45 tests agnósticos de
  render (estimación del inventario; el recuento exacto lo cierra `just rust-test`).
* **Otros criterios medibles:** cero referencias a `ratatui`/`crossterm` fuera de `Cargo.toml`; el log del
  wizard sigue fuera del vault; salida del binario intacta en los 16 códigos de `domain/error.rs:89-111`.

### 4.5 Nomenclatura de la acción roja — `remove` canónico y dos alias deprecados

Decidido por el dueño el 2026-12-01. **Es trabajo nuevo, no renombrado:** hoy solo existe `uninstall`.

| argv | Estado hoy | Destino |
| --- | --- | --- |
| `tepochcalli remove` | inexistente | **canónico desde `0.1.0-beta.7`**: menú, docs y errores dicen **Remove** |
| `tepochcalli uninstall` | el único real (`main.rs:44`, `FlagSpec` `UNINSTALL_SPEC` en `cli/commands.rs:38-43`) | alias deprecado toda la serie `0.1.0-beta.x`, con aviso que nombra `remove` y `0.1.0`; el argv cae en `0.1.0` estable |
| `desinstall` | **nunca fue argv**: solo etiqueta de H5 en docs y en los textos del wizard | alias deprecado con el mismo aviso y la misma caducidad |

* **Caducidad (decidido por el dueño el 2026-12-01):** `remove` es canónico **desde `0.1.0-beta.7`**;
  `uninstall` y `desinstall` siguen aceptándose con aviso de deprecación visible durante **toda la serie
  `0.1.0-beta.x`**, y el retiro real del argv cae en **`0.1.0` estable**. La justificación queda registrada:
  la regla one-version del repo (binario y payload comparten semver, §Versionado de
  spec-installer-wizard) y que **nunca existió un release con `desinstall` en argv** — era solo la etiqueta
  H5 del menú —, así que los alias no pueden caducar antes de la versión estable.
* El aviso de deprecación nombra el subcomando canónico y la versión de retiro (`0.1.0`).
* Reetiquetado asociado (fase de implementación, sin nombrar tests aquí): 10 líneas en 5 ficheros de
  `crates/tepochcalli/tests` mencionan `desinstall` y 61 líneas mencionan `uninstall`; en `src/` hay
  además 6 textos de panel/log con `Desinstall` (recuento `grep`, 2026-12-01). El inventario que recibió
  este lote hablaba de ~24 asserts con `desinstall`: medido, son 10 líneas (16 contando `src/`).

### 4.6 Límites aceptados del contrato de render

* Sin botones, la razón de una opción deshabilitada es texto: depende de que el usuario lea la línea.
* Sin pantalla, no hay región propia para banner/log: la salida del hijo (`uv`, `python`) se imprime
  interleada con el progreso — aceptado a cambio de un solo dueño del terminal.
* El ETA de descarga sigue sin ser promesa: `indicatif` pinta el total de `dry_run`, pero la velocidad
  real es la del host (mediana de rollback declarada: 15,0 s sobre 101.505 entradas, §Enmienda 2026-11-27
  de spec-installer-wizard).

## 5. Pros and Cons of the Options

### Option A — `dialoguer 0.12` + `indicatif` (elegida)

* ✅ **Pros:** `dialoguer` ya es la ruta no-TTY y ya está pineada; un solo dueño del terminal; el
  puerto `Ui` se queda sin vocabulario de teclas; el scroll conserva lo impreso (auditable en QA).
* ⚠️ **Cons:** dependencia nueva `indicatif` — **autorizada por el dueño el 2026-12-01** como enmienda
  del permiso de [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3; sin layout de tres zonas ni botones
  deshabilitados «reales» — la razón del bloqueo se imprime como texto.
* ⚖️ **Neutral:** 832 líneas reescritas y 898 muriendo; ~77 tests UI reescritos.

### Option B — `inquire` todo-en-uno

* ✅ **Pros:** una sola librería; buen aspecto de menú con búsqueda.
* ⚠️ **Cons:** reescritura total de la ruta no-TTY que hoy funciona; segundo ecosistema de prompts
  junto a `dialoguer` durante la migración; no resuelve el repintado del spinner con subprocesos.
* ⚖️ **Neutral:** viola R1 (no añadir dependencia si la capacidad ya existe en el grafo).

### Option C — stdout puro sin flechas

* ✅ **Pros:** cero dependencias; control total del formato.
* ⚠️ **Cons:** hay que reimplementar cursor de menú, preselección y eco oculto del secreto (V-05,
  V-12); reintroduce el bug de leer la línea equivoca cuando un hijo comparte el stdin.
* ⚖️ **Neutral:** el más barato en líneas de producción y el más caro en tests propios.

### Option D — mantener `ratatui` sin alternate screen

* ✅ **Pros:** conserva el layout y los badges que ya están escritos; cero dependencia nueva.
* ⚠️ **Cons:** deja el watcher, el loop de eventos y la cola de teclas —es decir, deja el dueño del
  problema de B2— para quitar solo el `EnterAlternateScreen`; el repintado en pantalla principal
  borra el historial del usuario.
* ⚖️ **Neutral:** «última oportunidad» ya la tuvo (fix04 → fix05 → ronda beta.6).

## 6. Consequences

* ✅ **Positives:** la clase de bug B2 («pregunta bloqueada tras Cancel») **deja de ser posible por
  construcción**: no hay pantalla ni diálogo activo que sobreviva a un `Cancel`; el prompt de
  `dialoguer` devuelve y ya no hay segundo dibujante que lo tape. El puerto `Ui` vuelve a ser
  vocabulario de caso de uso. Logs y scroll coinciden: lo que el usuario vio es lo que hay en el
  terminal.
* ⚠️ **Negatives / Risks:** **SIGINT es el único disparador de cancelación** (no hay botón Cancel; `Esc`
  sigue siendo navegación/salida según pantalla, D-011), así que el contrato de V-18 «el rollback no es
  cancelable» recae todo en el handler de `SigintGuard`; sin botones, la razón de un botón
  deshabilitado es texto y puede pasar desapercibida; el progreso de descarga real depende de
  `indicatif` y del hook `tqdm_class` del flow ([ADR-020](adr-020-catalogo-embedders-sin-default.md)).
  El retiro de `ratatui`/`crossterm` rompe cualquier test que dependa del PTY con frame
  (`e2e_install_tty`).
* ⚖️ **Paradigm shifts:** el wizard deja de ser «una app dentro de la terminal» y vuelve a ser un
  programa de línea de comandos; la documentación de UX del vault pasa de describir zonas de pantalla
  a describir bloques impresos (spec-installer-wizard §Enmienda 2026-12-01); BACKLOG §4 y las V-01…V-18
  se re-numeran por otro agente con el mismo vocabulario.

## 7. Related Decisions

* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — **reemplaza su decisión de interfaz**
  (§6 `:168-169`); su decisión de `device` sigue vigente. Sin re-editar.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) §4.3 — **enmendado por el dueño el 2026-12-01**: el permiso
  de dependencia que ese ADR dio el 2026-11-19 a `ratatui`/`crossterm` pasa a cubrir `indicatif` y autoriza
  el retiro de aquellas. Se enlaza; ADR-014 no se re-edita.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — intacto: R-offline-2 sigue exigiendo
  cancelación con limpieza de parciales; lo que cambia es el disparador (SIGINT) y el hecho de que el
  rollback no sea cancelable (V-18).
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — hermana del lote: el progreso de descarga que
  pinta `indicatif` sale del hook `tqdm_class` del flow.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — hermana del lote: las pantallas V-12/V-13 nombran la
  ruta nueva de la config.

## 8. Compliance and Review

* **Success metrics:** las 7 tajadas de §4.4 demoables cada una por separado; cero incidencias de la
  clase B1/B2 en la ronda QA del wizard CLI; `grep -rn "Clear\|EnterAlternateScreen\|wait_key"
  crates/tepochcalli/src` vacío; `int_architecture.rs` rojo si alguien importa un crate de interfaz
  desde `application/`; `just ci` verde con las 898 líneas fuera.
* **Next review date:** 2027-03-01
* **Revisit triggers:** si vuelve a exigirse una interfaz con zonas (p. ej. comparación de dos
  embedders lado a lado) ⇒ ADR nuevo que reemplace este; si `dialoguer`/`indicatif` quedan sin
  mantenimiento o rompen con Windows ⇒ reabrir Option B; si el dueño **revoca** el visto bueno de
  `indicatif` (2026-12-01) ⇒ Option C con contador textual de etapas.

## Impacto verificado (2026-12-01)

| ruta:línea | qué hace | destino |
| --- | --- | --- |
| `crates/tepochcalli/Cargo.toml:21,23` | declara `crossterm = "0.29"` y `ratatui = "0.30"` | **en retiro**: sin referencias desde la tajada 2; borrado físico en **S7**, estrena `0.1.0-beta.7` |
| `crates/tepochcalli/Cargo.toml:22` | `dialoguer = "0.12"` (dependencia directa ya usada por la ruta no-TTY) | se queda como motor de consola |
| `crates/tepochcalli/Cargo.toml` | `indicatif` ausente | **NUEVA — autorizada por el dueño el 2026-12-01** (enmienda de ADR-014 §4.3) |
| `crates/tepochcalli/Cargo.toml` (`libc`, `signal-hook`) | sostienen `SigintGuard` y `kill_group` | **SE QUEDAN** |
| `crates/tepochcalli/src/adapters/ui.rs:9,125,134,149` | `std::io::IsTerminal` y los tres `if` que bifurcan TUI/ruta en línea | los `if` mueren; la sonda sobrevive |
| `crates/tepochcalli/src/adapters/ui.rs:58,79,99,165-178` | `dialoguer::Select`/`Input`/`Password` y `line_menu` | ruta canónica del wizard CLI |
| `crates/tepochcalli/src/adapters/ui.rs:156` | `fn wait_key` que delega en `ui_ratatui::wait_any_key` | muere |
| `crates/tepochcalli/src/adapters/ui_ratatui.rs` (493) | watcher, alternate screen, `Clear` en `:170`, `ClearDialogOnDrop` `:388-390` | muere entero |
| `crates/tepochcalli/src/adapters/ui_selection.rs` (405) | diálogo de selección sobre `ratatui` | muere entero |
| `crates/tepochcalli/src/ports/ui.rs:321-364` | trait `Ui` con `wait_key` en `:363` | se reescribe sin vocabulario de teclas |
| `crates/tepochcalli/src/ports/ui.rs:106,123,153,171-292,298-316` | `DialogKey`/`Dialog`/`DialogOutcome`/`DialogHandle`/`ACTIVE_DIALOG` | mueren |
| `crates/tepochcalli/src/ports/ui.rs:80-100` | `ACTIVE_PROGRESS` y sus tres helpers | se reduce a contador de etapas |
| `crates/tepochcalli/src/cli/home.rs:125,335` | los 2 call sites de `wait_key` (el segundo en tests del módulo) | mueren |
| `crates/tepochcalli/src/main.rs:44` | subcomando `uninstall` (dispatch a `run_uninstall_cmd`) | sigue funcionando como alias deprecado hasta `0.1.0`; nace `remove` canónico en `0.1.0-beta.7` |
| `crates/tepochcalli/src/cli/commands.rs:38-43` | `UNINSTALL_SPEC: FlagSpec` (`prefix`/`help_command` = `uninstall`) | spec gemela `remove` + aviso de deprecación en el alias |
| `crates/tepochcalli/src/domain/error.rs:89-111` | matriz de exit codes 10-46 | **INTACTA** |
| `crates/tepochcalli/src/adapters/std_proc.rs:29-58,103,124-131` | `SigintGuard`, `process_group(0)`, `kill_group` | **INTACTOS** (sostienen el rollback V-18) |
| `crates/tepochcalli/tests/int_architecture.rs:173,186-192` | `application_has_no_infra_imports` y su `FORBIDDEN` | **se extiende** con los crates de interfaz |
| `crates/tepochcalli/tests/{int_ui_screen_ownership,int_ui_progress,int_ui_layout,int_ui_menu,int_progress_spec,int_failure_frame_contract,int_cancel_compartido,int_cancel_scopes,int_embedder_menu,int_gate_cancel,e2e_install_tty,e2e_progress_no_tty}.rs` | 77 tests de UI/progreso/cancelación | reescritos o retirados |

## Preguntas abiertas

Resuelto por el dueño el 2026-12-01 y ya integrado como decisión (no abierto aquí): la autorización de
`indicatif` con retiro de `ratatui`/`crossterm` y su **plazo** (borrado físico en S7, estrena
`0.1.0-beta.7`, §4.4); la nomenclatura `remove` con los dos alias deprecados **y su caducidad**
(`0.1.0-beta.7` canónico, retiro del argv en `0.1.0` estable, §4.5); y el presupuesto de **7 tajadas**
para Phase 6.12 (§4.4). Sigue pendiente:

1. **Recuento de tests agnósticos:** ~45 es estimación del inventario; lo cierra `just rust-test` en la
   tajada 1 (el recuento de los 77 reescritos sí está medido, §4.4).
2. **Ruta del panel/log del alias:** si el aviso de deprecación se imprime en `stdout` (usable en
   tuberías) o en `stderr` (visible sin contaminar la salida), que es lo que fija el test de `--help`.
3. **Versión real del retiro si la fase cruza betas:** §4.4 declara `0.1.0-beta.7` como target; si S7
   entra después de otra beta, el commit de borrado debe renombrar la versión (y con él, este ADR).

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — orden del dueño, registrada en C4.5 (Phase 6.12) y en
[CHANGELOG.md](../../CHANGELOG.md). **Prevalece sobre §4.4 (fila 4), §4.5, §4.6 y sobre el mermaid de §4.1** en
cuanto digan «rollback no cancelable»: los pasajes `:61`, `:113`, `:125`, `:169`, `:268` y `:288` se
conservan como historial y no se reescriben. Sin código, tag, Release ni PyPI en este lote.

### V-18 — aviso y salida forzada durante la compensación

* Antes de `rollback_install` se imprime
  `install: no cierres la terminal durante la compensación (V-18)`.
* Un **segundo SIGINT/Esc** permite ya la **salida forzada**
  (`register_conditional_shutdown(SIGINT, 130, …)`; `EXIT=130` demostrado). Esa salida **puede dejar
  restos**: se disuade, no se impide (riesgo aceptado por el dueño).
* La verificación «sin restos» y `elapsed_ms ≤15 s` aplican **solo a la compensación completada**
  (**630 ms medidos**). Evidencia: `docs/diagnosis/c4-cancel-pty-demo.md` y el test invertido
  `rollback_permite_salida_forzada_tras_el_aviso`.

### V-05 — confirmación sin rollback

* V-05 es la **confirmación anterior a ejecutar una tarea**. Salir de esa pantalla **no hace nada**:
  exit **41**, **sin rollback** y con el vault **byte-idéntico**.
* La selección de embedder dentro de `run_stages` es **V-10/V-11**, no V-05: V-05 no elige modelo.

## Enmienda 2026-12-04 (Accepted)

**Status: Accepted 2026-12-04** — orden del dueño tras probar la rueda `0.1.0-beta.7` (publicada):
vio las pantallas V-* acumuladas como un log. Registrada en [CHANGELOG.md](../../CHANGELOG.md) y en
`docs/backlog/wizard-cli-flujo-consola.md` §Reglas transversales. **Prevalece sobre §2 y §4.1**
(«sin alternate screen, sin `Clear`, sin repintado», «bloques secuenciales con scroll natural»,
«lo anterior queda en el historial del terminal») y sobre la consecuencia de §5 «el scroll conserva
lo impreso»: esos pasajes se conservan como historial del texto *Accepted 2026-12-01*, no se
reescriben. Sin cambio de canal, de contrato MCP ni de D1-D8.

### Limpieza entre pantallas V-*

* Cada transición V-* borra la pantalla anterior **antes** de pintar la siguiente en la **misma
  terminal**: secuencia `\x1b[H\x1b[2J\x1b[3J` (home + pantalla + scrollback) emitida por
  `adapters/ui_screen.rs::clear_screen` y compartida con las vistas de operación V-06/V-09/V-13/
  V-15/V-16 (`adapters/ui_progress.rs`). No hay alternate-screen ni repintado por watcher.
* **No-op en pipe o con `NO_COLOR`** (`stdout.is_terminal() && stderr.is_terminal()` sin `NO_COLOR`):
  la salida redirectada sigue siendo texto plano y parseable, sin secuencias de control.
* **Por qué:** con la regla derivada del pegado del 2026-12-01 cada pantalla se sumaba al buffer y
  el dueño percibía el diálogo como un log; el wizard debe mostrar solo la pantalla vigente. El
  bloque común (cabecera, separador, ayuda, `📂` y pie) y el selector `->` pasan a ser visibles en
  cada pantalla, incluidas V-01/V-05 y V-18.
* **Código ya entregado** en la rama `fix/tui-issues`: `df0a502` (limpieza y bloque común en
  V-01/V-05), `3da5616` (V-11/V-12 antes de V-05), `c5833a8` (V-07…V-17 y grafo), `6ece9eb`
  (el menú recorre el grafo), `81a522c` (V-18 limpia) y `198a3f8` (V-18 compensada vuelve al menú).
  Esta enmienda es solo documental: no publica nada, no crea tag ni GitHub Release.

## Enmienda 2026-12-04 (2) (Accepted) — interfaz en inglés y Esc en prompts

**Status: Accepted 2026-12-04** — orden del dueño tras probar la rueda `0.1.0b8`, registrada en
[CHANGELOG.md](../../CHANGELOG.md) y en `docs/backlog/wizard-cli-flujo-consola.md` §Reglas transversales.
**Prevalece sobre §4.1 y §6** donde nombran el idioma de la interfaz y el mecanismo «backup +
journal»: los pasajes se conservan como historial del texto *Accepted 2026-12-01*. Sin cambio de
canal, de contrato MCP ni de D1-D8.

### Interfaz en inglés

* **Todo lo visible al usuario se escribe en inglés:** pantallas V-01…V-18, menús, prompts,
  confirmaciones, barras y mensajes de progreso, errores y `--help`. Incluye los textos de los
  subcomandos `install`/`update`/`remove`/`config embedder`.
* **La documentación del repo sigue en español** (specs, ADRs, docs, BACKLOG); las citas de UI en
  español de `docs/backlog/wizard-cli-flujo-consola.md` son **glosa del requisito**, no literales.
* El idioma no altera códigos de salida, contrato MCP ni nombres de tools.

### Esc en cajas de texto

* **`Esc` en una caja de texto** (`input` de ID de modelo en V-11, `secret` de API key en V-12)
  **vuelve al menú principal** y **no cancela la instalación**; no hay escrituras.
* **`Ctrl+C` sigue siendo la cancelación global** con la semántica de §4.1 (prompt ⇒ exit **41**
  sin rollback; fase que escribe/descarga ⇒ rollback V-18). En menús y vistas de operación `Esc`
  conserva su papel por pantalla (navegación o V-18).
* El mecanismo de rollback que este ADR nombra como «backup + journal» (§4.1 mermaid, §6) queda
  superado por [ADR-022](adr-022-instalacion-staging-atomico.md) (staging atómico); el disparador
  SIGINT y el exit 41 no cambian.

## Enmienda de reemplazo (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — FTR del dueño concedido el 2026-12-07 (registro D-014/D-020 en
`docs/backlog/wizard-etapas-instalacion.md`). Prevalece sobre toda mención a las **fases F1–F8** del
flujo de instalación: el contrato vivo pasa a **etapas por operación** (I1–I5, U1–U5, C1–C3, D1–D3,
R1–R4) con literales de UI en inglés, y entra **V-19 «Gestión de dependencias»** como puerta del
venv; la norma visual canónica es `docs/backlog/wizard-cli-vistas.md` (V-01…V-19). El disparador
SIGINT, el exit **41** y el rol de V-18 se **refrendan**, con dos precisiones nuevas: en Install,
V-18 **conserva el snapshot completo** del modelo de la corrida (excepción escrita a R-offline-3), y
en Remove V-18 **no promete restore** (el menú ofrece «Finish removal» con el staging pendiente).
Decisiones de fondo: [ADR-023](adr-023-instalacion-por-etapas.md) y
[ADR-024](adr-024-update-backup-merge.md). Este texto Accepted no se re-edita.

---
*Formato: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
