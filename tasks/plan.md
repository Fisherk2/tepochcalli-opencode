# Plan de implementación — Fase 6.10 (beta.5, Fase A)

> Antecedente inmediato: Fase 6.9 (`0.1.0-beta.4`), cerrada en `docs/diagnosis/fix04-tui-f6-solapamiento-y-eta.md`; el summary vigente vive solo en la fila 6.10 de `docs/WORKFLOW.md` §2 «Fases pendientes».

## 1. Reglas de ejecución y decisiones congeladas

- **Justfile-first:** todo comando pasa por una receta del `Justfile` (`UV_PROJECT_ENVIRONMENT=venv`); prohibido `uv`, `pytest`, `cargo` o `python` crudos. Si falta una receta, añadirla en el mismo cambio que la usa. Borrar cachés solo con `just clean`.
- **Rust en fuseblk:** `CARGO_TARGET_DIR` fijo bajo `/tmp/opencode`; ante `Permission denied (os error 13)` revisar eso antes de tocar `crates/`. Nunca segundo plano (`&`, `nohup`, `disown`, `setsid`): corridas en primer plano y troceadas.
- **Commits:** `type: resumen` ≤72 columnas con el trailer `Co-Authored-By: Huitzilopochtli <dev@fisherk2.com>`; un commit = una decisión lógica.
- **Sin ADR nuevo:** enmienda de spec + §8 del `BACKLOG`; D1-D8 intactas; sin deploy (sin tag, Release ni PyPI). La Fase B 6.11 continuará en `0.1.0-beta.5` sin segundo bump.
- **Prosa en español, términos canónicos:** `tepochcalli`, `.tepochcalli/`, `paraphrase-multilingual-MiniLM-L12-v2`, `cocoindex`, `markitdown`; identificadores y nombres de tools en inglés.
- **Umbrales:** ficheros de código <500 líneas; los artefactos gitignored (`venv/`, `db/`, `models/`, `target/`) no cuentan.

## 2. Mapa de dependencias (textual)

Flecha `X → Y` = «X depende de Y»; `X ← Y` = «Y depende de X». Todo el flujo apunta hacia el contrato MCP (ADR-005); el dominio no importa I/O.

1. `domain/cancel.rs` (`Arc<AtomicBool>`) → `ports/ui`, `ports/proc`, `ui_ratatui`, `application/*`, `cli/install_phases`.
2. `domain/error.rs` (tabla 15→16 filas, banda `40..=46`) → `cli/*`.
3. `ports/proc.rs::run_cancellable` ← `adapters/std_proc.rs` → `application/flow_cli.rs`.
4. `flow_cli.rs` (`GATE_TIMEOUT` 300→900, `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME`) → `std_proc` → `domain/error` (hoy `PhaseFailed`).
5. `flow_contract.rs::spawn_refresh` (`cancel=None`) → `flow_cli` → `std_proc`; llamado por `install_phases` F7 y `swap.rs:659`.
6. `embedder_gate.rs::purge_partials` → `.tepochcalli/models/` (escrito por el flow Python, ADR-005).
7. `model_store.py:96-118` (`mkdtemp`, `*.incomplete`) ← `flow_cli` vía venv.
8. `removal.rs::remove_scope` (`thread::scope`, `WORKERS=8`, `Removal{entries_removed,workers_used}`, symlink-safe) ← hoy solo `maintenance.rs` (H8).
9. `rollback.rs:173-208` → hoy `remove_dir_all` secuencial → debe consumir `removal.rs`; `verify()` intacto.
10. `installer.rs:583` igual.
11. `install_phases.rs:75→88` con tokens nuevos en `:215`/`:294`/`:317`/`:390` y compartido `:85`.
12. `cli/install.rs:75-114→310→338→459` composition root.
13. `ui_ratatui.rs` watcher `:260-262`, cancel `:285-287` con `return`, frame final `:319-327`.
14. `main.rs:27` (handler SIGINT en composition root, NUNCA `domain/`); `Justfile`/specs/BACKLOG/WORKFLOW = salida final, ningún módulo depende de ellos.

**Paralelismo:** T1 es bloqueante. Tras CP1, T2 y T4 corren en paralelo; T3 va tras T2, T5 tras T2+T4, T6 tras T1–T5 y T7 es el cierre. T3 y T2 comparten `ui_ratatui.rs`/token: coordinar el seam antes de solapar.

## 3. Tabla de tareas

| # | Tarea | Criterios | Subagents | Skills | Tools | Resources | Conventions | Orden |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| T1 | Timeout tipado y causal | `GATE_TIMEOUT` 900; exit 46; 16 filas; stderr vivo; sin «compensated» | `rust-engineer`, `test-engineer`, `code-reviewer` | `rust-best-practices`, `test-driven-development`, `codebase-design` | `read`, `grep`, `shell`, `write`/`edit` | fix05 §Root Cause 1; WORKFLOW:76; `error.rs:110-159`; `e2e_ui.rs:187` | Justfile-first, `/tmp/opencode`, ≤500 líneas, trailer | 1 |
| T2 | Cancelación cooperativa extremo a extremo | Un token en 4 fases + refresh; 7 `is_cancelled()`; frame ≤200 ms | `rust-engineer`, `rust-refactoring-specialist`, `test-engineer` | `clean-ddd-hexagonal`, `design-patterns`, `incremental-implementation` | `read`, `grep`, `shell`, `write`/`edit`, `question` | fix05 §Root Cause 2; `install_phases.rs:85`; `flow_contract.rs:125-137`; `ui_ratatui.rs:285-287` | Sin I/O en `domain/`, ADR-005, trailer | 2 (paralelo con T4 tras CP1) |
| T3 | SIGINT al mismo token y muerte de grupo | Dependencias directas; exit 41; grupo <250 ms; `ps` sin `uv` | `rust-engineer`, `test-engineer`, `code-reviewer` | `rust-best-practices`, `clean-ddd-hexagonal`, `doubt-driven-development` | `read`, `grep`, `shell` (`ps`), `write`/`edit` | `Cargo.lock:1662`/`829`; fix05 §Root Cause 2; `main.rs:27`; `std_proc.rs:47` | `cfg(unix)`, deps autorizadas (R1), trailer | 3 (tras T2) |
| T4 | Caché HF estable y reanudable | `.cache/` reanudable; sin `*.incomplete`; `provider=local` | `python-pro`, `test-engineer`, `minimal-change-engineer` | `codebase-design`, `python-testing-patterns`, `test-driven-development` | `read`, `grep`, `shell` (`just python-test-file`), `write`/`edit` | `model_store.py:96-118`; `embedder_gate.rs:115-126`; fix05 §Solution 3; decisión 2 | Prosa ES/código EN, R1, shortcut comentado, trailer | 4 (paralelo con T2 tras CP1) |
| T5 | Rollback paralelo medido y visible | Reutiliza `remove_scope`; `verify()` intacto; `elapsed_ms`; mediana publicada | `rust-engineer`, `test-engineer`, `performance-benchmarker` | `codebase-design`, `design-patterns`, `performance-analysis` | `read`, `grep`, `shell`, `write`/`edit` | `removal.rs:32`; `rollback.rs:173-208`; `installer.rs:583`; decisión 4 | Sin nueva primitiva, mediana no aserto, trailer | 5 (tras T2+T4) |
| T6 | Contrato de frame y demo integrada sin red | Un panel; 4 filtros; métricas; dobles de `CommandRunner`; salvedad HF | `test-engineer`, `test-results-analyzer`, `code-reviewer` | `test-driven-development`, `doubt-driven-development`, `incremental-implementation` | `read`, `grep`, `shell`, `write`/`edit` | WORKFLOW:76; fix05 §Recurrences; Códice `legacy-banner-single-source.test.ts` | Único panel, salvedad honesta, trailer | 6 (tras T1–T5) |
| T7 | Cierre documental y bump beta.5 | Spec enmendada; 6.10 movida; 11 ficheros; sin tag/Release/ADR | `docs-writer`, `git-workflow-master`, `minimal-change-engineer`, `code-reviewer` | `documentation-and-adrs`, `git-workflow-and-versioning`, `code-review-and-quality` | `read`, `grep`, `shell`, `write`/`edit` | `git show --stat 9b29a4c`; spec del wizard; BACKLOG §8; ADR-005/014/017 | Sin ADR/deploy, commit ≤72 + trailer | 7 (ÚLTIMO) |

## 4. Tareas verticales

Cada tarea es un camino completo (dominio/puerto → adaptador → aplicación → CLI → tests → doc cuando aplica), demostrable por sí misma. Todas parten de un test RED y ejecutan el gate por nombre de función con `just rust-test-filter`.

### T1 — Timeout tipado y causal (ALTO, orden 1)

`flow_cli.rs:26-27` fija `GATE_TIMEOUT` de 300 a 900 s; `WizardError::Timeout` gana código de salida 46 con la tabla de 15→16 filas y banda `40..=46`; `std_proc.rs:217-224` conserva el stderr del gate antes del kill; `flow_cli.rs:65-71` propaga `Timeout` y `cli/install.rs:459` conserva `take_gate_cause()`. El panel dice «gate timeout tras N s», nunca «compensated». `provider=none` sigue siendo solo compensación de salida 5.

**Aceptación:** el timeout devuelve 46 con contexto y stderr del gate vivo; la tabla de códigos tiene 16 filas únicas en su banda documentada; `tests/e2e_ui.rs` solo cambia el rango `40..=44` → `40..=46`; ningún otro literal de UI se reescribe.

**Verificación:** RED `timeout_gate_devuelve_46_y_conserva_stderr_del_gate`; luego `just rust-test-filter timeout_gate`, `just rust-test-filter exit_code_table_is_pinned_per_variant`, `just rust-test-filter every_exit_code_falls_in_its_documented_band`, `just rust-test-filter exit_codes_are_unique`, `just rust-test-filter int_gate_errors`, `just rust-ci`.

**Instrucciones deterministas:** (1) Escribir el test RED antes de tocar `error.rs` y confirmar que falla. (2) Añadir la variante `Timeout`, actualizar la tabla a 16 filas y la banda `40..=46` sin re-editar el resto. (3) Preservar el stderr en `std_proc.rs` previo al kill; propagar en `flow_cli.rs` y conservar la causa en `cli/install.rs:459`. (4) Ajustar solo el rango en `e2e_ui.rs:187`. (5) Verificar con `rust-ci`.

**Archivos:** `domain/error.rs`, `application/flow_cli.rs`, `adapters/std_proc.rs`, `cli/install.rs`, `tests/e2e_ui.rs`.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `rust-engineer` (1º), `test-engineer` (RED), `code-reviewer` (cierre) | 46 con contexto; 16 filas únicas; stderr vivo; sin «compensated» | `rust-best-practices`, `test-driven-development`, `codebase-design` | `read`, `grep`, `shell` (`just rust-test-filter`, `just rust-ci`), `write`/`edit` | fix05 §Root Cause 1; WORKFLOW:76; `error.rs:110-159`; `e2e_ui.rs:187` | Justfile-first, `/tmp/opencode`, ≤500 líneas, commit ≤72 + trailer |

### T2 — Cancelación cooperativa extremo a extremo (ALTO, orden 2)

El token compartido de `install_phases.rs:85` llega a las cuatro `run_cancellable` (`:213`/`:292`/`:315`/`:388`) y desaparecen los `CancelToken::new()` de `:215`/`:294`/`:317`/`:390`. `spawn_refresh` gana `cancel: &CancelToken` y lo pasan `swap.rs:659-660` e `install_phases` F7. `is_cancelled()` tras cada hito (`:255`/`:309`/`:329`/`:360`/`:365`/`:412`/`:436`) devuelve `UserAborted` para que haya rollback. `ui_ratatui.rs:285-287` cambia `return` por estado cancelado + `continue`, con frame «Cancelación registrada — aplicando compensación, no cierres la terminal» en ≤200 ms. `domain/` intacto salvo el `Timeout` de T1.

**Aceptación:** un único token para F3/F4/F5/F7 y `spawn_refresh`; los siete puntos de comprobación devuelven `UserAborted` con rollback; el watcher sigue dibujando el frame de cancelación; si `ui_ratatui.rs` supera 500 líneas, extraer `adapters/ui_selection.rs`.

**Verificación:** RED `tests/int_cancel_compartido.rs`; `just rust-test-filter cancel_compartido`, `just rust-test-filter int_cancel_compartido_las_cuatro_fases_comparten_el_token`, `just rust-test-filter int_cancel_compartido_el_refresh_recibe_el_token`, `just rust-test-filter int_ui_screen_ownership`, `just rust-ci`.

**Instrucciones deterministas:** (1) Test RED del token compartido y del refresh. (2) Inyectar el token desde `:85` sin crear otros en las fases. (3) Ampliar la firma de `spawn_refresh` y actualizar los dos llamadores. (4) Añadir `is_cancelled()` en los siete hitos con `UserAborted`. (5) Sustituir el `return` del watcher por estado + `continue` y medir el frame. (6) Comprobar `domain/` byte-a-byte salvo T1.

**Archivos:** `cli/install.rs`, `cli/install_phases.rs`, `application/flow_contract.rs`, `application/swap.rs`, `adapters/ui_ratatui.rs`, `tests/int_cancel_compartido.rs` (nuevo), `tests/common/mod.rs` si cambia el puerto.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `rust-engineer`, `rust-refactoring-specialist` (seam), `test-engineer` | Un token; 7 comprobaciones; frame ≤200 ms; sin I/O en dominio | `clean-ddd-hexagonal`, `design-patterns` (Observer inyectado), `incremental-implementation` | `read`, `grep`, `shell`, `write`/`edit`, `question` | fix05 §Root Cause 2; `install_phases.rs:85`; `flow_contract.rs:125-137`; `ui_ratatui.rs:285-287`/`319-327` | Sin I/O en `domain/`, ADR-005, trailer |

### T3 — SIGINT al mismo token y muerte de grupo (ALTO, orden 3)

`Cargo.toml` declara `signal-hook` y `libc` como dependencias **directas** (autorizadas, ya transitivas en `Cargo.lock:1662`/`829`); regenerar con `just rust-lock-refresh` y `just third-party`. El handler SIGINT vive en el composition root (`main.rs:27`), clona el token de T2 y hace cleanup/rollback antes de salir con exit 41 canónico (**no** 130). `std_proc.rs:47` aplica `.process_group(0)` bajo `cfg(unix)` y mata el grupo con `libc::kill(-pid, SIGKILL)` en `:149-173` y `:217-224`; Windows conserva `guard.kill()`. Prueba con doble de `CommandRunner` con descendientes y `ps` sin `uv` vivo.

**Aceptación:** SIGINT usa el token compartido, termina con 41 y no deja huérfanos; el grupo muere en <250 ms; las dependencias son directas y no se añade ninguna otra (R1).

**Verificación:** RED `cancel_por_sigint_usa_el_token_compartido_y_mata_al_grupo`; `just rust-test-filter cancel`, `just rust-test-filter int_download_cancel`, `just rust-test-filter int_cancel_scopes`, `just rust-lock-refresh`, `just third-party`, `just rust-ci`.

**Instrucciones deterministas:** (1) Confirmar en `Cargo.lock` que ambas ya están presentes antes de declararlas. (2) Registrar el handler en el composition root, nunca en `domain/`. (3) Añadir `process_group(0)` y el kill de grupo tras `cfg(unix)`, preservando la rama Windows. (4) Verificar con doble de `CommandRunner` y `ps`. (5) Regenerar locks y `THIRD-PARTY.md`.

**Archivos:** `Cargo.toml`, `Cargo.lock`, `THIRD-PARTY.md`, `cli/install.rs`, `main.rs` si aplica, `adapters/std_proc.rs`, `tests/int_cancel_scopes.rs` o `tests/e2e_install_atomicity.rs`.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `rust-engineer`, `test-engineer`, `code-reviewer` | exit 41; grupo <250 ms; sin `uv` vivo; deps directas | `rust-best-practices`, `clean-ddd-hexagonal` (Adapter), `doubt-driven-development` | `read`, `grep`, `shell` (`ps`), `write`/`edit` | `Cargo.lock:1662`; fix05 §Root Cause 2; `main.rs:27`; `std_proc.rs:47`/`149-173`/`217-224` | Sin background, `cfg(unix)`, deps autorizadas, trailer |

### T4 — Caché HF estable y reanudable (MEDIO, orden 4)

`model_store.py:96-118` sustituye `mkdtemp(prefix=".model-cache-")` por `<models>/.cache/<model_slug(config.embedding.model, config.embedding.revision)>` con `mkdir(parents=True, exist_ok=True)`, reutilizando `model_slug` de `config.py` (espejo de `embedder_gate.rs:130-132`). El staging sigue siendo temporal por intento; conservar `os.replace` e `is_materialized()` byte-a-byte; en `finally` **no** borrar `.cache/`, solo el staging. `embedder_gate.rs:115-126` mantiene la lista blanca de `purge_partials` con `.cache/` y el snapshot canónico. Sin `%` de bytes (decisión 2, queda para 6.11). Al terminar: `embedder: provider=local paraphrase-multilingual-MiniLM-L12-v2` y `find .tepochcalli/models -name '*.incomplete'` vacío.

**Aceptación:** un loader falso que falla reanuda desde la misma ruta sin red; no aparecen `*.incomplete`; la ruta es estable entre intentos.

**Verificación:** RED `just python-test-file model_store` (assert de ruta, no de red); `just python-test-file embedder_gate`; `just quality`.

**Instrucciones deterministas:** (1) Test RED con loader falso que falla una vez y reanuda. (2) Cambiar la ruta base y reutilizar `model_slug`. (3) Dejar el staging temporal y ajustar `finally`. (4) Proteger `.cache/` en `purge_partials`. (5) Añadir el comentario `shortcut: la caché HF es reanudable pero no muestra ETA real (Fase A); 6.11 muestra estado declarado`.

**Archivos:** `model_store.py`, `embedder_gate.rs`, `tests/unit/test_model_store.py`.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `python-pro`, `test-engineer`, `minimal-change-engineer` | Reanudación en la misma ruta; sin red; sin `*.incomplete` | `codebase-design`, `python-testing-patterns`, `test-driven-development` | `read`, `grep`, `shell` (`just python-test-file`, `just quality`), `write`/`edit` | `model_store.py:96-118`; `embedder_gate.rs:115-126`; fix05 §Solution 3; decisión 2 | Prosa ES/código EN, R1, shortcut comentado, trailer |

### T5 — Rollback paralelo medido y visible (ALTO, orden 5)

`rollback.rs:173-178` e `installer.rs:583` sustituyen `remove_dir_all` secuencial por `removal.rs::remove_scope(vault, path, &cancel)`; **no** escribir una nueva primitiva. `verify()` y `RollbackReport{compensated,leftovers,preserved}` conservan su semántica. `RollbackReport` gana `elapsed_ms: u128` con `Instant` en `rollback_install` (`:142`) y `cli/install.rs:338-368` emite como primera línea `install: rollback elapsed_ms=<N>`. Solo cuando el disparo venga de `CancelToken` y `installed_version()` sea `None`, mostrar «instalación revertida tras cancelar — inspecciona `<vault>`» con ruta absoluta. `<5 s` es **objetivo a calibrar**, sin aserción dura: publicar la mediana de 5 corridas en fuseblk.

**Aceptación:** misma semántica de rollback y `verify()` intactos; `elapsed_ms` presente en el informe y en la primera línea de salida; mensaje visible solo en el caso de cancelación; mediana publicada sin prometer cota.

**Verificación:** RED `rollback_tiempo_paralelo_conserva_verify_y_registra_elapsed_ms`; `just rust-test-filter rollback_tiempo`, `just rust-test-filter int_rollback_integrity`, `just rust-ci`.

**Instrucciones deterministas:** (1) Test RED del rollback paralelo con `verify()` intacto. (2) Consumir `remove_scope` en los dos puntos; no reimplementar. (3) Añadir `Instant` en `:142` y el campo `elapsed_ms`. (4) Emitir la primera línea en `cli/install.rs` y condicionar el mensaje. (5) Medir 5 corridas y publicar la mediana.

**Archivos:** `application/rollback.rs`, `application/installer.rs`, `cli/install.rs`, `tests/int_rollback_integrity.rs`, `tests/int_cancel_scopes.rs`.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `rust-engineer`, `test-engineer`, `performance-benchmarker` | `verify()` intacto; `elapsed_ms`; mediana publicada; mensaje condicionado | `codebase-design` (deep module), `design-patterns` (Facade), `performance-analysis` | `read`, `grep`, `shell`, `write`/`edit` | `removal.rs:32`; `rollback.rs:173-208`; `installer.rs:583`; `install.rs:310-368`; decisión 4 | Sin nueva primitiva, mediana no aserto, trailer |

### T6 — Contrato de frame de error y demo integrada sin red (MEDIO-ALTO, orden 6)

Exactamente **un** panel por fallo con causa tipada y contexto (patrón Códice de conteo, nunca `contains`). Los cuatro filtros del gate en verde, con evidencia medida: frame ≤200 ms, grupo <250 ms, `ps` sin `uv`, `provider=local`, sin `*.incomplete`. Demo con dobles de `CommandRunner`: escenario A timeout→46+contexto; escenario B Esc en F7→frame→rollback medido→mensaje→detección revertida. Salvedad explícita: HF real no demostrada. `HeadlessUi`/`--non-interactive` sin regresión (`e2e_ui.rs:288-323`). `git diff --stat` solo con ficheros intencionados, sin `venv`/`db`/`models`/`.cache`.

**Aceptación:** un solo panel por fallo, conteo determinista en el test, métricas registradas y salvedad honesta; la demo sin red cubre ambos escenarios.

**Verificación:** los cuatro filtros del gate (`timeout_gate`, `cancel_compartido`, `cancel`, `rollback_tiempo`); `just rust-ci`; `just quality`; revisión de `git diff --stat` y de `ps`/`find`.

**Instrucciones deterministas:** (1) Crear `tests/int_failure_frame_contract.rs` con un `Ui` falso que cuenta `panel(...)`. (2) Sustituir cualquier `contains` por conteo. (3) Ejecutar la demo con dobles y capturar la evidencia. (4) Declarar la salvedad HF. (5) Verificar no-TTY y el árbol de cambios.

**Archivos:** `tests/int_failure_frame_contract.rs` (nuevo), `tests/e2e_ui.rs` (solo literales), `docs/acceptance/` (evidencia).

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `test-engineer`, `test-results-analyzer`, `code-reviewer` | Un panel; 4 filtros verdes; demo A/B; salvedad | `test-driven-development`, `doubt-driven-development`, `incremental-implementation` | `read`, `grep`, `shell` (`just rust-test-filter`, `just rust-ci`, `ps`, `find`), `write`/`edit` | WORKFLOW:76; fix05 §Recurrences; Códice `legacy-banner-single-source.test.ts` (patrón) | Único panel, salvedad honesta, trailer |

### T7 — Cierre documental y bump a `0.1.0-beta.5` (ÚLTIMO)

Enmendar `specs/spec-installer-wizard.md` (timeout 46, cancelación compartida, SIGINT, caché reanudable, rollback medido) **sin ADR** y con D1-D8 intactas; añadir fila en `docs/BACKLOG.md` §8 y mover la fila 6.10 de `WORKFLOW.md` §2 de pendientes a terminadas, borrando su summary según el protocolo de tres reglas. Bump one-version a `0.1.0-beta.5` en los 11 ficheros del precedente `git show --stat 9b29a4c`. No tocar `README.md`, `LICENSE`, `opencode.json` raíz ni `obsidian-workspace/.opencode/`.

**Aceptación:** 11 ficheros alineados; spec y BACKLOG coherentes; WORKFLOW con 6.10 en terminadas y sin sección de cierre; `git tag --list` sin tag nuevo; sin Release/PyPI.

**Verificación:** `just rust-lock-refresh` → `just payload-lock` → `just payload-lock-check` → `just third-party` → `just rust-ci` → `just quality` → `just md-lint` → `just ci` completo (solo local, **nunca** en GitHub Actions). `just md-lint` 0 issues.

**Instrucciones deterministas:** (1) Confirmar los 11 ficheros con `git show --stat 9b29a4c`. (2) Aplicar el bump y regenerar locks y `THIRD-PARTY.md`. (3) Enmendar la spec y el §8. (4) Mover 6.10 a terminadas sin crear sección de cierre. (5) Verificar tags y gates; sin deploy.

**Archivos:** los 11 del bump, `specs/spec-installer-wizard.md`, `docs/BACKLOG.md` §8, `docs/WORKFLOW.md` §2.

| subagents | criteria | skills | tools | resources | conventions |
| --- | --- | --- | --- | --- | --- |
| `docs-writer`, `git-workflow-master`, `minimal-change-engineer`, `code-reviewer` | 11 alineados; WORKFLOW movido; sin tag/Release/ADR | `documentation-and-adrs`, `git-workflow-and-versioning`, `code-review-and-quality` | `read`, `grep`, `shell`, `write`/`edit` | `git show --stat 9b29a4c`; spec del wizard; BACKLOG §8; ADR-005/014/017 | Sin ADR/deploy, commit ≤72 + trailer |

## 5. Checkpoints

| Checkpoint | Tras | Gates (nombres reales del Justfile) | Evidencia de paso |
| --- | --- | --- | --- |
| **CP1** | T1 | `just rust-test-filter timeout_gate` · `just rust-test-filter exit_code_table_is_pinned_per_variant` · `just rust-ci` | Código 46, 16 filas, `e2e_ui.rs` `40..=46`, stderr vivo; revisión de `code-reviewer` |
| **CP2** | T2 (+T4 si acabó) | `just rust-test-filter cancel_compartido` · `just rust-test-filter int_ui_screen_ownership` · `just rust-ci` · `just python-test-file model_store` | Un solo token, 7 `is_cancelled()`, frame ≤200 ms; caché reanudable si T4 terminó |
| **CP3** | T3 | `just rust-test-filter cancel` · `just rust-lock-refresh` · `just third-party` · `just rust-ci` | `ps` sin `uv`, grupo <250 ms, deps directas, exit 41 |
| **CP4** | T4 | `just python-test-file model_store` · `just python-test-file embedder_gate` · `just quality` | Reanudación en `.cache/`, sin `*.incomplete`, sin `%` de bytes |
| **CP5** | T5 | `just rust-test-filter rollback_tiempo` · `just rust-test-filter int_rollback_integrity` · `just rust-ci` | `verify()` intacto, `elapsed_ms`, mediana publicada, mensaje visible |
| **CP6** | T6 | 4 filtros (`timeout_gate`, `cancel_compartido`, `cancel`, `rollback_tiempo`) · `just rust-ci` · `just quality` | Un panel, demo sin red, métricas registradas, salvedad HF declarada |
| **CP7** | T7 | `just rust-lock-refresh` · `just payload-lock` · `just payload-lock-check` · `just third-party` · `just rust-ci` · `just quality` · `just md-lint` · `just ci` | 11 ficheros en `0.1.0-beta.5`, WORKFLOW movido, BACKLOG/spec alineados, sin tag/Release/PyPI/ADR |

`rust-test-filter` filtra por nombre de función: comprobar siempre `running N tests` con N ≥ 1. `test-file` es Python, **no** usarlo para Rust. `just ci` completo es local, nunca en GitHub Actions.

## 6. Riesgos y salvedades

| Riesgo | Impacto | Mitigación |
| --- | --- | --- |
| `<5 s` de rollback no garantizado | Alto — promesa no verificable | Publicar mediana de 5 corridas en fuseblk, no prometer cota; CP5 |
| Demo sin red HF | Medio — modelo real no ejercitado | Dobles de `CommandRunner` + salvedad declarada; CP6 |
| Kill de grupo solo Unix | Medio — regresión Windows | `cfg(unix)` con `libc::kill(-pid, SIGKILL)`; Windows conserva `guard.kill()`; CP3 |
| Dependencias directas autorizadas | Bajo — deriva de dependencias | `rust-lock-refresh` + `third-party`, no añadir otras (R1); CP3 |
| Pasar token cambia firmas de `run_phases` | Medio — llamadores rotos | cambios solo en `cli/` (binary-private); tests RED en T2; CP2 |
| Watcher sigue dibujando durante la cancelación | Alto — frame congelado | Estado cancelado + `continue`, medir 200 ms; shortcut documentado: no se reubica `rollback_install` dentro de `work()` en 6.10, si el frame no avanza se ajusta en 6.11 |
| Detección tras cancelar | Medio — pérdida del estado instalado | Conservar `installed.rs:17-20` y `rollback.rs:173-178`, añadir solo el mensaje; no tocar `domain/menu.rs:109-110` ni crear `.codice-version` (D2/D9.1) |
| Progreso HF sin `%` | Bajo — vaguedad en la barra | Decisión 2: queda para 6.11 |
| Banners/k/j/📂/Change Embedder | Bajo — deuda arrastrada | Quedan para 6.11 salvo que bloqueen T6 |
| Ctrl+C en TTY raw | Medio — dos caminos de cancelación | `signal-hook` en composition root, verificar ambos caminos; CP3 |
| Sin ADR y sin deploy | Alto — ruptura de gobernanza | Enmienda + BACKLOG + WORKFLOW; sin tag, Release ni PyPI; CP7 |

> Nota: la tabla usa tokens literales en inglés solo para identificadores del código; toda la prosa y todos los literales de interfaz están en español.

## 7. Cierre de la ronda QA de beta.6 (2026-11-30, sin deploy)

El plan de Fase 6.10 permanece como registro histórico de beta.5. Los cuatro puntos heredados
que esta ronda cerró, con sus commits en `fix/tui-issues`:

| Observación | Cierre en `0.1.0-beta.6` |
| --- | --- |
| A1 — banner duplicado y `📂` | `8a8e292`: ruta resuelta en `MenuView`/`HomeView`, `📂` en la franja inferior, `sin instalar` en el header; sin placeholder. |
| A2 — navegación `k`/`j` | `8a8e292`: solo ↑/↓/Tab en leyenda, menú y `dialog_key`; los caracteres siguen disponibles en inputs. |
| B1 — preflight del sidecar | `9c73cd8`: `probe_asset` HEAD ~8 s status-aware; 404 ⇒ salida 20 con URL antes del primer write, sin F3 ni rollback. Install sigue sin asset (404 verificado para beta.5). |
| B2 — aviso y cierre | `9c73cd8`: `Cancel ⇒ Aborted`, SIGINT en el watcher, cuerpo multi-línea con `Clear`, H11 sin espera de tecla; 300,7 ms al resolver el diálogo. |

Bump one-version a beta.6 en 11 ficheros + default de `pypi-publish-beta`; `just rust-ci` verde
(565 tests). Sin ADR nuevo, sin tag, Release ni PyPI. Quedan abiertos Change Embedder y `%` de
progreso HF; la mediana de rollback de 15,0 s sigue siendo riesgo aceptado.
