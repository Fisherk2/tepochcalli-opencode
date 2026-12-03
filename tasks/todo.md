# TODO — Phase 6.12: Wizard CLI de consola (S1–S7)

> Checklist derivado de `tasks/plan.md` y de `docs/WORKFLOW.md` §Phase 6.12. Cada marca se pone al
> ejecutarse. El summary de la fase vive **solo** en esa sección del WORKFLOW: al cerrar, la fila pasa
> a «Fases terminadas» y esta sección desaparece (no se crea sección de cierre).
>
> Reglas: Justfile-first (`just …`, nunca `uv`/`pytest`/`cargo`/`python` crudos) · `CARGO_TARGET_DIR` bajo
> `/tmp/opencode/` · nada en segundo plano · commits `type: resumen` ≤72 col con trailer
> `Co-Authored-By: Tlaloc <dev@fisherk2.com>` (decisión del dueño 2026-12-01; prevalece sobre el
> trailer del plan) · sin tag/Release/PyPI · sin `push` sin autorización.

## C0 — Gate FTR (BLOQUEANTE)

- [x] C0.1 `docs-writer` prepara el diff de aceptación: 3 ADR + 5 enmiendas de spec + fila §8 de `docs/BACKLOG.md` + estado de §Phase 6.12 en `docs/WORKFLOW.md`
- [x] C0.2 El dueño decide (Accepted / Proposed / cambios) → **FTR concedido 2026-12-01**
- [x] C0.3 Aplicar `Accepted 2026-12-01` en `adr-019`, `adr-020`, `adr-021` y en las 5 enmiendas; actualizar §8 y §Phase 6.12 (+ índices y referencias cruzadas)
- [x] C0.4 `git-workflow-master`: un commit atómico, solo `.md`, ≤72 col + trailer → `d2ef510` (18 ficheros .md, trailer `Tlaloc`)
- [x] C0.5 `just md-lint` en 0 issues (76 ficheros); `git show --stat --format= HEAD` sin ficheros de código

## C1 — S1 · Menú V-01…V-05 y V-17 en consola

- [x] RED: test PTY que demuestre que V-17 hoy **espera tecla** — fallo con timeout 15,16 s; consignado en el cuerpo del commit `dc61e0d`
- [x] T1 `cli/home.rs`: mueren los 2 `wait_key`; `Target::Uninstall` → `Target::Remove` en los 4 sitios (`:119`, `:150`, `:162`, tests)
- [x] T2 `adapters/ui.rs`: fuera los tres `if is_terminal()`; la sonda `IsTerminal` **vive** para S3
- [x] T3 `ports/ui.rs`: superficie del puerto intacta (`menu(&MenuView) -> Result<MenuAction, WizardError>`)
- [x] T4 `int_ui_menu` reescrito (8) · `int_ui_screen_ownership` **retirado** (10) · `e2e_install_tty` reescrito bajo PTY con `script(1)` (**6**, no 3: añade Esc y «No» de V-05) · `tests/common/helpers.rs` sin cambios necesarios
- [x] V-05 (orden del dueño 2026-12-01): `dialoguer::Confirm` con `wait_for_newline(true)` + aviso de backup; «No» vuelve al menú sin despachar ni escribir; cubierto por test PTY byte-idéntico
- [x] Aceptación: menú ↑/↓/Tab/Enter y razones en texto; Esc/q salen; «No» no escribe en disco; V-17 sin espera ni invitación a pulsar tecla
- [x] Verificación: `just rust-test-filter menu` 8/8 · `just rust-test-filter e2e_install_tty` 6/6 · `just rust-ci` exit 0 · `just rust-fmt` OK
- [x] `code-reviewer`: revisión de la tajada → 2 ALTO corregidos (Esc/q y el `\r` que debilitaba V-17)

**C1 cerrado:** commit `dc61e0d` (5 ficheros, 637+/1053−). Recuento UI revisado: 14 tests en S1, 70 en total.

## C2 — S2 · El crate olvida teclas y pantalla

- [x] T1 **PRIMERO**: extender `FORBIDDEN` de `tests/int_architecture.rs:186–192` con `use ratatui`, `use crossterm`, `use dialoguer`, `use indicatif` y las rutas reales `use crate::adapters::ui_ratatui` / `ui_selection` (no `crate::ui_*`, como decía el plan)
- [x] T1.1 Evidencia RED→GREEN: import `use ratatui::style::Color` plantado ⇒ `application_has_no_infra_imports` FAILED (exit 101); retirado ⇒ ok. `just rust-test-filter architecture` ejecuta **0 tests**: usar el nombre real del test o `just rust-ci`
- [x] T2 **DESPUÉS**: borrar `adapters/ui_ratatui.rs` (493) y `adapters/ui_selection.rs` (405)
- [x] T2.1 Reubicar `choose(spec, index)` (puro) en `domain/menu.rs` y actualizar los 2 call sites `adapters/ui.rs:178` y `:342`
- [x] T3 `ports/ui.rs` sin `DialogKey`/`Dialog`/`DialogOutcome`/`DialogHandle`/`ACTIVE_DIALOG`; `ACTIVE_PROGRESS` reducido a contador de etapas
- [x] T4 Desencajar `crossterm` de `cli/install.rs` e `install_phases.rs`
- [x] T5 `int_ui_layout` (6) fuera · `int_failure_frame_contract` (4) reescrito a «panel = texto impreso con la causa real»
- [x] Aceptación: `grep -rn 'ratatui\|crossterm' crates/tepochcalli/src` vacío; el gate atrapa reintroducciones
- [x] Verificación: `just rust-test-filter application_has_no_infra_imports` (el de `architecture` es vacuo) · `just rust-ci` · grep vacío
- [x] Umbral: `ports/ui.rs` y `adapters/ui.rs` cada uno <500 líneas al cerrar
- [x] `Deja`: `Cargo.toml:21,23` siguen declaradas (borrado en S7)

**C2 cerrado:** commits `c2af21e`/`e18fe68` (las casillas estaban desactualizadas en el checklist; el código y el gate ya lo demostraban).

**Riesgo diagnosticado (debugger, 2026-12-01):** un `just rust-ci` falló una vez en
`int_phase_f8_mcp_merge` (18+/1−, 149,39 s) y salió verde en 5 reintentos. Causa probable: el test
`f8_real_venv_loopback_ok_then_degraded` depende de la caché FUSE y tiene un probe con timeout de
120 s frente a imports en frío de ~250 s medidos en `docs/diagnosis/fix05-…`. **C2 inocente**: ni ese
test ni `phase8.rs`/`flow_cli.rs` están en el diff. Deuda pendiente (fuera de C2): usar
`just rust-test-filter f8_real_venv_loopback` como repro real, distinguir `Timeout` de `PhaseFailed`
y registrar la banda 70–210 s en `docs/TECH_DEBT.md`. `just rust-ci` verde en la corrida final.

## C3 — S3 · Progreso con `indicatif`

- [x] T1 `indicatif` **0.18.6** en `Cargo.toml` + `Cargo.lock` en el mismo commit; API citada en docs.rs 0.18.6 (y `context7`), no de memoria
- [x] T2 `run_stages`/`run_cancellable` sobre `ProgressSpec`; `git diff -- ports/ui.rs` vacío
- [x] T3 Cero secuencias ANSI sin TTY; con TTY barra de hitos reales, `ETA —` sin total y sin `{percent}`/`{eta}` en la plantilla
- [x] T4 Invariantes de C2 reintroducidas: tope de `done()`, monotonía, ETA declarada, sin % inventado, cero ANSI. Tests: `int_ui_progress` 7 · `int_progress_spec` 6 · `e2e_progress_no_tty` 1 · `e2e_progress_pty` 1 (**15**, no 14)
- [x] Carrera de línea final corregida: `Watcher` guarda `Progress`/`spec`/`Instant`; `finish()` tras `join()` vuelve a leer `done()`. RED→GREEN con test determinista
- [x] Aceptación: barra PTY con CSI y prompt `dialoguer` coexistente (`1/3<2/3<3/3`, `FINAL=3/3`, sin `%`)
- [x] Verificación: `just rust-test-filter progress` · gate · `just rust-ci` · `just rust-fmt` verdes; `adapters/ui.rs` 409 <500

**C3 cerrado:** commit `bf6fa3b` (9 ficheros, 724+/37−). Residual no bloqueante: el aserto «prompt legible» del PTY mide bytes del stream, no la rejilla del terminal.

## C4 — S4 · Ctrl+C por alcance

- [x] RED: `cancel_en_prompt_sale_41_sin_rollback` y el inverso de `rollback_ignora_esc_y_segundo_sigint` → `rollback_permite_salida_forzada_tras_el_aviso` (evidencia `/tmp/opencode/red_{prompt,rollback}.log`)
- [x] **Seguimiento de C2 (revisor):** docblocks de `ports/ui.rs` reescritos sin watcher/botón Cancel; aviso «no cierres la terminal durante la compensación» reimpreso en stderr antes de `rollback_install`
- [x] T1 Tres alcances en `cli/install.rs`: prompt (guard propio, 41), fase (token compartido + `kill_group`) y V-18 (`allow_forced_exit` con `register_conditional_shutdown`, porque `drop(SigintGuard)` no restaura el handler)
- [x] **Decisión del dueño 2026-12-02 (V-05):** única confirmación en `cli/home.rs`, alcance prompt, 41 sin rollback y vault byte-idéntico; `home.rs` necesitó su propio `SigintGuard` (sin él la PTY daba 130). La selección de embedder en `run_stages` es V-10/V-11; docblocks corregidos
- [x] **Decisión del dueño 2026-12-02 (V-18):** aviso antes de compensar + salida forzada permitida (`EXIT=130` demostrado, con restos reales documentados). Test de inmunidad invertido. ADR-019/US-V18 se enmiendan en C4.5
- [x] T2 `int_cancel_compartido` (**5 reales**, el plan decía 8) · `int_cancel_scopes` (**7**, el plan decía 6) · `int_gate_cancel` (2) · `int_rollback_cause` (2) reescritos → S4 = **16 tests**, el total del plan se mantiene
- [x] Intocables verificados: `adapters/std_proc.rs`, `domain/error.rs` y `Cargo.toml` sin diff; salidas 10–46 intactas. `signal-hook` se usa vía `flag::register_conditional_shutdown`, sin `unsafe`
- [x] Aceptación: rollback completado **630 ms medido** (tope 15 s, referencia beta.5 = 15,0 s) y «sin restos»; V-18 avisa y permite salida forzada, que sí puede dejar restos (decisión del dueño)
- [x] Regresión corregida: `mark_phase_done(F1/F2)` movido tras el guard de fase; Ctrl+C tardío ya no deja marcadores para `--resume` (test RED→GREEN)
- [x] Verificación: `just rust-test-filter cancel` · `gate_cancel` · `rust-test-nonet` · `just rust-ci` · `just rust-fmt` verdes
- [x] Demo PTY documentada en `docs/diagnosis/c4-cancel-pty-demo.md` (103 líneas): prompt 41 + V-18 130, aviso previo, `ps` sin huérfanos

**C4 cerrado:** commit `1e67ae0` (10 ficheros, 516+/240−). Riesgo aceptado: salida forzada a mitad de compensación deja marcadores/ficheros; el aviso es la única disuasión.

## C4.5 — Cierre de las preguntas abiertas que alimentan S5

- [x] C4.5.1 `trust_remote_code` = **registro por `id`+SHA** (`[embedding.concesiones]`), sin herencia en swap
- [x] C4.5.2 ID canónico en V-10…V-13 = **el que teclea el usuario**; los nombres concretos, solo ejemplos
- [x] C4.5.3 Mistral/Qwen = **ejemplos del prompt**, nunca filas de `presets.toml`; decide `test-embed`; sin descargar 2,48 GB. **Enmienda del dueño 2026-12-02:** el ejemplo del prompt pasa a ser `ibm-granite/granite-embedding-311m-multilingual-r2` como modelo recomendado; Mistral queda solo en el registro histórico R-020/TD-76 y en la instantánea congelada
- [x] «Preguntas abiertas» de `adr-020`/`adr-021` pasan a resueltas; variante 43-45 queda para S6 con `just rust-test`
- [x] Las 5 enmiendas de spec reflejan lo mismo; `spec-mcp-server` registra el campo aditivo para S6
- [x] **Sin aviso** de config vieja (no hay versión estable); C7.T3 queda sin «avisar» desde el inicio de la fase
- [x] V-18/V-05: ADR-019 enmendada **in place** por orden del dueño; se alinean APPFLOW, ARCHITECTURE, decisiones, TECH_DEBT (TD-76) y BACKLOG §8
- [x] Verificación: `just md-lint` 0 issues (77 ficheros); `git diff --check` limpio; 15 ficheros `.md`
- [x] Fecha de borrado de `ratatui`/`crossterm` resuelta: **S7 / `0.1.0-beta.7`** en `wizard-cli-flujo-consola.md`

**C4.5 cerrado:** commit `34ced5a` (15 ficheros .md, 199+/73−). S5 desbloqueada.

## C5.5 — Retirada del fallback MiniLM, sin sugerencia de Granite (orden del dueño 2026-12-02)

- [x] **No crear un default nuevo:** eliminar `DEFAULT_EMBEDDING_MODEL` y `MODEL_REVISION` de `config.py` y su copia embebida; sin modelo declarado en el TOML ⇒ aviso y proveedor `none` (degradado), nunca un modelo inventado. `revision` no-SHA tampoco inventa SHA: degrada a `none` conservando el valor declarado
- [x] **Sin fila de Granite 748m** (decisión del dueño 2026-12-02): se descarta la sugerencia; el modelo queda clasificado como rechazado en README (multi-vector, `custom_code`, columna vectorial única). No se añade `[[preset]]`, no se descarga nada
- [x] **Alcance todo el codebase (inventario medido: 92 referencias en 46 ficheros):** `config.py` y su copia en `crates/tepochcalli/wheel-data/data/obsidian-workspace/…` (9 pares `cmp -s` idénticos; el directorio se regenera desde ficheros rastreados al construir la rueda), `tepochcalli.toml.example` (las dos copias), `__main__.py`, `model_store.py`, `citation.py`, `parsers.py`, `backend.py`, `rag_status.py`, `pyproject.toml`, tests Python y Rust, specs, ADR-006/007/008/015/016/020 (enmienda in place, patrón autorizado), `docs/backlog/*`, `AGENTS.md`, `SPEC.md`, `README.md` y `.github/workflows/ci.yml` (clave de caché HF neutral). Cero menciones vivas de MiniLM como default/fallback; se conservan como registro histórico `CHANGELOG.md`, `docs/diagnosis/*`, R-020, TD-76, `docs/acceptance/*` y la instantánea del dueño. **No se tocó** `.mypy_cache` ni `venv/`
- [x] Sin modelos descargados para medir; `custom_code` sigue denegado por omisión y lo decide `test-embed`
- [x] Verificación: `just python-typecheck` · `just python-lint` · `just python-fmt-check` · `just python-test-file 'config or d15 or citation or mcp_rag_status or flow_cli or model_store'` (176 passed; RED previo 14 failed) · `just python-test-file 'mcp_contract or model_snapshot or mcp_e_dialect or mcp_budget'` (79 passed) · `just rust-ci` · `just rust-fmt` · `just md-lint` (0 issues) · `just quality` (715 passed) · `git diff --check`

**C5.5 cerrado:** commits `3fda7d8` (Rust), `561dddd` (docs), `fdba975` (Python). El filtro `embedder_menu` sigue ejecutando 0 tests (compara nombres, no ficheros); se usó `just rust-ci`. Residual: el flake FUSE de `f8_real_venv_loopback_ok_then_degraded` pasó a la primera en la corrida final; la clave de caché HF de CI cambia de nombre (primera corrida fría).

## C5.6 — Ejemplo recomendado en el prompt V-11 (orden del dueño 2026-12-02)

- [x] Sugerencia `ibm-granite/granite-embedding-311m-multilingual-r2` como **texto del prompt** en `application/embedder_menu.rs` y `application/swap.rs` (antes solo `HuggingFace model id`, sin ejemplo)
- [x] Sin preselección, sin fila nueva en `presets.toml`, sin descarga; el usuario sigue escribiendo el ID y decide `test-embed`
- [x] Ningún test comparaba el prompt literal; verificado con `just rust-ci` exit 0 (el filtro `embedder_menu` ejecuta 0 tests) y `just md-lint` 0 issues
- [x] Documentación alineada: `wizard-cli-flujo-consola.md` US-V11, `WORKFLOW.md` §S5 T5, `tasks/plan.md`, ADR-020 §Enmienda 2026-12-02. R-020/TD-76 siguen como registro histórico. **El dueño editó él mismo la instantánea V-11** el 2026-12-02: esa línea ya no es byte-idéntica a la original y debe conservarse así; yo la revertí por error y la devolví

## C5 — S5 · Embedder sin preselección y `revision` por SHA

- [x] RED: `el_menu_de_embedder_no_preselecciona_ninguna_fila` y `revision_no_sha_no_llega_a_red`
- [x] T1 `presets.toml` sin sufijo «(default)» ni `recommended_flag`; `config/presets.rs` deja de exponer el campo
- [x] T2 Badge `Recomendable: ✅/⚠️/⛔` desde peso medido + hardware (función pura sobre `HostProbe`)
- [x] T3 Guarda dura: `revision` no-SHA (40 hex) rechazada **antes del primer connect**, con espejo en `flow/tepochcalli_flow/config.py`
- [x] T4 Filtro de etiquetas HF verificado con dobles locales
- [x] T5 El prompt sugiere Granite 311m como ejemplo; Mistral/Qwen quedan solo en el registro histórico
- [x] T6 `int_embedder_menu` reescrito (16; los de avance de descarga migran a S6)
- [x] Aceptación: menú sin cursor inicial y sin «default»; `revision` no-SHA no toca red; el badge refleja peso + hardware
- [x] Verificación: `just rust-ci` (el filtro `embedder_menu` ejecuta 0 tests: compara nombres, no ficheros) · `just rust-model-check` · `just rust-ci`

**C5 cerrado:** commit `4c7253a` (las casillas estaban desactualizadas; el código y los gates ya lo demostraban).

## C6 — S6 · Descarga honesta y acotada

- [x] T1 `model_store.py`: `snapshot_download(dry_run=True)` ⇒ denominador real (suma de `file_size` con `will_download`); `allow_patterns` de `list_repo_tree(revision=<sha>, recursive=True)` excluyendo `onnx|openvino|tf|pytorch`; sin total o tamaño `None` ⇒ **estado, no %**. API verificada en Context7 v1.33.0 y en el source del venv pineado
- [x] T2 Comentarios y asserts de «caché reanudable» reescritos a verdad (`model_store.py` y `embedder_gate.rs`): en `huggingface_hub` 1.33.0 los blobs `.incomplete` se borran en `finally`; los reintentos `Range` solo viven dentro de una corrida. `.cache/` se conserva como workspace, no como promesa de reanudar
- [x] T3 Test de regresión de clasificación por MRO para `IncompleteSnapshotError` vía `LocalEntryNotFoundError`, **sin** añadir el nombre al frozenset
- [x] T4 Guarda `custom_code`/`auto_map`: probe metadata-only (`probe-custom-code`, sin bajar pesos), denegación por omisión, aviso con los `.py`, repo y SHA, constancia `[embedding] trust_remote_code = true` solo tras «Sí»; bajo `--non-interactive` ⇒ `ModelInvalid` (43-45, sin código nuevo), cero escritos y panel con `tepochcalli config embedder`. `non_interactive` se propaga desde flags, nunca del argv global; la constancia no autoriza descargas nuevas en no-interactivo. `revision=None` no puede sondearse (`shortcut:` declarado)
- [x] T5 Hook `tqdm_class` a stderr sin `{percentage}` cuando no hay total real; campo aditivo `trust_remote_code` en `rag_status` (última clave de `embedder`, 4 claves y orden intactos) + contract test
- [ ] Aceptación: se cubre con dobles el `auto_map` bloqueado en `--non-interactive` y cero textos «se reanuda/retoma»; **queda declarado el límite**: no se ejecutó la corrida real `#[ignore]` contra un repo pequeño con el porcentaje verificado (sin descargas autorizadas; `just rust-model-check` sigue disponible como gate explícito)
- [x] Verificación: RED unit 25 failed + 2 contrato ⇒ GREEN 71 dirigidos · `just python-typecheck` · `just python-lint` · `just python-fmt-check` · `just quality` (731 passed) · `just rust-test-filter embedder_gate` (8) · `just rust-test-filter custom_code`/`consent` · `just rust-ci` (570 passed, 0 failed) · `just rust-fmt` · `just md-lint` (0 issues) · `git diff --check`. `just test-engine`/`test-mcp-tools` quedan como informativos locales (TD-38)

**C6 cerrado en código:** commits `c71f480` (F8: vault sin TOML ⇒ `Degraded` según ADR-020), `954b7fa` (guarda Rust), `57ab7d0` (descarga Python), `e6008e9` (docs). El debugger demostró que el rojo de F8 no era C6 sino un test obsoleto tras C5.5: se arregló el test, no se relajó el contrato. Residual asumido: sin corrida real de red; la prueba F8 ahora tarda ~210 s locales por el probe extra.

## C7 — S7 · `remove` canónico, config blindada y cierre

- [x] T1 `CONFIG_RELPATH`/`config_path()` → `.tepochcalli/tepochcalli.toml` en Python y Rust; permisos `600` intactos; `rag_status.config.path` y los fixtures sincronizados. Espejos `cmp -s` idénticos
- [x] T2 Gitignore **por fichero** en `.gitignore` y `obsidian-workspace/.gitignore`; anclaje exacto con `grep -qFx` en `rust-wheel-verify` (el `.example` no caza); verificador bidireccional; `git check-ignore` confirma TOML ignorado y `.example` trackeado
- [x] T3 **Sin migración y sin aviso**: no se detecta ni avisa de `config/` vieja; no existe `config --migrate`. La única mención restante es una aserción que verifica que el directorio antiguo **no** se recrea
- [x] T4 Tres reglas globales tras `read * allow` (last-match-wins): `deny` del TOML, `deny` del backup `.tepochcalli-backup-*/**/tepochcalli.toml` y `allow` explícito del `.example`; recuento 313 → **316**. `test_payload_permissions` y `test_opencode_payload_registration` sincronizados
- [x] T5 `UNINSTALL_BACKUP_SCOPES` y los textos de «posible API key» siguen la ruta nueva; test «instala → clave ficticia → remove → el backup contiene la clave» en verde
- [x] T6 `remove` canónico en help/dispatch; `uninstall`/`desinstall` avisan nombrando `remove` y caducan en `0.1.0`; renombrados los 5 targets de test
- [x] T7 `ratatui`/`crossterm` fuera de `Cargo.toml` y `Cargo.lock`; versión `0.1.0-beta.7` alineada en crate, payload y `uv.lock`, **sin publicar**
- [x] T8 Cierre documental: fila §8 del BACKLOG, §Phase 6.12 del WORKFLOW, enmienda ADR-021 y **`just mermaid-check`** nacido con `scripts/mermaid-check.sh` (0 defectos)
- [x] Aceptación: config + gitignore + anclaje + verificador + `deny` en la misma tajada; `remove` manda y los alias avisan; build verde sin deps del TUI
- [x] Verificación: `just rust-wheel-verify` (836 ficheros, beta.7) · `just rust-test-filter maintenance` · `just test-mcp-wire` (28 passed, 516 s) · `just quality` (733) · `just rust-ci` (exit 0) · `just md-lint` (0) · `just mermaid-check` · `just python-test-file payload_permissions` (133) · `git diff --check`. `just test-engine` queda como informativo local (TD-38)
- [x] `code-reviewer` + `git-workflow-master` (commits) + `docs-writer` (cierre)

**C7 cerrado:** commits `4b75b60` (docs), `c25de2f` (config Python), `5694fc5` (blindaje), `220f72e` (Rust). Residual declarado: la semántica real de `/**/` del harness OpenCode no se verificó fuera del simulador del repo; si su engine exige un segmento, haría falta un patrón literal adicional (subiría el recuento a 317). No se ejecutó `just ci`/`just coverage` aún.

## Cierre de fase (local, una vez)

- [x] Criterios de salida de `docs/WORKFLOW.md` §Phase 6.12 cumplidos (9 puntos, §7 del plan)
- [x] Recuento cerrado de los 71 tests UI: S1 14 · S2 10 · S3 15 · S4 16 · S5 16 (S1 bajó de 21 y S3 subió de 14 con el e2e PTY)
- [x] `just ci` verde (exit 0; dos corridas previas fallaron por asertos obsoletos de C6/C5.5, corregidos en `f7378ed` y `a3171fe`) — **solo local**, prohibido en CI
- [x] `just coverage` verde (exit 0, **96 %** sobre gate 95 %, una sola corrida) — **solo local**
- [x] `git status --short` limpio; sin tag, sin Release, sin PyPI. Wheel local verificado en `0.1.0-beta.7`, sin publicar
- [ ] Push de `fix/tui-issues` **solo con autorización expresa del dueño** (todos los commits siguen locales)

**Phase 6.12 cerrada en local:** S1–S7 entregadas, 71 tests UI, `quality` 733, `rust-ci` 570,
`test-mcp-wire` 28, `ci` exit 0 y `coverage` 96 %. Límites declarados: sin descarga HF real, sin
Windows ni `uvx` desde PyPI, sin semántica globstar del harness verificada fuera del simulador, sin
push/tag/Release/PyPI.
