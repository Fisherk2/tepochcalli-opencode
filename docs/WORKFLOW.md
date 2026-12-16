# Implementation Plan — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Arquitecto (entrevista /spec) | **Methodology:** Especificación-driven, fases con gates (doc para `/plan`)

> Cada fase tiene: objetivo, entregables, dependencias, métricas de cierre y **gate** — la fase
> siguiente NO arranca sin gate verde. Los contratos (specs) se congelan en Phase 0; cambiar
> un contrato en vuelo requiere ADR, no solo código.

**Estado:** el cierre de cada fase está en la tabla de completadas y terminadas de §2. El gate de
GitHub Actions corre desde 2026-11-24 (`gitleaks`/`python`/`rust` verdes). Las fases posteriores
quedaron cerradas en local; las betas `0.1.0b12`–`0.1.0b15` se publicaron solo en PyPI (§2).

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
| 1 | Terminada | p95 con n=10 colapsaba al máximo; `RecursiveSplitter` mide bytes; Docling 49–51 s/30 págs frente a 5–30 s de la spec | Publicar siempre n + método; separar medición y `slow`; TD-2 con la cifra medida (TD-2) |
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
| 6.9 | Terminada | Doble dueño del TTY en F6; ETA dentro del spinner; banner con guion; k/j no escribibles en diálogos; foco invisible a 20x6 | Watcher único dueño del frame, tres zonas responsive, banner semántico, selección antes de F3 con gate tras F5, secretos sin eco, avisos con ack; bump `0.1.0-beta.4` en 11 ficheros; `just ci` 9/9 verde + PTY real; GO sin deploy (`docs/diagnosis/fix04-tui-f6-solapamiento-y-eta.md`; `specs/spec-installer-wizard.md` enmienda 2026-11-25; `CHANGELOG.md`; commits `03525ac`..`61c5a70`) |
| 6.10 | Terminada | F6 agotaba el plazo de 300 s y aplanaba la causa a «compensated»; Esc/Ctrl+C no era cooperativo, dejaba `uv` huérfano y el rollback secuencial tardaba minutos | Timeout 900 s + `WizardError::Timeout` (salida 46, stderr real); `CancelToken` compartido en F3/F4/F5/F7 + refresh, watcher vivo, SIGINT→token y `process_group(0)`/`kill(-pid)`; caché HF `.cache/` reanudable; rollback paralelo con `elapsed_ms` y aviso visible. **Mediana 15,0 s** (12.203 / 15.285 / 15.007 ms sobre 101.505 entradas) aceptada, NO <5 s; sin progreso por entrada y compensación fuera de `work()`; HF real no demostrada (demo con dobles), sin `%`; banner duplicado, teclas k/j, mensaje 📂, Change Embedder y progreso HF con % quedan para 6.11 (Fase B). Bump `0.1.0-beta.5` en 11 ficheros; `rust-ci`, `quality`, `md-lint` 0 issues y los 9 tramos de `just ci` locales en verde; sin tag/Release/PyPI ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md); spec enmienda 2026-11-27; `CHANGELOG.md`) |
| 6.11 (ronda QA parcial) | Cerrada en local · 2026-11-30 (`0.1.0-beta.6`, sin desplegar) | De la Fase B de 6.10 quedaban banner/k/j/📂; además un 404 del asset agotaba el timeout de descarga y el aviso de cancelación esperaba tecla | A1 ruta resuelta `📂` en la franja inferior + `sin instalar` en el header, sin banner duplicado; A2 navegación ↑/↓/Tab sin `k`/`j` (inputs intactos); B1 `probe_asset` HEAD ~8 s status-aware ⇒ 404 = salida 20 con URL antes del primer write; B2 `Cancel ⇒ Aborted` + SIGINT en el watcher y H11 sin espera de tecla (**300,7 ms** al resolver el diálogo). Bump one-version a beta.6; `just rust-ci` verde (565 tests), sin ADR nuevo. 404 verificado para beta.5: Install sigue fallando hasta que exista el asset; **sin tag, Release ni PyPI**. Siguen abiertos Change Embedder y `%` de progreso HF ([fix05](diagnosis/fix05-regresiones-wizard-beta4.md); spec enmienda 2026-11-30; `CHANGELOG.md`) |
| 6.12 (wizard CLI de consola) | Cerrada en local · 2026-12-02 (`0.1.0-beta.7` preparada 2026-12-03, sin publicar) | La TUI full-screen, el catálogo de presets y el default MiniLM contradecían ADR-019/020; el review de cinco ejes destapó que la descarga heredaba `trust_remote_code` y que un config ilegible se borraba al abortar un swap | 7 tajadas S1–S7 y 71 tests UI: menú de consola V-01…V-18, retiro de `ratatui`/`crossterm`, `indicatif` con `%` solo sobre total real, Ctrl+C por alcance y `remove` canónico; embedders sin default con badge ✅/⚠️/⛔ sobre metadatos HF reales y config `600` en la raíz del runtime. Correcciones del review en `52a6602`, `c3ecf1a`, `9ca87a5` y `262bb43`; `just ci` exit 0 y `just coverage` 96 %. Bump one-version en 11 ficheros y `## [0.1.0-beta.7]` en el CHANGELOG; **sin tag, Release ni PyPI** (`CHANGELOG.md`) |
| 6.12 UI (corrección post-beta.7) | Cerrada en local · 2026-12-04 (`0.1.0-beta.8` solo preparada, sin publicar) | El dueño probó la rueda publicada y vio las V-* acumuladas como un log: selector invisible, V-14 antes de la confirmación, sin grafo de 6 rutas y V-18 sin bloque común ni retorno al menú tras un 41 | Bloque común y limpieza `\x1b[H\x1b[2J\x1b[3J` en cada transición (enmienda 2026-12-04 de ADR-019, que deroga el scroll natural); V-05 con Si/No visible, V-11/V-12 antes de V-05 vía buzón, V-14 tras la confirmación sin barra, grafo pintado desde dato puro y V-18 limpia que vuelve al menú. 6 commits `df0a502`..`198a3f8`; `just md-lint`/`quality`/`rust-ci` verdes; limitaciones declaradas en `CHANGELOG.md` (entradas directas con `stage_header`, V-09 con swap `provider=none` + GC y retorno tras 41 cubierto por rama, no PTY) |
| Ola b9 (implementación) | Cerrada en local · 2026-12-04 (`0.1.0-beta.9` preparada, sin publicar) | `0.1.0b8` mostró UI en español, `Esc` ambiguo en las cajas de texto, sin tamaño de descarga antes de confirmar, descarga con pesos que no se usan (`openvino_model.*`), barra `tqdm` muda en pipe y rollback journal+backup costoso (Remove >1 min) | [ADR-022](adr/adr-022-instalacion-staging-atomico.md) staging atómico sin journal ni backup (`df08222`); UI inglesa con `Esc`→menú, cabecera con modelo+device y peso dinámico por modelo+revisión (`73f2dc2`, `3d9a3af`); descarga filtrada, `tqdm` en stderr no-TTY y caché hub descartable (`075d639`); stderr en vivo y sub-hitos con tiempo en F5/F6/F7/H7/H8 (`b91947a`, `67ad351`); timeout F8 configurable (`f06cba1`); paneles de reindex y cadenas de diagnóstico en inglés (`41cc099`, `b6b66dc`, `f85d5d2`); registro y bump en `2da97e1`/`ade320e`. **Gates**: `just ci` **exit 0** en **1h05m39s** — `quality` 11m08s (754 unit), `test-mcp-tools` 82 tests/1028 s, `test-mcp-wire` 28/526 s, `test-engine` 80/1113 s, `test-converter` 12/92 s, `test-acceptance` 10/4 s, `bench-smoke` Δ 1420 ms < 10 000 ms, `rust-ci` 7m07s con 0 failed; los tramos de 1028 s y 1113 s exceden su tope de 600 s por **TD-38** ya declarado. `just rust-wheel-verify` exit 0: `tepochcalli-0.1.0b9-py3-none-manylinux_2_39_x86_64.whl` (6 096 512 B), payload 836 ficheros = `git ls-files`, versión `0.1.0-beta.9` dentro del wheel y `uvx --from` la reporta; guard `tag == Cargo.toml == CHANGELOG` simulado, cuadra. Objetivo ≤15 min del modelo recomendado **sigue pendiente de medición**. Implementación y artefacto verificados; **publicación pendiente de orden expresa**, sin tag, push ni Release |
| Ola b10 (implementación) | Cerrada en local · 2026-12-04 (`0.1.0-beta.10` preparada, sin publicar) | La instalación de `0.1.0b9` tardó **22:36** más **4:24** de compensación; F7 se ofrecía sin índice útil, el panel de fallo no mostraba la causa, el Summary afirmaba lo no verificado, el progreso se congelaba y el log no avanzaba; la corrida previa (sobre `09c3dcd`) falló solo en `test-engine` por `TimeoutExpired` de 300 s en dos lanzamientos de `tepochcalli_flow.verify` (~250 s de import del stack con 3 workers xdist) | Entrega por función: F7 sin índice (`039bd3f`); panel con `status:`/`detail:` (`8cb53dc`); Summary honesto (`4d63990`); compensación con progreso (`54712d0`); log incremental (`7a98d14`); F8 estructural (`ab18b0b`); spec wizard + TD-82 (`cbf00b5`); spec embeddings (`5e3cbc7`); APPFLOW (`e94b5e7`); registro (`c22c6db`); bump + CHANGELOG (`09c3dcd`); calibración de tests con `VERIFY_TIMEOUT_S = 900` en cinco lanzamientos de dos ficheros (`daae7c5`). **Gates**: `just ci` **exit 0** en **42m48s** (17:55:11 → 18:37:59; envelope 20:58–45m49s) con ocho tramos — `python-sync` 0,04 s; `quality` ~65 s (754 unit; mypy 42 ficheros; ruff 302); `test-mcp-tools` 82/921 s; `test-mcp-wire` 28/397 s; `test-engine` 80/838 s (3 workers xdist); `test-converter` 12/82 s; `test-acceptance` 10/4 s; `bench-smoke` Δ **1.492 ms** < 10.000; `rust-ci` ~3,6 min con 0 failed y 3 ignored por red; `payload-lock-check` 142 packages; `md-lint` 0/78. `just rust-wheel-verify` exit 0: `tepochcalli-0.1.0b10-py3-none-manylinux_2_39_x86_64.whl` (6 107 762 B), 841 entradas con 836 del payload = `git ls-files`, `Version: 0.1.0b10` y `uvx --from` → `0.1.0-beta.10`; guard `tag == Cargo.toml == CHANGELOG` simulado, cuadra. **El objetivo ≤15 min total / ≤10 min modelo sigue sin medir en una instalación real** (presupuesto estimado **7,3–13,5 min**). Implementación y artefacto verificados; **publicación pendiente de orden expresa**, sin tag, push ni Release |
| 6.13 (etapas por operación) | Cerrada en local · 2026-12-08 (7 tajadas S1–S7 en `fix/tui-issues`, `be99f7a`..`15c2612`; target `0.1.0-beta.11`, sin publicar) | Enum F1–F8 → `Stage` I/U/C/D/R + `MODEL_DIR` plural con techo `rag_status` 220 (ADR-025); descarga por CLI-HF; auto-GC retirado; log por niveles + CUDA visible | S1 MODEL_DIR+payload · S2 downloader `uvx hf` · S3 Install I1–I5 (323 tests a `Stage`, split wizard 365 + historial 375) · S4 Update U1–U5 (backup 2 ficheros) · S5 Change/Delete C/D (`swap.rs`/`embedder_gc.rs` borrados) · S6 Remove R1–R4 (Finish removal) · S7 log `tracing` + CUDA (auditoría GO). `swap.rs`/`embedder_gc.rs` fuera: `grep gc/keep` vacío en `src`, `grep F[1-8]` solo histórico comentado (`resume.rs`). TD-82/83/84/85 cerradas (TD-83/84 verificadas, sin reapertura). Gates por tajada `rust-ci`/`quality` verdes, `int_architecture` verde. Riesgos abiertos: probe grueso I2, token no migrado (`shortcut`), C2 sin `%`/gate, heurístico staging, smoke I5, `logging.rs` 644, `shortcut` ports. **Sin tag, Release ni PyPI**; C5 (bump+CHANGELOG), C6 (`ci`/`coverage`/`md-lint`/`mermaid-check`) y C7 (`code-reviewer`) pendientes (`CHANGELOG.md`) |
| Olas b12–b15 (publicación) | Cerradas · 2026-12-10/11 | Publicar betas por orden expresa del dueño, sin tag/push/GitHub Release, con la receta autorizada | b12 (2026-12-10) y b13/b14/b15 (2026-12-11) publicadas solo en PyPI; el protocolo contractual de release por tag (`publish.yml`/`release.yml`) sigue vigente; gates, ruedas y bumps en `CHANGELOG.md` |
| Hotfix beta.17 (campo beta.16) | Implementado local · 2026-12-15; commits/despliegue pendientes de orden | Observaciones de campo R1–R5 sobre `0.1.0-beta.16` (fiabilidad del transporte MCP y del camino API, conversión con abandono, `heading: null` en PDF y coste de reindexar renombrados) | Alcance por frente: supervivencia/log (cierre de pipe limpio + log rotado 5 MB × 3); embed de lectura serializado en un loop dedicado; `api_base`/`api_version` con construcción única + probe manual de una llamada y errores de proveedor con `details.cause`; conversión síncrona cancelable a 1 h en subproceso sin huérfanos (`timeout.execution` en el payload); reporting (`index_refresh.files` solo binarios/problemas + `rag_status` aditivo); headings derivados solo donde el extracto trae ATX; memo por contenido con re-sellado de ruta. Verificación: composición completa 9/9 en 65m30s + correctores verdes (`test-engine` 85, `test-converter` 12, `test-mcp-tools` 82, `quality` 886 unit, `rust-ci` completa) + rerun post-corrector verde (`test-mcp-wire` 33 en 351 s, `test-acceptance` 10, bench Δ 1917 ms); Ship Decision revisada **GO** con la condición cumplida por el rerun (detalle y residuales en [diagnosis/beta16-field-report.md](diagnosis/beta16-field-report.md) §8) |
| Hotfix beta.19 (campo beta.18) | Implementado y verificado en local · 2026-12-15; commits/bump/publicación PyPI-only pendientes de orden | Observaciones de campo R1–R2 sobre `0.1.0-beta.18` (el gate de 1 llamada aborta con 32265 ms un refresh que el probe midió en 344 ms; el reintento tarda ~28 min y etiqueta 4 PDFs grandes como `extraction_failed` por fallos del proveedor) | Alcance por frente: gate de latencia de hasta 3 intentos en `index_refresh` (solo API: op construida una vez por refresh y reutilizada, misma medición que el probe del wizard —`embed("test")` con `perf_counter`—, cada intento acotado al umbral de 10000 ms, corte al primer OK; `add_source` exento vía `latency_gate=False`); `files[]` distingue `embed_failed` (fallos del embedder en el núcleo) de `extraction_failed` (solo extracción), con `cause` del vocabulario cerrado solo en entradas `error` y `ms` real de núcleo+sellado. Adenda D-ATTEMPTS (§8.3): timeout 120 s en escritura/lectura (constante única existente; máx. 8 intentos de capa por llamada frente a 24 a 600 s) + breaker W=3 por refresh (3 fallos embed consecutivos ⇒ latcheado: pendientes `embed_failed` con la última `cause`, sin extracción ni llamada al embedder; un éxito resetea el conteo y los núcleos en vuelo no se cancelan). Verificación: `python-test-file latency_gate` 16 passed (58,26 s; incluye el endurecimiento del Info de seguridad) y `refresh_files` 5 passed (73 s, engine real en subproceso); `quality` verde (904 unit, ruff limpio, fmt-check 328, mypy strict 44 —sin cambios Rust—); `test-engine` 85 por composición (83 passed intactos + 2 focalizados tras el ajuste de shape de `test_documents.py`); `test-mcp-tools` 82 passed sin ediciones; seguridad del diff **GO** (0 Critical/0 High/0 Medium/0 Low nuevos; 2 Info cerrados antes de publicar); barrido final `test-mcp-wire` 33, `test-acceptance` 10, `bench-smoke` Δ 2566 ms PASS, `md-lint` 0/90. Verificación del corrector D-ATTEMPTS: `embed_breaker` 6 passed (timeouts por captura: lifespan/op real/lectura a 120 s; 2 fallos no disparan, el 3.º sí, con reset sin deslatcheo) y `refresh_files` 6 passed (engine real siempre-429: 8 docs, 0 indexados, ≥2 pendientes sin tocar el embedder), `latency_gate` 16 passed, `quality` verde (912 unit, fmt 329, mypy strict 44), `test-engine` 85 por composición (84/1 en 1.ª corrida por el literal `_build_embedder(config)`; ajuste al call completo + focalizado 1 passed), `test-mcp-tools` 82 sin ediciones, seguridad del delta **GO** con 0 hallazgos y barrido `test-mcp-wire` 33, `test-acceptance` 10, `bench-smoke` Δ 1935 ms PASS, `md-lint` 0/90 (detalle, desviación del holder de módulo y residuales en [diagnosis/beta18-field-report.md](diagnosis/beta18-field-report.md) §8.3(c)) |
| Hotfix beta.18 (campo beta.17) | Implementado y verificado en local · 2026-12-15; commits/bump/publicación PyPI-only pendientes de orden | Observaciones de campo R1–R7 sobre `0.1.0-beta.17` (V-12 con prompt duplicado, probe sin progreso hasta 8,3 s, latencia API atada al proveedor: mismo pipeline, otro proveedor = otro tiempo) | Alcance por frente: V-12 un prompt por campo (etiqueta+ejemplo+ayuda en el prompt único de `dialoguer`, orden base→ID→clave, sin etiquetas ni «▶️ Type…») + sanitización D-UI2 de base/ID/clave con re-pedido ⚠️ sin eco (vacío ya no aborta en silencio); probe manual con pantalla de progreso estilo V-13 (`ui.run_stages`, log inicial solo-host) y panel de resultado limpio antes de Accept/Cancel; gate de latencia en `index_refresh` (solo API: 1 llamada probe `test`, >10000 ms ⇒ `E_PROVIDER_LATENCY` sin indexar nada; `add_source` exento vía `latency_gate=False`); benchmarks de rendimiento/coste API en `README.md` §Performance. Verificación: `rust-ci` EXIT 0 (65 suites `ok`); `python-test-file latency_gate` 12 passed; `quality` 899 unit (ruff/fmt limpios, mypy strict 44 ficheros); `test-engine` 85 (954 s), `test-mcp-tools` 82 (1059 s); seguridad del diff 0 Critical/0 High/3 Low/4 Info ⇒ **GO** (L1–L3 e Infos cerrados por correctores antes de publicar); barrido final `test-mcp-wire` 33 (924,81 s de pytest, sin causa verificada), `test-acceptance` 10, `bench-smoke` Δ 2377 ms PASS, `md-lint` 0/89 (detalle y residuales en [diagnosis/beta17-field-report.md](diagnosis/beta17-field-report.md) §8) |

### Fases pendientes

Protocolo de edición del summary de fases:

1. Cuando se establecen una o más fases nuevas, se escriben aquí con su summary: objetivo, entregables, dependencias y gate.
2. Al terminar o completar una fase, se añade una fila a la tabla de fases terminadas (§2) y después se elimina su entrada y su summary de esta sección, dejando el hueco correspondiente.
3. No se crean secciones «Cierre de la fase X» ni summaries de fase al final del documento: la fila en la tabla de terminadas es el único registro de cierre.

Plantilla para el summary de una fase pendiente (copiar la fila; no es una fase real):

| Fase | Nombre | Objetivo | Entregables | Dependencias | Gate (criterio de salida, medible) |
| --- | --- | --- | --- | --- | --- |
| `<N>` | `<nombre>` | `<objetivo>` | `<entregables>` | `<dependencias>` | `<gate medible>` |
| Hotfix beta.20 (campo beta.19) | Update sin flip de `extra` diferido, indexado API por lotes y 429 honesto | Sobre el árbol de pins refrescado (todo Python+Rust+maturin), hasta dejar `0.1.0-beta.20` preparada en local sin publicar | Freeze (enmiendas beta.20 en `spec-mcp-server`/`spec-rag-engine`/`spec-installer-wizard`/`spec-embeddings` + ADR-029 de pins) y spikes SP1–SP5 con criterio de salida; S-pins (relock completo, torch divergente por extra, hub 2.x alineado venv+`HF_PIN`, `uv` en commit separado) → S-batch (gather por documento sobre el batcher de la op con batch 32 inicial → 64 solo tras probe del dueño SP1, `max_inflight=4` intacto) → S-gate429 (probe single-shot + bound duro + `search` 3a/3b según spike SP3, sin `E_*` nuevo) → S-update (extra efectivo preservado en U5 + flip visible en V-19; `config embedder` solo actualiza TOML/marker, sin sync en el acto) → S-close (benchmarks README solo si se autoriza, CHANGELOG, bump espejo sin publicar) | Ninguna — fase única; diagnóstico [beta19-field-report](diagnosis/beta19-field-report.md) | Gate medible: refresh API de la fixture con requests ≤~160 y tokens invariantes; gate/`search` bajo 429 (fakes) ⇒ `cause=rate_limited` al primer intento/en segundos y suma de intentos ≤30 s + overhead declarado; Update sin cambio de embedder ⇒ 0 uninstall/install de `torch` y flip anunciado en V-19 si lo hay; árbol relockeado con `just ci` local completo en verde y rueda verificada; `0.1.0-beta.20` commiteada en local, **sin tag, Release ni PyPI** hasta OK expreso final |

La fase pendiente vigente es **Hotfix beta.20 (campo beta.19)** (tabla de arriba): el detalle de slices, spikes y rollback vive en la planificación Phase 2 (`tasks/plan.md` §beta.20) y en [beta19-field-report](diagnosis/beta19-field-report.md); al cerrarla, su fila pasa a la tabla de terminadas (§2) con el formato de las filas beta.17–19.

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
| Renumeración de fases introduce staleness de referencias cruzadas | med | bajo | auditoría grep por ola (tax de D10; rev. 3 la aplica); refs en ADRs congelados se REPORTAN, no se editan | corregir refs en la misma ola; registro en `CHANGELOG.md` |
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
