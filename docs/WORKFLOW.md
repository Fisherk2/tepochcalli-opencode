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

A 2026-12-03 no hay fases pendientes: la **Phase 6.12** se cerró el 2026-12-02 con
`0.1.0-beta.7` preparada, y su summary queda abajo como registro. La ronda QA de 6.11 sigue cerrada
en local (beta.6, sin desplegar); su deuda declarada —Change Embedder y `%` de progreso HF— quedó
absorbida por las tajadas S5 y S6 de 6.12.

### Phase 6.12 — Wizard CLI de consola (7 tajadas verticales)

* **Estado (2026-12-02): CERRADA — 7 tajadas S1–S7 entregadas**, con gate C0 superado por FTR del
  dueño el 2026-12-01; sustituye la TUI full-screen por un wizard CLI de consola. El texto anterior
  «EN CURSO» queda como historial; el precedente de fase iniciada con ADRs aún Proposed fue Phase 6.5
  (2026-11-18).
* **Cierre C7 (2026-12-02):** S1 menú en consola · S2 crate sin pantalla · S3 progreso `indicatif` ·
  S4 Ctrl+C por alcance · S5 embedder sin preselección · S6 descarga honesta · S7 `remove` canónico,
  config en la raíz y retiro de `ratatui`/`crossterm` (quedan `dialoguer`/`indicatif`). Recuento final
  de **71 tests UI**: S1 14 · S2 10 · S3 15 · S4 16 · S5 16 (el plan preveía 77; `int_ui_screen_ownership`
  se retiró y `e2e_progress_pty` se añadió en C3).
* **Gates finales de S7:** `just rust-wheel-verify` · `just rust-test-filter maintenance` ·
  `just test-mcp-wire` · `just python-test-file rag_status` · `just quality` · `just rust-ci` ·
  `just md-lint` · `just mermaid-check` (receta nueva) y `git diff --check`. `just ci` y
  `just coverage` se ejecutaron en local y quedaron en verde: `just ci` exit 0 (dos corridas previas
   destaparon asertos obsoletos de `trust_remote_code` y de `INDEX_EMPTY` sin modelo, corregidos en
   `f7378ed`/`a3171fe`) y `just coverage` exit 0 con **96 %** (gate 95 %), una sola corrida. Ninguno
   corrió en GitHub Actions.
* **Límites declarados:** sin descarga HF real (corrida `#[ignore]` no ejecutada), sin Windows ni
  `uvx` desde PyPI, sin push/tag/Release/PyPI; primera release **target declarada** `0.1.0-beta.7`.
* **Fuente (se cita, no se reescribe):** [adr-019](adr/adr-019-asistente-cli-consola.md),
  [adr-020](adr/adr-020-catalogo-embedders-sin-default.md) y
  [adr-021](adr/adr-021-config-tepochcalli-toml.md) — los tres **Accepted 2026-12-01**; las
  enmiendas Accepted 2026-12-01 de `specs/spec-installer-wizard.md`, `specs/spec-embeddings.md`,
  `specs/spec-vault-structure.md`, `specs/spec-mcp-server.md` y
  `specs/spec-payload-permissions.md` (en curso); [APPFLOW.md](APPFLOW.md) §Journey destino v2
  (tabla V↔F, 18 pantallas V-01…V-18) y `docs/backlog/wizard-cli-flujo-consola.md`
  (US-V01…US-V18).
* **Objetivo:** retirar `ratatui` 0.30 / `crossterm` 0.29 y operar por consola con `dialoguer`
  0.12 + `indicatif` — dependencia autorizada el 2026-12-01 como enmienda de ADR-014 §4.3 — con
  progreso y descarga honestos, Ctrl+C por alcance, embedder sin preselección, config blindada
  en `.tepochcalli/tepochcalli.toml` y `remove` canónico.
* **Orden:** cada tajada deja el crate compilando y `just rust-ci` verde; S2 extiende su gate
  ANTES de borrar nada; S7 cierra crate y documentación.
* **C4.5 (2026-12-02) CERRADO — calpulli solo documental:** decisiones del dueño escritas en la
  `## Enmienda 2026-12-02 (Accepted)` de [ADR-019](adr/adr-019-asistente-cli-consola.md), en las
  «Preguntas abiertas — resueltas» de [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) y
  [ADR-021](adr/adr-021-config-tepochcalli-toml.md), en las 5 specs y en
  `docs/backlog/wizard-cli-flujo-consola.md`; registrado en `docs/BACKLOG.md` §8. V-18 avisa antes
  de compensar y permite **salida forzada** (`EXIT=130`, con restos posibles), V-05 sale sin
  rollback ni escritura; `trust_remote_code` por `id`+SHA, ID del usuario canónico en V-10…V-13 y
  **sin aviso** de config vieja. Esta enmienda prevalece sobre el texto de S4 que decía «V-18 no
  cancelable» y «ignora Esc y un segundo SIGINT». **S5 queda desbloqueada** tras C4.5; entrega solo
  documental, sin código, tag, Release ni PyPI.
* **C5.5 (2026-12-02) CERRADO — calpulli solo documental:** orden del dueño de retirar el
  default/fallback de MiniLM en la documentación viva —**no hay modelo default ni preseleccionado**;
  sin modelo configurado, RAG `degraded` con `provider none` y `E_NO_EMBEDDER`—, sin inventar un
  modelo cuando el TOML está incompleto y **sin proponer**
  `ibm-granite/granite-embedding-748m-vision-r2` (multi-vector, `custom_code`, columna
  single-vector): sigue **RECHAZADO** en README, sin fila en catálogo ni tabla de tiers. ADR-020
  enmendada in place; históricos intactos (CHANGELOG, diagnosis, R-020, TD-76, ADR-006/007/008/015/016
  y la instantánea congelada del dueño). Entrega solo documental, sin código, tag, Release
  ni PyPI.

```mermaid
graph LR
    S1["S1 menu en consola"] --> S2["S2 crate sin pantalla"]
    S2 --> S3["S3 progreso indicatif"]
    S3 --> S4["S4 Ctrl+C por alcance"]
    S4 --> S5["S5 embedder sin preseleccion"]
    S5 --> S6["S6 descarga honesta"]
    S6 --> S7["S7 remove, config y cierre"]
```

#### S1 — Menú V-01…V-05 y V-17 en consola

* **Objetivo:** menú y confirmaciones operables con `dialoguer` en bloques secuenciales con
  limpieza entre pantallas desde el 2026-12-04 (antes «scroll natural», derogado por la
  [enmienda de ADR-019](docs/adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04):
  ↑/↓/Tab/Enter, la razón de bloqueo en texto, V-05 «No» vuelve al menú sin escribir nada y
  V-17 no espera tecla.
* **Tareas:** T1 — `cli/home.rs`: mueren `wait_key` en `:125` y `:335`; reetiqueta `:162`.
  T2 — `adapters/ui.rs`: retiran los `if is_terminal()` de `:125,:134,:149`; la sonda de `:9`
  sobrevive (la consume S3). T3 — `ports/ui.rs`: superficie intacta, el menú se sirve con el
  contrato actual. T4 — tests: reescribir `int_ui_menu` (8), retirar `int_ui_screen_ownership`
  (10) — sin pantalla alternativa no hay dueño de frame que probar —, reescribir
  `e2e_install_tty` (3) bajo PTY con `script(1)` y ajustar `tests/common/helpers.rs`.
* **Criterio de aceptación:** corrida en PTY real: V-01…V-04 navegables, bloqueo de V-05 con
  razón visible en texto, «No» sin escritura, V-17 sin espera de tecla.
* **Verificación:** `just rust-test-filter menu` · `just rust-test-filter e2e_install_tty` ·
  `just rust-ci`.
* **Retira:** la clase de bug B2 (espera de tecla sin TTY) en el camino interactivo.
* **Deja:** `ui_ratatui.rs`/`ui_selection.rs` siguen vivos porque aún dan el progreso; mueren en S2.
* **Demo:** en un PTY, el menú muestra la razón en texto, ↑/↓/Tab/Enter navegan, «No» regresa
  sin tocar disco y V-17 sale sin pedir tecla.

#### S2 — El crate olvida teclas y pantalla

* **Objetivo:** borrar la TUI del crate y poner la frontera bajo gate arquitectónico antes de
  tocar el disco.
* **Tareas (orden OBLIGATORIO):** T1 — PRIMERO extender `FORBIDDEN` de
  `tests/int_architecture.rs:186-192` (`application_has_no_infra_imports`) con `use ratatui`,
  `use crossterm`, `use dialoguer`, `use indicatif`, `use crate::ui_ratatui`,
  `use crate::ui_selection`, con evidencia RED→GREEN: import plantado ⇒ test rojo; retirado ⇒
  verde. T2 — después borrar `adapters/ui_ratatui.rs` (493 líneas) y `adapters/ui_selection.rs`
  (405). T3 — reescribir `ports/ui.rs:106-316` sin `DialogKey`/`Dialog`/`DialogOutcome`/
  `DialogHandle`/`ACTIVE_DIALOG`; `ACTIVE_PROGRESS:80-100` queda reducido a contador de etapas.
  T4 — desencajar `crossterm` de `cli/install.rs` e `install_phases.rs`. T5 — tests:
  `int_ui_layout` (6) fuera; `int_failure_frame_contract` (4) reescrito al contrato
  «panel = texto impreso con la causa real».
* **Criterio de aceptación:** grep de `ratatui|crossterm` vacío **fuera de `Cargo.toml`**; el
  gate atrapa cualquier import reintroducido.
* **Verificación:** `just rust-test-filter architecture` · `just rust-ci` · grep de
  `ratatui|crossterm` vacío fuera de `Cargo.toml`.
* **Retira:** 898 líneas del dueño-costoso del TTY y congela la frontera bajo gate.
* **Deja:** a propósito las líneas `Cargo.toml:21,23` (`ratatui`/`crossterm`) — su borrado es
  S7 (decisión del dueño 2026-12-01).
* **Demo:** borrados `ui_ratatui.rs` y `ui_selection.rs`, `just rust-ci` sigue verde; plantar
  `use ratatui` en `src/application/` pone el gate rojo.

#### S3 — Progreso con `indicatif`

* **Objetivo:** el progreso dice la verdad: barra por hitos monótonos, spinner, cronómetro
  inyectado y ETA **solo con total declarado**.
* **Tareas:** T1 — `indicatif` entra en `Cargo.toml` con `Cargo.lock` en el MISMO commit.
  T2 — implementar `run_stages`/`run_cancellable` sobre `ProgressSpec` (`ports/ui.rs:321-362`
  intacto). T3 — cero secuencias ANSI cuando `!IsTerminal`. T4 — reescribir `int_ui_progress`
  (7), `int_progress_spec` (6), `e2e_progress_no_tty` (1).
* **Criterio de aceptación:** con TTY, barra de hitos crecientes y ETA solo si el total es
  real; sin TTY, las mismas líneas planas sin ANSI; nunca un porcentaje inventado.
* **Verificación:** `just rust-test-filter progress` · `just rust-ci`.
* **Retira:** el progreso mentiroso.
* **Deja:** el caso de la descarga HF queda para S6.
* **Demo:** una corrida larga muestra barra monótona con ETA solo cuando hay total; la misma
  corrida redirigida a archivo imprime texto plano con la misma información.

#### S4 — Ctrl+C por alcance

* **Objetivo:** cancelar según el alcance: prompt ⇒ **exit 41 inmediato sin rollback**; fase que
  escribe o descarga ⇒ `CancelToken` + `kill_group` y **V-18 no cancelable** (Esc y un segundo
  SIGINT se ignoran durante la compensación), con barra, `elapsed_ms` y assert «sin restos».
* **Tareas:** T1 — separar los dos alcances del SIGINT en el wiring. T2 — reescribir
  `int_cancel_compartido` (8), `int_cancel_scopes` (6), `int_gate_cancel` (2). Intocables:
  `adapters/std_proc.rs:29-58` (`SigintGuard`), `:103` (`process_group(0)`) y `:124-131`
  (`libc::kill(-pid, SIGKILL)`) y `domain/error.rs:89-111` (salidas 41/46) quedan **intactos**;
  `libc`/`signal-hook` no se tocan.
* **Criterio de aceptación:** rollback **≤15 s medido** (la mediana de beta.5 fue 15,0 s); V-18
  inmune a Esc y segundo SIGINT; demo PTY documentada con `kill -INT`.
* **Verificación:** `just rust-test-filter cancel` · `just rust-test-filter gate_cancel` ·
  `just rust-test-nonet` · `just rust-ci` + demo PTY.
* **Retira:** la cancelación ambigua: el SIGINT que no distinguía prompt de fase y podía dejar
  compensación a medias.
* **Deja:** nada nuevo — las salidas 10-46 quedan intactas por diseño.
* **Demo:** `kill -INT` en un prompt sale con 41 al instante sin rollback; `kill -INT` en una
  fase que escribe muestra V-18 con barra y `elapsed_ms`, ignora Esc y un segundo SIGINT, y el
  assert «sin restos» pasa en ≤15 s.

#### S5 — Embedder sin preselección y `revision` por SHA

* **Objetivo:** catálogo sugerido **sin cursor sobre ninguna fila**: `recommended_flag` sale del
  contrato (decisión del dueño; reemplaza ADR-007 D7.2 en este punto, enlazado desde ADR-020) y
  la orientación queda solo como badge `Recomendable: ✅/⚠️/⛔` calculado con peso medido +
  hardware (`docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md:172,205,261`).
* **Tareas:** T1 — `presets.toml:3` pierde el sufijo «(default)» y `:14,:30` pierden el campo
  `recommended_flag`. T2 — badge de orientación desde peso medido + hardware. T3 — guarda dura:
  `revision` no-SHA (40 hex) **rechazada antes del primer connect**, con espejo en
  `flow/tepochcalli_flow/config.py`. T4 — filtro de etiquetas HF
  (`other=embeddings|text-embeddings-inference|text-embeddings|embedding`) verificado con
  dobles locales (como `int_embedder_menu::hf_meta`). T5 — el prompt sugiere
  `ibm-granite/granite-embedding-311m-multilingual-r2` como modelo recomendado (enmienda del dueño
  2026-12-02): es texto del placeholder, no fila de catálogo ni preselección. T6 — reescribir
  `int_embedder_menu` (16;
  los de avance de descarga migran a S6).
* **Criterio de aceptación:** el menú abre sin fila preseleccionada y sin «default»; una
  `revision` que no sea SHA de 40 hex no llega a la red; el badge refleja peso + hardware, no
  un default oculto.
* **Verificación:** `just rust-test-filter embedder_menu` · `just rust-model-check` ·
  `just rust-ci`.
* **Retira:** el default implícito del catálogo (ADR-020 Proposed) y las revisions sueltas.
* **Deja:** los tests de avance de descarga de `int_embedder_menu` los consume S6.
* **Demo:** abrir el menú de embedder: nada arranca con cursor, MiniLM es una fila más con su
  badge, y teclear `main` como `revision` falla antes de tocar red.

#### S6 — Descarga honesta y acotada

* **C6 (2026-12-02): CERRADA en código.** T1–T5 entregadas: `dry_run` con `allow_patterns` de
  `list_repo_tree` (sin `onnx`/`openvino`/`tf`/`pytorch`), sin total ⇒ texto de estado, nunca `%`;
  `probe-custom-code` metadata-only con `--revision` SHA; guarda `custom_code` denegada por omisión
  (aviso con los `.py`, repo+SHA y el riesgo, `--trust-remote-code` y constancia en
  `.tepochcalli/tepochcalli.toml`), bloqueo tipado 43-45 bajo `--non-interactive` sin escribir modelo
  ni heredar la concesión; campo aditivo `trust_remote_code` (bool) en `rag_status` con el orden de
  claves intacto. **Gates verdes:** `just quality` (731), `just rust-ci` (570), `just md-lint` (0),
  `git diff --check`. El rojo intermitente de F8 resultó ser un test obsoleto desde C5.5 (vault sin
  TOML ⇒ `Degraded`, no `Ok`): se actualizó el test, no se relajó el contrato. **Límite declarado:**
  no se ejecutó la corrida real `#[ignore]` de ~90 MB (sin descargas autorizadas; `just
  rust-model-check` queda como gate explícito); `revision=None` no se puede sondear.
* **Objetivo:** el porcentaje tiene denominador real, los patrones acotan lo que baja y el
  «resume» deja de contarse como garantía.
* **Tareas:** T1 — Python `model_store.py`: `snapshot_download(dry_run=True)` ⇒ denominador =
  suma de `will_download`; `allow_patterns` derivado de `list_repo_tree(revision=<sha>)`
  excluyendo `onnx|openvino|tf|pytorch` (el repo MiniLM completo son 4,62 GB frente a los
  470 MB del peso); sin total ⇒ **estado, no %**. T2 — reescribir a verdad los comentarios y
  asserts de «caché reanudable» (`model_store.py:9-12,98`; `embedder_gate.rs:102,116-118,243-244`):
  en `huggingface_hub` 1.33.0 no hay reanudación entre procesos (el parcial
  `<etag>.<nonce>.incomplete` se borra en el `finally`), solo reintentos `Range:` dentro de la
  corrida. T3 — test de regresión de clasificación por MRO para `IncompleteSnapshotError`
  (`flow/tepochcalli_flow/__main__.py:66-77`; no añadir el nombre al frozenset). T4 — guarda
  `custom_code`/`auto_map`: **denegar por omisión**, con lista de los `.py`, confirmación
  explícita que nombre repo+SHA, fuerza pineo SHA y deja constancia; bajo `--non-interactive` ⇒
  **bloqueo con error tipado en la banda 43-45 sin código nuevo**, sin herencia silenciosa de
  concesiones; única excepción: cargar un snapshot `<slug>@<sha>/` ya materializado. T5 — hook
  `tqdm_class` → stderr → barra V-13; campo aditivo `trust_remote_code` en `rag_status` con su
  contract test.
* **Criterio de aceptación:** corrida real `#[ignore]` contra un repo chico (~90 MB) con %
  verificado contra el `dry_run`; repo con `auto_map` bloqueado en `--non-interactive`; cero
  textos «se reanuda/retoma la descarga».
* **Verificación:** `just python-test-file model_store` · `just python-typecheck` ·
  `just quality` · `just rust-test-filter embedder_gate`; `just test-engine` y
  `just test-mcp-tools` **locales e informativos (TD-38)**.
* **Retira:** la deuda declarada de 6.11 del `%` de progreso HF y el mito del caché reanudable.
* **Deja:** límite declarado: la corrida real usa un repo chico (~90 MB) — **nunca** se exige
  un modelo de 15 GB.
* **Demo:** contra el repo chico la barra avanza sobre el total del `dry_run` y no baja nada de
  onnx/tf/pytorch; un repo con `auto_map` sale con error tipado en la banda 43-45 bajo
  `--non-interactive`.

#### S7 — `remove` canónico, config blindada y cierre

* **Objetivo:** cerrar el flujo destino: la ruta nueva de config viaja en la MISMA tajada que
  sus guardas, `remove` es canónico y el crate se libra de las deps del TUI.
* **Tareas:** T1 — `CONFIG_RELPATH`/`config_path()` a `.tepochcalli/tepochcalli.toml`
  (`flow/tepochcalli_flow/config.py:42`; `embedder_config.rs:16,78,95`, permisos `600` intactos)
  y contract tests de `rag_status.config.path` sincronizados. T2 — gitignore **por fichero** en
  `.gitignore:221-225` y `obsidian-workspace/.gitignore:22-26`; anclaje exacto del `forbidden`
  de `Justfile:492-494` (hoy `grep -qF` con substring: cazaría `tepochcalli.toml.example` si la
  regla nueva se escribe ingenuamente) y **verificador bidireccional** en
  `just rust-wheel-verify` (el `.toml` real ausente, el `.example` presente); prueba
  `git ls-files -- obsidian-workspace | grep -x 'obsidian-workspace/.tepochcalli/tepochcalli.toml'`
  vacío. T3 — **sin migración** de vaults con la ruta vieja: detectar + avisar + pedir
  re-entrada en `config embedder` (decisión del dueño); no existe `config --migrate`. T4 — regla
  **`deny`** global sobre la ruta en `obsidian-workspace/opencode.json` (hoy `read * allow` en
  `:1506`) con exclusión del `.example`, según la enmienda Proposed de
  `specs/spec-payload-permissions.md`; `tests/unit/test_payload_permissions.py:51,206-208` pasa
  de aserto GAP a aserto deny. T5 — `UNINSTALL_BACKUP_SCOPES` (`maintenance.rs:54-59`) y los 3
  textos de «posible API key» (`:275,310,324`; `commands.rs:289`) siguen a la ruta nueva, con
  test «instala → clave ficticia → remove → el backup contiene la clave». T6 — `remove` canónico
  (`main.rs:44`, spec gemela en `cli/commands.rs:38-43`) + alias `uninstall`/`desinstall` con
  aviso de deprecación que nombra `remove` y caduca en **`0.1.0` estable**; renombrar los 5
  targets de test con `desinstall`/`uninstall`. T7 — **borrado final de `ratatui`/`crossterm` de
  `Cargo.toml:21,23`** (consumidores cero desde S2/S4); primera release target declarada
  **`0.1.0-beta.7`**. T8 — cierre documental: fila §8 del BACKLOG, esta sección de WORKFLOW y
  **nace la receta `just mermaid-check`** — verificado 2026-12-01: hoy NO existe
  (`grep -in mermaid Justfile` vacío) — para validar los diagramas del lote.
* **Criterio de aceptación:** config nueva + gitignore por fichero + anclaje + verificador +
  `deny` viajan en la misma tajada; `remove` manda y los alias avisan; `cargo build` verde sin
  las deps del TUI.
* **Verificación:** `just rust-wheel-verify` · `just rust-test-filter maintenance` ·
  `just test-mcp-wire` · `just python-test-file rag_status` · `just quality` · `just rust-ci` ·
  `just md-lint`.
* **Retira:** la ruta `.tepochcalli/config/`, la canonicidad de `uninstall`/`desinstall` y las
  dos deps del TUI.
* **Deja:** deuda aceptada: sin migración automática del config viejo (re-entrada manual); el
  bump/tag/Release queda al prep de release.
* **Demo:** `tepochcalli remove` respalda la clave ficticia en el backup y `uninstall` imprime
  el aviso nombrando `remove`; `git ls-files -- obsidian-workspace` no lista el `.toml` real y
  `just rust-wheel-verify` falla si falta el `.example`.

* **Criterios de salida de la fase:**
  * grep de `Clear|EnterAlternateScreen|wait_key` vacío en `crates/tepochcalli/src`.
  * grep de `ratatui|crossterm` vacío en el crate, incluidas las líneas de `Cargo.toml`.
  * `int_architecture.rs` probado RED→GREEN (import plantado ⇒ rojo; retirado ⇒ verde).
  * Salidas 10-46 intactas, con `libc`/`signal-hook` presentes en el lock.
  * grep de `.tepochcalli/config` vacío salvo histórico documentado.
  * Verificador de rueda bidireccional verde y `git check-ignore -v` de fichero en las dos capas.
  * Cero textos «se reanuda/retoma la descarga» — ojo: `--resume` del wizard es otra cosa y
    sobrevive.
  * `revision` no-SHA rechazada antes de tocar red.
  * Los 71 tests UI quedan redistribuidos con recuento cerrado: S1 8+6 = 14, S2 6+4 = 10,
    S3 7+6+1+1 = 15, S4 8+6+2 = 16, S5 16 → 71 (S1 bajó de 21 y S3 subió de 14 con el e2e PTY).
* **Gates:** `just rust-ci` verde por tajada; `just quality` si la tajada toca Python;
  `just ci` (20:58–45m49s) y `just coverage` (50m46s) **una vez al cierre de fase** — ambos
  prohibidos en CI por regla del dueño.
* **Fuera de alcance:** Windows (TD-52), VM limpia, descarga HF de un modelo pesado,
  `just ci`/`just coverage` en CI, bump/tag/Release/PyPI, re-numeración de D-006/D7.1.

#### Pase de refactor posterior al cierre (2026-12-03)

Orden del dueño sobre **todo** lo implementado en la fase, tras cuatro auditorías en paralelo
(arqueología, calidad, Rust y Python). No cambia contratos: cierra dos P0 de la misma clase
—el swap podía escribir `model = ""` con exit 0 y escribía la config antes de materializar el
modelo—, deduplica la política del id libre, la cola del gate, el walker del payload y el par
`model\0api_key`, tipa `Provider`, retira el clúster sidecar de GitHub Releases (enmienda de
ADR-014) y alinea `model_store` con el predicado del read path.

* **Cerradas:** TD-63 (`unpack_external`), TD-67 (`walk_tree` + `EntryPolicy`), TD-74 (la falsa
  caché reanudable).
* **Declarado:** `install_phases.rs` en 716 líneas (tramo 701-1000 de `CODE_STYLE`, con
  justificación y advertencia en cabecera; próximo corte: los adaptadores `CancelAware*`); el
  prólogo ×4 de `commands.rs` se conserva porque el orden `--confirm`/`tty_ok` difiere por
  comando y decide exit 2 vs 41 (ahora pinned por 4 tests e2e).
* **Altas:** TD-78 (rama `model=""` sin semántica fijada), TD-79 (mappers 30↔31), TD-80
  (flake de `TEPOCHCALLI_PAYLOAD_DIR`).
* **Gates:** `just quality`, `just rust-ci` por lote y `just ci` completo al cierre del pase.

#### Review de cinco ejes (2026-12-03)

Segunda orden del dueño: revisar **todo** lo implementado en la fase con el protocolo de cinco
ejes (correctitud, legibilidad, arquitectura, seguridad y rendimiento), no solo simplificarlo.
Arquitectura salió limpia de fondo —los cinco puertos tienen implementación de producción, de
test y se reciben como `&dyn`; la TUI no deja código—, y el motor Python no amenaza ninguno de
los tres criterios numéricos. Lo que sí apareció:

* **Crítico**: la descarga del motor honraba `trust_remote_code` del TOML, de modo que un
  `index_refresh` podía ejecutar el `.py` de un repo sin consentimiento por corrida.
* **P1**: pérdida del config en un swap abortado con el fichero ilegible · Esc en F6 sin rollback
  tras escribir F3-F5 · Ctrl+C sin efecto en swap/remove/update/reindex · badge imposible de
  calcular (sin `?blobs=true` no llega ningún tamaño; `bge-m3` no publica `safetensors`) ·
  `.tmp` del config a 0644 con la clave dentro · plantilla que enseña a crear 0644 · `uv` sin pin
  en `publish.yml` · headless sin forma de instalar un modelo.
* **No arreglado por decisión del dueño**: `shell` deny de ruta exacta y `edit` inline por agente
  que gana al global; el límite está pineado por test para que un cambio futuro lo actualice a propósito.

Gates del cierre: `just quality` (750 tests) y `just ci` completos antes de integrar.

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
| S3 | Install en I1 payload+merge→I2 modelo→I3 TOML→V-19/I4 venv→I5 deps+gate+`index-meta.json` con `revision`; `--skip-model`, `--resume` por etapa y `.install-state` legacy b10 mapeado (L, mayor) | `install --skip-model --non-interactive` ⇒ orden I1→I3→I4→I5 y `MODEL_DIR` intacto; SIGINT en I5 y `--resume` reanuda en I5 sin re-descarga; «No» en V-19 ⇒ V-18 muestra «Kept: `<snapshot>`» (P2) | reescritura de los 323 tests (`e2e_install_*`, `int_install_f4_f5`, `int_phase_f7/f8`, `int_cancel_*`, `int_rollback_*`) con `Stage`; `just rust-ci` | `domain/phase.rs`→etapas, `cli/install_phases.rs`, `application/{installer,resume,rollback,phase7,phase8}.rs`, `cli/flags.rs` (`--skip-model`; hoy solo `--non-interactive/--confirm/--keep-previous`); división de `specs/spec-installer-wizard.md` (689 líneas) | TD-85 (grep F1–F8 vacío en `src/`) · TD-83 |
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
