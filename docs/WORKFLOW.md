# Implementation Plan — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Arquitecto (entrevista /spec) | **Methodology:** Especificación-driven, fases con gates (doc para `/plan`)

> Cada fase tiene: objetivo, entregables, dependencias, métricas de cierre y **gate** — la fase
> siguiente NO arranca sin gate verde. Los contratos (specs) se congelan en Phase 0; cambiar
> un contrato en vuelo requiere ADR, no solo código.

**Estado:** el cierre de cada fase está en la tabla de completadas y terminadas de §2; la fase 6.9 quedó completada el 2026-11-25, lista para desplegar y sin deploy. GitHub Actions corre desde
2026-11-24 (run `45316624910`, gates `gitleaks`/`python`/`rust` verdes). Phase 6.8 quedó
**CERRADA EN LOCAL el 2026-11-25 con veredicto GO, sin desplegar**: sin tag, Release ni PyPI;
el bump `beta.2→beta.3` está diferido al prep de release.

## 1. Phase Overview

| Phase | Nombre | Objetivo | Gate (criterio de salida, medible) |
| --- | --- | --- | --- |
| 0 | Foundations | Specs/ADRs aprobadas y congeladas | APROBACIÓN: usuario confirma este set de docs; D1-D9 sin cambios; ADR-001..008 Accepted |
| 1 | Engine + Flow | Flujo CocoIndex indexa un vault real incrementalmente | `cocoindex update` sobre vault muestra: Δ <30s; filas en LanceDB queryables con `{source_path,heading,char_start,char_end}`; bench PDF-exclusión documentado |
| 2 | MCP Server | `tepochcalli-rag` conecta a OpenCode con contratos D6 — 4 tools: `search`, `index_refresh`, `add_source`, `rag_status` *(histórico: hoy son 7 — ver §2)* | opencode listá tools; `search` devuelve chunks citados <500ms en fixture; asserts de token-budget (≤1600 payload) en tests; taxonomía `E_*` + precedencia `INDEX_EMPTY` cubiertas (contract tests D7.3) |
| 3 | Wizard | Instalador Rust atomico end-to-end | VM limpia (Linux/macOS/Windows, sin Python/Node) → `cargo binstall` (fallback `curl \| sh`) + `tepochcalli install` → vault instalado + índice inicial + `mcp.servers` validados; prueba de idempotencia (2 corridas); instalación con menú de embedder (D7.1) en sus 5 salidas |
| 4 | Diseño del agent workflow (blueprint) | Completar specs/spec-payload-vault.md hasta Approved: system prompts definitivos de los 5 agentes, permisos YAML (last-match-wins), templates de los 9 comandos, tabla de invocación 9×4 y matriz de conflictos contra el inventario REAL de skills — documentación pura, cero escritura de payload | BLUEPRINT APPROVED por el usuario (status → Approved en SPEC.md index); matriz cubre el 100% del inventario (recuento ls vs filas); cero skills/subagents inventados; permisos sin campos legacy V2 |
| 5 | Payload + Skills audit (ejecución) | Ejecución LITERAL del blueprint Approved sobre `obsidian-workspace/` | `obsidian-workspace/` = payload versión-release generado del blueprint; muestras md+PDF; acciones Anexo A ejecutadas (duplicados consolidados, gaps Jupyter/R/Graphviz-PlantUML/LaTeX instalados o declarados won't); alias 00-Resources resuelto: canónico `00-resources/` (TD-8; 2026-11-13); Validación del agent workflow (D9) verde: permission fixtures + methodology e2e *(2026-11-09: fixtures verdes; methodology e2e diferida a QA de cierre — D-P5-10, runbook entregado)* |
| 6 | E2E Acceptance | Validar los 7 criterios de BACKLOG.md sobre sistema completo | Aceptación: evidencia de los 7 criterios en docs/acceptance/ (criterio 6 con salvedad TD-36) en HW mínimo (8GB CPU-only) y corpus 10k/1k; docs de producto alineados |
| 6.5 | Wizard flujo destino (H5-H11) | Materializar el estado objetivo del instalador: canal uvx, TUI full-screen con botones por estado, versión desde pyproject, Update/Desinstall ampliados, selección de device/embedder | **COMPLETADA 2026-11-19** — 4 precondiciones del gate de entrada resueltas (ADR-014/015 Accepted; deps `maturin`/PyPI + `ratatui`/`crossterm` aprobadas; one-version alineada en `0.1.0`; enmiendas 2026-11-18 Accepted). Verificado: rueda local por `uvx --from`, H5 en TTY real, install/update/desinstall e2e con backup, `just ci` exit 0 (45m49s), `just md-lint` 0. **Salvedades declaradas:** VM limpia/`uvx` desde PyPI (no se publica), TTY en Windows (TD-52), Change Embedder e2e, payload del checkout (TD-53) |
| 6.8 | Fallos visibles, desinstall acotado y progreso honesto | Corregir 3 bugs y añadir 3 mejoras UX de cara a `beta.3`, sin desplegar | **CERRADA EN LOCAL 2026-11-25 — GO, sin desplegar** — gate: C8–C12 verdes + `just rust-ci` y `just quality`; bump y tag diferidos al prep de release |
| 6.9 | — | *(hueco — fase terminada el 2026-11-25; ver §2)* | — |
| 6.10 | — | *(hueco — fase terminada el 2026-11-27; ver §2)* | — |
| 6.12 | Wizard CLI de consola (7 tajadas S1–S7) | Retirar la TUI full-screen (`ratatui`/`crossterm`) por consola (`dialoguer` + `indicatif`): menú V-01…V-17, progreso y descarga honestos, Ctrl+C por alcance, embedder sin preselección, config en `.tepochcalli/tepochcalli.toml` y `remove` canónico | **CERRADA 2026-12-02** (ADR-019/020/021 Accepted); `0.1.0-beta.7` preparada 2026-12-03 (bump + CHANGELOG, sin tag ni publicación); summary y criterios de salida en §2 |

## 2. Phase Breakdown

> Los 7 criterios de `docs/BACKLOG.md` y el gate adicional D9 están documentados con su evidencia
> en `docs/acceptance/` y en `docs/BACKLOG.md`; el único FAIL de cota es el criterio 6 (TD-36).

### Fases completadas y terminadas

| Fase | Estado | Gate o issue encontrado | Resultado o solución (referencia) |
| --- | --- | --- | --- |
| 0 | Completada · 2026-10-21 | Gate limpio: Aprobación del usuario | ADR-001..008 *Accepted*; specs congeladas; D1-D9 sin cambios |
| 4 | Completada · 2026-11-09 | Gate limpio: BLUEPRINT APPROVED por congelamiento del dueño | 5 specs *Approved*; 40 skills; `obsidian-workspace/` intacto (`cf17f31`/`2e62e60`) |
| 1 | Terminada | Spec congelada con API pre-1.0 de cocoindex (`setup`, campo `heading`, include-patterns) | Corrección de hechos D11 contra `cocoindex==1.0.25`; sin ADR ni reescritura de ADRs *Accepted* (D11; `specs/spec-rag-engine.md`) |
| 1 | Terminada | p95 con n=10 colapsaba al máximo; `RecursiveSplitter` mide bytes; Docling 49–51 s/30 págs frente a 5–30 s de la spec | Publicar siempre n + método; separar medición y `slow`; TD-2 con la cifra medida (TD-2; §8) |
| 2 | Terminada | Bug de PDFs F-T7-2 heredado de Phase 1 | Arreglado en esta fase; gate final `just ci` verde (F-T7-2; §4) |
| 2 | Terminada | Fórmula 1590 tokens frente a JSON literal ~1740 | Decisión F-T7-1: manda la fórmula; cota de envoltura ≤200 con test (F-T7-1; 9 fixes `d68f978`..`b21e6af`; CR-1..CR-8) |
| 3 | Terminada | C1: el swap no re-indexaba con el embedder nuevo; timeouts, env, RAM y permisos | Revisión formal de 5 ejes: 29 commits, 311 passed (`b4ecaeb`; §4) |
| 3 | Terminada | F4 reportaba `DiskFull` con la red caída | `map_fetch_error` clasifica los `io::ErrorKind` de transporte como `NetDownload` (§4, fila Phase 3→4) |
| 3.5 | Terminada | `TEPOCHCALLI_TOP_K` fuera de `[1,20]` rompía toda `search` | Validación en el borde + `problems` en `rag_status.config` (`95082be`/`92efc16`/`f4a399c`) |
| 3.5 | Terminada | Golden de merge rebasado (comparaba el payload consigo mismo); guard SSRF en el prefetch del conversor | TD-30 declarado; cap de bytes y timeout (TD-30; W-02; `e191a45`..`6e00aa9`) |
| 5 | Terminada | 2.ª instalación fallaba en F5 (`uv venv` sobre venv existente y la compensación lo borraba) | `uv venv --clear` + test RED→GREEN (`int_install_f4_f5.rs`) |
| 5 | Terminada | Methodology e2e D9 diferida (D-P5-10) | Runbook entregado (TD-31; `tests/phase5-methodology-runbook.md`) |
| 6 | Terminada | Criterio 6: ratio 6,17× frente a la cota 2× (Δ p95 15 695 ms al 100 % vs 2 543 ms al 10 %) | Registrado; el 100 % sí cabe en 30 s al 52 % (TD-36; `docs/acceptance/scale-ratio.json`) |
| 6 | Terminada | Criterio 7: `url`/`.doc`/`.ppt`/PDF escaneado sin cubrir; margen de 5 tokens en el peor caso | GAP declarado con mensaje accionable; margen publicado (`docs/acceptance/format-matrix.json`; F-T6-1) |
| 6.5 | Terminada | Windows y `uvx` desde PyPI sin probar; Change Embedder e2e no ejecutado (~470 MB) | Fakes `e2e_swap`/`int_ui_menu`; salvedad TD-52 (TD-52; ADR-014/015) |
| 6.5 | Terminada | Payload completo del checkout: 19m10s | Salvedad declarada (TD-53) |
| 6.6 | Terminada | Sin journal por fichero en el install | Reutiliza `.install-intent`/`.bak`/marker/snapshot (ADR-016) |
| 6.6 | Terminada | Journal acumulativo sobre vault preexistente; TTY real, Ctrl+C, Windows y animación no medidos | Limitación declarada, sin maquillar (cierre de Phase 6.6, 2026-11-20) |
| 6.7 | Terminada | `zip` 2.6.1 con `CVE-2026-115905` | Actualizado a 9.8.2 (`CHANGELOG.md`) |
| 6.7 | Terminada | Sin rueda ni binarios (TD-71), workflow nuevo sin ejecutar (TD-72) | Salvedades declaradas (TD-71; TD-72) |
| 6.8 | Terminada | F6 degradaba sin panel; `E_MODEL_INVALID` aplanaba tres causas | Panel + log + causa real, con exit 0 y `none_config`, política intacta; seam con 3 códigos + fallback `ModelLoadFailed` (`docs/diagnosis/fix02-wizard-gate-modelinvalid-y-f6-silencioso.md`; ADR-016) |
| 6.8 | Terminada | `remove_dir_all` secuencial sobre ~51 k entradas; barra ondulada | Helper bottom-up con 8 workers, std-only sin `libc`; progreso monótono por hitos + spinner ASCII + cronómetro + ETA declarada (`docs/diagnosis/fix03-desinstall-lento-por-venv.md`; C8–C12) |
| 6.9 | Terminada | Doble dueño del TTY en F6; ETA dentro del spinner; banner con guion; k/j no escribibles en diálogos; foco invisible a 20x6 | Watcher único dueño del frame, tres zonas responsive, banner semántico, selección antes de F3 con gate tras F5, secretos sin eco, avisos con ack; bump `0.1.0-beta.4` en 11 ficheros; `just ci` 9/9 verde + PTY real; GO sin deploy (`docs/diagnosis/fix04-tui-f6-solapamiento-y-eta.md`; `specs/spec-installer-wizard.md` enmienda 2026-11-25; `docs/BACKLOG.md` §8; commits `03525ac`..`61c5a70`) |
| 6.10 | Terminada | F6 agotaba el plazo de 300 s y aplanaba la causa a «compensated»; Esc/Ctrl+C no era cooperativo, dejaba `uv` huérfano y el rollback secuencial tardaba minutos | Timeout 900 s + `WizardError::Timeout` (salida 46, stderr real); `CancelToken` compartido en F3/F4/F5/F7 + refresh, watcher vivo, SIGINT→token y `process_group(0)`/`kill(-pid)`; caché HF `.cache/` reanudable; rollback paralelo con `elapsed_ms` y aviso visible. **Mediana 15,0 s** (12.203 / 15.285 / 15.007 ms sobre 101.505 entradas) aceptada, NO <5 s; sin progreso por entrada y compensación fuera de `work()`; HF real no demostrada (demo con dobles), sin `%`; banner duplicado, teclas k/j, mensaje 📂, Change Embedder y progreso HF con % quedan para 6.11 (Fase B). Bump `0.1.0-beta.5` en 11 ficheros; `rust-ci`, `quality`, `md-lint` 0 issues y los 9 tramos de `just ci` locales en verde; sin tag/Release/PyPI ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md); spec enmienda 2026-11-27; `docs/BACKLOG.md` §8) |
| 6.11 (ronda QA parcial) | Cerrada en local · 2026-11-30 (`0.1.0-beta.6`, sin desplegar) | De la Fase B de 6.10 quedaban banner/k/j/📂; además un 404 del asset agotaba el timeout de descarga y el aviso de cancelación esperaba tecla | A1 ruta resuelta `📂` en la franja inferior + `sin instalar` en el header, sin banner duplicado; A2 navegación ↑/↓/Tab sin `k`/`j` (inputs intactos); B1 `probe_asset` HEAD ~8 s status-aware ⇒ 404 = salida 20 con URL antes del primer write; B2 `Cancel ⇒ Aborted` + SIGINT en el watcher y H11 sin espera de tecla (**300,7 ms** al resolver el diálogo). Bump one-version a beta.6; `just rust-ci` verde (565 tests), sin ADR nuevo. 404 verificado para beta.5: Install sigue fallando hasta que exista el asset; **sin tag, Release ni PyPI**. Siguen abiertos Change Embedder y `%` de progreso HF ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md); spec enmienda 2026-11-30; `docs/BACKLOG.md` §8) |
| 6.12 (wizard CLI de consola) | Cerrada en local · 2026-12-02 (`0.1.0-beta.7` preparada 2026-12-03, sin publicar) | La TUI full-screen, el catálogo de presets y el default MiniLM contradecían ADR-019/020; el review de cinco ejes destapó que la descarga heredaba `trust_remote_code` y que un config ilegible se borraba al abortar un swap | 7 tajadas S1–S7 y 71 tests UI: menú de consola V-01…V-18, retiro de `ratatui`/`crossterm`, `indicatif` con `%` solo sobre total real, Ctrl+C por alcance y `remove` canónico; embedders sin default con badge ✅/⚠️/⛔ sobre metadatos HF reales y config `600` en la raíz del runtime. Correcciones del review en `52a6602`, `c3ecf1a`, `9ca87a5` y `262bb43`; `just ci` exit 0 y `just coverage` 96 %. Bump one-version en 11 ficheros y `## [0.1.0-beta.7]` en el CHANGELOG; **sin tag, Release ni PyPI** (`docs/BACKLOG.md` §8) |
| 6.12 UI (corrección post-beta.7) | Cerrada en local · 2026-12-04 (`0.1.0-beta.8` solo preparada, sin publicar) | El dueño probó la rueda publicada y vio las V-* acumuladas como un log: selector invisible, V-14 antes de la confirmación, sin grafo de 6 rutas y V-18 sin bloque común ni retorno al menú tras un 41 | Bloque común y limpieza `\x1b[H\x1b[2J\x1b[3J` en cada transición (enmienda 2026-12-04 de ADR-019, que deroga el scroll natural); V-05 con Si/No visible, V-11/V-12 antes de V-05 vía buzón, V-14 tras la confirmación sin barra, grafo pintado desde dato puro y V-18 limpia que vuelve al menú. 6 commits `df0a502`..`198a3f8`; `just md-lint`/`quality`/`rust-ci` verdes; limitaciones declaradas en `docs/BACKLOG.md` §8 (entradas directas con `stage_header`, V-09 con swap `provider=none` + GC y retorno tras 41 cubierto por rama, no PTY) |
| Ola b9 (implementación) | Cerrada en local · 2026-12-04 (`0.1.0-beta.9` preparada, sin publicar) | `0.1.0b8` mostró UI en español, `Esc` ambiguo en las cajas de texto, sin tamaño de descarga antes de confirmar, descarga con pesos que no se usan (`openvino_model.*`), barra `tqdm` muda en pipe y rollback journal+backup costoso (Remove >1 min) | [ADR-022](adr/adr-022-instalacion-staging-atomico.md) staging atómico sin journal ni backup (`df08222`); UI inglesa con `Esc`→menú, cabecera con modelo+device y peso dinámico por modelo+revisión (`73f2dc2`, `3d9a3af`); descarga filtrada, `tqdm` en stderr no-TTY y caché hub descartable (`075d639`); stderr en vivo y sub-hitos con tiempo en F5/F6/F7/H7/H8 (`b91947a`, `67ad351`); timeout F8 configurable (`f06cba1`); paneles de reindex y cadenas de diagnóstico en inglés (`41cc099`, `b6b66dc`, `f85d5d2`); §8 y bump+CHANGELOG en `2da97e1`/`ade320e`. **Gates**: `just ci` **exit 0** en **1h05m39s** — `quality` 11m08s (754 unit), `test-mcp-tools` 82 tests/1028 s, `test-mcp-wire` 28/526 s, `test-engine` 80/1113 s, `test-converter` 12/92 s, `test-acceptance` 10/4 s, `bench-smoke` Δ 1420 ms < 10 000 ms, `rust-ci` 7m07s con 0 failed; los tramos de 1028 s y 1113 s exceden su tope de 600 s por **TD-38** ya declarado. `just rust-wheel-verify` exit 0: `tepochcalli-0.1.0b9-py3-none-manylinux_2_39_x86_64.whl` (6 096 512 B), payload 836 ficheros = `git ls-files`, versión `0.1.0-beta.9` dentro del wheel y `uvx --from` la reporta; guard `tag == Cargo.toml == CHANGELOG` simulado, cuadra. Objetivo ≤15 min del modelo recomendado **sigue pendiente de medición**. Implementación y artefacto verificados; **publicación pendiente de orden expresa**, sin tag, push ni Release |
| Ola b10 (implementación) | Cerrada en local · 2026-12-04 (`0.1.0-beta.10` preparada, sin publicar) | La instalación de `0.1.0b9` tardó **22:36** más **4:24** de compensación; F7 se ofrecía sin índice útil, el panel de fallo no mostraba la causa, el Summary afirmaba lo no verificado, el progreso se congelaba y el log no avanzaba; la corrida previa (sobre `09c3dcd`) falló solo en `test-engine` por `TimeoutExpired` de 300 s en dos lanzamientos de `tepochcalli_flow.verify` (~250 s de import del stack con 3 workers xdist) | Entrega por función: F7 sin índice (`039bd3f`); panel con `status:`/`detail:` (`8cb53dc`); Summary honesto (`4d63990`); compensación con progreso (`54712d0`); log incremental (`7a98d14`); F8 estructural (`ab18b0b`); spec wizard + TD-82 (`cbf00b5`); spec embeddings (`5e3cbc7`); APPFLOW (`e94b5e7`); BACKLOG §8 (`c22c6db`); bump + CHANGELOG (`09c3dcd`); calibración de tests con `VERIFY_TIMEOUT_S = 900` en cinco lanzamientos de dos ficheros (`daae7c5`). **Gates**: `just ci` **exit 0** en **42m48s** (17:55:11 → 18:37:59; envelope 20:58–45m49s) con ocho tramos — `python-sync` 0,04 s; `quality` ~65 s (754 unit; mypy 42 ficheros; ruff 302); `test-mcp-tools` 82/921 s; `test-mcp-wire` 28/397 s; `test-engine` 80/838 s (3 workers xdist); `test-converter` 12/82 s; `test-acceptance` 10/4 s; `bench-smoke` Δ **1.492 ms** < 10.000; `rust-ci` ~3,6 min con 0 failed y 3 ignored por red; `payload-lock-check` 142 packages; `md-lint` 0/78. `just rust-wheel-verify` exit 0: `tepochcalli-0.1.0b10-py3-none-manylinux_2_39_x86_64.whl` (6 107 762 B), 841 entradas con 836 del payload = `git ls-files`, `Version: 0.1.0b10` y `uvx --from` → `0.1.0-beta.10`; guard `tag == Cargo.toml == CHANGELOG` simulado, cuadra. **El objetivo ≤15 min total / ≤10 min modelo sigue sin medir en una instalación real** (presupuesto estimado **7,3–13,5 min**). Implementación y artefacto verificados; **publicación pendiente de orden expresa**, sin tag, push ni Release |

### Fases pendientes

Protocolo de edición del summary de fases:

1. Cuando se establecen una o más fases nuevas, se escriben aquí con su summary: objetivo, entregables, dependencias y gate.
2. Al terminar o completar una fase, se añade una fila a la tabla de fases terminadas (§2) y después se elimina su entrada y su summary de esta sección, dejando el hueco correspondiente.
3. No se crean secciones «Cierre de la fase X» ni summaries de fase al final del documento: la fila en la tabla de terminadas es el único registro de cierre.

Plantilla para el summary de una fase pendiente (copiar la fila; no es una fase real):

| Fase | Nombre | Objetivo | Entregables | Dependencias | Gate (criterio de salida, medible) |
| --- | --- | --- | --- | --- | --- |
| `<N>` | `<nombre>` | `<objetivo>` | `<entregables>` | `<dependencias>` | `<gate medible>` |

A 2026-12-07 la única fase pendiente es la **Phase 6.13** (HABILITADA, summary abajo); la
**Phase 6.12** se cerró el 2026-12-02 con `0.1.0-beta.7` preparada y su registro de cierre es la
fila de la tabla de terminadas (§2); el detalle del pase de refactor y del review de cinco ejes
vive en `docs/BACKLOG.md` §8 y en `docs/TECH_DEBT.md`. La ronda QA de 6.11 sigue cerrada en local
(beta.6, sin desplegar); su deuda declarada —Change Embedder y `%` de progreso HF— quedó absorbida
por las tajadas S5 y S6 de 6.12.

### Phase 6.13 — Etapas por operación del wizard CLI (7 tajadas verticales)

* **Estado (2026-12-07): HABILITADA — puerta cero superada: FTR del dueño concedido el 2026-12-07**
  ([ADR-023](adr/adr-023-instalacion-por-etapas.md)/[ADR-024](adr/adr-024-update-backup-merge.md)
  *Accepted*; enmiendas *Accepted* de las 5 specs; punteros de
  ADR-008/016/019/020/022). Cero código en el ciclo documental; las tajadas ejecutan en su propia
  ola sobre `fix/tui-issues` (o rama nueva `feature/wizard-etapas`).
* **Contexto:** orden del dueño 2026-12-07 (docs/backlog/wizard-etapas-instalacion.md §1,
  D-014…D-020, Q1–Q7, P1–P6): el flujo F1–F8 se re-etiqueta en etapas por operación
  I1–I5/U1–U5/C1–C3/D1–D3/R1–R4; `MODEL_DIR` canónico (el literal `opencode.json` singular queda
  como tarea S1); descarga vía subprocess `uvx --from "huggingface_hub==1.33.0" hf download`;
  acumulación de modelos sin auto-GC; backup de Update; log por niveles; CUDA visible. UI
  V-01…V-19 intacta (docs/backlog/wizard-cli-vistas.md es la norma). Alcance medido:
  `domain/phase.rs` es la enum F1–F8 y **323 de 438 tests** del crate referencian Phase/F
  (38 de 60 ficheros) — S3 es la tajada mayor.

| # | Capacidad user-visible (tamaño) | Demo observable | Tests / autogate | Rutas que toca | Cierra |
| --- | --- | --- | --- | --- | --- |
| S1 | Instalar y que `MODEL_DIR=.tepochcalli/models` (plural) lo lean wizard+MCP+flow; staging/backup invisibles para git y `edit` (M) | `just rust-wheel && uvx --from <rueda> tepochcalli install --vault /tmp/opencode/demo --non-interactive` ⇒ `grep MODEL_DIR <vault>/opencode.json` plural; `mkdir <vault>/.tepochcalli-staging && git -C <vault> status --porcelain` vacío; `rag_status` no lista `MODEL_DIR` como env desconocida | `just python-test-file payload_permissions` · `just python-test-file model_dir` · `just test-mcp-wire` · `just rust-wheel-verify` · `just quality` | `obsidian-workspace/opencode.json:117`, `.gitignore` (faltan las 2 líneas — solo hay `.codice-*`), mirror `crates/tepochcalli/wheel-data/`, `flow/tepochcalli_flow/config.py:45`, `mcp/tepochcalli_mcp/diagnostics.py` (`KNOWN_ENV:37`), `tests/unit/test_payload_permissions.py` | TD-84 (i–iii) |
| S2 | Descarga como hijo `uvx --from "huggingface_hub==1.33.0" hf download … --local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()`, `%` real del `--dry-run`, tqdm-stderr→barra, killpg en SIGINT; sin GC ni `--keep-previous` (L) | install de modelo ~700 MB: barra con `%`; Ctrl+C al 50 % ⇒ `pgrep -f hf` vacío y solo se purga el parcial; `find <MODEL_DIR> -name '*.onnx'` = 0; el bookkeeping `.cache/huggingface/` queda dentro del snapshot; README «Manual RAG setup» reproduce el comando a mano | `just rust-test-filter download` · `just rust-test-filter gate` · `just rust-ci` (nuevo `int_model_download.rs` con `ProcessRunner` fake) | `application/flow_cli.rs` (muere la descarga «en proceso»), `embedder_gate.rs`, `swap.rs` (quita `gc_old_model:256`), borra `application/embedder_gc.rs` + `--keep-previous` en `cli/commands.rs:29`, `adapters/std_proc.rs` (reusa `process_group`/`kill_group`), `tests/int_download_cancel.rs`; sección README (autorizada §4.6) | ADR-023 §4.4 (reemplaza ADR-020 §4.6); parte de TD-85 |
| S3 | Install en I1 payload+merge→I2 modelo→I3 TOML→V-19/I4 venv→I5 deps+gate+`index-meta.json` con `revision`; `--skip-model`, `--resume` por etapa y `.install-state` legacy b10 mapeado (L, mayor) | `install --skip-model --non-interactive` ⇒ orden I1→I3→I4→I5 y `MODEL_DIR` intacto; SIGINT en I5 y `--resume` reanuda en I5 sin re-descarga; «No» en V-19 ⇒ V-18 muestra «Kept: `<snapshot>`» (P2) | reescritura de los 323 tests (`e2e_install_*`, `int_install_f4_f5`, `int_phase_f7/f8`, `int_cancel_*`, `int_rollback_*`) con `Stage`; `just rust-ci` | `domain/phase.rs`→etapas, `cli/install_phases.rs`, `application/{installer,resume,rollback,phase7,phase8}.rs`, `cli/flags.rs` (`--skip-model`; hoy solo `--non-interactive/--confirm/--keep-previous`); división S3 ejecutada: `specs/spec-installer-wizard.md` 365 + `specs/spec-installer-historial.md` 375 (ambas <500) | TD-85-parte-S3 (enum→`Stage` + legacy b10 mapeado) · TD-83 + TD-82 |
| S4 | Update U1–U5: backup `.tepochcalli-backup-<UTC>/` de los 2 configs, alcance = solo los 3 gestionados, `AGENTS.md`/`MODEL_DIR` intocables, excepción `.gitignore` de 2 líneas solo si faltan, rollback restaura byte-a-byte (M) | `update --vault <demo> --confirm --non-interactive` ⇒ backup con exactamente 2 ficheros, `git -C <vault> diff --stat AGENTS.md` vacío; SIGINT en U3 ⇒ los 2 configs idénticos byte-a-byte y staging purgado; dos Updates ⇒ dos directorios de backup | reescribir `e2e_update.rs` (7) + `int_rollback_integrity.rs` + `int_staging.rs`; `just rust-ci`; grep `journal\|\.bak` vacío, `tepochcalli-backup` solo en ruta update | `application/{update,rollback,staging}.rs`, `cli/report.rs` (V-17 avisa configs respaldadas) | ADR-024 §4.1–§4.3 (grep de ADR-022 re-escrito) |
| S5 | Change Embedder C1–C3 y Delete D1–D3: listados de `MODEL_DIR` con badges `update`/`install`/`delete` y peso GB, «update al HEAD» vía `hf models info <id> --format json`, fin en el TOML con aviso «índice obsoleto hasta `index_refresh`»; swap con auto-GC muere (L) | menú → Change Embedder: C1 lista 2 snapshots en <3 s (nombre, dir, GB); elegir el activo cuyo SHA == HEAD ⇒ cero re-descarga; elegir ID nuevo ⇒ C2 crea directorio nuevo y el viejo sigue ahí; D2 del modelo activo ⇒ TOML vacío + V-17 «no hay modelo activo» | retira `int_swap_*` (30) y `e2e_swap_cli.rs`; nuevo `int_embedder_stages.rs` (peso con tempdir, subprocess fake); ajusta `e2e_maintenance.rs`; `just rust-ci` | `application/swap.rs` (borrado), `embedder_menu.rs`, `embedder_config.rs`, `maintenance.rs`, `cli/home.rs` (V-13/V-09) | ADR-023 §4.5 (reemplaza ADR-008 D8.4 §5); D-019 |
| S6 | Remove R1→R2 harness→R3 `MODEL_DIR`→R4 runtime sin prometer restore; cancelación deja el staging y el menú detecta estado parcial con «Finish removal» (M) | `remove --vault <demo>` → SIGINT en R3 ⇒ menú principal ofrece «Finish removal» y lo completa; V-17 lista borrado y conservado (notas, `00-resources/`); texto de V-18 sin la palabra restore | `e2e_desinstall_large_venv.rs` (+ruta finish-removal), `int_cancel_scopes.rs`; `just rust-ci` | `application/removal.rs`, `cli/home.rs`, `adapters/ui_wizard.rs` (V-16/V-18) | P6 del dueño |
| S7 | Log unificado `run-<pid>.log` en `state_dir()` con niveles (beta⇒DEBUG por `CARGO_PKG_VERSION`, estable⇒WARN), trail `[HH:MM:SS.mmm LEVEL etapa]` en V-06/V-09/V-13/V-15/V-16/V-18, `TEPOCHCALLI_LOG`>`RUST_LOG`, scrub de `hf_…`/`sk-…`; selector CPU/CUDA/`cuda:N` visible en V-08/V-10/V-14 (M) | instalar la beta con `TEPOCHCALLI_LOG=debug` ⇒ trail en pantalla etiquetado por etapa I/U y `grep -E 'hf_[A-Za-z]\|sk-' <log>` = 0; `install --device cuda:0` ⇒ TOML `device = "cuda:0"` | unit del MakeWriter redactor + formato de línea (timer UTC propio, sin `LocalTime`); `just rust-ci` · `just rust-wheel-verify` | `Cargo.toml` (`tracing` 0.1.44 + `tracing-subscriber` 0.3.23 + `tracing-appender` 0.2.5 — D-018), nuevo `adapters/logging.rs`, `application/failure.rs` (`state_dir`), `domain/embedder.rs` (existe `EmbedderChoice::LocalCuda`; gap es de UI), `adapters/ui_wizard.rs` | D-018; gap CUDA del dueño |

* **Dependencias:** S1→S2→S3→{S4, S5→S6}; S3→S7. S7 intercalable tras S2 si el subprocess necesita
  trail, pero cierra al final (las etiquetas del trail nacen en S3).

```mermaid
graph LR
    S1["S1 MODEL_DIR + payload"] --> S2["S2 downloader uvx hf"]
    S2 --> S3["S3 Install I1-I5"]
    S3 --> S4["S4 Update U1-U5"]
    S3 --> S5["S5 Change/Delete C y D"]
    S5 --> S6["S6 Remove R1-R4"]
    S3 --> S7["S7 logs + CUDA"]
```

* **Gates:** por tajada `just rust-ci` (+ `just quality` y `just test-mcp-wire` cuando S1 toca
  Python/payload); `just ci` completo y `just coverage` SOLO al cierre de la ola (envelope
  20:58–45m49s, regla del dueño); `just md-lint` con cada doc; cada tajada deja verde
  `tests/int_architecture.rs`.
* **Release:** target `0.1.0-beta.11` (bump one-version + sección CHANGELOG al cierre); sin tag,
  Release ni PyPI sin orden expresa del dueño (regla b7–b10).
* **Límites declarados:** Windows sigue `declarado` (TD-52); `uvx` desde PyPI sin corrida real;
  duraciones objetivo NFR `declarado→medido` durante la ola (baseline b10: 22:36); el `%` sin red
  no existe (`DryRunError`) por diseño.

## 3. Testing Strategy per Phase

| Fase | Herramienta | Alcance | Éxito |
| --- | --- | --- | --- |
| 1 | pytest + cocoindex runtime | flow unit/integración | evidencia en `docs/acceptance/` |
| 2 | pytest + fixture vault | contratos MCP, presupuestos, `rag_status` y `E_*` | shapes + cotas duras |
| 3 | cargo test + VM matrix | fases/rollback/idempotencia, menú 5 salidas, swap D8.4 | sin datos del usuario perdidos |
| 4 | ls + grep + revisión humana | tabla 9×4 + matriz de conflictos; permisos V2 | BLUEPRINT APPROVED |
| 5 | smoke e2e + fixtures D9 | payload del blueprint | golden vault citado; bandejas/frontmatters |
| 6 | suite TRD §6 + manual | criterios 1-7 | tabla de evidencia en `docs/acceptance/` |
| 6.9 | PTY + aserciones posicionales + gates Rust | selección en el frame, tres zonas a 80x24/40x12/30x8/20x6, no-TTY sin regresión, bump one-version | propiedad del tty y orden de tools; `just rust-ci` + `just ci` |

`just typecheck` (mypy `--strict`) corre en CI entre `ruff format --check` y `pytest`; superficie: `flow/` en Phase 1 y `flow/` + `mcp/` desde Phase 2 ([CODE_STYLE.md](CODE_STYLE.md)).

### Tiempo medido y cuándo ejecutarlo

| Receta | Cuándo | Tiempo medido (referencia) | Resultado / nota |
| --- | --- | --- | --- |
| `just quality` | gate táctico, cada cambio | 66–72 s (710 tests Python) | lint + fmt + typecheck + unit |
| `just python-test-file <patrón>` | un test suelto o depuración | segundos (sin medición publicada) | sustituye a la suite entera si se cancela |
| `just test-mcp-tools` | iteración en MCP tools | 13:23 (82 tests) | >10 min, informativo (**TD-38**) |
| `just test-mcp-wire` | iteración en el wire stdio | 7:09 (28 tests) | dentro del tope de 10 min |
| `just test-engine` | iteración en el flow | 15:03 (80 tests) | >10 min, informativo (**TD-38**) |
| `just test-converter` | iteración en el conversor | 1:15 (12 tests) | dentro del tope |
| `just test-acceptance` | gate de aceptación | 2,3 s (10 tests) | también corre en CI |
| `just rust-ci` | cada cambio Rust y CI | 2m45s caliente (506 passed / 4 ignored) | clippy `-D warnings` + tests |
| `just bench-smoke` | gate de integración | Δ 1,18 s < 10 s (índice frío 39,1 s) | PASS |
| `just ci` | cierre de fase / prep de release | 20:58–45m49s; última 2026-11-25: 1428 tests | **prohibido en CI** |
| `just coverage` | una vez al cierre de fase | 50m46s / 97 % | local, ausente de `ci`; `fail_under = 95` |
| CI en GitHub Actions | PR + push a `develop`/`main` | gitleaks 8–11 s · python 1m45–2m11 · rust 2m35–3m45 | `timeout-minutes: 10` por job |

Las suites de módulo solo informan su tiempo (sin gate que falle); `mcp-tools` y `engine` superan el tope informativo de 10 min (**TD-38**). No marcar tests `slow`: el coste está repartido entre integración y e2e.

### Cobertura

`just coverage` es la única cifra honesta: instrumenta también los subprocesos (`refresh` y `verify`) vía `sitecustomize` + `[tool.coverage.run] parallel`; `pytest --cov` a secas sub-mide. Alcance desde Phase 2 (decisión 2026-10-27): `source = ["tepochcalli_flow", "tepochcalli_mcp"]`. Medido: 98 % al ampliar el gate y 99 % tras cubrir gaps; las ramas sin cubrir son de Phase 1 ([TECH_DEBT.md](TECH_DEBT.md) Q-2). Es medición **local**, no gate: corre una vez al cierre de fase, no en `ci` ni en GitHub Actions (activo desde 2026-11-24, run `45316624910`).

## 4. Formal Technical Reviews (FTRs)

| Gate | Fecha | Resultado | Efecto / salvedades |
| --- | --- | --- | --- |
| Phase 0→1 | 2026-10-23 | Checklist verde: D1-D9 coherentes, 95 links, 12 bloques mermaid, lint 420→420 | `spec-rag-engine`/`spec-embeddings` → *Approved*; aprobación de usuario concedida |
| Phase 2→3 | 2026-10-27 | Checklist verde: 4 contratos en el wire, 5 `E_*`, e2e grabado | `spec-mcp-server`/`spec-markitdown` → *Approved*; Phase 3 liberada |
| Phase 3→4 | 2026-10-28 | Checklist verde: CP-A..D (6/6 cada uno) + suite local | `spec-installer-wizard` → *Approved*; salvedades: matriz CI no ejecutada, sin release, Windows sin probar |
| Phase 4→5 | 2026-11-04 / 2026-11-09 | Checklist verde + gate concedido por freeze 40 (`cf17f31`/`2e62e60`) | 5 specs del payload → *Approved*; `obsidian-workspace/` intacto |
| Phase 5→6 | 2026-11-09 | Checklist con salvedad D-P5-10 | Methodology e2e diferida; runbook entregado |
| Phase 6.5 | 2026-11-19 | Gate de entrada y cierre cumplidos | Rueda local y H5 en TTY real; salvedades TD-52/TD-53, `uvx` desde PyPI no probado |
| Phase 6.6–6.8 | — | Sin FTR formal | 6.6/6.7 con checkpoints internos; 6.8 con C8–C12 y GO local sin desplegar |

## 5. Risk Management

| Riesgo | Prob | Impacto | Mitigación | Contingencia |
| --- | --- | --- | --- | --- |
| Bump roto de cocoindex/lancedb | med | alto | pineos, CI con lock, capa fina TD-1 | pin downgrade; target migration (ADR-002) |
| Criterio 3 falla en HW mínimo | med | crítico | presupuesto por etapas (spec-mcp-server), ANN tuning | top_k default 3 + re-ranking ligero; revisar ADR-006 (dimensión) |
| Wizard multi-OS complejo | med | alto | CI matrix temprana (Phase 3), `--resume` | Windows en v1.1 si bloquea (Linux/macOS first) |
| Skills audit toca `.opencode/` prohibido ahora | baja | medio | diseño (Phase 4) propone vía blueprint; ejecución (Phase 5) autorizada; en el repo padre nunca | mantener inventario actual + TD-7 nota |
| Renumeración de fases introduce staleness de referencias cruzadas | med | bajo | auditoría grep por ola (tax de D10; rev. 3 la aplica); refs en ADRs congelados se REPORTAN, no se editan | corregir refs en la misma ola; registro en §8 |
| Modelo HF custom inválido/erróneo elegido (D8) | med | medio | portero test-embed + badges D8.2 + warn-never-block (D8.3) | swap rápido vía `tepochcalli config embedder` (D8.4) sin reinstalar |

## 6. Progress Metrics

* Δ-time de refresh p95, latencia search p95, tokens/consulta p95 — post-instalados en fixtures, tendencial por release.
* Done per layer: flow (filas correctas) → server (contrato) → wizard (VM limpia) → diseño (blueprint Approved) → payload (golden e2e) → aceptación (docs/acceptance/).

## 7. Schedule and Milestones

* Hitos: M0 (specs aprobadas) → M1 índice vivo → M2 agente cita → M3 un comando instala todo → M4 blueprint workflow Approved (diseño) → M5 payload limpio → M6 v1.
* Sin fechas comprometidas (proyecto individual); orden de dependencias como grafo de Phases arriba.

## 8. Change Control and Lessons Learned

* Cualquier desviación de un contrato = ADR nuevo (inmutabilidad Accepted).
* Cambios de scope solo con aprobación usuario; se registran al final de este documento.
* Lessons learned: fallas de benches, sorpresas de plataformas y cierres de gate, consolidadas abajo.

### Lessons learned (consolidadas)

| Fase / fecha | Lección aprendida | Aplicación / referencia |
| --- | --- | --- |
| Phase 1 / 2026-10-21 | Una spec congelada arrastra una API muerta pre-1.0: los hechos de API se re-verifican aunque el contrato esté congelado | D11; corrección sin ADR |
| Phase 1 / 2026-10-23 | Un gate no puede depender de una tarea posterior (CP-B exigía el test asignado a T9) | Test trasladado a sub-fase B con RED demostrado; T9 lo extendió |
| Phase 1 | `RecursiveSplitter` mide bytes (1536/192) y el p95 con n=10 es el máximo | Publicar siempre n + método; separar medición y `slow` |
| Phase 1 | Coste estimado ≠ medido: Docling 49–51 s/30 págs frente a 5–30 s de la spec | TD-2 con la cifra medida; jerarquía `medido > estimado > declarado` |
| Phase 1 | Un flag de hermeticidad se testea comprobando que se fija (slug de caché de `sentence-transformers` 6.x) | `model_cache.py`, 5 ramas |
| Phase 1 | fuseblk/NTFS descarta el bit de ejecución y `edit` puede reportar éxito sin persistir | Releer tras editar; invocar con `python -m` (D17) |
| Phase 1 | El campo es `extend`, no `extends` (ruff 0.17.1) | `a426250`; `extend-exclude` de `.opencode/` |
| Phase 3 / 2026-10-29 | El informe verde de un subagente no sustituye la verificación propia | Re-corrida en target limpio: clippy E0432 y 7 call sites; `b4ecaeb` |
| Phase 3.5 | La dieta se mide, no se estima: 1,921 GiB / 135 paquetes y lock 193 → 140 entradas | ADR-011; cifras medidas, mismo bench con n + método |
| Phase 3.5 | Lo no medido se escribe como no medido: PDF de 30 páginas con markitdown | TD-2 |
| Phase 3.5 | Un fixture rebasado convierte un test en tautología (golden de merge) | TD-30 |
| Phase 3.5 / 2026-11-03 | Cierre con FTR aprobado | ADR-009/010/011 *Accepted*; 4 specs enmendadas definitivas |
| D10 / 2026-10-21 | Pre-D10, «Phase 5» significaba hoy Phase 6 en ADR-002/006/007/008 | ADRs *Accepted* no se reeditan; benchmarks 10k/1k → Phase 6 |
| D11 / 2026-10-21 | `cocoindex setup` no existe en v1 (`cocoindex==1.0.25`): leerlo como `cocoindex update` | ADR-002 §4.1; estado en `COCOINDEX_DB` |
