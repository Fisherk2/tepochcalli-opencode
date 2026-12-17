# Spec: Estructura del vault y aislamiento del runtime

* **Status:** Approved; Amended 2026-11-02 (Phase 3.5; ADR-010 Accepted 2026-11-03) — `00-resources/` pasa de «única raíz indexable» a **valor por omisión del índice** · **Enmendada 2026-11-13** — el canónico de la carpeta de entrada pasa a `00-resources/` (minúsculas) en las tres capas (ver §Enmienda 2026-11-13) · **Enmienda 2026-12-01 (Accepted 2026-12-01) — `tepochcalli.toml` en la raíz del runtime** (§Enmienda 2026-12-01) · **Enmienda 2026-12-02 (Accepted) — config vieja sin aviso** (§Enmienda 2026-12-02) · **Enmienda 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR`, staging y backup de Update** (§Enmienda 2026-12-07) · **Enmienda beta.17 — congelamiento de contrato 2026-12-14** (§Enmienda beta.17 — congelamiento de contrato).
* **Date:** 2026-10-21
* **Author:** Arquitecto (entrevista /spec)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** docs/BACKLOG.md (convención de carpetas, flujo de datos), ADR-002 (db embebida), ADR-004 (venv local), ADR-010 (índice multi-raíz y cita vault-relativa), specs/spec-rag-engine.md, specs/spec-installer-wizard.md, specs/spec-agent-workflow.md (mapa comandos→bandejas D9.2); capa **D9** (zonas de propiedad) confirmada por el usuario vía question tool el 2026-10-21 — sin ADR nuevo, por decisión explícita del usuario (spec-only)

## Summary

Define la organización canónica del vault distribuible: carpetas numeradas de primer nivel visibles para Obsidian, directorios ocultos con prefijo punto (`.opencode/` para el harness, `.tepochcalli/` como runtime engine-neutral del RAG), y las reglas de no-interferencia que mantienen a Obsidian "sin percibir" al sistema. `00-resources/` es la **carpeta de entrada del usuario** y el **valor por omisión de `INDEXER_DIR`** (las raíces que el harness declara), con anidamiento libre; cualquier otro directorio del vault puede indexarse pidiéndolo en la llamada o declarándolo en esa env (ADR-010).

## Problem / Motivation

Un vault de Obsidian es una carpeta que el usuario edita visualmente, sincroniza por git/nube y abre con plugins. Si los artefactos del motor (índices, entorno Python, servidor MCP) aparecen en la vista de archivos o bloquean escrituras, el producto destruye la herramienta que pretende mejorar.

> Como investigador, quiero instalar capacidad RAG en mi vault sin que Obsidian muestre basura del sistema, sin plugins invasivos y sin romper mi sincronización por git.

## Goals and Non-Goals

### Goals

* Convención de carpetas numeradas clara y soportada por el scaffold existente (`obsidian-workspace/`).
* Layout completo de `.tepochcalli/` (D2) documentado y con estrategia gitignore.
* Reglas de no-interferencia observables (criterio 1) y testeables.
* `00-resources/` con subdirección libre, recursiva y **default de `INDEXER_DIR`** (raíz por
  omisión del índice); cualquier directorio del vault indexable cuando la llamada lo pide o la env
  lo declara (ADR-010).

### Non-Goals

* Gestionar el contenido de `.obsidian/` (propiedad del usuario; nunca se toca).
* Indexar **por omisión** las bandejas del agente (`01-tasks/`…`05-outputs/`) o la biblioteca personal:
  no es el caso normal; sí son indexables si el usuario pasa la raíz explícitamente (ADR-010 §7, D9.1).
* Redefinir los agentes/comandos del harness (spec-agent-workflow los documenta; no se modifican).

## Proposed Solution

Tres zonas de propiedad + una zona administrativa (D9.1, decisión confirmada del usuario 2026-10-21; alcance del índice replanteado por ADR-010):

* **Entrada del usuario** — `00-resources/`: la carpeta donde el usuario deposita material nuevo y el **destino por omisión de `add_source`**; es también la **raíz por omisión del índice**. El agente escribe ahí solo vía `add_source` bajo petición explícita del usuario (regla existente, intacta).
* **Bandejas del agente** (`01-…-05-…`): espacio de trabajo del agent workflow — bandejas de salida de los 9 comandos (mapa en specs/spec-agent-workflow.md §Mapa de comandos→bandejas). Semántica de caché: el usuario puede LEER, EXTRAER (copiar/mover hacia sus propias carpetas) y BORRAR (seguro: es regenerable); NO debe depositar archivos nuevos ni editar en sitio (no-contaminación: archivos sueltos rompen las convenciones del agent workflow).
* **Biblioteca personal** (`10+`/`20+`/`30+`, carpetas creadas por el usuario): organización personal de los resultados extraídos; no indexada por omisión. Si el usuario quiere consultarla, pasa su ruta como raíz (ADR-010) — ya no hace falta copiar el material a `00-resources/`.
* **Zona de runtime** (prefijo punto: `.tepochcalli/`, `.opencode/`, `.obsidian/`): la administran el wizard y el propio sistema; ignorada por Obsidian por convención de carpetas ocultas y excluida de git por artefactos regenerables. **Nunca se indexa**: la exclusión `**/.*` poda el subárbol entero (ver §Raíces del índice).

## Detailed Design

### Árbol canónico del vault distribuible

```text
<mivault>/                          # raíz del vault (usuario)
├── 00-resources/                   # ENTRADA del usuario: raíz POR OMISIÓN del índice (anidamiento libre)
│   └── ...                         #   p.ej. lit-pediatría/, datasets/, papers/*.pdf
├── 01-tasks/                       # bandeja del agente — Nezahualcóyotl (/rubric, /synthesize) — no indexada por omisión
│   └── research/                   #   sub-bandeja de Pochteca (única escritura suya permitida, D9.3)
├── 02-drafts/                      # bandeja del agente — Tlacuilo (/draft, /update) — no indexada por omisión
├── 03-citations/                   # bandeja del agente — Chilam (/cite) — no indexada por omisión
├── 04-review/                      # bandeja del agente — Chilam (/validate, /review) — NUEVA (D9.2)
├── 05-outputs/                     # bandeja del agente — Tlacuilo (/transform) — NUEVA (D9.2)
├── 10-*/ 20-*/ 30-*/               # biblioteca personal (carpetas del usuario; no indexadas por omisión)
├── .obsidian/                      # configuración Obsidian — intocable; NUNCA indexada (poda `**/.*`)
├── .opencode/                      # harness: agents/, commands/, skills/ (existente); nunca indexado
├── .tepochcalli/                   # runtime RAG (D2); nunca indexado — ver siguiente sección
├── .tepochcalli-staging/           # árbol transitorio del staging atómico (ADR-022) — solo vive durante una escritura
├── .tepochcalli-backup-<UTC>/      # Update (U1): copia de tepochcalli.toml + opencode.json (ADR-024, Accepted 2026-12-07)
├── AGENTS.md                       # system prompt del vault (regla MCP-first)
└── opencode.json                   # configuración OpenCode V2 (mcp.servers)
```

Nota de convención: el nombre canónico de la carpeta de entrada —y raíz por omisión del índice— es `00-resources/` (minúsculas; enmienda 2026-11-13). Hasta esa fecha el canónico de las specs era `00-Resources/` mientras el scaffold del repo ya era `00-resources/`, así que el wizard creaba una carpeta, el índice apuntaba a otra y en un FS sensible a mayúsculas el material depositado donde el placeholder dice **no se indexaba** (mismo patrón que TD-8 con `01-Tasks/`); se resolvió en la dirección de las minúsculas. Además, el scaffold TAMPOCO contiene `04-review/` ni `05-outputs/` (bandejas nuevas de D9.2): **Action Item para /plan (Phase 5, ejecución)** — crear ambas carpetas en el template con sus dueños de la tabla §Mapa de propiedad.

### Mapa de propiedad y acciones permitidas (D9.1)

| Carpeta | Dueño | Usuario puede | Agente puede |
| --- | --- | --- | --- |
| `00-resources/` | usuario (entrada; raíz por omisión del índice) | leer · extraer · borrar · **depositar** · editar (anidamiento libre) | leer (vía `search` preferente); escribir SOLO por `add_source` o por las tools del conversor, con petición explícita |
| `01-tasks/` · `02-drafts/` · `03-citations/` · `04-review/` · `05-outputs/` (bandejas del agente) | agente por comando (mapa D9.2 en specs/spec-agent-workflow.md) | leer · extraer · **borrar** (semántica de caché: regenerable) — NO depositar ni editar en sitio | escribir únicamente en su bandeja asignada; advertir ante archivos ajenos (no-contaminación) |
| `10+`/`20+`/`30+` (biblioteca personal) | usuario | todo: leer · extraer · borrar · depositar · editar | solo lectura si el usuario lo pide; NUNCA escribe ahí (indexable solo si el usuario la pide) |
| `.obsidian/` · `.opencode/` · `.tepochcalli/` (zona de runtime) | Obsidian / harness / wizard | no tocar (fuera del flujo diario) | `.tepochcalli/` solo el wizard; los agentes jamás (regla 4 de spec-agent-workflow) |

### Layout de `.tepochcalli/` (D2)

```text
<vault>/.tepochcalli/         # runtime RAG — nombre engine-neutral, sobrevive a migraciones de motor
├── flow/                      # definición del pipeline CocoIndex + config del engine — código fuente (el estado derivado vive en db/cocoindex/, D14)
├── mcp/                       # fuente del servidor tepochcalli-rag (paquete tepochcalli_mcp)
├── db/                        # LanceDB embebido (tepochcalli.lance, tabla chunks) — ADR-002
├── models/                    # default de MODEL_DIR (Enmienda 2026-12-07): cache de modelos — acumulación <slug>@<sha>/ sin auto-GC, cada snapshot con su bookkeeping .cache/huggingface/
├── venv/                      # entorno Python aislado creado por uv — ADR-004
├── bin/                       # entrada `uv`: symlink Unix al ejecutable del state dir del SO — ADR-004/017
├── tepochcalli.toml           # proveedor/modelo embeddings, chunk sizes y claves de embedders
│                              #   externos — NUNCA se commitea (gitignore por fichero, 600)
└── pyproject.toml             # deps pineadas: cocoindex[lancedb,sentence-transformers],
                               #   markitdown[docx,pptx,xlsx,xls,pdf] (+ uv.lock) — ADR-011
```

Nota ADR-017 (2026-11-24): el ejecutable real `uv` se descarga, se verifica con SHA-256 y se
ejecuta desde `state_dir()` (`$XDG_STATE_HOME/tepochcalli` / `$HOME/.local/state/tepochcalli`),
fuera del vault; `bin/uv` es un symlink en Unix (en Windows se conserva la copia `.exe`). La ruta
pública y el venv no cambian: ADR-004 sigue vigente, solo se refina su ubicación física.

### Estrategia gitignore

| Ruta | ¿Commit? | Razón |
| --- | --- | --- |
| `.tepochcalli/venv/`, `bin/`, `db/`, `models/` | ❌ | Artefactos regenerables, pesados, platform-dependent |
| `.tepochcalli-staging*/`, `.tepochcalli-backup-*/` (raíz del vault) | ❌ | Árboles transitorios (ADR-022 / ADR-024): el backup copia el TOML con `api_key` — ignorable obligatorio |
| `.tepochcalli/tepochcalli.toml` | ❌ | Puede contener claves API — nunca al repo ni al vault privado compartido (docs/SECURITY.md) |
| `.tepochcalli/flow/`, `mcp/`, `pyproject.toml`, `uv.lock` | ✅ | Son **código fuente** versionado: el vault distribuido los instala; auditable |
| `00-resources/` | ✅ (usuario decide) | Contenido del investigador; el .gitignore template no lo fuerza |
| `.obsidian/` | ⚠️ | Costumbre del usuario; el wizard no opina |

El template de `.gitignore` del vault distribuido marca: `.tepochcalli/venv/`, `.tepochcalli/bin/`, `.tepochcalli/db/`, `.tepochcalli/models/`, `.tepochcalli/tepochcalli.toml` (por fichero; el `.example` sí viaja). Desde la §Enmienda 2026-12-07 también `.tepochcalli-staging*/` y `.tepochcalli-backup-*/`: **tarea de implementación declarada del payload** (el `.gitignore` de `obsidian-workspace/` aún no las porta; no se ejecuta en esta ola documental). Update añade esas 2 líneas a vaults viejos solo si faltan (excepción de merge, P5 en docs/backlog/wizard-etapas-instalacion.md §7).

### Reglas de no-interferencia con Obsidian (criterio 1)

1. **Todo el runtime bajo punto-prefijo**: Obsidian no lista carpetas `.*` en su explorador.
2. **Sin plugins ni JS en `.obsidian/`**: cero escritura en la config de Obsidian.
3. **Sin procesos residentes**: ni daemon, ni cron, ni watch de filesystem persistente; la detección de delta ocurre cuando OpenCode invoca `index_refresh()`/`add_source` (modelado en spec-rag-engine).
4. **Sin puertos escuchados** (ADR-002/005): verificable en tests con `ss -ltn` antes/después.
5. **Escrituras atómicas dentro de `.tepochcalli/`**: el motor nunca escribe en el vault indexado (solo `add_source` y las tools del conversor escriben en `00-resources/`, explícitamente por petición del usuario y dentro de la convención).
6. **Compatibilidad de sync**: los artefactos ignorados por git no generan diffs de sincronización ruidosos.
7. **Bandejas = espacio de trabajo del agente (no-contaminación)**: que el usuario deposite archivos dentro de las bandejas 01-05 NO es una configuración soportada (D9.1) — el agente asume las bandejas como suyas y debe ADVERTIR si encuentra archivos ajenos (podrían consumirse por error en el pipeline; regla replicada en spec-agent-workflow §AGENTS del vault). El usuario interactúa con las bandejas solo leyendo, extrayendo o borrando.

### `00-resources/`: anidamiento libre + autodetección

* El usuario crea cualquier subárbol (`papers/2026/`, `datasets/raw/*.csv`); el source `localfs` del flow recurre y aplica la whitelist de 8 extensiones (spec-rag-engine §Fuentes) — no existe una lista de "rutas conocidas" que haya que mantener.
* El wizard deja placeholders de muestra (1 Markdown + 1 PDF) para el golden-vault test (SPEC.md §Testing).
* Subcarpetas punto (`00-resources/.privado/`) quedan excluidas — regla consistente con no-interferencia.
* Es la raíz **por omisión**, no la única: ver la sección siguiente.

### Raíces del índice: el conjunto declarado en `INDEXER_DIR` (D32, ADR-010)

* **(a) Convención + default.** `00-resources/` es donde el usuario deja material nuevo y donde `add_source` escribe por defecto. Es también el **valor por omisión de `INDEXER_DIR`** — la variable de entorno del harness (`opencode.json` → `environment`) que declara el conjunto de raíces de `index_refresh()` (`roots == ["00-resources"]` cuando no se declara otra cosa): compatibilidad con los agentes y prompts ya escritos. El usuario puede declarar otras raíces (`"00-resources,03-citations"`, multi-valor por comas) sin editar el toml ni re-ejecutar el wizard (ADR-010 §4.1, enmendado 2026-11-03).
* **(b) Cualquier directorio indexable, solo por configuración.** El conjunto lo declara el usuario en `INDEXER_DIR`: el MCP **no puede añadir ni quitar raíces** — el argumento `directories` se retiró el 2026-11-03 y **no tiene efecto**: el SDK valida por firma y descarta las claves desconocidas, así que la tool indexa el conjunto configurado (no es un error, es la garantía de que el wire no cambia el conjunto), porque una pasada declara el estado completo del índice y un subconjunto purgaría las demás raíces (ADR-010 §4.1 rev. 2). Tampoco hay `index.roots` en `tepochcalli.toml` ni paso por el wizard. Cada raíz la valida el borde MCP (dentro del vault, existe, directorio o fichero soportado) y la cita resultante es **vault-relativa** (`materiales/a.pdf`, `00-resources/nota.md`) para que dos raíces homónimas no colisionen (D41).
* **(c) Los directorios con prefijo punto nunca se indexan.** No es una lista nueva: la exclusión `**/.*` (más `**/.git/**`) hace que el conector **pode el subárbol** antes de descender (`is_dir_included` antes de encolar) ⇒ indexar la raíz del vault no recorre `.tepochcalli/venv/`, `.obsidian/` ni `.trash/` (ADR-010 §4.9).
* **(d) Anidamiento libre y recursivo.** Dentro de una raíz no hay límite de profundidad ni de niveles; una raíz puede ser además un **fichero suelto**.
* **(e) Fail-fast atómico.** El conjunto completo se valida **antes** de caminar ninguna raíz: si una falla, no se indexa ninguna y el error nombra la raíz mala; un índice parcial que nadie pidió es peor que un reintento (ADR-010 §4.1).
* **(f) `MODEL_DIR` nunca es raíz indexable** (§Enmienda 2026-12-07). Por default vive bajo `.tepochcalli/` (poda de la regla (c)); si el usuario lo declara absoluto dentro del vault pero fuera del runtime, sigue sin indexarse: los pesos y el bookkeeping son **datos del engine**, no material de cita — no entran en la whitelist de 8 extensiones y no deben pedirse en `INDEXER_DIR` (contrato de la variable en spec-mcp-server §Carga de configuración).
* **Relación con D9.1 (sin contradicción).** D9.1 decía «solo `00-resources/` es indexable»; esa convención se **replantea**: la responsabilidad pasa del nivel de la carpeta al **conjunto declarado en `INDEXER_DIR`**. `00-resources/` sigue siendo el default y el destino de `add_source` (que exige tenerla declarada); las bandejas `01-…05-…` siguen siendo bandejas del agente (indexables si el usuario lo declara, no es el caso normal), y la biblioteca personal deja de exigir copiar el material a `00-resources/` para consultarlo.

## Alternatives Considered

* **Runtime en `~/Library/Application Support/` (fuera del vault):** *rechazado:* rompe portabilidad "vault = todo" y el aislamiento multi-vault; además D2 decidió `.tepochcalli/`.
* **Carpeta visible `_tepochcalli/`:** *rechazado:* ensucia la vista de Obsidian y contradice el criterio 1.
* **Nombre del directorio por motor (`.cocoindex/`):** *rechazado en D2:* engine-neutral `.tepochcalli/` permite migrar motor (ADR-001 revisit) sin reestructurar el vault.

## Trade-offs

* ✅ **Pros:** Un solo lugar para todo el runtime; borrable sin daño; invisible para Obsidian.
* ⚠️ **Cons:** El vault pesa GB extra (venv+modelos — presupuestado en TRD); usuarios que copian el vault entre SO distintos deben re-ejecutar el wizard (venv no portable, ADR-004). El índice puede mezclar carpetas de distinta naturaleza: la responsabilidad de elegir bien las raíces pasa al agente (ADR-010 §6).
* ⚖️ **Neutral:** Aparece una distinción conceptual "zona de usuario / zona de runtime" que documentarse en el AGENTS.md del vault.

## Testing Strategy

* Test de criterio 1: abrir vault con `00-resources` populado + motor corriendo refresh; assert: `.obsidian/` byte-idéntico, 0 procesos escuchando puertos nuevos, 0 archivos `.`-prefijados listados en la API de workspace de Obsidian.
* Test de anidamiento: fixture con 3 niveles arbitrarios de subcarpetas → todos los elegibles indexados, todos los excluidos ausentes.
* Test multi-raíz: con `INDEXER_DIR="materiales,documentos"`, `index_refresh()` indexa ambos con
  `source_path` vault-relativo; una raíz que es el vault **no** produce filas bajo
  `.tepochcalli/`, `.obsidian/` ni `.trash/` (la exclusión poda el subárbol); pasar `directories`
  ⇒ se indexa el conjunto configurado, **sin error** (el SDK descarta la clave desconocida).
* Test de idempotencia de instalación (wizard): dos corridas → sin duplicados ni diffs de gitignore.

## Security Considerations

* `config/` gitignored: única justificación técnica de por qué las claves pueden vivir en el vault local; documentado también en docs/SECURITY.md.
* No se commit-ea `db/`: evitar filtración de contenido indexado al compartir el vault.

## Rollback / Monitoring

* Desinstalación = borrar `.tepochcalli/` completo (el vault queda en estado pre-instalación; ver spec-installer-wizard §rollback del wizard).
* Integridad: `index_refresh` reporta `skipped` por archivos ilegibles (>100MB, corruptos) — señal temprana de desorden en el material indexado.

## Open Questions

* Decisión de alias de caso de la carpeta de entrada — **resuelta 2026-11-13** en la dirección de las minúsculas (ver §Enmienda 2026-11-13 y Nota de convención).

## References

* docs/BACKLOG.md — sección organización del vault
* ADR-002 (db), ADR-004 (venv), ADR-010 (multi-raíz y cita vault-relativa), specs/spec-rag-engine.md (source rules), specs/spec-installer-wizard.md (payload)

## Enmienda 2026-11-13 — canónico `00-resources/` (minúsculas)

Decisión del dueño (2026-11-13): el nombre canónico de la carpeta de entrada del usuario pasa a
**`00-resources/`** en las tres capas que lo nombran. Motivo: la divergencia wizard↔índice es
invisible en macOS/Windows (FS case-insensitive) y **silenciosa** en Linux — el wizard creaba
`00-Resources/` con sus 2 placeholders (D22) mientras el payload declaraba
`INDEXER_DIR="00-resources"`, así que el material que el usuario escribía en la carpeta
anunciada **no se indexaba** (medido y publicado en
[acceptance/no-interference](../docs/acceptance/no-interference.md) §7). Es el hermano de
**TD-8** (`01-Tasks/` → `01-tasks/`), resuelto en la misma dirección.

* **D9.1 (canónico en minúsculas):** `00-resources/` — entrada del usuario, raíz por omisión
  del índice y destino de `add_source`. El histórico de esta spec queda como **superseded**.
* **Capa flow:** `citation.RESOURCES_DIR = "00-resources"` (y con él
  `config.DEFAULT_INDEXER_ROOTS` y el fallback de `INDEXER_DIR`).
* **Capa payload:** `INDEXER_DIR = "00-resources"` (ya lo era; sin cambios).
* **Capa wizard:** `installer.rs: pub const RESOURCES_DIR = "00-resources"` — la carpeta
  materializada y el texto que la anuncia son el mismo literal.
* **Guarda cross-capa:** `tests/unit/test_resources_dir_canonical.py` compara los tres literales
  y cae si una capa se separa; un test que solo mirase una capa no vería esta clase de bug.
* **Alcance del cambio:** el nombre de la carpeta, no el contrato: `add_source` sigue exigiendo
  la raíz declarada en `INDEXER_DIR` y `search` sigue devolviendo `source_path` vault-relativo.

## Enmienda 2026-12-01 — `tepochcalli.toml` en la raíz de `.tepochcalli/` (ADR-021)

**Status: Accepted 2026-12-01** — decisión del dueño D-013 (docs/backlog/decisiones.md §4)
formalizada en [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md); **el FTR lo concedió el
dueño el 2026-12-01**. Decisión nueva, no refrito: las cuatro capas del layout siguen siendo las
de D2; cambia **una ruta** y con ella la estrategia de gitignore. No toca `00-resources/`, las
bandejas, `INDEXER_DIR` ni las reglas de no-interferencia 1-7.

### Qué cambia respecto del texto vigente

| Ancla reemplazada (esta spec) | Antes | Ahora |
| --- | --- | --- |
| §Layout de `.tepochcalli/` (D2), fila `config/` (`:89-93`) | `config/` — `tepochcalli.toml` dentro | el fichero vive en la **raíz** del runtime: `.tepochcalli/tepochcalli.toml`; **`config/` desaparece del layout** |
| §Estrategia gitignore, fila `.tepochcalli/config/` (`:105`) y frase del template (`:110`) | ignores el **directorio** | ignore **por fichero**: `.tepochcalli/tepochcalli.toml` (raíz `.gitignore:221-225` y payload `obsidian-workspace/.gitignore:22-26`) |
| §Mapa de propiedad (D9.1), fila zona de runtime (`:77`) | `.tepochcalli/` solo el wizard | igual, **más** el usuario: la config es editable por él (motivo de D-013); los agentes siguen sin escribir ahí |
| §Security Considerations, primera bala (`:162`) | «`config/` gitignored: única justificación técnica» | la justificación es **por fichero**; `api_key` en claro exige permisos `600` y **regla global `deny`** hacia los agentes (específica en spec-payload-permissions, fuera de este lote); el fichero registra además la concesión `trust_remote_code` ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.4), que el `deny` también cubre |

### Criterios de aceptación medibles

* Dos `install` sucesivas (y una re-entrada `config embedder`) no crean ni dejan `.tepochcalli/config/`
  vacío en el vault.
* **Sin migrador** (decisión del dueño 2026-12-01, [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md)
  §4.3): un fixture con solo `.tepochcalli/config/tepochcalli.toml` produce aviso tipado que nombra ambas
  rutas y pide `uvx tepochcalli config embedder`; **cero escrituras**, cero borrados, el fichero viejo queda
  byte-idéntico y no aparece `.tepochcalli/tepochcalli.toml`.
* `git check-ignore -v <vault>/.tepochcalli/tepochcalli.toml` responde con la regla **de fichero** en
  las dos capas; ningún `.gitignore` sigue nombrando `.tepochcalli/config/`.
* El fichero real sale del staging de la rueda (`git ls-files -z -- obsidian-workspace`, `Justfile:416`)
  y `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` **sigue dentro** — verificador en los dos
  sentidos ([ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §4.1 a).
* Remove **borra directo, sin copia previa** ([ADR-022](../docs/adr/adr-022-instalacion-staging-atomico.md),
  Accepted 2026-12-04): renombra las entradas gestionadas a `.tepochcalli-staging/` y lo elimina; la
  `api_key` de `.tepochcalli/tepochcalli.toml` se va con la config (el aviso de V-05 recomienda al
  usuario su propio backup).

### Tabla de impacto (inventario anterior → destino)

| ruta:línea | qué hace hoy | destino con esta enmienda |
| --- | --- | --- |
| `specs/spec-vault-structure.md:89-93` | árbol D2 con `config/` | fila `tepochcalli.toml` en la raíz; sin `config/` |
| `specs/spec-vault-structure.md:105,110` | gitignore de directorio | gitignore por fichero |
| `specs/spec-vault-structure.md:162` | `config/` como justificación de claves | fichero + `600` + `deny` |
| `obsidian-workspace/.gitignore:22-26` | `.tepochcalli/config/` | `.tepochcalli/tepochcalli.toml` |
| `.gitignore:221-225` | ídem en la raíz del repo | ídem por fichero |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42` | `CONFIG_RELPATH` con `config/` | literal nuevo (única definición cross-capa) |
| `crates/tepochcalli/src/application/embedder_config.rs:16,78,95` | únicos creadores de `config/` | `CONFIG_DIR` muere; `write_config`/`config_path` a la raíz |

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — decisión del dueño en C4.5 (`CHANGELOG.md`). Prevalece sobre
el criterio «produce aviso tipado» de la §Enmienda 2026-12-01, que se conserva como historial.

* **Config vieja: sin aviso**, porque **no hay versión estable publicada**. No existe migración ni
  `tepochcalli config --migrate`; la ruta vieja no se mueve, no se borra y no se copia.
* La ruta canónica sigue siendo `.tepochcalli/tepochcalli.toml` (raíz del runtime, `600`, gitignore
  por fichero); el fichero registra las concesiones `trust_remote_code` por `id`+SHA
  ([ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §Preguntas abiertas).

## Enmienda 2026-12-07 — `MODEL_DIR`, staging y backup de Update en la raíz (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (FTR del dueño concedido el 2026-12-07) — D-015/D-017 (docs/backlog/wizard-etapas-instalacion.md §6) y
resolución P5 (§7), formalizadas en [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) y
[ADR-024](../docs/adr/adr-024-update-backup-merge.md). El layout D2 y las reglas de
no-interferencia 1-7 siguen intactos; cambian la lectura de `models/` y **los árboles
transitorios de la raíz**, ya documentados en §Árbol canónico y §Estrategia gitignore.

* `models/` pasa a ser el **default** de `MODEL_DIR` (`opencode.json` → `environment`,
  spec-mcp-server §Carga de configuración): acumulación `<slug>@<sha>/` sin auto-GC y
  bookkeeping `.cache/huggingface/` dentro de cada snapshot (spec-embeddings §Cache de modelos).
* Dos árboles transitorios nuevos en la raíz: `.tepochcalli-staging*/` (staging atómico,
  ADR-022; puede quedar más de uno entre corridas) y `.tepochcalli-backup-<UTC>/` (U1 de
  Update, ADR-024: `tepochcalli.toml` + `opencode.json`).
* Las 2 entradas del template de `obsidian-workspace/.gitignore` y la regla `edit` deny
  `*.tepochcalli-staging*` del payload son **tareas de implementación declaradas** (P5):
  el payload está fuera del alcance de esta ola documental.
* `MODEL_DIR` nunca es raíz indexable (§Raíces del índice, regla (f)).

### Criterios de aceptación (2026-12-07)

* Install + Update + Remove en fixture: `git status` del vault termina limpio — ni staging ni
  backup quedan trackeados; tras Update existe `.tepochcalli-backup-<UTC>/` con los dos ficheros.
* `INDEXER_DIR` apuntando a un `MODEL_DIR` fuera de `.tepochcalli/`: cero filas de pesos o
  bookkeeping en el índice (regla (f) + whitelist de 8).

## Enmienda beta.17 — congelamiento de contrato

**Status: congelamiento 2026-12-14** — decisión del dueño del 2026-12-14 (informe
[../docs/diagnosis/beta16-field-report.md](../docs/diagnosis/beta16-field-report.md) §1-R4/R5/§6-F4.1).
Añade **un solo** directorio al layout D2, sin tocar el resto: el log persistente del MCP.

* **Layout:** `.tepochcalli/logs/` dentro del runtime, con el fichero `tepochcalli-rag.log` del
  server `tepochcalli-rag` (traceback del guard, trazas de progreso y la línea obligatoria de
  terminación de conversión de [spec-markitdown](spec-markitdown.md) §Enmienda beta.17). Vive bajo
  el prefijo punto ⇒ nunca indexado (regla (c) de §Raíces del índice) y nunca visible para el
  flujo diario de Obsidian.
* **Rotación simple por tamaño (números congelados):** 5 MB por fichero, **3 copias rotadas**
  (`.1`, `.2`, `.3`) ⇒ 20 MB máximo por vault. Sin compresión ni retención por fecha: el log es
  diagnóstico de la sesión, no un archivo.
* **Gitignore por directorio de runtime:** `.tepochcalli/logs/` entra en la estrategia gitignore
  como artefacto regenerable (misma fila que `venv/`, `db/`, `models/`); añadirlo al template de
  `obsidian-workspace/.gitignore` es **tarea de implementación declarada del payload**, no de esta
  ola documental (mismo patrón que la nota de §Estrategia gitignore sobre staging/backup).
* **Fuera del backup de Update:** [ADR-024](../docs/adr/adr-024-update-backup-merge.md) copia solo
  `tepochcalli.toml` + `opencode.json` a `.tepochcalli-backup-<UTC>/`; los logs **no** se copian
  (son regenerables por definición y pueden contener trazas de trabajo, no config).
* **Redacción de secretos (deber):** ninguna clave API ni valor de `api_key`/`{env:VAR}` aparece
  en el log; las causas y líneas de error se scrubean antes de escribir (misma obligación que
  `details.cause` en [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.17).
* `stderr` se mantiene tal cual (trazas de progreso y errores siguen yendo allí, además del
  fichero); `stdout` sigue siendo exclusivo JSON-RPC.

### Criterios de aceptación de esta congelación

* Tras un fallo forzado del MCP, `.tepochcalli/logs/tepochcalli-rag.log` existe, contiene el
  traceback/motivo y **no** contiene la clave configurada; el directorio está gitignored y fuera
  de todo backup de Update.
