# Diagnosis: Regresiones del wizard beta.4 — F6, cancelación y detección

**Issue:** local (14 observaciones de QA empírico del dueño, 2026-11-27) — sin issue remoto
**Date:** 2026-11-27
**Severity:** critical
**Status:** diagnosed

---

## Summary

El reporte empírico del wizard `0.1.0-beta.4` en TTY real (`uvx tepochcalli`) concentra 14
observaciones en tres mecanismos distintos: (1) F6 agota el plazo de 300 s durante la descarga
del modelo y la causa real se aplana a `install phase failed (compensated)`, degradando a
`provider = "none"`; (2) la cancelación se registra pero no es cooperativa ni visible: el watcher
se retira, los tokens de F3/F4/F5/F7 son nuevos, el refresh no recibe token, Ctrl+C no llega como
señal en modo raw y el rollback secuencial tarda minutos; (3) regresiones de UI y de detección
(banner duplicado, ETA que solo se reescribe al redimensionar, teclas `k`/`j`, panel de Change
Embedder que exige Enter, y pérdida de la señal de instalación al borrar `.tepochcalli/` tras
cancelar). El alcance acordado son **dos fases, todo dentro de beta.5**: Fase A de fiabilidad y
Fase B de UI/detección. No hay ADR nuevo: D1-D8 intactas y la semántica de detección se conserva;
solo se hace visible el rollback. Este fichero es el primer registro versionado del texto del
dueño, que hasta ahora no estaba en el repo.

**Evidencia y límites.** Las 14 observaciones son transcripción del reporte del dueño (PTY real,
beta.4). Las cadenas `file:line` y las explicaciones de render son **inferidas de código estático
en lectura, no reproducidas en una nueva PTY**. Las duraciones de borrado (~4 m 21 s, 101.413
entradas) son **estimaciones heredadas de [fix03](fix03-desinstall-lento-por-venv.md), no
mediciones nuevas**; los 2–5 min de salida al cancelar y el >25 min de espera son reporte del dueño.
Los atimes del import y el tamaño del blob `*.incomplete` (410.529.792 B) son evidencia aportada
por el dueño, no re-mezclada aquí. No se afirma ningún porcentaje de descarga: el modelo lo
descarga el flow Python (ADR-005).

<!-- markdownlint-disable MD029 -- la numeración 1..14 es la del reporte del dueño, no ordinal -->

## Symptoms

Numeración del dueño, agrupada por mecanismo. Los literales marcados «texto del dueño» se
conservan verbatim.

### Grupo 1 — Menú H5, banner y detección (1, 2, 10, 14)

1. **Banner duplicado.** «Tepochcalli 0.1.0-beta.4 · directorio listo para instalar · embedder:
   sin configurar [espacios] directorio listo para instalar». El aviso aparece dos veces: una
   dentro del header y otra en la zona central.

2. **Falta la línea `📂 - [Directorio]`** en la parte inferior del TUI: el menú no muestra la ruta
   del vault que está gestionando.

10. **Tras reinstallar en** `/mnt/HDDFish/Documents/Programacion/PROYECTOS/test`, el menú H5
    muestra el banner «instalada: 0.1.0-beta.4 · embedder: local (.tepochcalli/models/)» pero
    **muestra un directorio que el dueño dice que no es correcto**. No se indica cuál sería el
    esperado: queda registrado como observación, no como diagnóstico cerrado.

14. **Texto del dueño:** «`uvx tepochcalli` ya no detecta el proyecto: "directorio listo para
    instalar", Update/Change Embedder/Desinstall dicen "no hay instalación aún"». El dueño
    confirmó que **el tercer estado vino de cancelar, NO de Desinstall**: es una consecuencia de
    la compensación, no una ejecución de H8.

### Grupo 2 — Progreso y teclado (3, 4, 5)

3. **ETA mezclado con la versión de uv**, leído como `(x86_61-45know-linux-gnu)` donde «1-45»
    quería ser «1:45». Solo se corrige al redimensionar: aparece entonces «transcurrido 16:11».
    Cronómetro y ETA comparten celda hasta que un resize fuerza el repintado.

4. **Mensaje redundante** «Progreso por etapas: el 100 % significa trabajo terminado.». El dueño
    pide en su lugar `🔽 [modelo] - Huggingface:[ID] - [%]` — modelo, ID de HuggingFace y estado
    real, **sin porcentaje inventado** (decisión 2).

5. **Teclas `k`/`j` innecesarias** en la navegación: el dueño prefiere `w`/`s` o simplemente
    quitarlas.

### Grupo 3 — F6 e instalación (6, 7, 9)

6. **Texto del dueño (crítico):** «install failed (F6) / cause: install: phase F6 failed (install
    phase failed (compensated)) / retry: tepochcalli install --resume / log:
    .../install-1795679011.log». Toda la causa real queda reducida a «install phase failed
    (compensated)».

7. **No se puede cerrar al instante al cancelar**: tarda 2–5 min en F6. El panel sigue en la
    pantalla mientras el rollback se ejecuta sin progreso visible.

9. **Cancelación por impaciencia**: el dueño canceló porque transcurrió >25 min en la pantalla,
    sin que el progreso mostrara trabajo real.

### Grupo 4 — Swap / Change Embedder (8, 11, 12, 13)

11. **Texto del dueño (crítico):** Change Embedder no pasa del panel «Estado actual del embedder /
    model: (sin configurar) / dims: (sin dato) / ficheros en db/: 0 / tamaño de db: 0 bytes /
    rag_status: {"state":"degraded","mode":"none"}» con la leyenda «↑/↓/k/j/Tab = mover · Enter =
    elegir · Esc = salir». La leyenda invita a elegir, pero el panel solo se cierra con Enter:
    no hay forma de avanzar al menú D7.1 desde esa pantalla.

12. **Cancelación del swap a los 4 min**: «Tepochcalli · Cambiando embedder (swap D8.4) / 0/6 ·
    0% / transcurrido 04:02». El contador no avanza porque el primer hito depende de un panel que
    nadie cierra (véase 11).

13. **Salida forzada**: tardó >5 min en salir; el dueño cerró la terminal a la fuerza y tuvo que
    reiniciar la PC (ni kill al proceso `uv`). De ahí deriva la observación 14.

8. **Según numeración del dueño:** el error de cancelación aparece también en la pantalla de
   swap (misma raíz que 7, con `0/6` en lugar de los hitos de install).

<!-- markdownlint-enable MD029 -->

## Root Cause

### Causa 1 — F6: el plazo de 300 s mata la descarga y se pierde la causa

> ¿Por qué falla F6? → `GATE_TIMEOUT = 300 s`
> (`crates/tepochcalli/src/application/flow_cli.rs:26`) cubre **imports + descarga**; el refresh,
> en cambio, tiene 900 s (`:27`). En el montaje fuseblk/NTFS-3G los imports comen ~250 s
> (atimes: `sentence_transformers/__init__.py` 01:38:31.99 → `hf_xet/__init__.py` 01:42:42.26) y
> el blob `*.incomplete` llegó a 410.529.792 B de ~470 MB. A los 300 s exactos,
> `crates/tepochcalli/src/adapters/std_proc.rs:217-224` hace `kill` + `wait` **sin leer
> stdout/stderr**.
>
> ¿Por qué el panel dice solo «compensated»? → `flow_cli.rs:69-71` convierte cualquier
> `status != 0` en `PhaseFailed` sin consultar `out.stderr`; `cli/install.rs:459` toma
> `take_gate_cause().unwrap_or_else(err.into())`, que aplana a «install phase failed
> (compensated)»; `application/embedder_config.rs:63-69,133-135` escribe
    `provider = "none"` como compensación de salida 5. El usuario ve una instalación «hecha» con
    RAG degradado y un log sin contexto.
>
> ¿Por qué no es un problema de red o de revisión? → **descartadas**: URL/token/revisión
> (`src/config/presets.toml:4,7` coincide con
> `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:74`; la caché resolvió
> `e8f8c211…`); disco (207 G libres); cancelación por token (el log diría «cancelled by user»);
> SHA256 (esa ruta no verifica bytes: el SHA es solo de F3/F4). Quedaron `.model-cache-op3bu2eq/`,
> `.model-staging-mhoxuij2/` y `*.incomplete` huérfanos en
> `<vault>/.tepochcalli/models/`.

### Causa 2 — Cancelación: registrada, no cooperativa, no visible y con hijos huérfanos

> ¿Por qué tarda 2–5 min en cerrarse? → el watcher de `run_stages` hace poll de 100 ms
> (`adapters/ui_ratatui.rs:260-262`), detecta Esc/Ctrl+C (`:120-123`), llama a `cancel.cancel()`
> en `:286` y **hace `return` en `:287`**: nadie dibuja ni lee teclas hasta `:318`. Mientras,
> `work()` corre en el hilo principal (`cli/install_phases.rs:88-112`) y los tokens nuevos de
> F3/F4/F5/F7 (`install_phases.rs:215,294,317,390`) no son el compartido, así que el sistema
> de espera cooperativa (`domain/cancel.rs:16-24`, `AtomicBool`) no llega a esos subprocessos:
> `adapters/std_proc.rs:200` espera el timeout de 600 s y `application/flow_contract.rs:125-137`
> (refresh, `cancel=None`) espera 900 s.
>
> ¿Por qué Ctrl+C no la detiene? → el modo raw (`adapters/ui_ratatui.rs:220`) desactiva ISIG,
> así que Ctrl+C no se entrega como SIGINT; `signal-hook` solo está **transitivo** en
> `crates/tepochcalli/Cargo.lock:1662`, sin handler propio. Además `std_proc.rs:47` construye el
> `Command` sin `process_group(0)`: el kill alcanza solo al hijo directo y los descendientes
> heredan los pipes ⇒ `uv` huérfano (observación 13).
>
> ¿Por qué el cierre tarda minutos aunque ya se canceló? → `cli/install.rs:319-321` entra en
> `rollback_install`, que en `application/rollback.rs:173-178` usa `remove_dir_all` secuencial
> sobre todo `.tepochcalli/` cuando no existía en el snapshot; `application/installer.rs:583`
> hace lo propio con `venv/`. Con 101.413 entradas (estimación de fix03) eso es ~4 m 21 s sin
> progreso. Y si Esc ocurre en F5/F7/F8, `work()` devuelve 0 y **ni siquiera hay rollback**:
> `cli/install_phases.rs` nunca consulta `is_cancelled()` entre fases (de ahí la observación 14).

### Causa 3 — Regresiones de UI y de detección

1. **Banner duplicado, inducido por fix04.** `adapters/ui.rs:197-211` inyecta `READY_NOTICE`
   (`domain/menu.rs:84,122`) en el header y `adapters/ui_ratatui.rs:67-72` lo repinta en el
   centro. El test `crates/tepochcalli/tests/int_ui_menu.rs:83-92,145` consagra el bug con
   `contains`, que no comprueba cuántas veces aparece.
2. **ETA que solo se reescribe al resize.** `cli/install_phases.rs:302` escribe
   `uv 0.12.9 (x86_64-unknown-linux-gnu) ready` a stderr dentro de la alternate screen; el
   watcher redibuja el mismo frame, el diff está vacío y las celdas no se reescriben, dejando
   visible el texto viejo mezclado. Un resize cambia `frame.area()` y fuerza el repintado
   (`adapters/ui_selection.rs:230-243,317-334`), momento en que aparece «transcurrido 16:11».
   *Inferido de código estático; no reproducido en PTY nueva.*
3. **`k`/`j`.** `adapters/ui_ratatui.rs:381-385`, `adapters/ui_selection.rs:45-46,113-116` y
   `ports/ui.rs:105-108`. **No tocar `ui_selection.rs:49`**: allí `k`/`j` son caracteres de
   entrada de texto, no navegación.
4. **`📂` ausente.** `ports/ui.rs:15-25` no transporta ruta; `grep 📂` sobre `src/` y `tests/`
   da 0 coincidencias. La ruta ya está disponible en `application/prereqs.rs:100-107` y
   `cli/home.rs:68-73`; solo falta llevarla al render inferior.
5. **Change Embedder no avanza.** `application/swap.rs:171-172` emite un `Dialog::Notice` que
   solo se cierra con Enter (`ports/ui.rs:248-253`), con una leyenda genérica engañosa
   (`ui_selection.rs:113-116`); el menú D7.1 se pide después, en `swap.rs:341-352`. No hay gate
   que bloquee el avance: es una regresión de presentación, no una validación que impida el swap.
6. **Detección tras cancelar.** La señal única es `.tepochcalli/pyproject.toml`
   (`application/installed.rs:17-20`, `cli/home.rs:55-66`); `rollback.rs:173-178` borra todo
   `.tepochcalli/` cuando no existía en el snapshot ⇒ `installed_version() = None` ⇒ banner
   «directorio listo para instalar» y `no hay instalación aún`. Decisión del dueño: conservar la
   semántica y hacer visible un mensaje «instalación revertida tras cancelar» con la ruta
   inspeccionada, sin ADR nuevo.
7. **Versión ilegible.** `domain/menu.rs:109-110` clasifica una versión instalada no parseable
   como `Outdated` ⇒ Update queda habilitado (patrón fail-closed de Códice). No se toca en este
   diagnóstico; si se cambia, va en enmienda de spec, no en código suelto.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | Todos los usuarios de beta.4 en TTY real sobre fuseblk/NTFS-3G; subset para el ETA (solo se corrige al resize) |
| Functionality | Broken — F6 degrada sin causa visible; la cancelación no se aplica de inmediato; Change Embedder no pasa del panel |
| Data integrity | At risk para el estado del runtime — quedan `*.incomplete`/staging huérfanos y la cancelación borra `.tepochcalli/`; safe para notas, PDFs y `.obsidian/` |
| Reproducibility | Always para F6 y la cancelación en este mount; environment-specific para el ETA y el banner; el patrón de detección es determinista tras cancelar |

Daño principal: el usuario no distingue «instalación degradada», «instalación revertida» y
«sin instalación», y cierra la terminal a la fuerza, dejando procesos `uv` huérfanos. No hay
pérdida de material de investigación ni toque a `.obsidian/`.

## Environment

- **Platform:** Linux; montaje fuseblk/NTFS-3G del repo (`CARGO_TARGET_DIR` fijado bajo `/tmp/opencode/`).
- **Version:** `0.1.0-beta.4`, rama `fix/tui-issues` @ `010012e`, `git status` limpio al escribir este diagnóstico.
- **Configuration:** TTY real ⇒ full-screen ratatui 0.30 + crossterm 0.29, modo raw sin ISIG;
  `uvx tepochcalli`; vault de prueba `/mnt/HDDFish/Documents/Programacion/PROYECTOS/test`;
  embedder local `paraphrase-multilingual-MiniLM-L12-v2` con revisión `e8f8c211…`; 207 G libres.

## Proposed Solution

Alcance: **Fase A y Fase B, todo en beta.5**. Pasos, sin código. Ninguna decisión D1-D8 se
reabre; no se crea ADR.

### Fase A — fiabilidad (F6, cancelación, rollback)

1. **Subir el plazo de F6 de 300 s a 900 s**, igual que REFRESH (`flow_cli.rs:26-27`), porque el
   gate cubre imports + descarga en un filesystem lento. Separar, si se puede sin cambiar el
   contrato, el tiempo de import del tiempo de descarga para no repetir el mismo error con otro
   número.
2. **Causa tipada de timeout con contexto real**: preservar stderr del subprocess antes del kill
   en `std_proc.rs:217-224`, distinguir `Timeout` de `PhaseFailed` y propagarlo desde
   `flow_cli.rs:69-71` hasta el panel (`cli/install.rs:459`), sin aplanar a
   `install phase failed (compensated)`.
3. **Caché estable para reanudar parciales**: reutilizar `.model-cache-*` / `*.incomplete`
   existentes en `<vault>/.tepochcalli/models/` en lugar de empezar de cero; el gate ya usa
   `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` (`flow_cli.rs:49-58`). Sin staging nuevo (sería
   redundante con snapshot + journal + verify).
4. **El watcher sigue dibujando tras la cancelación**: en `ui_ratatui.rs:285-287`, sustituir el
   `return` por un estado cancelado que siga sirviendo el frame con el mensaje «Cancelación
   registrada — aplicando compensación, no cierres la terminal». El hilo principal debe ver la
   compensación avanzar, no una pantalla congelada.
5. **Propagar el token compartido** a F3/F4/F5/F7 (`install_phases.rs:215,294,317,390`) y a
   `spawn_refresh` (`flow_contract.rs:125-137`), incluidas las ramas de swap (`swap.rs:659-660`).
   Consultar `is_cancelled()` entre fases (`domain/cancel.rs:16-24`) para que Esc en F5/F7/F8 sí
   produzca rollback y no un `Ok` con el runtime a medias.
6. **SIGINT → mismo `CancelToken`** vía `signal-hook` como dependencia directa (autorizada; hoy
   solo transitiva en `Cargo.lock:1662`), con limpieza y rollback antes de salir. Mantener el
   código de salida canónico 41: no adoptar el 130 de Códice.
7. **Matar el grupo de procesos**, no solo el hijo directo: `process_group(0)` en la construcción
   del `Command` (`std_proc.rs:47`) y kill/wait del grupo, para que `uv` no quede huérfano.
8. **Reutilizar la primitiva paralela de fix03 en el rollback** de `rollback.rs:173-178` y en
   `installer.rs:583`, y **meter el rollback dentro de `work()`** para que haya progreso visible.
   Objetivo <5 s **condicionado** a que el borrado paralelo baje de ese umbral: medirlo con los
   contadores `entries_removed`/`workers_used` de fix03 antes de prometerlo.

### Fase B — UI y detección

1. **Un solo `READY_NOTICE`**: dejarlo en el header (`ui.rs:197-211`) y quitar la repintura
   central (`ui_ratatui.rs:67-72`), o invertir la decisión, pero nunca emitirlo dos veces.
   Sustituir el `contains` de `int_ui_menu.rs:83-92,145` por un recuento exacto de emisiones.
2. **Zona propia para el estado del modelo**: mostrar `🔽 [modelo] - Huggingface:[ID] - [%]`,
   donde `%` es **estado real declarado**, nunca un porcentaje estimado de bytes. Retirar el
   mensaje redundante del 100 %. La descarga la hace el flow Python (ADR-005): el wizard solo
   muestra lo que el contrato le entrega.
3. **Arreglar el ETA**: el texto de `install_phases.rs:302` no debe escribirse en la alternate
   screen; el watcher debe repintar cuando cambie el contenido, no solo cuando cambie el frame.
   Conservar la separación cronómetro/ETA en columnas (`ui_selection.rs:230-243,317-334`).
4. **Navegación**: quitar `k`/`j` de los tres puntos (`ui_ratatui.rs:381-385`,
   `ui_selection.rs:45-46,113-116`, `ports/ui.rs:105-108`) o cambiarlos por `w`/`s` según
   prefiera el dueño. **No tocar `ui_selection.rs:49`** (caracteres en inputs) y actualizar la
   leyenda compartida.
5. **Línea `📂 - [Directorio]`** en la franja inferior: propagar la ruta resuelta
   (`prereqs.rs:100-107`, `cli/home.rs:68-73`) hasta `MenuView` (`ports/ui.rs:15-25`) y
   renderizarla; el test debe comprobar que es la ruta resuelta, no un literal.
6. **Change Embedder**: que el panel de estado (`swap.rs:171-172`) tenga salida propia hacia el
   menú D7.1 (`swap.rs:341-352`) y una leyenda coherente con sus teclas reales; el `Dialog::Notice`
   de `ports/ui.rs:248-253` no debe ser un callejón sin salida. El hito 1 dejará de quedar en `0/6`.
7. **Detección visible sin cambiar semántica**: conservar `.tepochcalli/pyproject.toml` como
   señal única (`installed.rs:17-20`) y el borrado de `rollback.rs:173-178`; añadir solo el
   mensaje «instalación revertida tras cancelar» con la ruta inspeccionada cuando
   `installed_version()` sea `None` tras una cancelación. No crear `.codice-version` en la raíz
   (D2/D9.1).
8. **No tocar `domain/menu.rs:109-110` en este cambio**: si se decide alterar el fail-closed de
   versión ilegible, va en enmienda de spec y con el patrón de Códice, no por sorpresa en código.

### Fuera de alcance

No `@clack/prompts`, no exit 130, no staging propio, no porcentaje de bytes, no cambio de
semántica de detección, no ADR nuevo, no tocar `README.md`, `LICENSE`, `opencode.json` ni
`obsidian-workspace/.opencode/`. Registro de ambos fases en `docs/BACKLOG.md` §8 por el agente que
implemente el fix; este diagnóstico no lo edita.

## Workarounds

> ⚠️ **WORKAROUND** (hasta beta.5)
>
> - Ante F6: esperar a que venza el plazo y reintentar con `tepochcalli install --resume`;
>   verificar después que `rag_status` no diga `{"state":"degraded","mode":"none"}`.
> - Al cancelar: **no cerrar la terminal**; dejar que el rollback termine aunque tarde minutos.
>   Si ya se cerró, comprobar si quedó `.tepochcalli/pyproject.toml`; si no está, la instalación
>   fue revertida y hay que reinstalar. No borrar `models/` a mano: los restos `*.incomplete` se
>   reutilizarán en la Fase A.
> - Para Change Embedder: pulsar Enter en el panel de estado para llegar al menú D7.1.
> - Ruta no interactiva (`--non-interactive`) para instalaciones sin TTY: no sufre el watcher ni
>   el modo raw, aunque tampoco ofrece elección de embedder.

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-11-25 | [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md) | Corrigió el mapeo de errores del gate (`E_MODEL_INVALID` → causa real), pero no el **plazo** de 300 s ni la pérdida de stderr en el `kill` del timeout: vuelve a aparecer como «compensated» en F6 |
| 2026-11-25 | [fix03](fix03-desinstall-lento-por-venv.md) | Paralelizó el borrado en `desinstall` (`maintenance.rs`), pero la ruta de cancelación usa `rollback.rs:173-178` / `installer.rs:583`, que siguen con `remove_dir_all` secuencial: reaparece como salida lenta al cancelar |
| 2026-11-25 | [fix04](fix04-tui-f6-solapamiento-y-eta.md) | Unificó el dueño de pantalla e introdujo `READY_NOTICE` en el centro: solucionó el solapamiento de F6 pero **indujo el banner duplicado**; el watcher sigue sin repintar cuando el diff está vacío ⇒ ETA ilegible hasta el resize |

Patrón de 3+ repeticiones: el mismo síntoma «F6 falla y no dice por qué» aparece en fix02, fix04
y ahora fix05. La automatización que corresponde no es un test nuevo suelto, sino un **test de
contrato del frame de error**: toda falla de fase debe producir exactamente un panel con la causa
tipada y su contexto (análogo al test de emisión única de Códice).

## File:lines

Rutas relativas a `crates/tepochcalli/` salvo la del flow Python. Todas verificadas en lectura
sobre `010012e`; tres rutas citadas en los análisis previos difieren y se corrigen aquí:
`presets.toml` vive en `src/config/`, `prereqs.rs` en `src/application/` y `Cargo.lock` en
`crates/tepochcalli/`.

| Evidencia (`ruta:línea`) | Qué sostiene |
| --- | --- |
| `src/application/flow_cli.rs:26-28` | 300 s de gate frente a 900 s de refresh y 120 s de probe |
| `src/application/flow_cli.rs:49-58,69-71` | `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` y `PhaseFailed` sin stderr |
| `src/adapters/std_proc.rs:47,190-224` | `Command` sin `process_group`, espera y kill sin leer salida |
| `src/cli/install.rs:319-321,459` | Entrada a rollback y aplanamiento de la causa |
| `src/application/embedder_config.rs:63-69,133-135` | Compensación a `provider = "none"` |
| `src/config/presets.toml:4,7` · `flow/…/config.py:74` | `hf_id` y revisión coincidentes (descarta red/revisión) |
| `src/adapters/ui_ratatui.rs:120-123,220,260-262,285-287,312-326` | Tecla de cancelación, modo raw, poll, `return` del watcher y frame final |
| `src/domain/cancel.rs:16-24` | `CancelToken` cooperativo compartido |
| `src/cli/install_phases.rs:88-112,215,294,317,390,302` | `work()` en el hilo principal, tokens nuevos, versión de uv en stderr |
| `src/application/flow_contract.rs:125-137` | `spawn_refresh` con `cancel=None` |
| `src/application/rollback.rs:173-178` · `src/application/installer.rs:583` | Borrado secuencial en la compensación |
| `src/adapters/ui.rs:197-211` · `src/domain/menu.rs:84,122` | `READY_NOTICE` inyectado en el header |
| `src/adapters/ui_ratatui.rs:67-72` · `tests/int_ui_menu.rs:83-92,145` | Repintura central y test con `contains` |
| `src/adapters/ui_selection.rs:45-46,49,113-116,230-243,317-334` | `k`/`j`, input de texto, leyenda y columnas de ETA |
| `src/ports/ui.rs:15-25,105-108,248-253` | `MenuView` sin ruta, navegación y `Dialog::Notice` solo con Enter |
| `src/application/prereqs.rs:100-107` · `src/cli/home.rs:55-66,68-73` | Ruta resuelta y señal de detección |
| `src/application/swap.rs:171-172,341-352,659-660` | Panel inicial, menú posterior y refresh sin token |
| `src/application/installed.rs:17-20` · `src/domain/menu.rs:109-110` | `installed_version()` y versión ilegible → `Outdated` |
| `crates/tepochcalli/Cargo.lock:1662` | `signal-hook` presente solo de forma transitiva |
| Grep `📂` sobre `src/` y `tests/` | 0 coincidencias |

## References

- [Plantilla de diagnóstico](diagnosis-template.md) · [fix02](fix02-wizard-gate-modelinvalid-y-f6-silencioso.md) · [fix03](fix03-desinstall-lento-por-venv.md) · [fix04](fix04-tui-f6-solapamiento-y-eta.md)
- [spec-installer-wizard](../../specs/spec-installer-wizard.md) · [spec-embeddings](../../specs/spec-embeddings.md) · [BACKLOG](../../docs/BACKLOG.md) §8
- [ADR-005](../../docs/adr/adr-005-mcp-ports-adapters.md) · [ADR-014](../../docs/adr/adr-014-distribucion-uvx-pypi.md) · [ADR-015](../../docs/adr/adr-015-dispositivo-inferencia-wizard.md) · [ADR-017](../../docs/adr/adr-017-instalacion-filesystem-agnostica.md)
- Cinco análisis independientes previos a este fichero, todos solo lectura; ninguna fuente web nueva.

### Comparativa Códice — patrones a adoptar, no código

Códice-opencode (TS/bun) ya resolvió problemas análogos. Se adoptan **patrones**, no artefactos:

| Patrón en Códice | Analogía aquí |
| --- | --- |
| `src/cli/signalHandlers.ts:33-55` — SIGINT → cleanup best-effort → exit | Nuestro `CancelToken` compartido + rollback antes de salir (Fase A, paso 6) |
| `src/cli/versionContext.ts:18-22,34-47` — detección fail-closed | Conservar `installed.rs:17-20` y `menu.rs:109-110` salvo enmienda de spec |
| `tests/integration/use-cases/legacy-banner-single-source.test.ts:78-108` — cuenta emisiones, exactamente 1 | Sustituir los `contains` de `int_ui_menu.rs` por recuento del banner |
| `src/infrastructure/adapters/AtomicStager.ts:284-403` — intent marker con PID | Solo como referencia de trazabilidad; **no** reimplementar staging |

**No adoptar:** `@clack/prompts` (tenemos ratatui propio), `.codice-version` en la raíz (rompe
D2/D9.1), exit 130 (nuestro 41 es canónico), staging propio (duplica snapshot + journal + verify),
ni `%` de bytes (el modelo lo descarga el flow Python, ADR-005).

## Decision log

Cuatro decisiones del dueño, 2026-11-27, tomadas antes de escribir este diagnóstico:

| # | Decisión | Consecuencia en este diagnóstico |
| --- | --- | --- |
| 1 | Alcance = **dos fases**, todo en beta.5 | `Proposed Solution` se divide en Fase A (fiabilidad) y Fase B (UI/detección); no se difiere nada a beta.6 |
| 2 | Progreso HF = modelo + ID de HuggingFace + **estado real**, sin porcentaje inventado | Fase B, paso 2; se retira el mensaje redundante del 100 % y no se estima `%` de bytes |
| 3 | Autoriza declarar `signal-hook` como dependencia **directa** (ya transitiva en `Cargo.lock`) | Fase A, paso 6: SIGINT → `CancelToken` con cleanup previo, sin pedir visto bueno de dependencia |
| 4 | La detección se arregla solo haciendo visible el rollback, **sin cambiar su semántica y sin ADR nuevo** | Fase B, paso 7 y fuera de alcance: se conserva `installed.rs:17-20` y `rollback.rs:173-178`; solo mensaje visible |
| 5 | Acepta, con la ejecución de la Fase A ya cerrada, que el rollback paralelo sobre 101.505 entradas midió 12.203 / 15.285 / 15.007 ms → **mediana 15,0 s**, NO <5 s; hay mensaje visible pero sin progreso por entrada y la compensación corre fuera de `work()`. Salvedades T3/T4/T5/T6 declaradas sin maquillar | Mediana publicada en spec, BACKLOG, CHANGELOG y WORKFLOW como riesgo aceptado, no como objetivo cumplido; T3: sin sondeo de socket (conexión sin bytes aguanta hasta 60 s), sidecar SHA de F3 sin token, Windows mata solo al hijo directo y el handler de SIGINT se registra solo en `install`; T4: descarga HF real no demostrada (demo con dobles de `CommandRunner`), sin `%` de bytes; T5: compensación fuera de `work()` y sin progreso por entrada; T6: banner, `k`/`j`, `📂` y Change Embedder quedan para 6.11 |
| 6 | Tras el pase corrector de Fase 5 (`4890a04`..`6eced13`, test RED previo, `rust-ci`/`quality` verdes) quedan corregidos los tres Important (I-1 causa real del timeout, I-2 `.cache/` sin restos, I-3 SIGINT sin falso aborto) y las dos regresiones de accesibilidad (A-1/A-2 `Notice` con «Enter = continuar» y wrap a 40 columnas), más M-1 (`redact()` `hf_…`) y las claves propias de compensación | La mediana 15,0 s y T3/T4/T5/T6 siguen como riesgo aceptado; la salvedad de token visual de la enmienda 2026-11-24 queda SUPERSEDED por la enmienda 2026-11-27 de [spec-installer-wizard](../../specs/spec-installer-wizard.md); detalle en [CHANGELOG](../../CHANGELOG.md) §`0.1.0-beta.5` |

---

## Cierre beta.6 — 2026-11-30 (ronda QA parcial, sin deploy)

Las observaciones de Fase B quedan así en `0.1.0-beta.6` (commits `8a8e292` y `9c73cd8`);
el diagnóstico de beta.5 y sus decisiones se conservan sin reescribir:

| Observación | Estado en beta.6 | Evidencia |
| --- | --- | --- |
| A1 (Fase B, pasos 1 y 5) — banner duplicado y mensaje `📂` | **Cerrada** | `MenuView`/`HomeView` transportan la ruta resuelta; `📂 <ruta>` en la franja inferior, `sin instalar` en el header; sin placeholder «directorio listo para instalar». |
| A2 (Fase B, paso 4) — `k`/`j` en navegación | **Cerrada** | Fuera de leyenda, menú, `dialog_key` y docs del puerto; solo ↑/↓/Tab; inputs intactos. |
| B1 (T3, salvedad de sondeo) — sidecar sin sondeo status-aware | **Cerrada en el modo de fallo** | `probe_asset` (HEAD ~8 s) detecta el 404 antes del primer write: salida 20 con URL, sin F3 ni rollback. No hace que Install funcione: no hay asset para beta.5/beta.6 (404 verificado). |
| B2 (A-1/A-2, aviso de cancelación) — `Notice` sin salida operable y H11 con espera | **Cerrada** | `Cancel ⇒ Aborted`, watcher también con SIGINT, cuerpo multi-línea con `Clear`, H11 sin espera de tecla; resolución del diálogo medida en **300,7 ms**. |

Siguen abiertos el Change Embedder (Fase B, paso 6) y el `%` de progreso HF (decisión 2); la
mediana de rollback de **15,0 s** sigue siendo riesgo ACEPTADO, no SLA. Sin ADR nuevo: ADR-016
permanece vigente. Gates: `just rust-ci` verde (565 tests). Sin tag, Release ni PyPI.

---

*Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights.*
