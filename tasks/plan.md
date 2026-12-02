# Plan de implementación — Phase 6.12: Wizard CLI de consola (7 tajadas verticales)

> Fuente de verdad: `docs/WORKFLOW.md` §Phase 6.12 (7 tajadas S1–S7, orden obligatorio, plan aprobado por el
> dueño el 2026-12-01). Decisiones: `docs/adr/adr-019-asistente-cli-consola.md`,
> `docs/adr/adr-020-catalogo-embedders-sin-default.md`, `docs/adr/adr-021-config-tepochcalli-toml.md`
> (los tres `Proposed` 2026-12-01) + las 5 enmiendas `Proposed` de spec. Pantallas: `docs/APPFLOW.md`
> §Journey destino v2 (V-01…V-18) y `docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md` (copia
> literal del dueño). Historias: `docs/backlog/wizard-cli-flujo-consola.md` (US-V01…US-V18).
>
> Este plan **no implementa**: describe, desglosa y verifica. La ejecución vive en `tasks/todo.md`.

## 1. Reglas de ejecución y decisiones congeladas

* **Justfile-first.** Todo comando pasa por una receta del `Justfile` (`UV_PROJECT_ENVIRONMENT=venv`).
  Prohibidos `uv`, `pytest`, `cargo` o `python` crudos. Si falta una receta, se añade **en el mismo
  commit** que la usa. Cachés: solo `just clean`.
* **Rust en fuseblk/NTFS-3G.** `CARGO_TARGET_DIR` bajo `/tmp/opencode/` (ya lo fijan las recetas
  `rust-*`). Ante `Permission denied (os error 13)`, revisar eso **antes** de tocar `crates/`.
* **Nunca en segundo plano.** Prohibidos `&`, `nohup`, `disown`, `setsid`. Corridas largas en primer
  plano y troceadas.
* **Commits.** `type: resumen` ≤72 columnas, un commit = una decisión lógica, trailer obligatorio
  `Co-Authored-By: Huitzilopochtli <dev@fisherk2.com>` (el cierre de este plan lo firma el orquestador
  con `Moctezuma <dev@fisherk2.com>`).
* **Sin deploy.** Fuera de alcance: tag, GitHub Release, PyPI, `just ci`/`just coverage` en CI. La
  primera release target declarada es `0.1.0-beta.7` (S7), pero **no** se publica nada.
* **Rama.** `fix/tui-issues` (local, sin upstream). **Sin `push`** hasta autorización expresa del dueño.
* **Umbral de líneas.** Código <500 líneas por fichero (`ports/ui.rs` + `adapters/ui.rs` suman 832 hoy y
  se reescriben en S2: cada uno debe quedar <500). `tasks/**` <1000 líneas.
* **Prosa en español, términos canónicos exactos:** `tepochcalli`, `.tepochcalli/`, `00-resources/`,
  `paraphrase-multilingual-MiniLM-L12-v2`, `cocoindex`, `markitdown`, `tepochcalli-rag`.
* **ADR Accepted no se re-edita.** C0 pasa los tres ADR de `Proposed` a `Accepted`; a partir de ahí,
  cualquier cambio de contrato es **enmienda nueva**, no re-edición.

## 2. Mapa de dependencias

```mermaid
graph LR
    C0["C0 gate FTR"] --> C1["C1 S1 menu consola"]
    C1 --> C2["C2 S2 sin TUI"]
    C2 --> C3["C3 S3 progreso indicatif"]
    C3 --> C4["C4 S4 Ctrl+C por alcance"]
    C4 --> C45["C4.5 cierre preguntas S5"]
    C45 --> C5["C5 S5 embedder sin default"]
    C5 --> C6["C6 S6 descarga honesta"]
    C6 --> C7["C7 S7 remove config y cierre"]
```

Dependencias de código que fijan el orden (verificadas en el árbol actual):

1. `ports/ui.rs::Ui` (`select`/`input`/`input_secret`/`panel`/`menu`/`run_cancellable`/`run_stages`/
   `ProgressSpec`/`Progress`) → **sobreviven** con firma intacta (ADR-019 §4.1). El puerto es el seam
   que sobrevive a la retirada del TUI.
2. `ports/ui.rs::DialogKey`/`Dialog`/`DialogOutcome`/`DialogHandle`/`ACTIVE_DIALOG` (`:106–:316`) →
   **mueren** en S2; `ACTIVE_PROGRESS` (`:80–:100`) se reduce a contador de etapas.
3. `adapters/ui.rs::TtyUi` (`:37–:159`) → `adapters/ui_ratatui.rs` (493) + `adapters/ui_selection.rs`
   (405) → **mueren** en S2. `adapters/ui.rs` (468) y `ports/ui.rs` (364) se reescriben.
4. `adapters/ui_ratatui.rs::choose(spec, index)` (`:37–:42`) es **puro** (no toca ratatui) pero vive en
   un módulo ratatui: al borrar el fichero hay que **reubicarlo** (destino natural:
   `domain/menu.rs`, que ya posee `MenuSpec`/`MenuAction`) y actualizar los 2 call sites
   (`adapters/ui.rs:178` y `:342`). **Sin esta reubicación, S2 no compila.**
5. `adapters/std_proc.rs:29–58,103,124–131` (`SigintGuard`, `process_group(0)`,
   `libc::kill(-pid, SIGKILL)`) y `domain/error.rs:89–111` (salidas 10–46) → **INTACTOS** en toda la
   fase. `libc`/`signal-hook` no se tocan.
6. `config/presets.rs` (223) + `config/presets.toml` → `recommended_flag` sale del contrato (S5).
7. `application/embedder_config.rs:16,78,95` (`CONFIG_DIR="config"`, `CONFIG_FILE`,
   `config_path()`) ⇄ `flow/tepochcalli_flow/config.py:42` (`CONFIG_RELPATH`) → **espejo de una sola
   fuente**; ambos cambian en S7.
8. `application/maintenance.rs:54–59` (`UNINSTALL_BACKUP_SCOPES` incluye `.tepochcalli/config`) →
   sigue a la ruta nueva en S7.
9. `flow/tepochcalli_flow/model_store.py` (133) + `__main__.py:66–77` → motor de descarga (S6).
10. `Justfile:492–494` (grep `forbidden` con `-qF` por substring) + `.gitignore:221–225` +
    `obsidian-workspace/.gitignore:22–26` + `obsidian-workspace/opencode.json:1506`
    (`read * allow`) + `tests/unit/test_payload_permissions.py:51,206–208` → el blindaje de la config
    (S7).

## 3. Mapa de subagentes, skills, tools y recursos

Solo se asignan subagentes **verificados existentes** en `agents/*.md` (180 subagentes) y skills
**verificadas** en `.opencode/skills/` (69 del repo) o en el catálogo de sesión
(`rust-best-practices`, `domain-cli`, `find-docs`). Los MCPs son los declarados en `opencode.json`:
`codebase-memory-mcp`, `context7`, `chrome-devtools`, `excel`, `jupyter`, `vercel-grep`, `gitmcp`.

| # | Calpulli | Subagentes (orden) | Skills | Tools / MCPs | Recursos externos y del repo | Convenciones |
| --- | --- | --- | --- | --- | --- | --- |
| **C0** | Gate FTR de ADR-019/020/021 + 5 enmiendas | `docs-writer` → `git-workflow-master` (sec.) | `documentation-and-adrs`, `git-workflow-and-versioning` | `read`, `grep`, `shell`, `edit` | 3 ADR; `specs/spec-{installer-wizard,embeddings,vault-structure,mcp-server,payload-permissions}.md`; `docs/BACKLOG.md` §8; `docs/backlog/decisiones.md`; `docs/adr/adr-template.md` | ADR Accepted no se re-edita; commit ≤72 + trailer; prosa ES |
| **C1** | S1 — Menú V-01…V-05/V-17 en consola | `rust-engineer` → `test-engineer` → `code-reviewer` (sec.) | `rust-best-practices`, `test-driven-development`, `doubt-driven-development`, `domain-cli` | `read`, `grep`, `shell` (`script(1)` para PTY), `edit`/`write`; MCP `context7` (`dialoguer 0.12`), `codebase-memory-mcp` (call sites) | ADR-019 §4.1/§4.4; `docs/backlog/wizard-cli-flujo-consola.md` US-V01…V05/V17; `docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md` V-01…V-05/V-17; `docs/APPFLOW.md` §Journey destino v2; `crates/tepochcalli/src/{ports,adapters}/ui.rs`, `cli/home.rs` | Seam `Ui` intacto; sin ANSI cuando `!IsTerminal`; sin `wait_key` |
| **C2** | S2 — El crate olvida teclas y pantalla | `rust-engineer` (gate RED→GREEN) → `rust-refactoring-specialist` (borrado) → `test-engineer` → `code-reviewer` (sec.) | `rust-best-practices`, `clean-ddd-hexagonal`, `refactoring-patterns`, `solid`, `test-driven-development` | `read`, `grep`, `shell` (`just rust-test-filter application_has_no_infra_imports`, grep de `ratatui` y `crossterm`), `edit`/`write`; MCP `codebase-memory-mcp` | ADR-019 §4.2/§4.3 + §Impacto verificado; `crates/tepochcalli/tests/int_architecture.rs:186–192` (`FORBIDDEN`); `docs/adr/adr-019` §4.4 fila 2 | Gate arquitectónico **antes** de borrar; dominio sin I/O; <500 líneas |
| **C3** | S3 — Progreso con `indicatif` | `rust-engineer` → `test-engineer` → `code-reviewer` (sec.) | `rust-best-practices`, `test-driven-development`, `doubt-driven-development` | `read`, `grep`, `shell`, `edit`; MCP `context7` (`indicatif`: `ProgressBar`, `ProgressStyle`, `is_hidden`) | ADR-019 §4.4 fila 3; `ports/ui.rs:321–362` (`ProgressSpec` intacto); `docs/adr/adr-019` §Impacto | `Cargo.toml` + `Cargo.lock` en el **mismo** commit; ETA solo con total real |
| **C4** | S4 — Ctrl+C por alcance | `rust-engineer` → `test-engineer` → `chaos-engineer` (demo PTY) → `code-reviewer` (sec.) | `rust-best-practices`, `doubt-driven-development`, `test-driven-development`, `observability-and-instrumentation` | `read`, `grep`, `shell` (`kill -INT`, `ps`, `just rust-test-nonet`), `edit`; MCP `codebase-memory-mcp` | ADR-019 §4.4 fila 4; `adapters/std_proc.rs:29–58,103,124–131` (intacto); `domain/error.rs:89–111` (intacto); US-V18 | Salidas 10–46 intactas; V-18 no cancelable; rollback ≤15 s **medido** |
| **C4.5** | Cierre de las preguntas abiertas que alimentan S5 | `rust-engineer` → `python-pro` → `docs-writer` → `code-reviewer` (sec.) | `codebase-design`, `documentation-and-adrs`, `doubt-driven-development` | `read`, `grep`, `shell`, `edit` | ADR-020 §Preguntas abiertas 2 y 3; ADR-021 §Preguntas abiertas 1; `docs/backlog/decisiones.md` D-012; `crates/tepochcalli/src/application/embedder_config.rs`; `flow/tepochcalli_flow/config.py` | Decisión con evidencia o con honestidad de límites; sin descarga de 2,48 GB |
| **C5** | S5 — Embedder sin preselección y `revision` por SHA | `rust-engineer` → `test-engineer` → `code-reviewer` (sec.) | `rust-best-practices`, `test-driven-development`, `security-and-hardening`, `clean-code` | `read`, `grep`, `shell`, `edit`; MCP `context7` (`huggingface_hub` 1.33.0), `codebase-memory-mcp` | ADR-020 §4.1–§4.3; `crates/tepochcalli/src/config/presets.rs:3,14,30` + `presets.toml`; `docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md:172,205,261,287,313`; US-V10…V12 | Sin default en el contrato; SHA de 40 hex obligatorio; badge = función pura |
| **C6** | S6 — Descarga honesta y acotada | `python-pro` → `rust-engineer` → `test-engineer` → `code-reviewer` (sec.) | `python-testing-patterns`, `source-driven-development`, `test-driven-development`, `rust-best-practices` | `read`, `grep`, `shell` (`just python-test-file model_store`, `just python-typecheck`), `edit`; MCP `context7` (HF 1.33.0), `codebase-memory-mcp` | ADR-020 §4.4/§4.6; `flow/tepochcalli_flow/model_store.py:9–12,98`; `flow/tepochcalli_flow/__main__.py:66–77`; `application/embedder_gate.rs:102,116–118,243–244`; `specs/spec-mcp-server.md` (`trust_remote_code`) | Cero Dependency::new (ADR-011); prosa ES; sin «reanudable» |
| **C7** | S7 — `remove` canónico, config blindada y cierre | `rust-engineer` → `python-pro` → `minimal-change-engineer` → `test-engineer` → `code-reviewer` → `git-workflow-master` → `docs-writer` (sec.) | `security-and-hardening`, `deprecation-and-migration`, `documentation-and-adrs`, `git-workflow-and-versioning`, `changelog-generate`, `markdown-mermaid-writing` | `read`, `grep`, `shell`, `edit`/`write`; MCP `vercel-grep` (búsqueda de texto plano) | ADR-021 §4.1–§4.3; `application/embedder_config.rs:16,78,95`; `flow/…/config.py:42`; `application/maintenance.rs:54–59,275,310,324`; `main.rs:44`; `cli/commands.rs:38–43`; `.gitignore:221–225`; `obsidian-workspace/.gitignore:22–26`; `Justfile:492–494`; `obsidian-workspace/opencode.json:1506`; `tests/unit/test_payload_permissions.py:51,206–208`; `specs/spec-payload-permissions.md` | Una sola fuente de verdad para la ruta; `deny` explícito; backup antes de pisar |

### Por qué este orden de delegación

* **Secuencial dentro de cada calpulli**: el código (T1…Tn de producción) precede al test que lo
  ejercita, y el test precede a la revisión. Delegar en paralelo el código y sus tests produce
  tests escritos contra una interfaz que todavía no existe.
* **Secuencial entre calpullis**: el orden S1→S7 es *obligatorio* por decisión del dueño y por
  dependencia técnica real (S2 borra lo que S1 deja de usar; S3 rellena el hueco de progreso que S1/S2
  abren; S4 depende del wiring de S3; S5/S6 dependen del gate que S2 congela; S7 depende de todo).
* **C0 bloquea todo**: hasta que los tres ADR y las cinco enmiendas no están `Accepted`, el código
  nace sin decisión aceptada — el precedente de Phase 6.5 lo permite, pero el dueño eligió gate
  explícito.
* **C4.5 antes de S5**: tres de las cinco preguntas abiertas de los ADR cambian el contrato que S5
  escribe (forma del registro `trust_remote_code`, ID canónico de V-10…V-13, y el carácter de
  ejemplo — no de fila — de los IDs Mistral/Qwen). Las otras dos (variante del fallo
  `--non-interactive` y ruta del aviso de deprecación) las cierra la propia implementación de S6 y S7,
  que son las tajadas que las consumen.

## 4. Calpullis en detalle

### C0 — Gate FTR (bloqueante)

**Objetivo.** Que la fase arranque sobre decisiones aceptadas, no sobre `Proposed`.

**Subtareas.** C0.1 preparar el diff de aceptación (3 ADR + 5 enmiendas + fila §8 del BACKLOG +
estado de §Phase 6.12 en `docs/WORKFLOW.md`); C0.2 el dueño decide; C0.3 aplicar `Accepted 2026-12-01`;
C0.4 commit atómico.

**Criterios de aceptación.** Los 3 ADR con `Accepted 2026-12-01`; las 5 enmiendas con `Accepted`; una
fila nueva en `docs/BACKLOG.md` §8; `docs/WORKFLOW.md` §Phase 6.12 con el estado actualizado (de
«AÑADIDA» a «EN CURSO»); `just md-lint` en 0 issues; el diff toca **solo** `.md`.

**Verificación.** `just md-lint` · `grep -c 'Accepted 2026-12-01' docs/adr/adr-0{19,20,21}-*.md` = 1
cada uno · `git show --stat --format= HEAD` sin ficheros de código.

**Riesgo.** Un ADR `Accepted` re-editado después es una violación de `AGENTS.md`; por eso C0 acepta
**una sola vez** y las tajadas siguientes solo pueden enmendar.

---

### C1 — S1 · Menú V-01…V-05 y V-17 en consola

**Objetivo.** Menú y confirmaciones operables con `dialoguer` en bloques secuenciales con scroll
natural: ↑/↓/Tab/Enter, la razón de bloqueo en texto, V-05 «No» vuelve al menú sin escribir nada y
V-17 no espera tecla.

**Subtareas.**

* T1 — `cli/home.rs`: mueren los 2 call sites de `wait_key` (`:125` en `run_home_cmd` y `:335` en el
  módulo de tests); se reetiqueta `:162` (`Target::Uninstall` → `Target::Remove`, y su uso en `:119`).
  **Solo nombre interno**: el argv `uninstall` y la etiqueta visible siguen siendo de S7 (ADR-019 §4.5).
* T2 — `adapters/ui.rs`: retirar los tres `if is_terminal()` de `:125`, `:134`, `:149` (los caminos
  `ui_ratatui::run_menu`/`run_progress`/`run_stages`); **la sonda `IsTerminal` de `:9` sobrevive** (la
  consume S3 para decidir si hay barra o texto plano).
* T3 — `ports/ui.rs`: la superficie del puerto queda **intacta**; el menú se sirve con el contrato
  actual (`menu(&MenuView) -> Result<MenuAction, WizardError>`).
* T4 — tests: reescribir `int_ui_menu` (8 tests), **retirar** `int_ui_screen_ownership` (10 tests) —
  sin pantalla alternativa no hay dueño de frame que probar —, reescribir `e2e_install_tty`
  (finalmente 6 tests: menú, Esc, «No» de V-05, fallo, despedida y una ruta más) bajo PTY real con
  `script(1)`, y ajustar `tests/common/helpers.rs`. V-05 se implementa en C1 por orden del dueño
  2026-12-01: `dialoguer::Confirm` con `wait_for_newline(true)` y aviso de backup; «No» vuelve al
  menú sin despachar ni escribir.

**Criterios de aceptación.** En PTY real: V-01…V-04 navegables con ↑/↓/Tab/Enter; el bloqueo de V-05
muestra la razón en texto plano; «No» no escribe nada en disco; V-17 sale sin pedir tecla.

**Verificación.** `just rust-test-filter menu` · `just rust-test-filter e2e_install_tty` · `just rust-ci`
· demo manual bajo `script(1)` documentada en la entrega de la tajada.

**Retira.** La clase de bug B2 (espera de tecla sin TTY) en el camino interactivo.

**Deja.** `ui_ratatui.rs` y `ui_selection.rs` siguen vivos (ya no llamables) porque S2 los borra.

**Ojo (lectura del plan).** `ui_ratatui::choose` (`:37–:42`) es puro pero vive en módulo ratatui: S1
**no** lo reubica (S1 no borra nada), pero quien ejecute S2 debe reubicarlo en `domain/menu.rs` o la
compilación falla. Consta en §2.4.

---

### C2 — S2 · El crate olvida teclas y pantalla

**Objetivo.** Borrar la TUI del crate y poner la frontera bajo gate arquitectónico **antes** de tocar
disco.

**Subtareas (orden OBLIGATORIO).**

* T1 — **PRIMERO**: extender `FORBIDDEN` de `tests/int_architecture.rs:186–192`
  (`application_has_no_infra_imports`) con `use ratatui`, `use crossterm`, `use dialoguer`,
  `use indicatif`, y las rutas reales `use crate::adapters::ui_ratatui` / `ui_selection` (el plan
  original citaba `crate::ui_*`, que no coincide con `adapters/mod.rs:13-14`). Evidencia RED→GREEN
  obligatoria:
  un import plantado pone el test rojo; retirado, verde.
* T2 — después, borrar `adapters/ui_ratatui.rs` (493 líneas) y `adapters/ui_selection.rs` (405),
  **reubicando `choose(spec, index)`** en `domain/menu.rs` y actualizando los 2 call sites
  (`adapters/ui.rs:178`, `:342`).
* T3 — reescribir `ports/ui.rs:106–316` sin `DialogKey`/`Dialog`/`DialogOutcome`/`DialogHandle`/
  `ACTIVE_DIALOG`; `ACTIVE_PROGRESS:80–100` queda reducido a contador de etapas (lo llama
  `application/maintenance.rs:302`).
* T4 — desencajar `crossterm` de `cli/install.rs` e `install_phases.rs`.
* T5 — tests: `int_ui_layout` (6) fuera; `int_failure_frame_contract` (4) reescrito al contrato «panel =
  texto impreso con la causa real».

**Criterios de aceptación.** `grep -rn 'ratatui\|crossterm' crates/tepochcalli/src` **vacío**; el gate
atrapa cualquier import reintroducido; `just rust-ci` verde tras el borrado.

**Verificación.** `just rust-test-filter application_has_no_infra_imports` (el filtro `architecture`
no selecciona ningún test: 0 ejecutados) · `just rust-ci` · grep de `ratatui|crossterm`
vacío fuera de `Cargo.toml`.

**Retira.** 898 líneas del dueño-costoso del TTY y congela la frontera bajo gate.

**Deja.** A propósito `Cargo.toml:21,23` (`ratatui`/`crossterm`) siguen declaradas — su borrado físico
es S7 (decisión del dueño 2026-12-01).

---

### C3 — S3 · Progreso con `indicatif`

**Objetivo.** El progreso dice la verdad: barra por hitos monótonos, spinner, cronómetro inyectado y
ETA **solo con total declarado**.

**Subtareas.** T1 — `indicatif` entra en `Cargo.toml` con `Cargo.lock` en el **mismo** commit (la
versión se fija leyendo la doc vigente con `context7`, no de memoria); T2 — implementar `run_stages`/
`run_cancellable` sobre `ProgressSpec` (`ports/ui.rs:321–362` **intacto**); T3 — cero secuencias ANSI
cuando `!IsTerminal`; T4 — reescribir `int_ui_progress` (7), `int_progress_spec` (6), `e2e_progress_no_tty` (1).

**Criterios de aceptación.** Con TTY: barra de hitos crecientes y ETA solo si el total es real. Sin
TTY: las mismas líneas planas, sin ANSI. Nunca un porcentaje inventado.

**Verificación.** `just rust-test-filter progress` · `just rust-ci`.

**Deja.** El caso de la descarga HF queda para S6.

---

### C4 — S4 · Ctrl+C por alcance

**Objetivo.** Cancelar según el alcance: prompt ⇒ **exit 41 inmediato sin rollback**; fase que escribe
o descarga ⇒ `CancelToken` + `kill_group` y **V-18 no cancelable** (Esc y un segundo SIGINT se ignoran
durante la compensación), con barra, `elapsed_ms` y assert «sin restos».

**Subtareas.** T1 — separar los dos alcances del SIGINT en el wiring (composition root; `main.rs`).
T2 — reescribir `int_cancel_compartido` (8), `int_cancel_scopes` (6), `int_gate_cancel` (2).

**Intocables.** `adapters/std_proc.rs:29–58` (`SigintGuard`), `:103` (`process_group(0)`), `:124–131`
(`libc::kill(-pid, SIGKILL)`) y `domain/error.rs:89–111` (salidas 41/46) quedan **intactos**.
`libc`/`signal-hook` no se tocan.

**Criterios de aceptación.** Rollback **≤15 s medido** (la mediana de beta.5 fue 15,0 s — es la
referencia, no un aserto de <5 s); demo PTY documentada con `kill -INT`. **Enmienda del dueño
2026-12-02:** V-18 ya no es inmune — imprime el aviso de que cerrar durante la compensación no es
recomendable, pero permite salida forzada en emergencia; y V-05 (confirmación previa a ejecutar)
no compensa nunca porque aún no se hizo nada.

**Verificación.** `just rust-test-filter cancel` · `just rust-test-filter gate_cancel` ·
`just rust-test-nonet` · `just rust-ci` + demo PTY.

**Deja.** Nada nuevo: las salidas 10–46 quedan intactas por diseño.

---

### C4.5 — Cierre de las preguntas abiertas que alimentan S5

**Objetivo.** Cerrar, con evidencia o con honestidad de límites, las tres preguntas de los ADR que
cambian el contrato que S5 escribe. **No** es una fase de código: es investigación + decisión escrita.

**Subtareas.**

* C4.5.1 — **Forma del registro `trust_remote_code`** (ADR-021 §Preguntas abiertas 1): booleano único
  en `[embedding]` atado al modelo activo, o registro por `id`+SHA (p. ej. `[embedding.concesiones]`)
  para que un swap con `--keep-previous` no herede la concesión. **Decisión con el dueño**, respaldada
  por el alcance real de `embedder_config.rs` y del parser de `config.py`.
* C4.5.2 — **ID canónico citado en V-10…V-13** (ADR-020 §Preguntas abiertas 2): ya no hay default ni
  fila obligatoria, así que las pantallas deben citar un identificador estable (p. ej. la etiqueta HF
  `other=embeddings` y el `slug@sha` del modelo activo). **Decisión con el dueño.**
* C4.5.3 — **Carácter de los IDs Mistral/Qwen** (ADR-020 §Preguntas abiertas 3): no se ejercitó
  `SentenceTransformer` sobre `mistralai/Mistral-Multimodal-Embed-1B`, y el `sentence-transformers`
  pineado podría no conocer `model_type: mistral_contrastive`. **Decisión:** siguen siendo **ejemplos
  del prompt**, nunca filas de `presets.toml`; el `gate test-embed` decide sobre cualquier ID que
  introduzca el usuario. Se documenta el límite; **no** se descarga 2,48 GB para medirlo.

**Criterios de aceptación.** Las tres preguntas pasan de «abiertas» a «resueltas» en los ADR
respectivos, con la respuesta escrita y el enlace a la evidencia; las 5 enmiendas de spec reflejan el
mismo texto.

**Verificación.** `grep -n 'Preguntas abiertas' docs/adr/adr-0{20,21}-*.md` y lectura de las tres
secciones · `just md-lint`.

---

### C5 — S5 · Embedder sin preselección y `revision` por SHA

**Objetivo.** Catálogo sugerido **sin cursor sobre ninguna fila**: `recommended_flag` sale del
contrato (decisión del dueño; reemplaza ADR-007 D7.2 en este punto, enlazado desde ADR-020) y la
orientación queda solo como badge `Recomendable: ✅/⚠️/⛔` calculado con peso medido + hardware.

**Subtareas.** T1 — `presets.toml:3` pierde el sufijo «(default)» y `:14,:30` pierden el campo
`recommended_flag` (y `config/presets.rs` deja de exponerlo); T2 — badge de orientación desde peso
medido + hardware (función pura sobre `HostProbe`, como ya son los badges D8.1–D8.3); T3 — guarda
dura: `revision` no-SHA (40 hex) **rechazada antes del primer connect**, con espejo en
`flow/tepochcalli_flow/config.py`; T4 — filtro de etiquetas HF (`other=embeddings|
text-embeddings-inference|text-embeddings|embedding`) verificado con dobles locales (como
`int_embedder_menu::hf_meta`); T5 — el prompt sugiere `ibm-granite/granite-embedding-311m-multilingual-r2`
como **modelo recomendado**, sin preselección ni fila nueva de catálogo (enmienda del dueño 2026-12-02,
que sustituye el ejemplo Mistral); T6 — reescribir `int_embedder_menu` (16; los de avance de descarga
migran a S6).

**Criterios de aceptación.** El menú abre sin fila preseleccionada y sin «default»; una `revision` que
no sea SHA de 40 hex no llega a la red; el badge refleja peso + hardware, no un default oculto.

**Verificación.** `just rust-ci` (el filtro `embedder_menu` ejecuta 0 tests: compara nombres, no ficheros) · `just rust-model-check` · `just rust-ci`.

**Deja.** Los tests de avance de descarga de `int_embedder_menu` los consume S6.

---

### C6 — S6 · Descarga honesta y acotada

**Objetivo.** El porcentaje tiene denominador real, los patrones acotan lo que baja y el «resume» deja
de contarse como garantía.

**Subtareas.** T1 — Python `model_store.py`: `snapshot_download(dry_run=True)` ⇒ denominador = suma de
`will_download`; `allow_patterns` derivado de `list_repo_tree(revision=<sha>)` excluyendo
`onnx|openvino|tf|pytorch` (el repo MiniLM completo son 4,62 GB frente a los 470 MB del peso); sin
total ⇒ **estado, no %**. T2 — reescribir a verdad los comentarios y asserts de «caché reanudable»
(`model_store.py:9–12,98`; `embedder_gate.rs:102,116–118,243–244`): en `huggingface_hub` 1.33.0 no hay
reanudación entre procesos (el parcial `<etag>.<nonce>.incomplete` se borra en el `finally`), solo
reintentos `Range:` dentro de la corrida. T3 — test de regresión de clasificación por MRO para
`IncompleteSnapshotError` (`flow/tepochcalli_flow/__main__.py:66–77`; **no** añadir el nombre al
frozenset). T4 — guarda `custom_code`/`auto_map`: **denegar por omisión**, con lista de los `.py`,
confirmación explícita que nombre repo+SHA, fuerza pineo SHA y deja constancia; bajo
`--non-interactive` ⇒ **bloqueo con error tipado en la banda 43–45 sin código nuevo**, sin herencia
silenciosa de concesiones; única excepción: cargar un snapshot `<slug>@<sha>/` ya materializado.
T5 — hook `tqdm_class` → stderr → barra V-13; campo aditivo `trust_remote_code` en `rag_status` con su
contract test.

**Criterios de aceptación.** Corrida real `#[ignore]` contra un repo chico (~90 MB) con % verificado
contra el `dry_run`; repo con `auto_map` bloqueado en `--non-interactive`; cero textos «se
reanuda/retoma la descarga».

**Verificación.** `just python-test-file model_store` · `just python-typecheck` · `just quality` ·
`just rust-test-filter embedder_gate` · `just test-engine` y `just test-mcp-tools` **locales e
informativos** (TD-38).

**Deja.** Límite declarado: la corrida real usa un repo chico (~90 MB) — **nunca** se exige un modelo de
15 GB.

---

### C7 — S7 · `remove` canónico, config blindada y cierre

**Objetivo.** Cerrar el flujo destino: la ruta nueva de config viaja en la **misma** tajada que sus
guardas, `remove` es canónico y el crate se libra de las deps del TUI.

**Subtareas.**

* T1 — `CONFIG_RELPATH`/`config_path()` a `.tepochcalli/tepochcalli.toml`
  (`flow/tepochcalli_flow/config.py:42`; `embedder_config.rs:16,78,95`, permisos `600` intactos) y
  contract tests de `rag_status.config.path` sincronizados.
* T2 — gitignore **por fichero** en `.gitignore:221–225` y `obsidian-workspace/.gitignore:22–26`;
  **anclaje exacto** del `forbidden` de `Justfile:492–494` (hoy `grep -qF` con substring: cazaría
  `tepochcalli.toml.example` si la regla nueva se escribe ingenuamente) y **verificador bidireccional**
  en `just rust-wheel-verify` (el `.toml` real ausente, el `.example` presente); prueba
  `git ls-files -- obsidian-workspace | grep -x 'obsidian-workspace/.tepochcalli/tepochcalli.toml'`
  vacía.
* T3 — **sin migración** de vaults con la ruta vieja: detectar + avisar + pedir re-entrada en
  `config embedder` (decisión del dueño); **no** existe `config --migrate`.
* T4 — regla **`deny`** global sobre la ruta en `obsidian-workspace/opencode.json` (hoy `read * allow`
  en `:1506`) con exclusión del `.example`, según la enmienda `Proposed` de
  `specs/spec-payload-permissions.md`; `tests/unit/test_payload_permissions.py:51,206–208` pasa de
  aserto GAP a aserto deny.
* T5 — `UNINSTALL_BACKUP_SCOPES` (`maintenance.rs:54–59`) y los 3 textos de «posible API key»
  (`:275,310,324`; `commands.rs:289`) siguen a la ruta nueva, con test «instala → clave ficticia →
  remove → el backup contiene la clave».
* T6 — `remove` canónico (`main.rs:44`, spec gemela en `cli/commands.rs:38–43`) + alias
  `uninstall`/`desinstall` con aviso de deprecación que nombra `remove` y caduca en **`0.1.0` estable**;
  renombrar los 5 targets de test con `desinstall`/`uninstall`.
* T7 — **borrado final de `ratatui`/`crossterm` de `Cargo.toml:21,23`** (consumidores cero desde
  S2/S4); primera release target declarada **`0.1.0-beta.7`**.
* T8 — cierre documental: fila §8 del BACKLOG, §Phase 6.12 de WORKFLOW, y **nace la receta
  `just mermaid-check`** (verificado 2026-12-01: hoy **no** existe — `grep -in mermaid Justfile` vacío)
  para validar los diagramas del lote.

**Criterios de aceptación.** Config nueva + gitignore por fichero + anclaje + verificador + `deny`
viajan en la misma tajada; `remove` manda y los alias avisan; `cargo build` verde sin las deps del TUI.

**Verificación.** `just rust-wheel-verify` · `just rust-test-filter maintenance` · `just test-mcp-wire` ·
`just python-test-file rag_status` · `just quality` · `just rust-ci` · `just md-lint` ·
`just mermaid-check` (nacida en T8).

**Deja.** Deuda aceptada: sin migración automática del config viejo (re-entrada manual); el
bump/tag/Release queda al prep de release.

## 5. Checkpoints entre fases

| Checkpoint | Se pasa si | Bloquea |
| --- | --- | --- |
| **CP0 — Decisión aceptada** | 3 ADR `Accepted` + 5 enmiendas `Accepted` + fila §8 + `just md-lint` verde | toda la fase |
| **CP1 — Menú en consola** | `just rust-test-filter menu` y `just rust-test-filter e2e_install_tty` verdes; demo PTY de V-01…V-05/V-17 | C2 (no se borra lo que no está probado) |
| **CP2 — Sin TUI** | `grep -rn 'ratatui\|crossterm' crates/tepochcalli/src` vacío; gate `FORBIDDEN` probado RED→GREEN; `just rust-ci` verde | C3 (indicatif entra sobre el crate limpio) |
| **CP3 — Progreso y cancelación** | `just rust-test-filter progress` + `just rust-test-filter cancel` + `just rust-test-filter gate_cancel` + `just rust-test-nonet` verdes; demo `kill -INT` | C4.5/C5 |
| **CP4 — Embedder sin default** | `just rust-ci` (el filtro `embedder_menu` ejecuta 0 tests: compara nombres, no ficheros) verde; `just rust-model-check` verde; `revision` no-SHA rechazada antes de red | C6 |
| **CP5 — Descarga honesta** | `just python-test-file model_store` + `just python-typecheck` + `just quality` verdes; repo con `auto_map` bloqueado en `--non-interactive`; cero textos «reanudable» | C7 |
| **CP6 — Cierre de fase** | `just rust-wheel-verify` + `just rust-ci` + `just md-lint` + `just mermaid-check` verdes; criterios de salida de §Phase 6.12 cumplidos | release (fuera de alcance) |
| **CP-FINAL — Suite completa (local, una vez)** | `just ci` (20:58–45m49s) y `just coverage` (50m46s) verdes, **fuera de CI** | cierre de fase |

## 6. Omens y mitigaciones

| OmEN | Impacto | Mitigación | Dueño del omen |
| --- | --- | --- | --- |
| Gate arquitectónico puesto **después** del borrado | Se borra código y el gate no lo atrapa; la frontera queda sin congelar | T1 de C2 es **obligatorio primero**, con evidencia RED→GREEN en la entrega | `rust-engineer` |
| `ui_ratatui::choose` puro en módulo ratatui | S2 no compila y la tajada se alarga | Reubicación a `domain/menu.rs` declarada en §2.4 y en T2 de C2 | `rust-refactoring-specialist` |
| `adapters/ui.rs` (468) + `ports/ui.rs` (364) = 832 líneas | Umbral de 500 violado tras reescribir | Cada fichero <500 al cerrar C2; si no, dividir por módulo | `rust-refactoring-specialist` |
| `indicatif` con versión no verificada | Compila contra una API distinta a la asumida | Versión fijada leyendo la doc vigente con `context7`; `Cargo.toml`+`Cargo.lock` en el mismo commit | `rust-engineer` |
| `%` sin denominador real | El progreso miente (deuda heredada de 6.11) | Sin total ⇒ **estado, no %**; aserto en `int_ui_progress` | `rust-engineer` |
| «Caché reanudable» falso en `huggingface_hub` 1.33.0 | Promesa incumplible al usuario | T2 de C6 reescribe comentarios y asserts a verdad; criterio «cero textos ‘reanudable’» | `python-pro` |
| `custom_code` con ejecución remota | Código arbitrario del repo ajeno | Denegar por omisión; SHA pineado; confirmación que nombre repo+SHA; bloqueo tipado 43–45 en `--non-interactive` | `rust-engineer` + `security-and-hardening` |
| `grep -qF` del `forbidden` de la rueda cazaría el `.example` | Falso positivo que rompe `rust-wheel-verify` | Anclaje exacto + verificador bidireccional (real ausente, `.example` presente) | `minimal-change-engineer` |
| Regla `deny` mal escrita en `opencode.json` | El agente pierde lectura útil o la clave queda legible | Regla `deny` explícita con exclusión del `.example`; test que pasa de GAP a deny | `appsec-engineer` |
| Rollback >15 s en fuseblk | Incumple US-V18 | Medir y publicar la mediana; el objetivo es ≤15 s, no un aserto de <5 s | `chaos-engineer` |
| `just ci` (45 min) y `just coverage` (50 min) en CI | Rompe el presupuesto de 10 min del gate | Ambas **solo locales**, una vez al cierre (CP-FINAL) | `git-workflow-master` |
| ADRs en `Proposed` durante la implementación | Código que hereda un contrato no aceptado | C0 bloquea hasta el FTR | `docs-writer` |
| `fix/tui-issues` sin upstream (55 commits locales) | Pérdida de trabajo si el disco falla | Sin push sin autorización: **pedirla antes** de C1 | dueño |
| Línea 10 de `.env.example` con valor alta entropía | El job `gitleaks` de CI puede romper el gate | Riesgo ya aceptado por el dueño; rotación en PyPI si el valor resulta operativo | dueño |

## 7. Criterios de salida de la fase (checklist literal de `docs/WORKFLOW.md`)

* `grep` de `Clear|EnterAlternateScreen|wait_key` vacío en `crates/tepochcalli/src`.
* `grep` de `ratatui|crossterm` vacío en el crate, incluidas las líneas de `Cargo.toml`.
* `int_architecture.rs` probado RED→GREEN (import plantado ⇒ rojo; retirado ⇒ verde).
* Salidas 10–46 intactas, con `libc`/`signal-hook` presentes en el lock.
* `grep` de `.tepochcalli/config` vacío salvo histórico documentado.
* Verificador de rueda bidireccional verde y `git check-ignore -v` de fichero en las dos capas.
* Cero textos «se reanuda/retoma la descarga» (ojo: `--resume` del wizard es otra cosa y sobrevive).
* `revision` no-SHA rechazada antes de tocar red.
* Los 71 tests UI quedan redistribuidos con recuento cerrado: S1 8+6 = 14 (el plan preveía
  8+10+3 = 21; `int_ui_screen_ownership` se retiró en C1 y `e2e_install_tty` pasó de 3 a 6 al
  cubrir Esc, «No» de V-05, fallo y V-17), S2 6+4 = 10, S3 7+6+1+1 = 15 (C3 añadió
  `e2e_progress_pty` para cubrir la barra TTY), S4 8+6+2 = 16, S5 16 → 71.

## 8. Decisiones de plan que el dueño puede vetar

1. **C0 como gate duro.** El precedente (Phase 6.5) permitía empezar con ADRs `Proposed`; el dueño
   eligió gate explícito. Coste: una fase parada hasta el FTR.
2. **C4.5 como calpulli aparte** en vez de resolver cada pregunta dentro de su tajada. Concentra la
   decisión de contrato antes de que S5 la escriba.
3. **`choose` se reubica en `domain/menu.rs`** (no en `ports/ui.rs`): es lógica pura de dominio sobre
   `MenuSpec`→`MenuAction`; `domain/menu.rs` ya posee ambos tipos.
4. **El rótulo visible «Remove» aterriza en S7**, no en S1: S1 solo reetiqueta el nombre interno
   `Target::Uninstall`→`Target::Remove`. El argv y la etiqueta son la superficie de deprecación de
   ADR-019 §4.5.
5. **Sin push.** Toda la fase vive en `fix/tui-issues`; la subida se pide antes de C1.
