# Navigation Flow — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Arquitecto (entrevista /spec)

## 1. Actores y roles

| Rol | Descripción | Superficies | Inicial |
| --- | --- | --- | --- |
| Investigador (humano) | Dueño del vault | Obsidian (notas/PDFs) + terminal OpenCode | abrir vault |
| Kukulkán | Orquestador del workspace | enrutamiento, estado, sugerencias | conversación |
| Especialistas | Nezahualcóyotl · Pochteca · Chilam · Tlacuilo | comandos `/rubric…/update` | vía Kukulkán |
| tepochcalli-rag | MCP tools (7) | `search`, `index_refresh()`, `add_source`, `rag_status`, `convert_document`, `convert_base64`, `list_formats` | tool-call del agente |
| markitdown | biblioteca en proceso | conversión a Markdown dentro de `tepochcalli-rag` (motor + tools del conversor) | `add_source` / `convert_*` |

Nota: la UI del producto dentro del vault es Obsidian + OpenCode; no hay pantallas propias ahí
(out of scope PRD §5). El instalador sí las tiene: consola V-01…V-19, en §5.

## 2. Journey (a) — flujo diario de investigación (9 comandos)

```mermaid
flowchart TD
    A["Usuario abre vault y describe tema a Kukulkán"] --> B["/rubric (Nezahualcóyotl)<br/>matriz: pregunta, alcance, criterios"]
    B --> C["/research (Pochteca)<br/>index_refresh + search en 00-resources + web<br/>escribe solo 01-tasks/research/ (frontmatter obligatorio)"]
    C --> D["/validate (Chilam)<br/>informe de calidad en 04-review/, contradicciones"]
    D -->|No| C
    D -->|Sí| E["/synthesize (Nezahualcóyotl)<br/>ejes temáticos + outline"]
    E --> F["/cite (Chilam)<br/>referencias APA/MLA/Chicago + trazabilidad"]
    E --> G["/draft (Tlacuilo) en 02-drafts/<br/>redacción con citas de /cite"]
    G --> H["/review (Chilam)<br/>revisión por pares simulada en 04-review/"]
    H -->|Correcciones| E
    H -->|Aprobado| I["documento final en 02-drafts/ (+ citas en 03-citations/)"]
    I --> J["/transform (Tlacuilo)<br/>artefactos en 05-outputs/: CSV/Excel · Jupyter · presentación · mapa mental"]
    I --> K["/update (Tlacuilo)<br/>correcciones puntuales posteriores"]
```

Regla transversal: todo paso que consulte material propio pasa primero por `search`
(MCP-first, spec-agent-workflow §AGENTS.md); los resultados citan `source_path`+`heading`.

## 3. Journey (b) — "añado un PDF y pregunto 30s después"

1. Usuario arrastra `paper.pdf` a `00-resources/lit/` en Obsidian (o por gestor de archivos).
2. Pregunta en OpenCode: "¿qué dice paper.pdf sobre X?"
3. El agente (regla AGENTS.md) invoca `tepochcalli-rag.index_refresh()` →
   respuesta `{scanned, indexed:1, skipped, elapsed_ms}` (Δ<30s para material típico;
   PDF grande puede tardar más — progreso visible).
4. Agente invoca `search("X", path_filter="00-resources/lit/**")` (<500ms).
5. Respuesta generada con citas: `00-resources/lit/paper.pdf » 2.3 Medidas de resultado (chars 4120-5088)`.
6. Usuario navega en Obsidian al PDF y ve el pasaje exacto — bucle completo sin salir del vault.

## 4. Journey (c) — "convierte esta URL a mis fuentes"

1. Usuario: "guarda https://…/informe como fuente en `lit-clima/`".
2. Agente: `add_source(uri="https://…/informe", subdir="lit-clima/")`.
3. Server `add_source`: markitdown **en proceso** convierte el URI a Markdown; escribe
   `00-resources/lit-clima/informe.md` con frontmatter `source_uri`/`converted_at`; ejecuta
   `index_refresh` y devuelve `{ok, written_to, indexed}`.
4. Agente confirma ruta citable; la fuente ya entra en futuras `search`.
5. (Conversión sin indexar: `convert_document`/`convert_base64` escriben el `.md` dentro del
   vault y devuelven **solo el resumen de 5 claves** — nunca el cuerpo; el `index_refresh` se
   pide aparte cuando el usuario quiera buscar en él.)

## 5. Journey (d) — primer arranque con wizard (mecánica heredada, canal sustituido 2026-11-19)

> **Estado:** el canal y la TUI de este journey quedaron **sustituidos el 2026-11-19** por el
> journey destino de abajo (ADR-014 `Accepted`); la mecánica de las 8 fases F1-F8 del install
> sigue vigente por debajo. **Nota 2026-12-07:** F1–F8 quedan retiradas de la nomenclatura viva
> (etapas I/U/C/D/R, Enmienda 2026-12-07 — ver journey v2); este bloque se conserva como historia.

1. **Paso 1 — instalar el binario (heredado):** `cargo binstall tepochcalli` (canal de
   ADR-013, sustituido por ADR-014). El usuario ve a binstall resolver el crate en crates.io, descargar el asset de la
   release y dejarlo en `~/.cargo/bin/tepochcalli`; **no ejecuta ningún `.sh`** y no compila si
   hay asset para su target (`x86_64`/`aarch64` Linux GNU, `x86_64`/`aarch64` macOS, `x86_64`
   Windows MSVC). Requisito del host: `cargo` + `cargo-binstall`
   (`cargo install cargo-binstall --locked`). Fallback sin toolchain:
   `curl -L https://github.com/Fisherk2/…/install.sh | sh` (o `install.ps1`), inspeccionando el
   script antes de ejecutarlo.
2. **Paso 2 — configurar el vault:** `tepochcalli install --vault <ruta>`. Son dos comandos
   porque **binstall no reenvía flags al binario**: `--vault`, `--offline` y `--skip-model` van
   aquí, no en el `cargo binstall`. El usuario veía la TUI line-based (`dialoguer`, luego
   `ratatui`+`crossterm` con el menú H5 entre 2026-11-19 y 2026-12-01, de nuevo `dialoguer` desde
   el journey v2; sin TTY con `--non-interactive`): detección de prereqs F1 (SO/arch, RAM ≥ 8 GB, disco ≥ 4 GB;
   Obsidian y OpenCode V2 solo se detectan, no se instalan) → F2 elige/crea el
   directorio del vault (reutiliza si existe, nunca borra).
3. F3 copia el payload `obsidian-workspace/` **embebido en la misma rueda** de `uvx`
   (`[tool.maturin] data = "wheel-data"`, §Enmienda 2026-12-01): **regla one-version** sin
   descargar `tar.gz`/sidecar de Releases (`--payload-url` queda solo como compatibilidad
   con releases antiguas), con merge sin sobreescribir
   (lo existente queda intacto y se anota), sin tocar `.obsidian/`; crea `00-resources/`
   con 2 placeholders (1 `.md` + 1 `.pdf` válido) y escribe `.install-intent`.
4. F4 bootstrap de `uv` en `.tepochcalli/bin/` (SHA-256 verificado, sin scripts remotos)
   → F5 `uv venv` + `uv sync --frozen` en `.tepochcalli/venv/` → F6 menú
   "Embedding provider" (5 salidas, sin modelo preseleccionado: el usuario teclea un ID de HF
   o elige API; cada fila con
   💾/🧠/🎮 y etiqueta `medido`/`estimado`/`declarado` + badges; gate test-embed con
   RSS pico medido) → F7 escribe `index-meta.json` con `model`/`dims` **sin indexar**
   (el harness construye el índice con `index_refresh`; 2.ª corrida ⇒ `INDEX_EMPTY` se
   resuelve con un refresh idempotente) → F8 merge conservador de `mcp.servers`
   (staging atómico, comando portable por SO, sin registrar `markitdown`) + verificación
   estructural en Rust, sin arrancar Python.
5. Fin: "abre Obsidian en `<ruta>`, ejecuta `opencode`, prueba /rubric". El usuario NO
   instaló Python/Node ni tecleó comandos de dependencias.
6. Smoke: usuario añade una nota a `00-resources/` → journey (b) funciona.

**Windows está soportado con verificación pendiente (decisión firmada, 2026-11-13,
etiqueta `declarado`).** El journey anterior asume Linux o macOS. En el repo existen el target
`x86_64-pc-windows-msvc` (`dist.toml` y `release.yml`), el `install.ps1`, el layout
`venv/Scripts/python.exe` (D20) y las ramas `cfg!(windows)` del wizard, pero **nada de ese camino
se ejecutó nunca en Windows**: ni el instalador, ni el smoke path-5, ni la matriz CI
(la matriz era ubuntu+macos; `release.yml` no ha corrido — M6). **Consecuencia para el
usuario:** puede instalarlo en Windows por ese camino, pero nadie ha verificado que funcione; si
falla, no hay soporte comprometido.
La coletilla «verificación pendiente» cae con un smoke path-5 (`--non-interactive --skip-model`)
ejecutado en un runner `windows-latest` sobre una release real, el layout `Scripts/` verificado en
el vault instalado, la evidencia archivada y una fila de Windows en la matriz CI. Detalle:
[docs/TRD.md](TRD.md) §2 y [docs/TECH_DEBT.md](TECH_DEBT.md) §D-b.

Flags: `--offline` (re-instalación con cachés; sin red), `--skip-model` = salida
"Configurar después" del menú de embedder (ADR-007 D7.1-5): el vault se instala completo, la
indexación inicial se omite y el RAG queda en estado `degraded`;
`search`/`index_refresh`/`add_source` devuelven `E_NO_EMBEDDER` con `fix_hint`, y `rag_status()`
reporta `degraded` con la solución; re-entrada vía `tepochcalli config embedder` (flujo D8.4).

### Journey destino de 2026-11-19 (Phase 6.5 completada — mecánica vigente, interfaz sustituida el 2026-12-01)

> **Estado:** este bloque queda como **histórico-vigente**: la mecánica (gating H5 por versión,
> H6-H11, fases F1-F8, códigos de salida) sigue siendo el estado del wizard; su capa de
> **interfaz** —TUI full-screen con botones, `ratatui`/`crossterm` y cancelación «desde la
> pantalla»— quedó **sustituida el 2026-12-01** por el journey v2 (wizard CLI de consola)
> de abajo, como se hizo con el journey (d).

Requisito: [docs/BACKLOG.md §"Wizard de instalación: flujo destino"](BACKLOG.md) (H5-H11); diseño:
[../specs/spec-installer-wizard.md](../specs/spec-installer-wizard.md) §Enmienda 2026-11-18 —
flujo destino (Accepted 2026-11-19) y [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) /
[adr-015](adr/adr-015-dispositivo-inferencia-wizard.md) (**Accepted 2026-11-19**). Este journey
**sigue siendo** el estado vigente de la **mecánica** del wizard; el journey (d) describe la
instalación que vive por debajo, y el journey v2 de abajo reemplaza solo la capa de interfaz.

1. **Arranque:** `uvx tepochcalli` — un solo comando, sin binario del proyecto en PATH y sin
   descargas en runtime (canal único, ADR-014 Accepted). Refresco: `uvx --refresh tepochcalli`.
2. **Menú con botones según la versión (H5; interfaz de entonces: TUI full-screen, hoy prompt de
   consola con el mismo gating — ver journey v2):** cabecera con la versión del
   wizard, la instalada (leída de `.tepochcalli/pyproject.toml`) y el estado del embedder — API
   key externa o modelo local en `.tepochcalli/models/`, o `sin configurar`; verificado en TTY
   real con `Tepochcalli 0.1.0 · instalada: — · embedder: sin configurar`. Los **5 botones** son
   🔵Install · 🟢Update · 🟣Change Embedder · 🔴Desinstall · 🟠Exit, y todo bloqueo es un botón
   deshabilitado con razón visible:
   * **no instalado** → único disponible 🔵Install (🟢Update, 🟣Change Embedder, 🔴Desinstall
     deshabilitados);
   * **instalada == wizard** → deshabilitados 🟢Update y 🔵Install;
   * **instalada < wizard** → deshabilitado 🔵Install;
   * **instalada > wizard** → todos deshabilitados **salvo 🟠Exit**, con el comando exacto a
     copiar para refrescar la caché de `uvx`: `uvx --refresh tepochcalli`.
3. **🔵 Install (H6):** confirma qué y dónde (incluido el runtime `.tepochcalli/` con `cocoindex`
   y `markitdown`) → fase del embedder con extracción de requisitos y detección de hardware →
   barra de progreso.
4. **🟢 Update (H7):** sobrescribe `.opencode/` y `.tepochcalli/` y **advierte** que también se
   pisarán `.gitignore`, `opencode.json` y `AGENTS.md`; **staging atómico antes de escribir**
   ([ADR-022](adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; sustituye el backup
   obligatorio de la excepción del dueño 2026-11-18); muestra el directorio
   objetivo y progresa.
5. **🔴 Remove (H8):** remueve `.opencode/`, `.tepochcalli/` y `opencode.json` — nada más —
   tras advertencia y confirmación, dejando `AGENTS.md` y `00-resources/` intactos (medido:
   1,44 s con el backup antiguo; sin copia previa tras ADR-022, pendiente de re-medición).
6. **🟣 Change Embedder (H9):** catálogo **sugerido** de `presets.toml` (filas sin preselección,
   p. ej. `paraphrase-multilingual-MiniLM-L12-v2` o `BAAI/bge-m3`) e ID libre de
   HuggingFace con gate `test-embed` y `HF_TOKEN` opcional; requisitos 💾/🧠/🎮 etiquetados
   `declarado`/`estimado`/`medido` antes de elegir; badge `no recomendado` es **advertencia, nunca
   bloqueo**; **device explícito** `cpu` (preseleccionado) / `cuda`/`cuda:N` — GPU sin sonda ⇒ botón
   deshabilitado con la razón `GPU no detectada`; forzarlo solo advierte con procedencia `medido`
   (autoselección en runtime: rechazada). La re-entrada `tepochcalli config embedder` **preserva**
   el device existente como preselección ([ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) Accepted 2026-11-19). **Verificación e2e de este journey: no ejecutada** (exige descargar ~470 MB y reindexar); se cubre con integración de fakes (`e2e_swap`, `int_ui_menu`) — ver [WORKFLOW.md](WORKFLOW.md) §Phase 6.5.
7. **🟠 Exit (H10):** sale sin materializar ni modificar nada.
8. **Cierre (H11):** tras cualquier opción salvo Exit, cualquier tecla confirma y el mensaje de
   agradecimiento despide el instalador.

### Journey destino v2 (2026-12-01 — wizard CLI de consola)

> **Estado:** reemplaza al bloque de arriba **solo en la capa de interfaz**. Diseño:
> [ADR-019](adr/adr-019-asistente-cli-consola.md) (interfaz), [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md)
> (embedders) y [ADR-021](adr/adr-021-config-tepochcalli-toml.md) (config) — los tres
> **Accepted 2026-12-01**. Pantallas V-01…V-19 (norma visual):
> [wizard-cli-vistas.md](backlog/wizard-cli-vistas.md) · historias formales:
> [wizard-cli-flujo-consola.md](backlog/wizard-cli-flujo-consola.md).
>
> **Enmienda 2026-12-07 (Accepted 2026-12-07 — ADR-023/ADR-024):** las 8 fases F1–F8 quedan **RETIRADAS de
> la nomenclatura viva** por la Enmienda 2026-12-07 (etapas I/U/C/D/R de
> [wizard-etapas-instalacion.md](backlog/wizard-etapas-instalacion.md) §6); los bloques Accepted
> 2026-11-xx se conservan como historia.

1. **Motor de interfaz:** `dialoguer 0.12` + `indicatif` (nueva, **autorizada por el dueño el
   2026-12-01**) sustituyen a `ratatui 0.30`/`crossterm 0.29` (**retiro completado en S7**). `libc`/`signal-hook` se
   quedan (SIGINT + `killpg`). Render en **bloques secuenciales con limpieza entre pantallas**
   (enmienda 2026-12-04 de [ADR-019](adr/adr-019-asistente-cli-consola.md)): `\x1b[H\x1b[2J\x1b[3J`
   sobre la misma terminal, sin alternate-screen ni `wait_key`; no-op en pipe
   (`NO_COLOR` gatea solo el color, no el borrado — F5, 2026-12-10).
2. **Arranque:** `uvx tepochcalli` (canal único, ADR-014). Menú principal como prompt de
   consola: V-01 (sin instalar) · V-02 (versión antigua) · V-03 (versión actual) · V-04 (versión
   futura, con el comando exacto `uvx --refresh tepochcalli` o `uvx tepochcalli@latest`). El
   gating H5 sobrevive íntegro: todo bloqueo es opción deshabilitada con razón visible.
3. **Acciones (5):** 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit.
   Subcomando canónico `tepochcalli remove` (primera release **target declarada** `0.1.0-beta.7`,
   no publicada); `uninstall`/`desinstall` quedan como alias deprecados que **nombran `remove`** en
   su aviso y **caducan en `0.1.0` estable** (ADR-019 §4.5).
4. **Flujos (grafo vigente — copia de las vistas 2026-12-07, con V-19):**
   * 🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-17 — **etapas I1–I5 corren
     en V-15/V-19** (V-19 es la puerta de I4).
   * 🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-17 — C1–C3.
   * 🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17 — D1–D3.
   * 🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17 — sin etapas de payload/venv.
   * 🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17 — U1–U5 (V-19 puerta de U4; backup U1, D-017).
   * 🔴 Remove: V-05 -> V-16 -> V-17 — R1–R4; borra `.opencode/`, `.tepochcalli/`, `opencode.json`
     y `MODEL_DIR`, deja `AGENTS.md`, `00-resources/`, `.obsidian/` y las notas del usuario.
5. **Ctrl+C (regla congelada):** en prompt (menú, confirmación, selección) aborta con **exit 41**
   (`UserAborted`) **sin rollback** — nada escrito todavía; durante una fase que escribe o
   descarga dispara el **rollback V-18**: **aviso antes de compensar + salida forzada posible**
   (segundo SIGINT/Esc, `EXIT=130`), que puede dejar restos; «sin restos» y ≤15 s solo si la
   compensación se completa; si tarda, el log explica el porqué; al terminar regresa al menú
   principal (enmienda 2026-12-02 de ADR-019).
6. **Config (ADR-021 Accepted 2026-12-01):** `.tepochcalli/tepochcalli.toml` en la raíz del runtime — la
   carpeta `.tepochcalli/config/` desaparece; `api_key` en claro con permisos `600` y gitignore
   **por fichero** (el staging de la rueda es `git ls-files -z -- obsidian-workspace`: lo no
   ignorado viajaría a PyPI). Modelo en `MODEL_DIR` (default `.tepochcalli/models`, D-015) vía
   subprocess `uvx --from "huggingface_hub==1.33.0" hf download` (D-016, ADR-023 Accepted 2026-12-07; era
   `huggingface_hub` 1.33.0 en proceso).
7. **Embedders (ADR-020 Accepted 2026-12-01):** **sin default de modelo** — catálogo sugerido + ID libre de
   HuggingFace saneado a modelos con etiquetas de embedding; gate `test-embed`; `--skip-model`
   sigue mapeando a `degraded` con `fix_hint` en runtime. Progreso honesto: `%` **solo** con
   total real obtenido del `dry_run`; en otro caso, contadores de bytes/entradas sin porcentaje.

#### Tabla V↔Etapas (19 pantallas; Enmienda 2026-12-07, Accepted 2026-12-07)

| V | Pantalla | Acción disparadora | Etapa(s) (I1–I5…) | Resultado visible | Camino de cancelación |
| --- | --- | --- | --- | --- | --- |
| V-01 | Menú principal (sin instalar) | `uvx tepochcalli` | ninguna (lee estado) | solo 🔵 Install hábil; 🟢🟣🔴 bloqueadas con razón | Ctrl+C → exit 41 |
| V-02 | Menú (versión antigua) | arranque con install previa | ninguna | 🟢 Update hábil con la versión del wizard; 🔵 bloqueada | Ctrl+C → exit 41 |
| V-03 | Menú (versión actual) | arranque | ninguna | 🔵🟢 bloqueadas con razón; 🟣🔴 hábiles | Ctrl+C → exit 41 |
| V-04 | Menú (versión futura) | arranque | ninguna | comando exacto para refrescar `uvx`; 🔵 bloqueada; 🟢 no bloqueada (permite bajar de versión) | Ctrl+C → exit 41 |
| V-05 | Confirmación | toda acción que escribe (🔵🟢🔴, 🟣 cambiar o borrar modelo) | preflight de red antes del primer escrito (sin red ⇒ exit 20-22) | resumen de cambios; «No» regresa al menú | «No» → menú; Ctrl+C → exit 41 sin rollback |
| V-06 | Update en curso | «Sí» en V-05 (🟢) | U1–U5 con V-19 como puerta de U4/U5: U1 backup `.tepochcalli-backup-<UTC>/` + `tepochcalli.toml`/`opencode.json`; alcance = solo los 3 gestionados, `MODEL_DIR` intacto (D-017; histórico: staging atómico ADR-022 sobre 5 rutas) | barra + cronómetro + trail (D-018) | Ctrl+C → V-18 (P2: conserva el modelo) |
| V-07 | 🟣 Change Embedder | elegir 🟣 | ninguna (lectura en forma `rag_status`) | modelo, peso, ID HF, ejecución, RAM/VRAM/CPU, Recomendable ✅/⚠️/⛔ | Cancelar → menú; Ctrl+C → exit 41 |
| V-08 | Cambiar ejecución | «Cambiar modo de ejecución» en V-07 (requiere modelo local) | ninguna: persiste `[embedding].device` en `.tepochcalli/tepochcalli.toml` — no toca payload ni venv ni `MODEL_DIR` (mismo modelo y dims: el índice sigue válido) | elección CPU/CUDA persistida | Cancelar → V-07; Ctrl+C → exit 41 |
| V-09 | Borrar modelo en curso | «Sí» en V-05 tras «Eliminar Modelo Local» | D1 List models (badge `delete`) → D2 Delete model → D3 Clear config | borra el snapshot de `MODEL_DIR`; limpia las variables del TOML; embedder queda `degraded` con `fix_hint` | Ctrl+C → V-18 |
| V-10 | Cambiar modelo (CPU/CUDA/API Key) | «Cambiar Modelo» en V-07 | ninguna (subselección del embedder: insumos de C2/C3 o I2/I3) | selector a tres vías, bloqueos con razón | Cancelar → menú; Ctrl+C → exit 41 |
| V-11 | ID de modelo HuggingFace | elegir CPU/CUDA en V-10 (🟣) o en V-14 (🔵) | captura insumo de C2 (🟣) / I2 (🔵) | input de una línea saneado: solo IDs con etiquetas de embedding en HF | Cancelar → menú; Ctrl+C → exit 41 |
| V-12 | API key | elegir API Key en V-10 (🟣) o en V-14 (🔵) | captura insumo de C3 (🟣) / I3 (🔵) | ID del modelo + secret (input oculto); clave al toml con `600` | Cancelar → menú; Ctrl+C → exit 41 |
| V-13 | Descarga del modelo en curso | «Sí» en V-05 (🟣 cambiar modelo) | C1 List models (badge `update`/`install`) → C2 Download model (`hf download` al HEAD o id nuevo, acumulación sin auto-GC) → C3 Write config; **el re-index NO es del wizard** (D-019) | `%` solo con total real del `--dry-run`; velocidad; trail | Ctrl+C → V-18 (`killpg` corta la descarga; P2: purga solo parciales) |
| V-14 | Install — hardware y ejecución | elegir 🔵 | ninguna (prepara I2/I3) | listado de ficheros del payload + RAM/VRAM/CPU detectados | Cancelar → menú; Ctrl+C → exit 41 |
| V-15 | Install en curso | «Sí» en V-05 (🔵) | **I1–I3 e I5 aquí; I4 tras V-19** — I1 Copy workspace (merge, F8-merge `mcp.servers` dentro) → I2 Download model → I3 Write config → I4 Create venv → I5 Install dependencies (gate `test-embed` + `index-meta.json` con `revision` + verificación cierran I5) | progreso por etapa + cronómetro + trail | Ctrl+C → V-18 (P2: conserva el snapshot completo) |
| V-16 | Remove en curso | «Sí» en V-05 (🔴) | R1 List models (badge `delete`) → R2 Remove harness → R3 Remove models (`MODEL_DIR`) → R4 Remove runtime (`.tepochcalli/`) | borra `.opencode/`, `.tepochcalli/`, `opencode.json` y `MODEL_DIR`; deja `AGENTS.md` y `00-resources/` | Ctrl+C → V-18 (P6: sin restore, queda staging; menú ofrece `Finish removal`) |
| V-17 | Resumen final | fin de cualquier acción | ninguna | ficheros modificados + «Gracias por usar Tepochcalli»; en 🟣 avisa «índice obsoleto hasta `index_refresh`» y lista `MODEL_DIR` (nombre, directorio, peso GB); en 🟢 nombra el backup; «Salir / Ir al menú» | — (operación ya cerrada) |
| V-18 | Rollback de cancelación | Esc/Ctrl+C o «No» en V-06/V-09/V-13/V-15/V-16/V-19 | descarta el staging de la operación (ADR-022); **conserva el snapshot del modelo** (P2) | «sin restos» y ≤15 s solo si se completa, demora explicada en el trail | aviso antes de compensar + salida forzada posible; al terminar → menú |
| V-19 | Gestión de dependencias | «Sí» en V-05 (🔵/🟢), tras I3/U3 | puerta de I4 `Create venv` / U4 `Update venv` | listado de dependencias a descargar; aviso de que el `.venv` queda en `.tepochcalli/`; «No» o Esc ⇒ V-18 conservando el modelo (P2); sin TTY ⇒ sí implícito con WARN (P3) | «No»/Esc/Ctrl+C → V-18 |

#### Navegación por acción

##### 🔵 Install

```mermaid
flowchart LR
    M["Menú V-01 (sin instalar)"] --> V14["V-14 — hardware y ejecución"]
    V14 --> V11["V-11 — ID modelo HF"]
    V14 --> V12["V-12 — API key"]
    V11 --> V05["V-05 — confirmación"]
    V12 --> V05
    V05 -->|"Sí"| V15["V-15 — I1→I3, reanuda en I4"]
    V15 -->|"tras I3"| V19["V-19 — puerta de dependencias"]
    V19 -->|"Sí · I4-I5"| V15
    V19 -->|"No o Esc"| V18["V-18 — avisa y permite salida forzada"]
    V05 -->|"No"| M
    V15 --> V17["V-17 — resumen"]
    V15 -->|"Ctrl+C a mitad"| V18
    V18 --> M
```

##### 🟢 Update

```mermaid
flowchart LR
    M["Menú V-02 a V-04"] --> V05["V-05 — confirmación"]
    V05 -->|"Sí"| V06["V-06 — Update U1→U3, reanuda en U4"]
    V06 -->|"tras U3"| V19["V-19 — puerta de dependencias"]
    V19 -->|"Sí · U4-U5"| V06
    V19 -->|"No o Esc"| V18["V-18 — avisa y permite salida forzada"]
    V05 -->|"No"| M
    V06 --> V17["V-17 — resumen"]
    V06 -->|"Ctrl+C a mitad"| V18
    V18 --> M
```

##### 🔴 Remove

```mermaid
flowchart LR
    M["Menú (instalado)"] --> V05["V-05 — confirmación"]
    V05 -->|"Sí"| V16["V-16 — Remove (R1→R4)"]
    V05 -->|"No"| M
    V16 --> V17["V-17 — resumen"]
    V16 -->|"Ctrl+C a mitad"| V18["V-18 — avisa y permite salida forzada"]
    V18 --> M
```

##### 🟣 Change Embedder — cambiar modelo

```mermaid
flowchart LR
    M["Menú"] --> V07["V-07 — Change Embedder"]
    V07 --> V10["V-10 — CPU, CUDA o API Key"]
    V10 --> V11["V-11 — ID modelo HF"]
    V10 --> V12["V-12 — API key"]
    V11 --> V05["V-05 — confirmación"]
    V12 --> V05
    V05 -->|"Sí"| V13["V-13 — C1→C3, descarga sin re-index"]
    V05 -->|"No"| M
    V13 --> V17["V-17 — resumen"]
    V13 -->|"Ctrl+C a mitad"| V18["V-18 — avisa y permite salida forzada"]
    V18 --> M
```

##### 🟣 Change Embedder — borrar modelo

```mermaid
flowchart LR
    M["Menú"] --> V07["V-07 — Change Embedder"]
    V07 -->|"Eliminar Modelo Local"| V05["V-05 — confirmación"]
    V05 -->|"Sí"| V09["V-09 — borrado (D1→D3)"]
    V05 -->|"No"| M
    V09 --> V17["V-17 — resumen"]
    V09 -->|"Ctrl+C a mitad"| V18["V-18 — avisa y permite salida forzada"]
    V18 --> M
```

##### 🟣 Change Embedder — cambiar ejecución (sin etapas de payload/venv)

```mermaid
flowchart LR
    M["Menú"] --> V07["V-07 — Change Embedder"]
    V07 -->|"Cambiar modo de ejecución"| V08["V-08 — CPU o CUDA (solo device)"]
    V08 -->|"persiste toml, sin re-index"| V17["V-17 — resumen"]
    V08 -->|"Cancelar"| M
```

##### Rollback (V-18)

```mermaid
flowchart LR
    E["V-06, V-09, V-13, V-15, V-16 o «No» en V-19"] -->|"Esc/Ctrl+C a mitad de etapa"| V18["V-18 — descarta el staging (ADR-022), conserva el snapshot del modelo (P2)"]
    V18 -->|"si completa: sin restos de staging, ≤15 s"| M["Menú V-01 a V-04 (estado original)"]
```

> En Remove (V-16) no hay restore: la cancelación deja el staging y el menú ofrece
> `Finish removal` (P6).

#### Fases F1-F8 y su punto de compensación (histórico — F1–F8 retiradas de la nomenclatura viva el 2026-12-07; contrato vigente: etapas I/U/C/D/R en [wizard-etapas-instalacion.md](backlog/wizard-etapas-instalacion.md) §6)

```mermaid
flowchart TD
    F1["F1 prereqs — SO/arch, RAM, disco"] --> F2["F2 destino — directorio del vault (nunca borra)"]
    F2 --> F3["F3 payload — embebido en la rueda, merge sin sobreescribir"]
    F3 --> F4["F4 uv — verificado, ejecutado desde state_dir()"]
    F4 --> F5["F5 venv — uv venv + uv sync --frozen"]
    F5 --> F6["F6 embedder — modelo local o API key"]
    F6 --> F7["F7 index-meta — sin indexar; el harness indexa con index_refresh"]
    F7 --> F8["F8 merge MCP + verificación estructural (sin Python)"]
    F1 -.->|"abortar aquí: exit 41, cero escritos"| C0["sin compensación necesaria"]
    F2 -.->|"abortar aquí: exit 41, cero escritos"| C0
    F3 -.->|"compensa: revoca payload copiado e .install-intent"| RB["V-18 rollback con aviso y salida forzada"]
    F4 -.->|"compensa: retira .tepochcalli/bin"| RB
    F5 -.->|"compensa: retira .tepochcalli/venv"| RB
    F6 -.->|"compensa: retira models y la clave del toml (600)"| RB
    F7 -.->|"compensa: retira index-meta.json y su .tmp"| RB
    F8 -.->|"compensa: restaura opencode.json (staging, sin .bak)"| RB
```

## 6. Journey (e) — fallo y recuperación

1. Caída de red durante fase 5 (venv sync): el wizard detecta fallo, **rollback compensado**
   (`rm -rf .tepochcalli/venv/`), panel en stderr con: fase fallida, causa, comando de
   reintento (`tepochcalli install --resume`) y ruta del log — hoy **log por niveles
   `run-<pid>.log` en `state_dir()` + trail en pantalla (D-018, Accepted 2026-12-07)**; histórico:
   `install-<ts>.log` en `$XDG_STATE_HOME/tepochcalli/` (o `%LOCALAPPDATA%` en Windows),
   **nunca** dentro del vault; códigos de salida por rangos (10-19 prereqs, 20-29
   red — `E_OFFLINE_NO_CACHE` = exit 21 —, 30-39 validación, 40+ interno).
   La clave de API de la salida 4 nunca aparece en log, panel ni `opencode.json`.
2. Usuario restaura red → `--resume` reanuda desde la fase correcta (artefactos +
   marker `.tepochcalli/.install-state`), sin re-descargar lo ya válido → completa.
   `--offline` sin caché ⇒ fallo limpio `E_OFFLINE_NO_CACHE` **antes** de tocar el vault.
3. Fallo de fase 8 (merge opencode.json): se revierte desde `.bak` byte a byte; el vault ya instalado es
   usable sin MCP hasta reintentar. La compensación de la etapa del modelo (histórico F6; hoy
   I2/C2) cae a **salida 5**
   (instalación COMPLETA degradada), no a "instalación fallida".
4. Usuario borra el runtime a mano o `tepochcalli remove --vault <ruta>` (alias deprecados
   `uninstall`/`desinstall`) → `.tepochcalli/` eliminado (runtime: `venv/`, `bin/`, `db/`,
   `models/`, `tepochcalli.toml`); notas, payload y `opencode.json` intactos — `00-resources/`
   nunca se borra. Bajo el canal `uvx` (ADR-014) no hay binario en PATH que retirar: se purga
   la caché de `uv` (el retiro por `cargo uninstall` era del canal heredado ADR-013).
5. Índice corrupto o cambio de modelo: `tepochcalli reindex --confirm` borra y reconstruye
   con el modelo actual (sin `--confirm` no hace nada); `E_MODEL_MISMATCH` explica el
   desajuste dims del modelo vs índice.
6. **Sin red al instalar, actualizar o cambiar el embedder (2026-11-20, H6/H7/H9):** el usuario
   elige 🔵/🟢/🟣 y, **antes de que se escriba nada**, ve un error tipado con la razón y la acción
   correctiva (conectarse a la red y reintentar). Vuelve al menú con el vault **idéntico**: sin
   `.tepochcalli/` a medias, sin `.bak` nuevo, sin modelo parcial. No hay opción «continuar
   degradado» en este momento; el `degraded` de `rag_status` es solo de runtime.
7. **El usuario cancela (Ctrl+C):** la regla congelada (journey v2, §5) gobierna. En un **prompt**
   (menú, confirmación V-05, selección V-07/V-10/V-14) Ctrl+C aborta con **exit 41**
   (`UserAborted`) **sin rollback** — todavía no se escribió nada. Durante una **fase que escribe
   o descarga** (V-06/V-13/V-15, o V-16), el wizard propaga la señal, detiene el trabajo hijo
   (`libc`/`signal-hook` mantienen SIGINT + `killpg`) y **descarta el staging atómico**
   ([ADR-022](adr/adr-022-instalacion-staging-atomico.md)); si la compensación se completa, verifica
   que no quedan restos ni un modelo a
   medias en `.tepochcalli/models/`. El **rollback (V-18) avisa antes de compensar y permite salida
   forzada** (segundo SIGINT/Esc, `EXIT=130`; puede dejar restos); «sin restos» y objetivo ≤15 s
   aplican solo si se completa; si tarda, el log explica el porqué. Mensaje de cancelación, no de
   éxito: la operación completa se cancela.
   Notas, PDFs, `.obsidian/` y su configuración siguen intactos. Antes el botón del TUI hacía de
   disparador; hoy lo hace Ctrl+C en la consola.

Regla maestra de journeys e): **ningún fallo pierde datos del usuario** — solo artefactos
derivados/installables se deshacen. Ver diagrama de fases en
[../specs/spec-installer-wizard.md](../specs/spec-installer-wizard.md).

## 7. Journey (f) — "Elegí el modelo equivocado" — cambio sin reinstalar (histórico: D8.4/ADR-008)

Síntomas típicos: índice lento o con picos de memoria en un host de 4 GB (se ignoró el badge
`no recomendado` de `BAAI/bge-m3`), o simplemente "cambié de opinión" tras la instalación.

> **SUPERSEDED (Enmienda 2026-12-07, ADR-023/ADR-024 Accepted 2026-12-07 — D-015/D-019).** Flujo histórico
> (D8.4/ADR-008, Accepted 2026-10-21): `tepochcalli config embedder` mostraba el estado (forma
> `rag_status`) y el menú D7.1 con transparencia D8.1/badges D8.2; el swap descargaba, pasaba el
> gate `test-embed` (RSS pico medido, D25) y **re-indexaba dentro del wizard** con el índice
> viejo servible («swap=full»), conmutaba `config.model` atómicamente y hacía **auto-GC** del
> modelo viejo (`--keep-previous` lo desactivaba); fallo ⇒ rollback con cero cambio de estado.
> Abajo el flujo vigente: sin re-index ni GC dentro del wizard.

**Flujo vigente (Change Embedder 2026-12-07; rutas V-07 → V-10 → V-11/12 → V-05 → V-13 → V-17,
o re-entrada `tepochcalli config embedder`):**

1. 🟣 Change Embedder: V-07 muestra el estado (modelo, peso, ID, ejecución, RAM/VRAM/CPU con
   badge `Recomendable ✅/⚠️/⛔`) → «Cambiar Modelo» → V-10 → V-11 (ID HF) o V-12 (API) → V-05.
2. V-13 pinta **C1 `List models`** (todo `MODEL_DIR`; el objetivo lleva badge `update` si existe
   o `install` si no; HEAD vía `hf models info`) → **C2 `Download model`**
   (`uvx --from "huggingface_hub==1.33.0" hf download` al HEAD o al id nuevo; los modelos se
   **acumulan** — sin auto-GC, D-015) → **C3 `Write config`** (`.tepochcalli/tepochcalli.toml`).
3. V-17: aviso **«índice obsoleto hasta `index_refresh`»** y listado de `MODEL_DIR` (nombre,
   directorio, peso GB). El re-index pertenece al harness (b10/D-019); `--keep-previous` deja de
   necesitarce. Volver a un modelo previo = editar el TOML o repetir Change.
4. Borrar modelo es ruta propia: **V-07 → V-05 → V-09** con **D1 `List models` (badge `delete`) →
   D2 `Delete model` → D3 `Clear config`**; V-17 nombra el eliminado y su ubicación y lista lo que
   queda (`Delete model` y Remove son las únicas rutas de borrado, D-015).

Variante de higiene (futura, no existe en v1): `tepochcalli models list` /
`tepochcalli models prune` para inventariar y limpiar caches de modelos huérfanos
tras varios cambios de modelo.

## 8. Mapa de navegación del vault (referencia rápida del usuario)

Zonas de propiedad (D9.1, specs/spec-vault-structure.md): bandejas del agente = leer/extraer/borrar OK, **no depositar ni editar**; biblioteca personal = carpetas tuyas (no indexadas v1).

```text
00-resources/       → # ENTRADA del usuario — meter aquí todo lo consultable (única fuente indexable; libre subniveles)
01-tasks/           → # bandeja del agente (Nezahualcóyotl: /rubric, /synthesize) — no depositar/editar; leer/extraer/borrar OK
01-tasks/research/  → # bandeja del agente (Pochteca: /research) — evidencia con frontmatter {agent, timestamp, fuentes, método}
02-drafts/          → # bandeja del agente (Tlacuilo: /draft, /update) — no depositar/editar; leer/extraer/borrar OK
03-citations/       → # bandeja del agente (Chilam: /cite) — no depositar/editar; leer/extraer/borrar OK
04-review/          → # bandeja del agente (Chilam: /validate, /review) — informes de calidad y revisión por pares
05-outputs/         → # bandeja del agente (Tlacuilo: /transform) — CSV/Excel, notebooks, presentaciones, mapas mentales
10+ / 20+ / 30+     → # biblioteca personal del usuario — organiza resultados extraídos; NO indexada v1 (copia a 00-resources/ para buscarla)
.opencode/          → # agentes/comandos/skills del harness (no tocar sin plan)
.tepochcalli/       → # runtime RAG (borrable/desinstalable, ver SECURITY/TRD)
opencode.json       → # config del harness (el wizard administra solo mcp.servers)
```
