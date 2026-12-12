# Plan de ejecución — Phase 6.13: Etapas por operación del wizard CLI

> Fuente de verdad: `docs/WORKFLOW.md` §Phase 6.13 (7 tajadas S1–S7, HABILITADA el 2026-12-07 con
> FTR del dueño). Decisiones *Accepted*: [ADR-023](../../docs/adr/adr-023-instalacion-por-etapas.md)
> (etapas I/U/C/D/R, `MODEL_DIR` canónico, descarga por CLI de HF) y
> [ADR-024](../../docs/adr/adr-024-update-backup-merge.md) (backup de Update, merge de Install,
> alcance de 3 entradas gestionadas). Pantallas normativas:
> [docs/backlog/wizard-cli-vistas.md](../../docs/backlog/wizard-cli-vistas.md) (V-01…V-19).
> Solicitud y cuestionario: [docs/backlog/wizard-etapas-instalacion.md](../../docs/backlog/wizard-etapas-instalacion.md)
> (§1 del dueño, Q1–Q7, D-014…D-020, P1–P6). Deuda viva: TD-83/TD-84/TD-85 en
> [docs/TECH_DEBT.md](../../docs/TECH_DEBT.md).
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
  `Co-Authored-By: Huitzilopochtli <dev@fisherk2.com>`. El cierre de la ola lo firma el orquestador
  con `Moctezuma <dev@fisherk2.com>`.
* **Sin deploy.** Fuera de alcance: tag, GitHub Release, PyPI. `just ci` y `just coverage` son
  **locales** (prohibidos en CI por regla del dueño). Nada se publica sin orden expresa.
* **Rama.** `fix/tui-issues` (local, sin upstream) — decisión del dueño 2026-12-07. **Sin `push`**
  hasta autorización expresa.
* **Umbral de líneas.** Código <500 líneas por fichero (`swap.rs` 925 y `install.rs` 793 caen en esta
  ola: cada uno debe quedar <500 o generar ficheros nuevos). `tasks/**` <1000 líneas.
* **Prosa en español, términos canónicos exactos:** `tepochcalli`, `.tepochcalli/`, `00-resources/`,
  `tepochcalli-rag`, `cocoindex`, `markitdown`, `MODEL_DIR`.
* **ADR *Accepted* no se re-edita.** ADR-023/024 ya son *Accepted* (2026-12-07): cualquier cambio de
  contrato durante la ola es **enmienda nueva** en `docs/adr/` + fila en `docs/BACKLOG.md` §8, o
  permiso expreso del dueño. No se tocan ADR-008/016/019/020/022 (solo Receiven su párrafo de
  enmienda ya escrito en el ciclo documental).
* **Cierre documental por tajada.** Cada tajada cierra con su fila en `docs/BACKLOG.md` §8 y su
  deuda cerrada en `docs/TECH_DEBT.md` (decisión del dueño 2026-12-07).
* **UI inmutable.** V-01…V-19 no cambian: la ola toca la *mecánica interna* de V-06/V-09/V-13/V-15/
  V-16 y añade V-19 como puerta. Cualquier cambio visual es un ADR/enmienda nuevo, no una initiative
  de implementación.
* **`--skip-model` y `--resume`** son flags nuevos (hoy solo existen `--non-interactive`, `--confirm`,
  `--keep-previous` — este último **muere** con D-019).

## 2. Mapa de dependencias

```mermaid
graph LR
    S1["S1 MODEL_DIR + payload"] --> S2["S2 downloader uvx hf"]
    S2 --> S3["S3 Install I1-I5"]
    S3 --> S4["S4 Update U1-U5"]
    S3 --> S5["S5 Change/Delete C y D"]
    S5 --> S6["S6 Remove R1-R4"]
    S3 --> S7["S7 logs + CUDA"]
```

Dependencias de código que fijan el orden (verificadas en el árbol actual, 2026-12-07):

1. `MODEL_DIR` es hoy una variable **muerta**: `grep MODEL_DIR` en `crates/` y en
   `obsidian-workspace/.tepochcalli/{flow,mcp}/` = 0 hits. El flow resuelve el destino con el literal
   `MODELS_RELPATH = .tepochcalli/models` (`flow/tepochcalli_flow/config.py:45`) y el wizard con
   `MODELS_DIR = "models"` (`application/flow_cli.rs:21`). **S1 crea el seam**; sin él, S2 no tiene
   dónde descargar y S5 no tiene qué listar.
2. `application/embedder_gate.rs` (548 líneas) mezcla dos responsabilidades: descarga in-process y
   gate `test-embed`. ADR-023 §4.4 mueve la descarga al CLI; el gate **sobrevive** (se ejecuta al
   final de I5, dentro del venv). S2 separa ambos; S3 recoloca el gate.
3. `domain/phase.rs` (114 líneas) es la enum `F1..F8` y `Phase::order_index()` alimenta
   `resume`/`rollback` y el `.install-state` legacy (formato b10). **S3 la renombra a etapas**; hasta
   entonces, S4/S5/S6 seguirían nombrando F1–F8 en su UI (prohibido por D-014).
4. `application/swap.rs` (925) + `application/embedder_gc.rs` (139) implementan el auto-GC de D8.4 §5,
   retirado por ADR-023 §4.5. **S5 los borra**; S7 (que toca `application/failure.rs` para `state_dir`)
   no depende de ellos, pero S3 sí reescribe `cli/install_phases.rs`, que hoy referencia `Phase::F6`
   para el gate.
5. `ports/ui.rs::Ui` (`select`/`input`/`input_secret`/`panel`/`menu`/`run_cancellable`/`run_stages`/
   `ProgressSpec`/`Progress`) **sobrevive con firma intacta**: es el seam que las 7 tajadas tocan sin
   reescribir. S7 añade el trail al `ProgressSpec`, no al puerto.
6. `adapters/std_proc.rs` (382) ya trae `process_group`/`kill_group` (usados por el SIGINT de b9):
   S2 reutiliza ese seam en vez de crear otro mecanismo de kill.
7. `application/failure.rs::state_dir()` (línea 15) es el directorio canónico del log y del `uvx`
   host (ADR-017): S2 y S7 dependen de él, no lo redefinen.

## 3. Alcance medido (la ola es grande)

| Medida | Valor | Consecuencia de planificación |
| --- | --- | --- |
| Tests del crate que referencian `Phase`/`F1..F8` | **323 de 438** (38 de 60 ficheros) | S3 es la tajada mayor: reescritura masiva, no adición de líneas |
| Ficheros Rust sobre el umbral de 500 líneas | `swap.rs` 925, `install.rs` 793, `install_phases.rs` 706, `phase8.rs` 649, `installer.rs` 620 | S3/S5 deben dividir, no solo mover código |
| `specs/spec-installer-wizard.md` | 689 líneas (>500) | TD-83: división exigida dentro de S3 |
| Deps Rust nuevas | `tracing` 0.1.44 + `tracing-subscriber` 0.3.23 + `tracing-appender` 0.2.5 | Autorizadas por el dueño (D-018); `just rust-lock` |

## 4. Tajadas S1–S7

### S1 — `MODEL_DIR` canónico y payload

**Descripción.** Convierte `MODEL_DIR` en la fuente de verdad leída por wizard, MCP y flow; corrige el
`opencode.json` del payload (singular → plural) y aplica las tres tareas de payload de TD-84.

**Criterios de aceptación:**

* [ ] `obsidian-workspace/opencode.json` y su espejo
  `crates/tepochcalli/wheel-data/data/obsidian-workspace/opencode.json` declaran
  `"MODEL_DIR": ".tepochcalli/models"` (plural, ADR-023 §4.3).
* [ ] El flow resuelve `Config.models_dir` desde la env `MODEL_DIR` (relativa al vault o absoluta
  **dentro** del vault); sin la variable ⇒ default `.tepochcalli/models` + línea DEBUG, cero fallo.
* [ ] `mcp/tepochcalli_mcp/diagnostics.py` reconoce `MODEL_DIR` en `KNOWN_ENV` (no aparece como env
  desconocida) y lo publica en `rag_status.config`.
* [ ] Frontera B′: `MODEL_DIR` con `..` o escape por symlink ⇒ `VALIDATION_ERROR` **antes** del primer
  escrito; dentro del vault pero fuera de `.tepochcalli/` ⇒ **warning** en
  `rag_status.config.problems`, la operación continúa.
* [ ] `.gitignore` del payload gana `.tepochcalli-staging*/` y `.tepochcalli-backup-*/` (P5).
* [ ] Permisos del payload: regla `edit` deny `*.tepochcalli-staging*` (el `deny` de lectura sobre
      `.tepochcalli-backup-*/**/` ya existe desde 2026-12-03).
* [ ] `git -C <vault> status --porcelain` tras un install ⇒ vacío (staging/backup invisibles).

**Verificación:**

* [ ] `just python-test-file payload_permissions` verde
* [ ] `just python-test-file model_dir` verde (fichero nuevo `tests/unit/test_model_dir.py`)
* [ ] `just test-mcp-wire` verde
* [ ] `just rust-wheel-verify` verde (el payload entra en la rueda)
* [ ] `just quality` verde
* [ ] `grep -rn "MODEL_DIR" obsidian-workspace/.tepochcalli/` ≥3 (flow + mcp lo leen)

**Dependencias.** Ninguna (arranca la ola). **Ficheros.** `obsidian-workspace/opencode.json`,
`crates/tepochcalli/wheel-data/data/obsidian-workspace/opencode.json`,
`obsidian-workspace/.gitignore`, permisos del payload,
`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py`,
`obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/diagnostics.py`,
`tests/unit/test_payload_permissions.py`, `tests/unit/test_model_dir.py`.
**Cierra.** TD-84 (i–iii). **Llamador.** `python-pro` (Python) → `rust-engineer` (payload Rust).

---

### S2 — Descarga por CLI de HuggingFace

**Descripción.** Sustituye la descarga in-process por el subprocess
`uvx --from "huggingface_hub==1.33.0" hf download …` (ADR-023 §4.4), con `%` real, killpg en SIGINT
y purgado solo de parciales.

**Criterios de aceptación:**

* [ ] El comando ejecutado es exactamente
      `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack --local-dir <MODEL_DIR>/<slug>@<sha>`,
      con cwd = `state_dir()` (ADR-017) y el `uvx` **del host** (no el pineado del venv).
* [ ] El SHA del HEAD se consulta con `hf models info <id> --format json` (no existen `hf repo info`
      ni `hf rev-parse` en v1.33.0).
* [ ] El total de la barra sale de `hf download … --dry-run`; sin red (`DryRunError`) la barra muestra
      **estado sin `%`** (nunca un porcentaje inventado).
* [ ] El `tqdm` del **stderr** del hijo alimenta la barra (patrón b9).
* [ ] SIGINT al 50 % ⇒ el grupo del hijo muere (`killpg`), `pgrep -f hf` vacío, se purga **solo** el
      parcial y **se conserva** el snapshot completo (P2; excepción escrita a R-offline-3).
* [ ] El bookkeeping `.cache/huggingface/` queda **dentro** del snapshot (`--local-dir` no toca la
      caché global); `find <MODEL_DIR> -name '*.onnx'` = 0.
* [ ] Ya no hay descarga in-process: `grep -rn "snapshot_download" crates/tepochcalli/src` vacío; el
      gate `test-embed` sobrevive **separado** de la descarga (lo reubica S3 al final de I5).

**Verificación:**

* [ ] `just rust-test-filter download` verde
* [ ] `just rust-test-filter gate` verde (el gate `test-embed` sigue vivo)
* [ ] `just rust-ci` verde
* [ ] Nuevo `crates/tepochcalli/tests/int_model_download.rs` con `ProcessRunner` fake (tier `int_`:
      necesita FS y fakes, no spawna el binario)

**Dependencias.** S1. **Ficheros.** `application/flow_cli.rs` (muere la descarga «en proceso»),
`application/embedder_gate.rs` (separa gate de descarga), `adapters/std_proc.rs` (reusa
`process_group`/`kill_group`), `crates/tepochcalli/tests/int_model_download.rs`,
`crates/tepochcalli/tests/int_download_cancel.rs` (reescribir).
**Cierra.** Parte de TD-85.

---

### S3 — Install por etapas I1–I5

**Descripción.** Reetiqueta el install como I1 payload+merge → I2 modelo → I3 TOML → V-19/I4 venv →
I5 deps+gate+`index-meta.json` con `revision`; añade `--skip-model`, `--resume` por etapa y el
mapeo del `.install-state` legacy (b10).

**Criterios de aceptación:**

* [ ] `domain/phase.rs` (o `domain/stage.rs`) expone las etapas por operación; `grep -rn "F1\|F2\|…\|F8" crates/tepochcalli/src` vacío
      salvo histórico comentado (TD-85).
* [ ] Orden real de I1→I5 con literales de UI (`Copying workspace files…`, `Downloading embedding
      model…`, `Writing configuration…`, `Creating virtual environment…`, `Installing dependencies…`).
* [ ] I1 publica por **unión de árboles** con el payload ganando en conflicto (P1/ADR-024 §4.2); los
      extras del usuario (`models/`, `db/`, skills propias) sobreviven; `opencode.json` se fusiona por
      clave y solo en `mcp.servers.tepochcalli-rag`.
* [ ] I1 define `MODEL_DIR` **antes** de I2 (ex-F8-merge reubicado).
* [ ] I3 escribe **solo** `.tepochcalli/tepochcalli.toml` (modelo + `device`).
* [ ] I4 abre la **puerta V-19** antes de crear el venv; con `--non-interactive` se acepta implícitamente
      con **WARN** (P3); con «No» ⇒ V-18 honesto.
* [ ] I5 termina con gate `test-embed` + `index-meta.json` (campo `revision`, 40 hex) + verificación
      estructural (ex-F7/F8 reubicados al final de I5).
* [ ] `--skip-model` ⇒ orden I1→I3→I4→I5 con `MODEL_DIR` intacto.
* [ ] `--resume` reanuda en la etapa interrumpida (SIGINT en I5 ⇒ reanuda en I5, sin re-descargar).
* [ ] El `.install-state` legacy (b10, ids F1–F8) se mapea a las etapas nuevas sin abortar la
      re-entrada.
* [ ] `specs/spec-installer-wizard.md` (<500 líneas) queda dividida según TD-83, con los enlaces
      re-indexados.

**Verificación:**

* [ ] `just rust-ci` verde (reescritura de los 323 tests afectados: `e2e_install_*`, `int_install_f4_f5`,
      `int_phase_f7/f8`, `int_cancel_*`, `int_rollback_*` → `Stage`)
* [ ] `just quality` verde
* [ ] `just md-lint` verde tras la división de la spec
* [ ] `tests/int_architecture.rs` verde (la convención de tiers se respeta)

**Dependencias.** S2. **Ficheros.** `domain/phase.rs`, `cli/install_phases.rs`, `cli/install.rs`,
`cli/flags.rs`, `application/installer.rs`, `application/resume.rs`, `application/rollback.rs`,
`application/phase7.rs`, `application/phase8.rs`, `application/update.rs`, `application/removal.rs`,
`specs/spec-installer-wizard.md` (+ nueva spec de etapas). **Cierra.** TD-83, TD-85.

---

### S4 — Update por etapas U1–U5

**Descripción.** Backup U1 en `.tepochcalli-backup-<UTC>/`, refresh gestionado U2, copia U3 de las
**3 entradas gestionadas**, puerta V-19 en U4 y deps en U5.

**Criterios de aceptación:**

* [ ] U1 copia `.tepochcalli/tepochcalli.toml` + `opencode.json` a `.tepochcalli-backup-<UTC>/` en la
      raíz del vault, con **exactamente 2 ficheros**.
* [ ] U2 conserva `[embedding]` y `api_key` del TOML del usuario; actualiza `tepochcalli.toml.example`
      solo si el del payload cambió; en `opencode.json` merge por clave limitado a
      `mcp.servers.tepochcalli-rag`.
* [ ] U3 toca **solo** `.tepochcalli/`, `.opencode/` y `opencode.json`; `AGENTS.md` y `MODEL_DIR`
      quedan **intocables** (`git -C <vault> diff --stat AGENTS.md` vacío; los modelos del usuario
      siguen ahí).
* [ ] U3 añade `.tepochcalli-staging*/` y `.tepochcalli-backup-*/` al `.gitignore` del vault **solo
      si faltan** (excepción única de P5).
* [ ] SIGINT en U3 ⇒ los 2 configs idénticos **byte-a-byte** y staging purgado.
* [ ] Dos Updates seguidos ⇒ **dos** directorios `.tepochcalli-backup-<UTC>/` (los viejos no se purgan).
* [ ] V-17 avisa que las configuraciones anteriores fueron sobrescritas y respaldadas, con la ruta.
* [ ] `grep -rn "journal\|\.bak" crates/tepochcalli/src` vacío; `tepochcalli-backup` aparece **solo**
      en la ruta de update (ADR-024 §4.3).

**Verificación:**

* [ ] `just rust-ci` verde (reescritura de `e2e_update.rs` — 7 tests —, `int_rollback_integrity.rs`,
      `int_staging.rs`)
* [ ] `just quality` verde

**Dependencias.** S3. **Ficheros.** `application/update.rs`, `application/rollback.rs`,
`application/staging.rs`, `cli/report.rs` (V-17). **Cierra.** ADR-024 §4.1–§4.3.

---

### S5 — Change Embedder C1–C3 y Delete D1–D3

**Descripción.** Reemplaza el swap con auto-GC por las etapas C (cambiar) y D (borrar), con
acumulación de modelos en `MODEL_DIR`.

**Criterios de aceptación:**

* [ ] C1 lista los snapshots de `MODEL_DIR` con nombre, directorio y peso en GB en **<3 s**, con
      badge `update` (existe) o `install` (no existe).
* [ ] Elegir el modelo cuyo SHA ya es el HEAD ⇒ **cero re-descarga**.
* [ ] C2 crea un directorio **nuevo** `<slug>@<sha>`; el snapshot viejo **sigue ahí** (acumulación
      D-015).
* [ ] C3 actualiza `[embedding]` del TOML y **ahí termina** la operación; V-17 avisa «índice obsoleto
      hasta `index_refresh`»; el re-index es del harness (D-019).
* [ ] D1 lista con badge `delete`; D2 borra el snapshot del modelo **activo**; D3 deja vacías las
      variables afectadas del TOML (si era API: `api_key` **y** ID del modelo/proveedor).
* [ ] D2 ⇒ V-17 nombra el modelo eliminado y su ubicación, lista los que quedan y sugiere volver a
      Change Embedder.
* [ ] `grep -rn "embedder_gc\|gc_old_model\|keep_previous" crates/tepochcalli/src` vacío
      (ADR-023 §4.5; `--keep-previous` **muere**).
* [ ] `application/swap.rs` (925) y `application/embedder_gc.rs` (139) **desaparecen**; el código que
      sobrevive queda en ficheros <500 líneas.

**Verificación:**

* [ ] `just rust-ci` verde (retira `int_swap_*` — 30 tests — y `e2e_swap_cli.rs`; nuevo
      `int_embedder_stages.rs` con peso sobre tempdir y subprocess fake; ajusta `e2e_maintenance.rs`)
* [ ] `just quality` verde

**Dependencias.** S3 (S2 le dio el downloader). **Ficheros.** `application/swap.rs` (borrado),
`application/embedder_gc.rs` (borrado), `application/embedder_menu.rs`, `application/embedder_config.rs`,
`application/maintenance.rs`, `cli/home.rs` (V-13/V-09), `cli/commands.rs` (`--keep-previous`),
`crates/tepochcalli/tests/int_embedder_stages.rs`. **Cierra.** ADR-023 §4.5, D-019.

---

### S6 — Remove por etapas R1–R4

**Descripción.** Lista con badges, borra harness, `MODEL_DIR` y runtime, con V-18 honesto (sin restore)
y «Finish removal» tras cancelación.

**Criterios de aceptación:**

* [ ] R1 lista los modelos instalados con badge `delete` (<3 s).
* [ ] R2 elimina `.opencode/` + `opencode.json`; R3 elimina `MODEL_DIR` y su contenido; R4 elimina
      `.tepochcalli/` y todo su contenido (orden del dueño; evita config-rota, P6).
* [ ] El texto de **V-18 en Remove no promete restore** en ninguna forma (no existe backup; ADR-022).
* [ ] SIGINT en R3 ⇒ el menú principal detecta el estado parcial y ofrece **«Finish removal»**, que
      completa R3–R4.
* [ ] V-17 lista lo borrado y lo conservado (notas del usuario, `00-resources/`).
* [ ] Cancelación deja el staging pendiente (no se borra a medias) y el menú lo detecta.

**Verificación:**

* [ ] `just rust-ci` verde (`e2e_desinstall_large_venv.rs` + ruta finish-removal,
      `int_cancel_scopes.rs`)
* [ ] `just quality` verde

**Dependencias.** S5. **Ficheros.** `application/removal.rs`, `cli/home.rs`,
`adapters/ui_wizard.rs` (V-16/V-18). **Cierra.** P6 del dueño.

---

### S7 — Log por niveles y selector CUDA

**Descripción.** Log unificado tipo syslog con archivo y trail en pantalla, y el selector de
ejecución CPU/CUDA/`cuda:N` visible en las tres vistas que lo ofrecen.

**Criterios de aceptación:**

* [ ] `Cargo.toml` incorpora `tracing` 0.1.44, `tracing-subscriber` 0.3.23 y `tracing-appender` 0.2.5
      (autorizadas por el dueño, D-018); `just rust-lock` deja el lock al día.
* [ ] Archivo `run-<pid>.log` en `state_dir()` (ADR-017) con dos capas (archivo + trail).
* [ ] Trail `[HH:MM:SS.mmm LEVEL etapa] mensaje` en V-06/V-09/V-13/V-15/V-16/V-18, **etiquetado** por
      etapa I/U/C/D/R.
* [ ] Default por versión: `*beta*` ⇒ DEBUG, estable ⇒ WARN; override `TEPOCHCALLI_LOG` > `RUST_LOG`.
* [ ] Redacción de secretos en archivo **y** trail: `grep -E 'hf_[A-Za-z]|sk-' <log>` = 0.
* [ ] Timer **UTC propio** (nada de `LocalTime`: `unsound_local_offset`).
* [ ] El selector muestra **CPU / CUDA / cuda:N** en V-08, V-10 y V-14 (gap del dueño; el contrato
      ya existe en ADR-015/019/020 y `domain/embedder.rs::EmbedderChoice::LocalCuda` — el hueco es
      de UI, no de dominio).
* [ ] `install --device cuda:0` ⇒ `tepochcalli.toml` con `device = "cuda:0"`.

**Verificación:**

* [ ] `just rust-ci` verde (unit del `MakeWriter` redactor + formato de línea)
* [ ] `just rust-wheel-verify` verde
* [ ] `just quality` verde

**Dependencias.** S3 (las etiquetas del trail nacen en S3); intercalable tras S2 si el subprocess
necesita trail, pero cierra al final. **Ficheros.** `crates/tepochcalli/Cargo.toml`,
`crates/tepochcalli/src/adapters/logging.rs` (nuevo), `application/failure.rs` (`state_dir`),
`domain/embedder.rs`, `adapters/ui_wizard.rs`. **Cierra.** D-018; gap CUDA del dueño.

## 5. Asignación: subagentes, skills, herramientas y recursos

Subagentes y skills **verificados contra el árbol** (`.opencode/agents/`, `.opencode/skills/`).
Ningún nombre inventado. Los subagentes **no** se lanzan en paralelo: las tajadas comparten
`domain/phase.rs`, `application/failure.rs` y `adapters/ui_wizard.rs`, y tres editores simultáneos
sobre los mismos ficheros garantizan conflicto.

| Tajada | Subagente(s) | Secuencia | Skills a cargar | Herramientas / MCP | Recursos externos |
| --- | --- | --- | --- | --- | --- |
| **S1** | `python-pro` → `rust-engineer` | 1) Python: `config.py` + `diagnostics.py` + `tests/unit/test_model_dir.py`. 2) Rust/payload: `opencode.json` (payload + espejo), `.gitignore`, permisos. | `test-driven-development`, `spec-driven-development`, `source-driven-development` | `codebase-memory-mcp` (`search_graph`/`get_code_snippet` sobre `tepochcalli_flow.config`), `context7` (doc de `huggingface_hub` si hace falta), `just python-test-file`, `just quality` | <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/file_download.py> (semántica de `--local-dir`), ADR-023 §4.3 (interno) |
| **S2** | `rust-engineer` (guerrero de combate) | 1) `rust-engineer`: módulo de descarga + `int_model_download.rs`. 2) `test-engineer`: fixtures de cancelación y SIGINT. | `rust-best-practices`, `test-driven-development`, `doubt-driven-development` (probar el subprocess antes de crearlo), `error-handling-patterns` | `context7` (API de `tracing` no aplica aquí; `huggingface_hub` CLI sí), `gitmcp` (leer el source de `huggingface_hub` v1.33.0), `just rust-test-filter download`, `just rust-ci` | <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/download.py> · <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/models.py> · ADR-023 §4.4 |
| **S3** | `rust-engineer` → `rust-refactoring-specialist` → `docs-writer` | 1) `rust-engineer`: enum de etapas + `cli/install_phases.rs` + flags. 2) `rust-refactoring-specialist`: dividir `install.rs` (793) / `installer.rs` (620) / `phase8.rs` (649) bajo 500. 3) `docs-writer`: división de `spec-installer-wizard.md` (TD-83) + §8. | `incremental-implementation`, `rust-best-practices`, `refactoring-patterns`, `clean-code`, `api-and-interface-design` (el seam `ports/ui.rs` no cambia), `documentation-and-adrs` | `codebase-memory-mcp` (grafo de `Phase` → callers: 323 tests), `context7`, `just rust-ci`, `just quality`, `just md-lint` | ADR-023 §4.1–§4.2, §4.6 · `docs/backlog/wizard-cli-vistas.md` (V-15/V-19) |
| **S4** | `rust-engineer` → `test-engineer` | 1) `rust-engineer`: U1–U5 + rollback. 2) `test-engineer`: `e2e_update.rs` (7), `int_rollback_integrity.rs`, `int_staging.rs`. | `rust-best-practices`, `test-driven-development`, `security-and-hardening` (el backup contiene la `api_key`: permisos 600 y deny) | `just rust-test-filter update`, `just rust-ci`, `just quality` | ADR-024 §4.1–§4.3 · <https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md> |
| **S5** | `rust-engineer` → `test-engineer` | 1) `rust-engineer`: C1–C3, D1–D3, borrar `swap.rs`/`embedder_gc.rs`, `--keep-previous` muerto. 2) `test-engineer`: `int_embedder_stages.rs`, retirement de `int_swap_*`. | `rust-best-practices`, `test-driven-development`, `clean-code` (el swap tiene un solo lector), `doubt-driven-development` | `gitmcp` (source de `huggingface_hub` para `hf models info`), `just rust-ci`, `just quality` | <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/models.py> · ADR-023 §4.5 · ADR-008 D8.4 §5 (reemplazado) |
| **S6** | `rust-engineer` → `test-engineer` | 1) `rust-engineer`: R1–R4 + «Finish removal» + V-18 honesto. 2) `test-engineer`: `e2e_desinstall_large_venv.rs`, `int_cancel_scopes.rs`. | `rust-best-practices`, `test-driven-development`, `error-handling-patterns` | `just rust-ci`, `just quality` | ADR-022 (staging) · ADR-024 §4.1 (sin backup en Remove) |
| **S7** | `rust-engineer` → `test-engineer` → `security-auditor` | 1) `rust-engineer`: `adapters/logging.rs` + trail + `Cargo.toml`. 2) `test-engineer`: unit del redactor y del formato de línea. 3) `security-auditor`: revisión del scrub de secretos (gate de cierre de la tajada). | `observability-and-instrumentation`, `rust-best-practices`, `security-and-hardening`, `test-driven-development` | `context7` (`tracing` 0.1.44 / `tracing-subscriber` 0.3.23 / `tracing-appender` 0.2.5 — APIs exactas), `just rust-ci`, `just rust-wheel-verify` | <https://docs.rs/tracing/0.1.44> · <https://docs.rs/tracing-subscriber/0.3.23> · <https://docs.rs/tracing-appender/0.2.5> · <https://en.wikipedia.org/wiki/Log4j> (patrón pedido por el dueño) |
| **Cierre de ola** | `docs-writer` → `code-reviewer` → `git-workflow-manager` | 1) `docs-writer`: §8 de BACKLOG, cierre de TD-83/84/85, passadas `declarado` → `medido` en specs. 2) `code-reviewer`: revisión de la ola completa. 3) `git-workflow-manager`: bump one-version + CHANGELOG `## [0.1.0-beta.11]` + commits. | `changelog-generate`, `documentation-and-adrs`, `code-review-and-quality`, `git-workflow-and-versioning` | `just ci`, `just coverage` (locales, una vez), `just md-lint`, `just mermaid-check` | `docs/BACKLOG.md` §8 · `docs/TECH_DEBT.md` · `CHANGELOG.md` |

**Plugins del workspace disponibles** (de `opencode.json`): `opencode-navigator` (navegación del repo),
`opencode-skills-collection`, `opencode-skill-creator`, `opencode-search-plugin`, `@dietrichgebert/ponytail`.
Ninguno es necesario para la ola: la navegación se hace con `codebase-memory-mcp` y `grep`.

## 6. Checkpoints (gates entre tajadas)

| # | Momento | Condición para avanzar |
| --- | --- | --- |
| **CP-1** | Fin de S1 | `just quality` verde · `just test-mcp-wire` verde · `just rust-wheel-verify` verde · `grep MODEL_DIR` lee en flow y mcp · TD-84 cerrada en `docs/TECH_DEBT.md` + fila en `docs/BACKLOG.md` §8 · commit atómico |
| **CP-2** | Fin de S2 | `just rust-ci` verde · `int_model_download.rs` verde · SIGINT deja `pgrep -f hf` vacío y conserva el snapshot completo · commit atómico |
| **CP-3** | Fin de S3 | `just rust-ci` verde · `just quality` verde · `just md-lint` verde · `grep "F[1-8]"` vacío en `src/` salvo histórico · spec dividida (<500) · TD-83/TD-85 cerradas · commit atómico |
| **CP-4** | Fin de S4 | `just rust-ci` verde · backup con exactamente 2 ficheros · rollback byte-a-byte · `grep "journal\|\.bak"` vacío · commit atómico |
| **CP-5** | Fin de S5 | `just rust-ci` verde · `grep "embedder_gc\|keep_previous"` vacío · acumulación verificada (el snapshot viejo sobrevive) · commit atómico |
| **CP-6** | Fin de S6 | `just rust-ci` verde · «Finish removal» disponible tras SIGINT en R3 · V-18 sin promesa de restore · commit atómico |
| **CP-7** | Fin de S7 | `just rust-ci` verde · `just rust-wheel-verify` verde · `grep -E 'hf_[A-Za-z]\|sk-' <log>` = 0 · CUDA visible en V-08/V-10/V-14 · commit atómico |
| **CP-8** | Cierre de ola | `just ci` completo verde (local) · `just coverage` ≥95 % (local, una vez) · `just md-lint` y `just mermaid-check` verdes · bump one-version + `## [0.1.0-beta.11]` en CHANGELOG · revisión de `code-reviewer` sin hallazgos bloqueantes · **sin tag, sin Release, sin PyPI, sin push** |

## 7. Riesgos y mitigaciones (omens)

| Omens | Prob. | Impacto | Mitigación en el plan | Contingencia |
| --- | --- | --- | --- | --- |
| Reetiquetar `Phase` rompe los 323 tests que lo referencian | alta | alto | S3 es la tajada mayor y va **antes** que S4–S7; CP-3 exige `grep "F[1-8]"` vacío | Si CP-3 no cierra, S3 se subdivide en S3a (enum) + S3b (runner) |
| El subprocess `uvx hf download` añade un modo de fallo nuevo (hijo muerto, stderr no parseable) | media | alto | S2 exige mapeo a los códigos tipados existentes; `doubt-driven-development` prueba el hijo antes de escribir el parser | El stderr crudo viaja al panel de fallo (patrón b9 ya existente) |
| `--dry-run` sin red ⇒ no hay `%` | alta | bajo | Declarado por diseño (R-offline-1): la barra muestra estado sin porcentaje | Ninguna: el dueño lo conoce y lo aceptó |
| El backup U1 contiene la `api_key` en claro | media | alto | Permisos 600 + deny del payload (ya existentes) + `security-and-hardening` en S4 | Si el deny no cubre el backup, se añade regla antes de S4 |
| La acumulación de modelos llena el disco | media | medio | `Delete model` (D2) y Remove (R3) son las rutas de borrado; V-17 los explica; disco libre se sigue mostrando | Política de retención ⇒ ADR nuevo (trigger ya escrito en ADR-024 §7) |
| El gate `test-embed` depende del venv ⇒ I5 depende de I4 | alta | medio | El gate va al **final** de I5 (única reinterpretación legal del orden del dueño) | Con `--skip-model`, I5 omite el gate y avisa en V-17 |
| Los subagentes se solapan en `domain/phase.rs` / `ui_wizard.rs` | media | alto | Ejecución **secuencial** (decisión del dueño); cada tajada commitea antes de abrir la siguiente | Un conflicto ⇒ se resuelve hacia el commit ya verde, nunca con `ours/theirs` a ciegas |
| `spec-installer-wizard.md` supera el umbral de 500 líneas | alta | medio | TD-83 lo divide **dentro** de S3, no después | Si CP-3 falla, la división se adelanta a S3a |
| La suite completa (`just ci`) no cabe en el tiempo de una sesión | media | medio | `just ci` solo en CP-8; iteración con `just rust-ci` y `just rust-test-filter` | Trocear por módulos (`just test-mcp-tools` / `just test-engine`) |

## 8. Cierre de ola

1. `docs/BACKLOG.md` §8: una fila por tajada (S1…S7) + fila de cierre de ola.
2. `docs/TECH_DEBT.md`: cierres de TD-83, TD-84, TD-85 (con la evidencia del grep/pytest que los cierra).
3. Specs: passadas de `declarado` → `medido` donde la ola aportó medida real (duraciones NFR).
4. `docs/WORKFLOW.md`: fila de cierre de la Phase 6.13 en §2 y retirada del summary de §Fases pendientes
   (mismo protocolo que 6.12: la fila en §2 es el único registro de cierre).
5. Bump one-version a `0.1.0-beta.11` en los 11 ficheros que lo llevan + `## [0.1.0-beta.11]` en
   `CHANGELOG.md`.
6. `just ci` + `just coverage` **locales**; `just md-lint`; `just mermaid-check`.
7. **Sin** tag, **sin** GitHub Release, **sin** PyPI, **sin** `push`. La publicación exige orden
   expresa del dueño.

## 9. Decisiones del dueño que este plan ejecuta (2026-12-07)

| # | Decisión | Efecto en el plan |
| --- | --- | --- |
| Rama | `fix/tui-issues` (no rama nueva) | Los 7 commits documentales previos son la base; la ola sigue encima |
| Alcance | Código **+** cierre documental por tajada | Cada tajada cierra con fila en §8 y TD cerrada (CP-1…CP-7) |
| Versión | Bump + CHANGELOG `0.1.0-beta.11` al cierre | Punto 5 de §8; sin publicación |
| Paralelización | Secuencial por dependencia, un subagente por tajada | §5: cada tajada es una columna; orden S1→S2→S3→S4→S5→S6 y S7 al final |
