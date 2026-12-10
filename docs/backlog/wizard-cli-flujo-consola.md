# Wizard CLI — flujo consola (2026-12-01)

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md) · norma visual:
> [wizard-cli-vistas.md](wizard-cli-vistas.md). Historias derivadas del pegado del dueño
> del 2026-12-01 (pantallas **V-01…V-18** + bloque `**Workflow**`).
> Sustituye **en la interfaz** el flujo destino TUI de
> [wizard-flujo-destino.md](wizard-flujo-destino.md): D-011 reemplaza a D-006; las decisiones
> no-interfaz (D-005 canal `uvx`, D-007 versión, D-008 alcance, D-009 resiliencia) sobreviven y
> se adaptan al teclado de consola. Decisiones nuevas:
> [decisiones.md](decisiones.md) D-011/D-012/D-013, con ADR-019/ADR-020/ADR-021 en
> `docs/adr/` **Accepted 2026-12-01** (FTR concedido por el dueño el 2026-12-01).
> Estado de las US-V: `accepted` como requisito del dueño 2026-12-01; la implementación queda
> gated por esos ADR; las dependencias ya están aprobadas (§Dependencias). Aclaraciones del
> 2026-12-02 (V-05/V-18) en [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-02.
>
> **Alineado a [wizard-cli-vistas.md](wizard-cli-vistas.md) (2026-12-07, norma visual por D-020):**
> entra V-19; etapas por operación según ADR-023/ADR-024 (**Accepted 2026-12-07**); la instantánea del dueño
> 2026-12-01 fue **ELIMINADA** por orden del dueño (Q7) — las referencias al fichero se retiran.

## Reglas transversales del flujo consola (requisito del dueño 2026-12-01)

Aplican a las 19 pantallas (V-01…V-19); las secciones por pantalla no las repiten.

* **Interfaz:** wizard CLI de prompts inline con `dialoguer 0.12` + `indicatif` (D-011).
  Pantallas como **bloques secuenciales con limpieza entre pantallas**: cada transición V-*
  borra la anterior en la misma terminal (`\x1b[H\x1b[2J\x1b[3J`), sin alternate-screen ni
  espera de tecla; no-op en pipe o con `NO_COLOR`. Deroga el «scroll natural / sin Clear» del
  flujo derivado original por orden del dueño del **2026-12-04**
  ([ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04 (Accepted) y
  `docs/BACKLOG.md` §8); implementado en los commits `df0a502`…`198a3f8` de `fix/tui-issues`.
* **Idioma:** todo lo visible al usuario (pantallas, menús, prompts, progreso, errores y `--help`)
  se escribe en **inglés**; la documentación del repo sigue en español y las citas en español de
  este documento son glosa del requisito, no literales de UI
  ([ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04 (2)).
* **Teclado:** ↑/↓/Tab mueven el selector (`->`), Enter elige; Esc = cancelar/salir según la
  pantalla: en menús e inputs ⇒ volver al menú principal **sin cancelar la instalación** (en cajas
  de texto, 2026-12-04); en vistas de operación (V-06/V-09/V-13/V-15/V-16) ⇒ cancelar hacia el
  rollback V-18. **V-19 (Accepted 2026-12-07):** Esc ⇒ cancelar hacia V-18 (no al menú), según las
  notas de [wizard-cli-vistas.md](wizard-cli-vistas.md) y el grafo de abajo.
* **Ctrl+C:** en un prompt abierto —incluida la confirmación V-05— ⇒ aborta con **exit 41** sin
  rollback; durante una fase que escribe o descarga ⇒ dispara el rollback V-18, que **avisa antes de
  compensar** y admite **salida forzada** por un segundo SIGINT/Esc (`EXIT=130`, puede dejar restos;
  decisión del dueño 2026-12-02, [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda
  2026-12-02).
* **Cabecera común:** `Tepochcalli <versión wizard> · Version instalada <versión de
  `.tepochcalli/pyproject.toml`> · embedder: <estado>`. La versión instalada se lee SOLO del
  `pyproject.toml` dentro de `.tepochcalli/` (nota del dueño V-02/V-03). `embedder:` muestra
  modelo y modo de ejecución (`cuda`/`cpu`/`api`) si está configurado; si no, el aviso ⚠️ del
  pegado («No configurada, selecciona Change Embedder…»).
* **Bloque común:** separador ASCII bajo la cabecera; línea de ayuda de teclas;
  `📂 <ruta absoluta del vault destino>`; pie con `⭐ https://github.com/Fisherk2/tepochcalli-opencode`
  y `✉️ dev@fisherk2.com` en toda pantalla (requisito R-017: link del repositorio e info de
  contacto, heredado de US-H5).
* **Bloqueos visibles:** toda opción no disponible se muestra **bloqueada con la razón visible**
  en la misma línea (herencia H5 adaptada a consola: línea atómica, no botón deshabilitado).
* **Nomenclatura:** `🔴 Remove` es el término canónico de menú y subcomando; los alias
  `uninstall`/`desinstall` quedan **deprecados** y responden con aviso de sustitución.
  **Abierto (anotado por el dueño):** el subcomando real de hoy en `cli/` es `uninstall`;
  `desinstall` nunca fue subcomando, solo la etiqueta del menú H5.
* **Config y modelos:** `tepochcalli.toml` se genera en `.tepochcalli/tepochcalli.toml` — el
  directorio `config/` desaparece del layout (D-013) — con la `api_key` del proveedor **en
  claro, permisos `600`, gitignored por fichero**; el modelo descargado vive en
  `.tepochcalli/models/` (D-012/D-013). **Alineación 2026-12-07 (D-015, ADR-023 Accepted 2026-12-07):** el
  destino de modelos es `MODEL_DIR` de `opencode.json` (bloque
  `mcp.servers["tepochcalli-rag"].environment`), default `.tepochcalli/models`.
* **Embedders sin default (D-012):** no hay modelo preseleccionado; el usuario escribe el ID de
  HuggingFace o elige API. El catálogo **solo sugiere** (V-11); `presets.toml` deja de imponer
  un default.
* **Descarga (D-012):** `huggingface_hub` 1.33.0 **en proceso** (sin subproceso `hf`), **sin
  reanudación entre procesos** (R-019): si el proceso muere, un proceso nuevo reanada desde el
  principio. El total del % sale de `dry_run=True` — nunca del `size_mb` del preset (el repo
  completo de MiniLM son 4,62 GB frente a los ~470 MB del peso, R-020).
  **(SUPERSEDED 2026-12-07:** descarga vía subprocess `uvx --from "huggingface_hub==1.33.0" hf
  download` — ADR-023 (Accepted 2026-12-07); sin reanudación, % del `--dry-run` y R-018/R-020 intactos**)**

## User stories US-V01…US-V19 (flujo consola 2026-12-01; US-V19 Accepted 2026-12-07)

Mismo esquema de columnas que US-H5…US-H11 en el §2 de
[historias-base.md](historias-base.md).

| Historia | Rol | Capacidad | Beneficio | Prioridad | Tamaño | Estado |
| --------- | ----- | ---------- | ---------- | ---------- | ------- | --------- |
| US-V01 | usuario | menú principal sin instalación detectada | ver solo 🔵 Install operativo y el resto bloqueado con razón | high | M | accepted |
| US-V02 | usuario | menú principal con versión instalada antigua | ver Update hacia la versión del wizard y Remove de la instalada | high | S | accepted |
| US-V03 | usuario | menú principal con versión actual | ver Update/Install bloqueadas y gestionar embedder o Remove | high | S | accepted |
| US-V04 | usuario | menú principal con versión futura | refrescar `uvx` o bajar de versión sin que Update se bloquee | mid | M | accepted |
| US-V05 | usuario | confirmación con resumen de cambios antes de ejecutar la tarea | decidir informado; «No» regresa al menú sin tocar nada; salir del prompt ⇒ 41 sin rollback y vault byte-idéntico | high | M | accepted |
| US-V06 | usuario | vista de Update en curso | seguir %, velocidad, ETA y logs; Esc dispara rollback | high | M | accepted |
| US-V07 | usuario | pantalla Change Embedder con estado y hardware | elegir cambiar modelo, cambiar ejecución o borrar el local | high | M | accepted |
| US-V08 | usuario | cambio de modo de ejecución CPU/CUDA | mover el modelo local a otro dispositivo sin re-descarga | mid | S | accepted |
| US-V09 | usuario | vista de borrado de modelo local | ver qué se elimina con progreso; Esc dispara rollback | mid | S | accepted |
| US-V10 | usuario | pantalla cambiar modelo (CPU/CUDA/API Key) | reconfigurar el embedder sin default preseleccionado | high | S | accepted |
| US-V11 | usuario | input de ID de modelo HuggingFace filtrado por etiquetas | instalar solo modelos de embedding, con sugerencias y sus avisos | high | M | accepted |
| US-V12 | usuario | input de API (OpenCode Go) con secret y ruta de la clave | rotar la clave sabiendo dónde queda guardada | high | M | accepted |
| US-V13 | usuario | vista de descarga del modelo | ver % sobre total real (`dry_run`); sin reanudación entre procesos | high | L | accepted |
| US-V14 | usuario | pantalla Install con ficheros, hardware y modo del embedder | instalar eligiendo ejecución sin preselección | high | M | accepted |
| US-V15 | usuario | vista de instalación en curso | seguir el progreso del payload; Esc dispara rollback | high | L | accepted |
| US-V16 | usuario | vista de Remove en curso | ver la lista exacta a eliminar con progreso | mid | M | accepted |
| US-V17 | usuario | resumen final con ficheros modificados | confirmar el resultado y salir o volver al menú sin esperar tecla | mid | S | accepted |
| US-V18 | usuario | rollback con aviso y salida forzada | recuperar la instalación y los documentos en ≤15 s si se completa, o explicarlo; la salida forzada puede dejar restos | high | L | accepted |
| US-V19 | usuario | puerta de dependencias antes de crear/actualizar el venv | decidir informado; «No» ⇒ V-18 conservando el modelo ya descargado (P2); sin TTY ⇒ yes implícito con WARN (P3) | high | S | **proposed 2026-12-07** |
| US-V20 | usuario | puerta opt-in del gate del embedder antes de correr `embed-check` | decidir si se paga la prueba (hasta 30 min por defecto); Saltar ⇒ sigue sin verificar y V-17 avisa; sin TTY ⇒ omitido | high | S | **accepted 2026-12-10** |

## Criterios de aceptación por pantalla

Cada pantalla cumple además las reglas transversales (cabecera, separador, ayuda, `📂`, pie).

### US-V01 — Menú principal · sin `.tepochcalli/`

* Cabecera con `sin instalar · embedder: sin configurar` y línea `✅ Directorio listo para instalar`.
* Bloqueados con razón «no hay instalación aún»: 🟢 Update, 🟣 Change Embedder, 🔴 Remove;
  disponibles 🔵 Install y 🟠 Exit.
* V-01…V-04 son **un mismo menú con cuatro estados de versión**, no cuatro menús: el estado se
  deriva de la presencia de `.tepochcalli/` y la comparación semver (D-007).
* Demoable: en un directorio sin `.tepochcalli/` el menú renderiza en un solo bloque, con
  limpieza previa de la pantalla según la enmienda 2026-12-04 (sin repintado dentro del bloque).

### US-V02 — Menú principal · versión instalada antigua

* Cabecera con `Version instalada <pyproject.toml>` menor que la del wizard; línea
  `🔃 Directorio listo para actualizar a <versión wizard>`.
* 🟢 Update disponible con la versión destino del wizard; 🔵 Install bloqueada; 🔴 Remove
  disponible etiquetada con la versión instalada.
* 🟣 Change Embedder muestra el estado del embedder; sin modelo configurado ⇒ ⚠️
  «No hay modelo Embedder».

### US-V03 — Menú principal · versión actual

* Versión instalada == versión del wizard ⇒ línea `✔️ El directorio tiene la ultima version
  instalada <versión>`; 🟢 Update y 🔵 Install bloqueadas; 🟣 Change Embedder y 🔴 Remove
  disponibles.

### US-V04 — Menú principal · versión instalada futura

* Instalada > wizard ⇒ cabecera con ⚠️ sobre la versión del wizard y mensaje ❌ de refresco con
  los dos comandos exactos del pegado: `uvx --refresh tepochcalli` ó `uvx tepochcalli@latest`.
* **Update NO se bloquea** (requisito del dueño 2026-12-01): queda disponible etiquetado con
  ⚠️ y la versión del wizard, para permitir bajar de versión; 🔵 Install bloqueada.
  (Sustituye el «todos los botones deshabilitados excepto Exit» de US-H5 en este estado.)

### US-V05 — Confirmación

* Resumen de los cambios con la **lista de ficheros/directorios que se realizarán/tocarán** por
  la operación en curso; pregunta «¿Deseas [Acción]?» con Sí/No.
* **No ⇒ retorno al menú principal sin escribir nada** (nota del dueño); salir de V-05 tampoco
  compensa: **exit 41, sin rollback y vault byte-idéntico** (decisión del dueño 2026-12-02). V-05
  confirma **antes** de ejecutar la tarea; la selección de embedder en `run_stages` es **V-10/V-11**,
  no V-05.
* Aviso «⚠️ Realiza backup de tu vault en caso de corrupción de ficheros».
* Se reutiliza en cinco rutas del grafo: Install (tras V-11/12), cambiar modelo (tras V-11/12),
  borrar modelo (desde V-07), Update y Remove (desde el menú).

### US-V06 — Update en curso

* Lista de ficheros/directorios que «seran remplazados y actualizados»; barra con **%**,
  velocidad, **ETA**, cronómetro transcurrido desde `00:00`, spinner y logs del instalador
  (`indicatif`).
* Alcance heredado de D-008: sobrescribe `.opencode/`, `.tepochcalli/`, `.gitignore`,
  `opencode.json` y `AGENTS.md` con staging atómico (ADR-022; sin journal ni backup previo).
* Aviso visible: «Si decides cancelar con ESC, el instalador entrara en modo rollback…»;
  Esc/Ctrl+C ⇒ V-18.
* **Etapas (Enmienda 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-06 pinta
  `U1 Backup configs → U2 Refresh managed config → U3 Copy payload → [V-19] → U4 Update venv →
  U5 Update dependencies`; U1 crea `.tepochcalli-backup-<UTC>/` en la raíz del vault y el alcance
  son solo los 3 gestionados (D-017). Cancelación en U4/U5 o «No» en V-19 ⇒ V-18 **conservando el
  snapshot del modelo** (P2).

### US-V07 — Change Embedder

* Estado actual del embedder («[NO esta configurado/esta configurado]») con: Modelo, Peso (MB),
  ID (HuggingFace), Ejecucion (API/CUDA/CPU), RAM total del host, VRAM del GPU, CPU del host y
  badge `Recomendable ✅/⚠️/⛔` derivado del peso del modelo y el hardware (herencia H9: cifras
  etiquetadas `declarado`/`estimado`/`medido`).
* Opciones: «Cambiar Modelo - Local o API Key» (→ V-10), «Cambiar modo de ejecución - CUDA o
  CPU» (→ V-08), «Eliminar Modelo Local - `<nombre>`» (→ V-05), «Cancelar» (→ menú).
* **Bloqueos con razón visible:** «Cambiar modo de ejecución» y «Eliminar Modelo Local» se
  bloquean si no hay modelo local configurado.
* Aviso de backup; Esc ⇒ menú.

### US-V08 — Cambiar modo de ejecución

* Muestra el modo actual («esta configurado como [CPU/CUDA]») y el bloque de estado de US-V07.
* Opciones: CPU - Usar procesador · CUDA - Usar GPU · Cancelar (→ menú).
* Solo reescribe `[embedding].device` de `.tepochcalli/tepochcalli.toml`; no descarga ni
  re-indexa; flujo V-07 → V-08 → V-17 (sin V-05: no borra ni baja ficheros).
* CUDA sin GPU detectada ⇒ opción bloqueada con razón (herencia H9; la autoselección sigue
  rechazada).

### US-V09 — Borrado de modelo local en curso

* Lista de ficheros/directorios afectados; barra %, velocidad, ETA, cronómetro, spinner y logs;
  aviso de rollback por Esc (⇒ V-18).
* Destino: el snapshot del modelo en `.tepochcalli/models/` y su referencia en
  `.tepochcalli/tepochcalli.toml`; nunca toca notas, PDFs ni `.obsidian/` (R-offline-3).

### US-V10 — Cambiar modelo · local o API

* Opciones: CPU - Usar procesador · CUDA - Usar GPU · API Key - Usar OpenAI's Embeddings API ·
  Cancelar (→ menú). **Sin default preseleccionado** (D-012): ninguna opción viene elegida.
* Literal conservado del pegado «Usar OpenAI's Embeddings API»; el requisito decidido el
  2026-12-01 para la rama API es el modo OpenCode Go de US-V12 (se anota en
  [decisiones.md](decisiones.md) D-012 como detalle a cerrar en ADR-020).
* CPU/CUDA ⇒ V-11 (input de ID HF); API Key ⇒ V-12.

### US-V11 — Input de ID de modelo HuggingFace

* Prompt de texto de una línea: «Ingrese ID del modelo embedder de HuggingFace
  (recomendado: ibm-granite/granite-embedding-311m-multilingual-r2)»; Aceptar/Cancelar (Cancelar ⇒
  menú; nota del dueño 2026-12-02). El ejemplo es **solo una sugerencia en el texto del prompt**:
  no preselecciona fila, no añade una entrada nueva al catálogo y el usuario sigue escribiendo el ID.
* El input se **sanea/valida contra las etiquetas de embedding** que fijó el dueño:
  `other=embeddings`, `text-embeddings-inference`, `text-embeddings`, `embedding`.
  **Límite declarado:** el filtro de etiquetas **no es una guarda de seguridad** — es requisito
  de UX; la validación funcional sigue con el gate `test-embed` (herencia H9, ADR-020 Accepted 2026-12-01).
* El catálogo **sugiere**, sin preseleccionar (D-012; enmienda del dueño 2026-12-02):
  `ibm-granite/granite-embedding-311m-multilingual-r2` — **modelo recomendado**, sentence-transformers
  estándar sin `custom_code`, 311 M params, 768 dims, multilingüe; SHA
  `44399559930365213510b1ee2eb15ded83374f0e`. Se recomienda como texto del prompt para evitar
  sorpresas de compatibilidad; el usuario sigue escribiendo el ID y el gate `test-embed` decide.
  `Qwen/Qwen3-Embedding-8B` — 7.567.295.488 params BF16 ⇒ ~15,1 GB en 4 shards; etiqueta
  `text-embeddings-inference`; 4096 dims ⇒ **re-index completo** al adoptarlo; **excede el
  prerequisito de RAM ≥ 8 GB (F1, nomenclatura histórica)** ⇒ badge ⛔/⚠️ según hardware
  (advertencia, nunca bloqueo —
  herencia D8.1/8.3).
* Tras aceptar, el flujo sigue por V-05 (confirmación) con estimación de requisitos por la API
  de HF (R-020); API sin respuesta ⇒ `sin dato`, sin fallar (herencia H9, solo estimación).
* **Antes de la confirmación** se muestra el **tamaño real de descarga** del modelo (bytes de
  `dry_run=True` filtrados por `allow_patterns`) y el **espacio libre necesario**, contando el
  staging de la operación (≈2×); si la sonda de metadatos falla, `unknown (offline)`. Nunca un
  valor inventado ni un modelo por defecto (enmienda 2026-12-04 de `spec-installer-wizard`).

### US-V12 — Input de API (OpenCode Go)

* Prompt de ID «de tu OpenAI API (e.g. qwen3-embedding-8b)» + prompt **secret** de una línea
  para la API Key del proveedor; Aceptar/Cancelar (Cancelar ⇒ menú).
* **Modo API = OpenCode Go** (R-021): endpoint `https://opencode.ai/inference/go/openai/v1/embeddings`,
  autenticación `Bearer $OPENCODE_API_KEY`; modelos `text-embedding-3-small`,
  `qwen3-embedding-8b`, `gemini-embedding-2`. El ejemplo `qwen3-embedding-8b` **es un ID de Go,
  no de HuggingFace** (aclaración del dueño 2026-12-01).
* La pantalla debe decir **dónde queda la clave para rotarla**: el aviso del pegado
  «tu secret estará guardado en [directorio de configuración]» se materializa en
  `.tepochcalli/tepochcalli.toml` (D-013), `api_key` en claro con permisos `600` y gitignored
  por fichero; la clave no viaja a logs ni al wire.
* Advertencia del pegado: «Solo se acepta modelos dedicados al embedding; si ocurre algún error
  en el procesado de documentos, cambia de modelo».

### US-V13 — Descarga del modelo en curso

* Vista de operación: barra **%** + velocidad + **ETA** + cronómetro desde `00:00` + spinner +
  logs; aviso de rollback por Esc (⇒ V-18).
* Descarga con `huggingface_hub` 1.33.0 en proceso hacia `.tepochcalli/models/`;
  **REQUISITO NUEVO 2026-12-01:** sin reanudación entre procesos (R-019) — corrige la premisa
  «caché HF reanudable» de beta.5 registrada en §8 (2026-11-27); el histórico no se reescribe.
* El % del total se calcula con `dry_run=True` sobre los ficheros reales del repo (R-018/R-020),
  **nunca** con el `size_mb` del preset.
* Cancelación (Esc/Ctrl+C) ⇒ V-18; si el proceso muere sin cancelación, la re-entrada vuelve a
  empezar la descarga desde cero (sin resume).
* **Etapas (Enmienda 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-13 pinta
  `C1 List models (badge update/install) → C2 Download model → C3 Write config` — C2 usa el CLI
  `hf download` al HEAD del id o al id nuevo, los modelos se **acumulan** (sin auto-GC, D-015);
  el re-index NO es del wizard (D-019, V-17 avisa «índice obsoleto hasta `index_refresh`»). El
  borrado pinta `D1 List models (badge delete) → D2 Delete model → D3 Clear config` en V-09.
  Cancelación ⇒ V-18 con compensación P2 (se purgan solo los parciales de esta corrida).

### US-V14 — Install · elección de modo del embedder

* Lista de «los ficheros que seran instalados en el vault» + bloque `💻 Hardware disponible:`
  (RAM, VRAM, CPU del host).
* Pregunta «¿Como deseas correr el modelo embedder?» con CPU / CUDA / API Key / Cancelar
  (→ menú); **sin default preseleccionado** (D-012); CUDA bloqueada con razón si la sonda no
  detecta GPU (herencia H9).
* El flujo no baja nada aún: CPU/CUDA ⇒ V-11 → V-05; API Key ⇒ V-12 → V-05.
* **Antes de la confirmación** muestra el **tamaño real de descarga** del modelo (bytes de
  `dry_run=True` filtrados por `allow_patterns`) y el **espacio libre necesario** con el staging
  (≈2×); si la sonda falla, `unknown (offline)` (enmienda 2026-12-04 de
  `spec-installer-wizard`).

### US-V15 — Instalación en curso

* Vista de operación (%, velocidad, ETA, cronómetro, spinner, logs) sobre la lista de
  ficheros/directorios instalados; aviso de rollback por Esc (⇒ V-18).
* Pre-flight de red antes del primer escrito y compensación por **staging atómico** (ADR-022;
  sin journal ni backup): R-offline-1..3
  (D-009) adaptados a consola — el progreso visible es texto secuencial, no repintado.
* Materializa el payload de la rueda (default embebido, §Enmienda 2026-12-01 de
  `spec-installer-wizard`) incluido `.tepochcalli/pyproject.toml` fuente de la versión
  instalada (D-007).
* **Etapas (Enmienda 2026-12-07, Accepted 2026-12-07 — ADR-023):** V-15 pinta
  `I1 Copy workspace → I2 Download model → I3 Write config → [V-19] → I4 Create venv →
  I5 Install dependencies` (labels UI en inglés; preflight/prereqs y destino = preámbulo sin
  numerar antes de V-05; el merge de `mcp.servers` vive en I1, que define `MODEL_DIR` antes de
  I2; el `uv` pineado es sub-paso de I4; gate `test-embed` + `index-meta.json` (con campo
  `revision`) + verificación estructural cierran I5). Cancelación en I4/I5 o «No» en V-19 ⇒ V-18
  **conservando el snapshot completo del modelo** (P2, excepción expresa a R-offline-3; solo se
  purgan parciales).

### US-V16 — Remove en curso

* Lista de «los ficheros/directorios seran eliminados de tu vault» y vista de operación con
  %, ETA, cronómetro, spinner y logs; Esc ⇒ V-18.
* Alcance canónico D-008: remueve `.opencode/`, `.tepochcalli/` y `opencode.json` — **no**
  `AGENTS.md`; nunca toca notas, PDFs ni `.obsidian/`.
* Nomenclatura: menú y subcomando `🔴 Remove`; `uninstall`/`desinstall` deprecados con aviso
  (§Reglas transversales).
* **Etapas (Enmienda 2026-12-07, Accepted 2026-12-07 — ADR-023, P6):** V-16 pinta
  `R1 List models (badge delete) → R2 Remove harness → R3 Remove models → R4 Remove runtime`.
  En Remove no hay restore: la promesa de V-18 se reescribe — la cancelación deja el staging y el
  menú ofrece `Finish removal` (P6, semántica honesta de V-18).

### US-V17 — Resumen final

* Lista de los ficheros/directorios «que fueron modificados» + «🎉 Realizaste el
  [Update/Install/Remove/Change Embedder] exitosamente 🎉» + «Gracias por usar Tepochcalli».
* Opciones `-> Salir` / `Ir al menú`; sin espera de tecla (herencia H11, sustituida por el
  cierre en 2026-12-01).
* Sustituye la «confirmación presionando cualquier tecla» de US-H11: la pantalla es un bloque
  final con selector.

### US-V18 — Rollback de cancelación

* Vista «⚠️ Rollback ⚠️» con la lista de ficheros/directorios «descartados del staging»,
  barra %, cronómetro, spinner y logs.
* **Aviso y salida forzada:** antes de `rollback_install` se imprime
  `install: no cierres la terminal durante la compensación (V-18)`; un segundo SIGINT/Esc permite
  la **salida forzada** (`register_conditional_shutdown(SIGINT, 130, …)`, `EXIT=130` demostrado).
  La salida forzada **puede dejar restos**: se disuade, no se impide (decisión del dueño
  2026-12-02).
* Objetivo **≤15 s** y verificación «sin restos» **solo para la compensación completada**
  (**630 ms medidos**; referencia beta.5: mediana 12.203 / 15.285 / 15.007 ms ⇒ **15,0 s**); si
  tarda más, **el log debe explicar por qué** durante la corrida.
* Aviso «⚠️ En caso de corrupción, restaura el vault con tu backup»; al terminar, retorno
  automático al menú principal (V-01…V-04 según estado).
* Integridad R-offline-3: descarta el staging atómico (ADR-022), sin restos, sin tocar el contenido
  del usuario.

### US-V19 — Puerta de dependencias (Accepted 2026-12-07)

* Lista las dependencias de `.tepochcalli/uv.lock` escaneando las entradas `[[package]]` (sin
  parser TOML nuevo; shortcut: tamaños por paquete omitidos — sin `HEAD` de red; se añaden cuando
  la spec Accepted los exija).
* «Sí» ⇒ continúa I4/I5 (Install) o U4/U5 (Update) y la vista de operación **reanuda** (V-15 o
  V-06) en la etapa que quedó en espera.
* «No» o Esc ⇒ V-18 con la excepción **P2**: conserva el snapshot `<slug>@<sha>` completo de esta
  corrida y purga solo los parciales, con el literal
  `Kept: embedding model <id>@<sha> — reused on next install`.
* Sin TTY (`--non-interactive`) ⇒ aceptación **implícita con WARN** en el log (P3).
* `--skip-model` **no** salta la puerta: el MCP necesita el venv para `rag_status`.
* Fuentes: [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md) §7 ·
  [spec-installer-wizard.md](../../specs/spec-installer-wizard.md) §Enmienda 2026-12-07 ·
  ADR-023/ADR-024 (**Accepted 2026-12-07**).

### US-V20 — Puerta opt-in del gate del embedder (Accepted 2026-12-10)

* Pantalla `🧪 Test Model Embedder 🧪` dentro de la vista de operación (V-15 en
  Install, V-13 en Change Embedder · cambiar modelo), justo antes del spawn del
  gate `embed-check`. Opciones `Saltar` (default, índice 0) / `Probar Modelo
  Embebido`; la duración anunciada sale del presupuesto real del gate
  (`TEPOCHCALLI_GATE_TIMEOUT_SECS`, 1800 s = 30 min por defecto).
* **Saltar no es fallo:** Install sigue con `dims: null` en el meta y la
  verificación estructural corre igual; Change aplica la config nueva sin
  verificar. En ambos flujos V-17 (o el panel de cierre) avisa «modelo sin
  verificar».
* Esc ⇒ cancelar hacia V-18 (rollback del lifecycle), nunca skip.
* Sin TTY (`--non-interactive`) ⇒ gate omitido siempre, con el hito de log
  `gate omitted: non-interactive`.
* Update **no** tiene V-20 (su gate ya se validó al instalar).

## Grafo de transiciones

Bloque `**Workflow**` del pegado del dueño 2026-12-01, reproducido literal (**histórico** — el
vigente es el de abajo, según vistas):

```text
**Workflow**
🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-17
🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-17
🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
```

**Workflow vigente (vistas 2026-12-07, actualizado 2026-12-10 con V-20)** — copiado literal de
[wizard-cli-vistas.md](wizard-cli-vistas.md) §Appflow (añade V-19 a Install y Update, y V-20 a
Install y Change Embedder · cambiar modelo):

```text
🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-20 -> V-15 -> V-17
🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-20 -> V-13 -> V-17
🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
```

Vistas derivadas (las notas por pantalla del mismo pegado): V-01…V-04 son el menú según estado;
el «No» de V-05 y los «Cancelar» de V-07…V-12 vuelven al menú; Esc/Ctrl+C en V-06/V-09/V-13/
V-15/V-16 lleva a V-18 y V-18 termina en el menú si compensa entero —un segundo SIGINT/Esc fuerza la salida con 130—; V-17 ofrece `Salir` o `Ir al menú`.
**V-19 (2026-12-07):** Esc/Ctrl+C o «No» ⇒ cancelar hacia V-18 (conserva el snapshot del modelo ya
descargado, P2); «Sí» reanuda V-15 (I4) o V-06 (U4). La arista V-07 → V-09 existe vía V-05.
**V-20 (2026-12-10):** dentro de V-15 (I5) o V-13 (C2); `Saltar` reanuda la operación sin gate
(aviso en V-17), `Probar Modelo Embebido` corre el gate, Esc ⇒ V-18.

```mermaid
graph TD
    MENU["Menú principal · V-01…V-04 según estado de versión"]
    V05["V-05 Confirmación"]
    V06["V-06 Update en curso"]
    V07["V-07 Change Embedder"]
    V08["V-08 Cambiar ejecución"]
    V09["V-09 Borrando modelo"]
    V10["V-10 Cambiar modelo"]
    V11["V-11 ID modelo HF"]
    V12["V-12 API Key"]
    V13["V-13 Descargando modelo"]
    V14["V-14 Install"]
    V15["V-15 Instalando"]
    V16["V-16 Remove en curso"]
    V19["V-19 Gestión de dependencias"]
    V20["V-20 Test Model Embedder (opt-in)"]
    V17["V-17 Resumen"]
    V18["V-18 Rollback con aviso y salida forzada"]

    MENU -->|"🔵 Install"| V14
    V14 -->|"CPU o CUDA"| V11
    V14 -->|"API Key"| V12
    V11 --> V05
    V12 --> V05
    V05 -->|"Sí · Install"| V15
    V15 --> V17
    MENU -->|"🟣 cambiar modelo"| V07
    V07 --> V10
    V10 -->|"CPU o CUDA"| V11
    V10 -->|"API Key"| V12
    V05 -->|"Sí · cambiar modelo"| V13
    V13 --> V17
    MENU -->|"🟣 borrar modelo"| V07
    V07 -->|"Sí en V-05 tras borrar"| V05
    V05 -->|"Sí · borrar"| V09
    V09 --> V17
    MENU -->|"🟣 cambiar ejecución"| V07
    V07 --> V08
    V08 --> V17
    MENU -->|"🟢 Update"| V05
    V05 -->|"Sí · Update"| V06
    V06 --> V17
    MENU -->|"🔴 Remove"| V05
    V05 -->|"Sí · Remove"| V16
    V16 --> V17
    V05 -->|"No"| MENU
    V06 -->|"Esc o Ctrl+C"| V18
    V09 -->|"Esc o Ctrl+C"| V18
    V13 -->|"Esc o Ctrl+C"| V18
    V15 -->|"Esc o Ctrl+C"| V18
    V16 -->|"Esc o Ctrl+C"| V18
    V15 -->|"Install · antes de I4"| V19
    V06 -->|"Update · antes de U4"| V19
    V19 -->|"Sí · I4-I5"| V15
    V19 -->|"Sí · U4-U5"| V06
    V19 -->|"No o Esc/Ctrl+C"| V18
    V15 -->|"Install · antes del gate I5"| V20
    V13 -->|"Change · tras descargar C2"| V20
    V20 -->|"Saltar o Probar · Install"| V15
    V20 -->|"Saltar o Probar · Change"| V13
    V20 -->|"Esc o Ctrl+C"| V18
    V18 -->|"completo"| MENU
    V17 -->|"Ir al menú"| MENU
```

*La arista `V-07 → V-05 (borrar)` refleja el orden del grafo del dueño (`V-07 -> V-05 -> V-09`):
la confirmación de borrado es la propia V-05.*

## Dependencias declaradas

* **Dependencias autorizadas por el dueño el 2026-12-01** (política de dependencias del repo —
  SPEC.md §Boundaries; ADR-019/ADR-020 **Accepted**): `indicatif` (barras/spinner de consola) y
  `huggingface_hub` 1.33.0, que pasa a uso directo del wizard (hoy es transitiva en el lock);
  `dialoguer 0.12` ya está declarada en `crates/tepochcalli/Cargo.toml` (interfaz primaria con
  D-011). Ninguna sigue «sujeta a visto bueno».
* **2026-12-07:** `tracing 0.1.44` + `tracing-subscriber 0.3.23` (+ `tracing-appender 0.2.5`)
  autorizadas por el dueño (D-018) para el log por niveles beta/release; `huggingface_hub` 1.33.0
  pasa a consumirse vía `uvx --from` (CLI `hf`), el extra `[cli]` **NO** existe (errata 2026-12-07).
* **En retiro:** `ratatui 0.30`/`crossterm 0.29` quedan sin uso en la interfaz con D-011; su
  remoción real del crate es parte de ADR-019 (Accepted 2026-12-01). **Cerrado 2026-12-01:** borrado
  físico en **S7**, release target **`0.1.0-beta.7`** (`docs/BACKLOG.md` §8, fila del 2026-12-01);
  si la fase cruza betas, el commit de retiro nombra la versión real.
* **Formalización (Accepted 2026-12-01):** ADR-019 (interfaz consola), ADR-020
  (catálogo sin default + descarga), ADR-021 (config en la raíz del runtime) en `docs/adr/`;
  enmiendas **Accepted 2026-12-01** de `spec-installer-wizard`, `spec-embeddings`, `spec-vault-structure` y
  `spec-mcp-server` (redacción en curso por otro agente el 2026-12-01).
* **Sobreviven del flujo destino:** canal `uvx` (D-005; comandos de V-04), versión canónica por
  `.tepochcalli/pyproject.toml` (D-007), alcance Update/Remove (D-008), resiliencia offline
  R-offline-1..4 (D-009/ADR-016) adaptada a Esc/Ctrl+C, gate `test-embed` y detección de
  hardware con badges (US-H9), pie de contacto (US-H5 → R-017), cierre sin espera de tecla
  (US-H11 → US-V17).
* **Organización del código:** el anexo R-016 de [decisiones.md](decisiones.md) queda
  materializado como requisito con los nombres reales `cli/`, `application/`, `domain/`,
  `adapters/` (verificados en `crates/tepochcalli/src/`); V-01…V-04 viven como estados de un
  mismo menú en `application/` con render en `adapters/`.
* **Fuentes nuevas:** R-018…R-022 en [referencias.md](referencias.md) (huggingface_hub 1.33.0,
  PR de no-resume, API viva de HF, docs de OpenCode Go; guía dev-solve **descartada**).

## Apéndice — instantánea del dueño 2026-12-01

Era el pegado original del dueño (pantallas V-01…V-18 + bloque `**Workflow**`, 495 líneas),
conservado íntegro y byte a byte en un fichero aparte. **ELIMINADA 2026-12-07** por orden del
dueño (Q7); la norma visual es [wizard-cli-vistas.md](wizard-cli-vistas.md).
