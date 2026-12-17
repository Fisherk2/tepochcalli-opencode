# Spec: Estratégia de embeddings (sin default, cache y proveedores)

* **Status:** Approved 2026-10-23 (FTR Phase 0→1, docs/WORKFLOW.md §4) · **Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)** (§Enmienda 2026-11-18) · **Enmienda 2026-12-01 — catálogo sin default y descarga agnóstica (Accepted 2026-12-01)** (§Enmienda 2026-12-01) · **Enmienda 2026-12-02 (Accepted) — ID del usuario y concesiones por `id`+SHA** (§Enmienda 2026-12-02) · **Enmienda 2026-12-02 C5.5 (Accepted) — sin fallback de modelo** (§Enmienda 2026-12-02) · **Enmienda 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR`, acumulación y descarga CLI** (§Enmienda 2026-12-07) · **Enmienda 2026-12-11 (documental, sin cambio de contrato): prosa duplicada de ADR-020/027/028 contraída a punteros** · **Enmienda beta.17 — congelamiento de contrato 2026-12-14** (§Enmienda beta.17 — congelamiento de contrato) · **Enmienda beta.20 — refresco de pins, condicionada a ADR-029 Accepted** (§Enmienda beta.20 — refresco de pins)
* **Date:** 2026-10-23 (original: 2026-10-21)
* **Author:** Arquitecto (entrevista /spec)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** docs/BACKLOG.md (deuda cognitiva 6), ADR-006 (modelo default), ADR-007 (selección de provider en instalación, D7), ADR-008 (transparencia de hardware y swap atómico, D8), specs/spec-rag-engine.md, specs/spec-installer-wizard.md, specs/spec-mcp-server.md (`rag_status`, códigos `E_*`)

## Summary

Define cómo Tepochcalli genera embeddings: **sin modelo default ni preseleccionado**, el usuario elige un ID de HF local o un proveedor API; cache de modelos en `MODEL_DIR` (default `.tepochcalli/models/`), proveedor/modelo configurables vía `.tepochcalli/tepochcalli.toml` con soporte de embedders externos por LiteLLM (100+ proveedores), requisitos mínimos de hardware y el procedimiento (y su costo) para cambiar de modelo.

## Problem / Motivation

El usuario quiere embebidos locales "donde configure sus modelos" y, a la vez, la opción de claves de APIs externas — preguntas abiertas de BACKLOG.md. Además, cambiar de modelo no puede degradar silenciosamente la búsqueda: un índice con dos familias de vectores es peor que un índice viejo.

> Como investigador con laptop sin GPU, quiero búsquedas semánticas decentes en español e inglés sin pagar APIs ni enviar mis PDFs a terceros.

## Goals and Non-Goals

### Goals

* Sin modelo default: el wizard ofrece el menú y descarga solo el ID que elige el usuario; sin modelo ⇒ `degraded`.
* Matriz documentada local vs externo (coste, privacidad, latencia, requisitos).
* Cache determinista en `MODEL_DIR` (default `.tepochcalli/models/`) vía `SENTENCE_TRANSFORMERS_HOME`/`HF_HOME`; acumulación de snapshots sin auto-GC (§Enmienda 2026-12-07).
* Piso de hardware explícito (8GB RAM, CPU 4-core) y señal clara si no se cumple.
* Procedimiento de swap de modelo con re-indexación completa explícita (consecuencia registrada en TECH_DEBT).

### Non-Goals

* Fine-tuning o entrenamiento de modelos propios.
* Comparación continua contra leaderboards (revisión semestral, no en runtime).
* Multi-modelo simultáneo (varios embedders indexando el mismo vault): soportado **no** — un índice, un modelo.

## Proposed Solution

El flow lee `[embedding]` de `tepochcalli.toml`: `provider = "local"` o `provider = "litellm"` con `model` y `env_name_api_key` —o `provider = "none"`, sin valor por omisión—. Para `local`, CocoIndex usa `SentenceTransformerEmbedder` con el ID elegido por el usuario, materializado en `<models>/<slug>@<revision>/`, y el entorno del venv/vault apunta `SENTENCE_TRANSFORMERS_HOME=$VAULT/.tepochcalli/models` — la descarga ocurre una vez (wizard, fase de modelos) y nunca más viaja por red. Para externo, LiteLLM resuelve el resto.

## Detailed Design

### Ficha del modelo elegido (D4/ADR-020; sin default)

| Propiedad | Valor |
| --- | --- |
| Modelo | el ID de HF que elija el usuario (fila del catálogo o texto libre); sin default |
| Dimensiones | las del embedder elegido (384, 768, 1024…) |
| Peso | el del ID elegido, calculado con `hf download --dry-run` (subprocess de la CLI pineada; §Enmienda 2026-12-07) |
| Inferencia | Local con la variante torch del device+vendor elegidos (extra `cpu` → wheel `+cpu`; NVIDIA con CC sonda 5.0 ≤ CC <7.5 → extra `cu126` → wheel `+cu126`; resto de NVIDIA → extra `cu130` → wheel `+cu130`; AMD (Linux) → extra `rocm714` → wheel `+rocm7.14`, ADR-026/027/028) o remota en API |
| Idiomas objetivo | según el modelo elegido |
| Uso en sistema | chunks de `00-resources/` + query de `search` |

### Matriz local vs externo

| Criterio | Local (ID elegido, sin default) | Local bge-m3 (opción con GPU) | Externo vía LiteLLM |
| --- | --- | --- | --- |
| Coste por consulta | $0 | $0 | $ (tokens embedder) |
| Privacidad | material no sale del host | no sale | sale al proveedor |
| RAM mín. | 8GB | 16GB + GPU recomendada | host liviano |
| Latencia query | decenas de ms (presupuestado en spec-mcp-server) | cientos de ms en CPU | red + proveedor |
| Setup | elegir ID en el wizard | elegir ID + reindex | clave API + elegir modelo + reindex |
| Calidad ES/EN | según el modelo elegido | muy alta | alta (según proveedor) |

### Upgrade path (config, no código)

* `BAAI/bge-m3` (1024 dims, GPU recomendada): cambiar `model` en `[embedding]` → ejecutar re-index completo → refresh. Documentado para usuarios con hardware.
* API externa (OpenAI/Voyage/Cohere/etc. vía LiteLLM): `provider = "litellm"`, `model = "openai/text-embedding-3-small"` (ejemplo). La clave tiene dos fuentes, resueltas en un solo sitio (`EmbeddingConfig.resolve_api_key()`, flow y MCP comparten la regla): la variable de entorno nombrada por `env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"` — referenciable desde opencode.json con `{env:TEPOCHCALLI_EMBED_API_KEY}` — o la clave literal `api_key = "sk-…"` que el wizard escribe en `tepochcalli.toml` (gitignored). **Precedencia: la env var gana**; el fichero es el fallback. Una apunta, la otra contiene: `env_name_api_key` guarda solo el **nombre** (el secreto vive en el entorno del proceso que lanza OpenCode/MCP) y `api_key` es el **valor** literal — trampa: una clave vieja aún exportada en el entorno tapará la literal recién escrita en el toml. Coste: la indexación consume API tokens — advertencia visible en docs y en el wizard si se activa.

### Selección de provider en instalación (D7 — ADR-007)

El wizard incluye un paso **"Embedding provider"** (ubicación y rollback en specs/spec-installer-wizard.md §Fases) con cinco salidas. La elección alimenta `[embedding]` de `tepochcalli.toml`; ninguna salida escribe half-config.

| # | Salida del menú | provider/model en config | Descarga | Comportamiento |
| --- | --- | --- | --- | --- |
| 1 | Fila del catálogo, sin preselección (p. ej. `paraphrase-multilingual-MiniLM-L12-v2`) | `local` / ID elegido | ~470MB en el ejemplo | El usuario elige; F7 registra el embedder en `index-meta.json`; el índice lo construye `index_refresh` en el harness (ADR-020) |
| 2 | Preset local alternativo: `BAAI/bge-m3` o `all-MiniLM-L6-v2` | `local` / id del preset | ~2.3GB / ~90MB | Peso estimado + detección de GPU en la UI; advertencia (no bloqueo) si no hay GPU para `BAAI/bge-m3`; `all-MiniLM-L6-v2` avisa EN-only, calidad ES limitada |
| 3 | ID libre de HuggingFace | `local` / id escrito por el usuario | variable | Pasa el **gate test-embed** (§abajo); campo opcional `HF_TOKEN` para modelos gated |
| 4 | API externa vía LiteLLM (OpenAI/Cohere/Voyage/Ollama-compatible) | `litellm` / model del proveedor | ninguna | Clave en `.tepochcalli/tepochcalli.toml` (gitignored por fichero, nunca en logs); sin descarga local; coste por token advertido |
| 5 | "Configurar después" | ninguno — `mode: none` | ninguna | el vault se instala COMPLETO (todas las demás fases del wizard corren), F7 no escribe `index-meta.json`, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config |

#### Gate test-embed y prueba de footprint (salidas locales — D7.1 + D8.1)

1. Para las salidas 1-3 (todo camino local, presets y HF custom por igual) el wizard descarga el modelo y corre la prueba de embedding: incrusta la frase de prueba `"tepochcalli embedding check"` con sentence-transformers **mientras muestrea el RSS pico del proceso** — la huella medida (`medido`) se muestra en la fila del menú; para la salida 3 la prueba actúa además como portero de validez.
2. El wizard descarga el ID de HuggingFace propuesto (con `HF_TOKEN` opcional si el modelo es gated — el campo `gated` de la API de HF lo anuncia antes de la descarga, D8.1).
3. Exige: respuesta vectorial válida (dims > 0, floats finitos) y lectura del nombre real del modelo desde su config.
4. Escribe `model + dims` en los metadatos del índice (`.tepochcalli/db/`); `search` los usará luego para rechazar cruces de dimensiones (`E_MODEL_MISMATCH`, spec-mcp-server).
5. Fallo de identidad del candidato (tags no-embedding, salida 3) → `E_MODEL_INVALID`: el candidato se rechaza —incluidos modelos que sentence-transformers cargaría en silencio como no-embeddings— y el wizard vuelve al menú sin escribir config. Fallo de carga/dispositivo en el gate —incluido `E_DEVICE_UNSUPPORTED` (la rueda CUDA instalada no compila la arquitectura de la GPU; precheck ADR-027 §6)— **en Install**: con `device` CUDA se pregunta si reintentar el gate en CPU (sin re-descargar; aceptar persiste `device = "cpu"` y completa); declinar/Esc o un segundo fallo es fatal (rollback V-18, exit 45, snapshot conservado). **En Change (C2)** el fallo del gate aborta sin aplicar cambios (config intacta, snapshot acumulado en `MODEL_DIR`), sin prompt — el reintento es solo de Install.

#### `presets.toml` — el catálogo como datos (D7.2)

Embebido en el binario Rust del wizard vía `include_str!`. Actualizar modelos = editar datos + release por cargo-dist; la UI del wizard nunca se toca. Revisión periódica vinculada a los revisit-triggers de ADR-006.

| Campo | Tipo | Descripción |
| --- | --- | --- |
| `name` | string | Etiqueta mostrada en el menú |
| `hf_id` | string | ID en HuggingFace (p.ej. `BAAI/bge-m3`) |
| `revision` | string | (T6/D59) SHA del commit HF que se materializa; es lo que se escribe en `[embedding].revision` y lo que fija el path `<slug>@<sha>` |
| `dims` | integer | Dimensiones del vector (384, 1024…) |
| `size_mb` | integer | Peso estimado de la descarga (blob HF) |
| `gpu_recommended` | boolean | Muestra aviso de GPU recomendada (no bloquea) |
| `recommended_flag` | boolean | **Retirado del contrato** (ADR-020): no marca RECOMENDADO ni preselecciona fila |
| `disk_mb` | integer | (D8.1, presets.toml v2) Disco a ocupar en `models/` tras la descarga |
| `min_ram_gb` | float | (D8.1) RAM mínima para que el modelo funcione en CPU |
| `rec_ram_gb` | float | (D8.1) RAM cómoda (holgada) — denominador del ratio de badge D8.2 |

```toml
# presets.toml (embebido) — v2 hardware (D8.1/ADR-008), sin default (ADR-020). Fila BGE-M3 (mismos valores que la tabla §presets): hf_id="BAAI/bge-m3", dims=1024, size_mb=disk_mb=2300, min_ram_gb=2.4, rec_ram_gb=2.9, gpu_recommended=true, recommended_flag=false
[[preset]]
name = "MiniLM multilingüe"
hf_id = "paraphrase-multilingual-MiniLM-L12-v2"
revision = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"   # T6/D59
dims = 384
size_mb = 470
disk_mb = 500
min_ram_gb = 0.7
rec_ram_gb = 1.0
gpu_recommended = false
# sin recommended_flag (ADR-020): ninguna fila se preselecciona
```

#### Tres fuentes de verdad de los requisitos (D8.1/ADR-008)

Cada fila muestra `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status` ANTES de la selección
(presets e IDs libres); **todo número se etiqueta** (`medido`/`estimado`/`declarado`) — nunca una
estimación como promesa (NFR cero-sorpresas).

| Fuente | Certidumbre | Cómo se obtiene | Cuándo aplica |
| --- | --- | --- | --- |
| **Medido** | ground truth | muestreo del RSS pico durante la prueba de embedding del gate test-embed (salidas 1-3, presets y HF custom por igual) | tras ejercitar el modelo en el host real |
| **Estimado (API HF)** | fórmula sobre metadatos | consulta a la API pública de HF antes de la descarga (tabla §abajo) | cualquier id de HF, pre-elección |
| **Declarado (presets.toml v2)** | curado por mantenedores | campos `disk_mb`, `min_ram_gb`, `rec_ram_gb`, `gpu_recommended` | presets; fallback cuando no hay red ni sondeo |

#### Extracción de requisitos vía API pública de HuggingFace (D8.1)

Para CUALQUIER id de HF (preset o libre), el wizard consulta la API pública ANTES de descargar:

| Campo de la API HF | Uso en el menú |
| --- | --- |
| `safetensors.parameters.total` | conteo de parámetros → RAM estimada con la fórmula canónica `params × 4 bytes × 1.3 overhead factor` (fp32, CPU resident); VRAM para modo GPU: el mismo tamaño de pesos + margen de activaciones |
| tamaños de blobs de `model.safetensors` | requisito de disco exacto (`disk_mb` estimado) |
| `gated` | si es `true` → el requisito de `HF_TOKEN` se surfaced temprano, antes de intentar la descarga |
| `pipeline_tag` + tags | pre-filtro barato antes del gate: tags válidos = `sentence-similarity` / `feature-extraction` / `sentence-transformers`; un modelo sin ninguno de los tres se rechaza como "not an embedding model" con semántica `E_MODEL_INVALID` (sin tocar disco) |

* Verificación en vivo (2026-10-21): `sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2` reporta `safetensors.parameters.total` = 117.6M → RAM estimada ≈ 117.6M × 4 B × 1.3 ≈ 0.61 GB, consistente con la fila de ejemplo de badges (host 4 GB: `recommended`).
* Host sin red o API inalcanzable: el número estimado degrada a `declarado` (presets) o a "sin dato" (id libre); la instalación nunca falla por esto (misma regla de fallback que D8.2 en specs/spec-installer-wizard.md).

#### HF_TOKEN

Las salidas 2-3 aceptan `HF_TOKEN` opcional para modelos gated: se usa solo durante la corrida
del wizard (env del proceso de descarga) y **nunca** se loggea ni se persiste sin que el usuario
lo pida explícitamente. La API key de la salida 4 sí se persiste, solo en
`.tepochcalli/tepochcalli.toml` (gitignored por fichero) bajo `[embedding].api_key`, y el motor la
resuelve con precedencia env-var > fichero (§Upgrade path); el flow y el MCP comparten esa regla.

#### Matriz de edge cases (D7)

| Caso | Comportamiento motor-MCP (código) | Comportamiento wizard (código/flag) | Recuperación (comando) |
| --- | --- | --- | --- |
| Sin modelo + sin key (salida 5 o config vacía) | `search`/`index_refresh` → `E_NO_EMBEDDER`; `rag_status` → `health.state = degraded` con `fix_hint` | instala el vault COMPLETO, omite indexación inicial, muestra checklist final de re-entrada | `tepochcalli config embedder` |
| API key inválida/expirada (salida 4) | detectada al primer embed → `E_API_AUTH` (proveedor nombrado, clave NUNCA loggeada) | valida la clave con un test-embed en el paso; reintento sin continuar | `tepochcalli config embedder` (re-ingresar clave) |
| Modelo HF no-válido (no es embedding model, salida 3) | no alcanza al motor si el gate funciona; índice corrupto → `E_MODEL_INVALID` | rechazo en el gate test-embed; no escribe config (flag implícita: volver al menú) | `tepochcalli config embedder` |
| Modelo gated sin `HF_TOKEN` (salida 3) | n/a (la descarga ocurre en el wizard, no en el motor) | descarga 401 → pide `HF_TOKEN` opcional; no bloquea otras salidas | `tepochcalli config embedder` con `HF_TOKEN` |
| Mismatch config vs índice (`config.model` ≠ modelo del índice) | `search` se niega a cruzar dims → `E_MODEL_MISMATCH`; `index_refresh()` reconstruye vía subproceso fresco del flow | advierte en re-instalación/re-entrada; nunca re-indexa solo | `index_refresh()`; si el rebuild no puede completarse, `uvx tepochcalli config embedder` y reintentar |
| GPU insuficiente para `BAAI/bge-m3` (salida 2) | sin código: funciona pero excede presupuestos de latencia (lento) | detección de GPU → advertencia, no bloqueo (peso ~2.3GB mostrado) | `tepochcalli config embedder` (elegir default/preset CPU) |
| `--offline` sin `models/` cacheado | modo offline sin cache → `E_OFFLINE_NO_CACHE` | `--offline` solo válido si hay `models/` o config API presente; si no, fallo limpio | quitar `--offline` o `tepochcalli config embedder` |

La observabilidad de todos estos estados vive en el tool `rag_status()` y el dialecto `E_*` de
specs/spec-mcp-server.md §Códigos de error estructurados (ADR-007 §4.3).

### Estructura de `tepochcalli.toml` (raíz de `.tepochcalli/`)

```toml
# .tepochcalli/tepochcalli.toml — NUNCA se commitea (gitignore por fichero, 600)
[embedding]
provider = "local"            # local | litellm | none (sin valor por omisión; D15)
model = "<id-de-hf-elegido>"  # el usuario elige el ID; sin modelo inventado si falta
revision = "e8f8c211226b894fcb81acc59f3b34ba3efd5f42"   # SHA HF del modelo (T6/D59); el path estable se deriva de model+revision
device = "cpu"                # device explícito para SentenceTransformerEmbedder(..., device=...); sobre-escribible por el usuario (ADR-008)
# provider = "litellm"
# model = "openai/text-embedding-3-small"
# env_name_api_key = "TEPOCHCALLI_EMBED_API_KEY"
# api_key = "sk-..."          # alternativa LITERAL a env_name_api_key (gitignored); la env var gana si existe
# provider = "none"           # D15: sin embedder — RAG en modo degraded (E_NO_EMBEDDER) hasta `tepochcalli config embedder`

[chunking]
max_chunk_size = 1536         # unidad: BYTES, no chars (el splitter mide bytes) — ver F4, spec-rag-engine.md §Chunking
overlap = 192                 # 12,5% de max_chunk_size (mismo ratio que el 128/1024 original en chars)

[extraction]
max_file_bytes = 104857600    # bytes por fichero (F5); rango [1048576, 1073741824]
max_total_chars = 20000000    # glifos PDF (doble pasada ⇒ ≈mitad de salida); rango [1000000, 200000000]
max_output_chars = 10000000   # chars de salida PDF; rango [1000000, 100000000]
```

La sección `[extraction]` es **aditiva** (como `[chunking]`, sin ADR: no toca D1-D8): sin clave manda el default del motor; cualquier valor que no sea `int` positivo dentro de su rango (`bool`/`float`/`str`/cero/negativo/fuera de rango) ⇒ **warning + default de ese campo** y el loader no lanza (las hermanas válidas se respetan). `max_chars_per_page = 100000` es interno del pin y **no** es configurable. Las mismas cifras de rango viven en el loader (`config.py`), esta spec y el comentario de `tepochcalli.toml.example`. En `[embedding]`, `device` solo admite `cpu` | `cuda` | `cuda:N` (N entero ≥0) | `mps` | `auto` en minúsculas exactas (ADR-015): inválido ⇒ warning con el valor + `device = "cpu"`, **sin degradar** provider/modelo (campo periférico: `cpu` mantiene el RAG útil, a diferencia de `api_base`); `env_name_api_key` solo admite el patrón de nombre de entorno `^[A-Za-z_][A-Za-z0-9_]*$`: inválido ⇒ warning + `TEPOCHCALLI_EMBED_API_KEY`, sin tocar `api_key` (cuyo valor jamás se loguea). `[chunking]` se acota igual: `max_chunk_size` ∈ [256, 32768] bytes, `overlap` ∈ [0, 32767] bytes y pareja `overlap < max_chunk_size` efectivos (si no, ambos defaults 1536/192; detalle en [spec-rag-engine](spec-rag-engine.md) §Chunking F4). Renombre en esta versión: la clave TOML solo-nombre anterior ya no se reconoce (warning de clave desconocida + default `TEPOCHCALLI_EMBED_API_KEY`); con el nombre por defecto el comportamiento no cambia. El wizard migra la clave vieja en Update (rename textual en U2; [ADR-031](../docs/adr/adr-031-migracion-toml-en-update.md)) y el loader sigue sin alias.

`top_k`, `INDEXER_DIR` y `MODEL_DIR` **no** son claves del toml: son variables de entorno del
harness (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`; contrato y validación en
[spec-mcp-server](spec-mcp-server.md) §Carga de configuración). La ubicación de los modelos vive
**solo** ahí — `MODEL_DIR`, default `.tepochcalli/models` —: `[embedding]` no tiene clave de ruta
(§Enmienda 2026-12-07). La sección `[search]` está
**jubilada**: un toml viejo que la traiga solo recibe el aviso de sección desconocida y el valor
se ignora (el loader nunca lanza).

### Cache de modelos (`MODEL_DIR`; default `.tepochcalli/models/`)

* **Un solo snapshot, dos caminos (T6/D59).** El modelo se materializa en `<MODEL_DIR>/<slug>@<revision>/` (`slug` = id con `/`→`__`) y **ambos** caminos cargan ese directorio con `cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`: el write path lo materializa (descarga pineada + `save` + rename atómico) y el read path **lo exige** sin descargar — si falta, `E_MODEL_INVALID` con guía `tepochcalli config embedder`. Consecuencia: ya no hay «índice con main y query con SHA»; `[embedding].revision` es el pin único y `embedding.model` sigue siendo el id que se muestra en `rag_status`.
* `SENTENCE_TRANSFORMERS_HOME` y `HF_HOME` se exportan apuntando a `MODEL_DIR` (env del venv vía archivo `.env` interno del venv o wrapper del entrypoint — decisión Phase 1). La descarga del wizard es un **subprocess** `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha> --exclude <globs> --local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()` (§Enmienda 2026-12-07; reemplaza el «en proceso» de ADR-020 §4.6 — el extra `[cli]` no existe en 1.33.0: `click` es dependencia núcleo, errata 2026-12-07). Con `--local-dir` la caché global no se toca y queda un bookkeeping `.cache/huggingface/` **dentro** de cada snapshot: **se conserva** — habilita el re-download no-op offline del commit pineado (`file_download.py:1342-1360`). El directorio estable `<slug>@<revision>/` es el que se carga.
* **Acumulación sin auto-GC (D-015/ADR-023):** varios `<slug>@<sha>/` conviven en `MODEL_DIR`; borrar solo vía `Delete model` (V-09) o `Remove` (V-16); Update nunca toca `MODEL_DIR`.
* El wizard valida la presencia del modelo post-descarga (peso del ID elegido vía `hf download --dry-run`) y ofrece reintento; la salida 5 del menú D7.1 (o `--skip-model`) la omite: el vault se instala COMPLETO (todas las demás fases del wizard corren), la indexación inicial se omite, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config — `search` responderá `E_NO_EMBEDDER` hasta `tepochcalli config embedder`.
* `models/` es eliminable en cualquier momento: se regenera (provenance HuggingFace documentada en docs/SECURITY.md).

### Requisitos mínimos (TRD §hardware, respuesta a BACKLOG.md §3 / Q-006)

* CPU 4 núcleos modernos; 8GB RAM; 3-4GB libres para `.tepochcalli/` completo (venv 1-2GB + peso del modelo elegido + LanceDB inicial); disco SSD recomendado.
* Sin GPU obligatoria para un modelo local en CPU. Si RAM <8GB: el wizard aborta con mensaje y requisitos (no instala "mitad").

### Procedimiento de swap de modelo

Camino recomendado (D8.4/ADR-008): `tepochcalli config embedder` ejecuta el swap atómico sin reinstalar — el índice viejo permanece servable durante el re-index y el modelo viejo solo se borra tras el éxito (`--keep-previous` desactiva el GC). **SUPERSEDED 2026-12-07 (§Enmienda 2026-12-07, ADR-023/D-019): el auto-GC y `--keep-previous` dejan de necesitarce — los modelos se acumulan en `MODEL_DIR`; el cambio termina en la escritura del TOML, el aviso de re-index viaja a V-17 («índice obsoleto hasta `index_refresh`») y `E_MODEL_MISMATCH` (vigente, ahora nombre+SHA) protege el cruce hasta ese refresh.** La secuencia de estados e invariantes viven en specs/spec-installer-wizard.md §Swap atómico; no se duplican aquí. El procedimiento manual equivalente:

1. Editar `[embedding]` en `tepochcalli.toml`.
2. El próximo `index_refresh` detecta mismatch (campo `model` de las filas vs config) y reconstruye; hasta entonces `search` se niega a cruzar dims (`E_MODEL_MISMATCH`, alias legado `INDEX_STALE_MODEL`, spec-mcp-server §errores).
3. El rebuild corre en un subproceso fresco del flow (`python -m tepochcalli_flow refresh` vía el seam MCP) porque el lifespan de un proceso caliente no se re-provee tras el swap; no se vacía la tabla a mano. Si el rebuild no puede completarse (snapshot ausente, device incompatible, dims), responde `E_MODEL_MISMATCH` tipado — remedio: `uvx tepochcalli config embedder` y reintentar. Ningún `fix_hint` ordena un CLI bare imposible tras instalar vía `uvx`.
4. Consecuencia registrada: docs/TECH_DEBT.md TD-3 (re-index = tiempo de CPU proporcional al corpus; sin modelo externo, sin costo $).

## Alternatives Considered

* **Hardcodear un modelo sin config** y **autoselección de GPU en runtime:** *rechazados* — el primero no responde a la deuda cognitiva de BACKLOG.md (modelos configurables + API key externa); la segunda rompe el determinismo ("un índice, un modelo": el espacio vectorial no puede depender del hardware).
* **Compartir cache global (`~/.cache/huggingface`):** *rechazado:* el vault debe ser autocontenido (portabilidad) y `models/` bajo `.tepochcalli/` es parte de D2.

## Trade-offs

* ✅ **Pros:** offline-after-first-run; coste $0; privacidad; mejora sin fork del motor. ⚠️ **Cons:** peso del modelo + re-index al cambiarlo; calidad según el ID elegido. ⚖️ **Neutral:** nueva superficie `tepochcalli.toml` que el wizard valida/mergea sin pisar al usuario.

## Testing Strategy

* Unit (parser de `tepochcalli.toml`: sin modelo inventado si faltan claves ⇒ `degraded`); integración (fixture de cambio de modelo: `INDEX_STALE_MODEL` y éxito tras re-index); perf (latencia de query-embed en CPU de referencia → presupuesto de spec-mcp-server, ≤120ms).

## Security Considerations

* API keys: solo `tepochcalli.toml` (gitignored) o variable de entorno; nunca en opencode.json commiteado — substitution `{env:VAR}` (docs/SECURITY.md).
* La descarga del default es de HuggingFace (org `sentence-transformers`): el pin de la revisión del modelo queda documentado en SECURITY §provenance — concreta: `tepochcalli_flow.config.MODEL_REVISION` = `e8f8c211226b894fcb81acc59f3b34ba3efd5f42` (2026-10-23), **default de `[embedding].revision`** y aplicado por igual a la ruta de escritura y a la de lectura desde T6/D59 (ambas cargan el mismo directorio `<models>/<slug>@<sha>/`).

## Rollback / Monitoring

* Volver al default = restaurar la clave `[embedding]` + re-index; `models/` viejo puede purgarse para liberar disco.
* Señal de monitoreo: tamaño de `models/` y dims del índice (`search` debug reporta modelo/actual).

## Open Questions

* ¿Exponer batch-size/threads de inferencia en config v1? (propuesto: no, heurística del engine)

## Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)

**Status: Accepted 2026-11-19** (FTR del dueño; gobernó Phase 6.5, BACKLOG §H9; [ADR-015](../docs/adr/adr-015-dispositivo-inferencia-wizard.md)). *Contraída en beta.18: el cuerpo incorpora el resultado; se conserva el invariante.* `device` es clave **electiva** (`cpu`|`cuda`|`cuda:N`; sin autoselección por hardware), preservada en re-entrada y compartida por indexación y búsqueda. La variante de torch por CC/`device` y el gate con `--device`/`E_DEVICE_UNSUPPORTED` son de ADR-026/027/028 (§Ficha del modelo, §Gate test-embed).

* Drift entonces documentado: `local_config()`/`picked_config_body()` hardcodeaban `device = "cpu"` (a corregir en implementación futura). Autoselección en runtime **RECHAZADA** (no-determinismo del índice): sin GPU detectada, botón deshabilitado con la razón; si se fuerza, aviso con la cifra `medido`, nunca bloqueo —el fallo ocurriría al cargar, no al configurar—.

### Catálogo local ACTIVO (aclaración de `all-MiniLM-L6-v2`)

* **Catálogo ACTIVO = `presets.toml`** (`crates/tepochcalli/src/config/presets.toml`), **sin preselección ni marca de recomendación** (corrección 2026-12-02, ADR-020); ejemplos `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) y `BAAI/bge-m3` (~2300MB); `all-MiniLM-L6-v2` es solo ejemplo de la guarda `test-embed`. ID libre de HF vigente: descarga a `.tepochcalli/models/`, portero **test-embed**, `HF_TOKEN` opcional. Procedencia/badges: §Tres fuentes de verdad y spec-installer-wizard §D8.2.

### Sin campo `endpoint` + guarda anti-exfiltración (LAG de documentación, comportamiento YA implementado)

* `[embedding]` **NO tiene campo `endpoint`**: LiteLLM deriva proveedor/endpoint del prefijo de `model` (`openai/` → `https://api.openai.com/v1`); la clave externa usa el endpoint preestablecido del proveedor (ni wizard ni TOML lo escriben); `env_name_api_key` gana sobre la literal (§Upgrade path).
* Guarda anti-exfiltración (comportamiento ya implementado, aquí contrato): el loader **rechaza `://`, `http` o `@` dentro de `model`** con `provider = "litellm"` —sin ella, LiteLLM enviaría el texto del usuario a ESA URL por config—. Endpoint custom (Ollama/vLLM/proxy): variable de entorno de LiteLLM en `opencode.json`, contrato de LiteLLM. (Beta.17 precisa la construcción con `api_base`; §Enmienda beta.17.)

## Enmienda 2026-11-20 — descarga de embedder cancelable y sin red (ADR-016, H9)

**Status: Accepted 2026-11-20** (orden de Fisherk2; BACKLOG §2/US-H9, §4/D-009; [ADR-016](../docs/adr/adr-016-resiliencia-offline-y-rollback.md)). Refina ADR-007/008/015 y §Enmienda 2026-11-18; alcance: solo la descarga del modelo local (H6/H9, H7 si descarga); la rama API no descarga y el degradado de runtime **no cambia**. *Contraída en beta.18.*

* **Preflight antes del primer escrito:** conectividad mínima según la operación (HF para snapshot; LiteLLM si API) antes de crear `<models>/<slug>@<revision>/` o la caché temporal. Sin red ⇒ cancelar con rollback antes de escribir `[embedding]`: error tipado con acción correctiva; `models/`/`db/` intactos e índice previo servible; ninguna instalación degradada ni parcial por falta de red.
* `--offline` (D7.3) conserva su regla: snapshot válido ⇒ sin preflight; sin caché, `E_OFFLINE_NO_CACHE`.

### Cancelación en progreso y limpieza de parciales

* **Cancel** y `Ctrl+C` comparten cancelación cooperativa (spec-installer-wizard §Enmienda 2026-11-20, hoy staging atómico ADR-022): detienen el stream, descartan el fichero y el staging, cancelan la instalación completa. El snapshot solo se publica por **rename atómico** tras el gate `test-embed` (T6/D59); cancelado ⇒ parcial borrado, nada a medias en `models/`. Verificación «sin restos» (ni parcial, ni marker, ni `[embedding]` nuevo) para presets e IDs libres por igual.

### Frontera con el modo degradado y con `sin dato` (R-offline-4)

* `degraded` (`rag_status`, salida 5/`--skip-model`/`provider = "none"` → `E_NO_EMBEDDER`) es estado de **runtime** vigente sin cambios; no es la salida de una instalación cancelada por red. «`sin dato`» (US-H9/ADR-015 §4.2) regula solo la **estimación previa** (§Extracción de requisitos): si falla la API de estimación ⇒ `sin dato` y el flujo continúa; si falla la red en la **descarga real** ⇒ cancelación con rollback. `sin dato` nunca autoriza instalar parcialmente ni degrada el RAG.
* Swap D8.4: índice viejo servable durante el proceso y modelo viejo solo borrado tras el éxito; ante cancelación, config/índice/modelo viejos intactos.
* **Verificación exigida:** sin red ⇒ cancelación tipada sin tocar `models/` ni escribir `[embedding]`; cancelación (botón/Ctrl+C) a mitad ⇒ cero parcial + «sin restos»; no regresión en `degraded`/`E_NO_EMBEDDER` y `sin dato` solo en estimación. Evidencia `declarado` hasta implementación (ADR-016 §6).

## References

* ADR-006; CocoIndex embedders docs (SentenceTransformerEmbedder, LiteLLM); <https://www.sbert.net/docs/pretrained_models.html>; HF: `BAAI/bge-m3`

## Enmienda 2026-12-01 — catálogo sin default y descarga agnóstica del modelo (ADR-020)

**Status: Accepted 2026-12-01** — decisión del dueño D-012 (docs/backlog/decisiones.md §4) formalizada
en [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md); **el FTR lo concedió el dueño el
2026-12-01**. **Reemplaza el default preseleccionado** de ADR-006 §4 y de la D7.1 de ADR-007 (aquí,
§Selección de provider en instalación) y corrige la semántica de caché de §Cache de modelos. No reabre
el rechazo a la autoselección por hardware (§Alternatives Considered, reafirmado en ADR-015) ni el
procedimiento de swap D8.4. La ruta del fichero cambia con
[ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md).

### Qué cambia respecto del texto vigente

La tabla comparativa quedó contraída el 2026-12-11: el contrato resultante ya está en el cuerpo de esta spec (§Summary/Goals, §Selección de provider, §`presets.toml`, §Tres fuentes de verdad, §Cache de modelos, §Estructura de `tepochcalli.toml`, §Requisitos mínimos y §Catálogo local ACTIVO). Puntos que la gobernaban: sin default ni preselección, `recommended_flag` retirado, cifras canónicas de `dry_run`, caché reintentable (sin reanudación entre procesos) y config en `.tepochcalli/tepochcalli.toml` (600, gitignored). Tabla histórica y evidencia: [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) y [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md).

### Reglas nuevas del contrato de descarga

* `revision` **SIEMPRE commit SHA de 40 hex**: con SHA ya cacheado la librería omite toda red
  (`_snapshot_download.py:262-279`); con branch/tag el repo es mutable (Mistral movido el mismo
  2026-12-01) y el snapshot materializado puede no ser lo pineado.
* `allow_patterns` **derivado del listado del repo** (pesos + `config.json` + tokenizer; fuera
  `onnx/`, `openvino/`, `tf/`, `pytorch/` duplicados) — el repo completo de MiniLM son 4,62 GB frente a
  los 470 MB del preset.
* El denominador del % sale de `dry_run` (`file_size`, `will_download`, `is_cached`); si
  `Content-Encoding ≠ identity` no hay total (`file_download.py:317-321`) y **se muestra estado, no %**.
* Modo API: el ID es del proveedor (OpenCode Go `…/v1/embeddings`, `Bearer $OPENCODE_API_KEY`) — la
  validación de etiquetas HF **no aplica** ahí; la guarda anti-exfiltración (`://`, `http`, `@`) sigue.
* `custom_code` / `trust_remote_code` — **decidido por el dueño el 2026-12-01**: denegar por omisión.
  Si el repo trae la etiqueta `custom_code` **o** un `auto_map` en `config.json`, el wizard (a) lista los
  `.py` que se van a ejecutar, (b) exige confirmación explícita con advertencia visible, (c) fuerza pineo
  por SHA de 40 hex, (d) deja constancia en `.tepochcalli/tepochcalli.toml` (`trust_remote_code = true`),
  que reportan la re-entrada y `rag_status`. Caso motivador: `mistralai/Mistral-Multimodal-Embed-1B` (`model_type: mistral_contrastive`, `auto_map` a `configuration_mistral_contrastive.py`, `modeling_mistral_contrastive.py`, `image_processing_mistral_contrastive.py` y `processing_mistral_contrastive.py`); sin concesión **no carga** — la denegación absoluta lo dejaría fuera del catálogo. El filtro de etiquetas **no** es guarda de seguridad: `embeddings` ✓ ≠ confianza.
* **`--non-interactive` (CI, re-instalación): bloquear y fallar tipado** (dueño 2026-12-01). Sin TTY no
  hay a quién confirmar: un candidato que exija `trust_remote_code` **no se descarga ni se materializa**
  y falla con el error tipado de candidato rechazado (banda 43-45 del wizard, sin código de salida nuevo)
  más la acción correctiva explícita (`tepochcalli config embedder` en corrida interactiva). La constancia
  escrita en una corrida interactiva previa **no se hereda silenciosamente** para habilitar una descarga
  nueva sin re-advertir; lo único que autoriza sin re-preguntar es **cargar el snapshot `<slug>@<sha>/` ya
  materializado** — así el runtime headless del MCP (`search`, `index_refresh`) no se rompe.

### Criterios de aceptación medibles

* `just test-engine`/`test-mcp-tools` en verde con `model_store.py` re-escrito a «reintentable»: cero promesas de reanudación en código, docs o TUI (`grep -rniE "reanud|resume" flow mcp crates/tepochcalli/src` sin hits sobre la descarga).
* Gate `test-embed` y barra de progreso sobre un ID libre **no listada** en el catálogo: el % tiene denominador real o no se imprime % (fallback a estado).
* `revision` no-SHA rechazado antes de tocar red; dos corridas del mismo id+SHA no repiten descarga de lo ya terminado.
* Cambio de dims (384 → 4096): `search` responde `E_MODEL_MISMATCH`/`INDEX_STALE_MODEL` sin cruzar dims e `index_refresh()` reconstruye vía subproceso fresco (sin mezcla de vectores); si el rebuild falla, `E_MODEL_MISMATCH` tipado, jamás `INTERNAL`.
* Fixture con `auto_map` servido por mirror local, corridos los dos modos: en `--non-interactive` falla tipado (banda 43-45) con cero escritos en `models/` y cero red fuera del loopback; en interactivo, tras listar los `.py` y confirmar, materializa y deja `[embedding].trust_remote_code = true` visible en la re-entrada y en `rag_status`. (Inventario anterior → destino: ADR-020 §Impacto.)

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — decisiones del dueño cerradas en C4.5 y registradas en `CHANGELOG.md`; **prevalece** sobre la §Enmienda 2026-12-01 en los puntos que aquí se corrigen, sin borrar su texto.

* **ID canónico en V-10…V-13:** el **ID que teclea el usuario**; los nombres concretos son solo ejemplos entre paréntesis, sin default ni fila obligatoria.
* **Mistral/Qwen:** **ejemplos del prompt, nunca filas de `presets.toml`**; el gate `test-embed` decide sobre el ID del usuario. Límite declarado: **no se descargaron los ~2,48 GB** para medir `mistral_contrastive`, y **ninguna ID de ejemplo se promociona a catálogo**.
* **`trust_remote_code`:** **registro por `id`+SHA** (p. ej. `[embedding.concesiones]`), no booleano único, para que la concesión **no se herede entre modelos** en un swap con `--keep-previous`. Denegación por omisión y bloqueo bajo `--non-interactive` intactos; la variante exacta del error en la banda 43-45 la fija la implementación de S6 con `just rust-test`.
* `huggingface_hub` 1.33.0 quedó **autorizada por el dueño el 2026-12-01** (ADR-020 Accepted): no está «sujeta a visto bueno».
* **C5.5 (orden del dueño 2026-12-02), retirada del fallback:** no hay modelo default ni preseleccionado; si `[embedding].model`/`revision` faltan **no se inventa ningún ID** ⇒ RAG `degraded` (`provider none`, `E_NO_EMBEDDER`). Los ejemplos anteriores quedan como históricos, no como recomendación vigente.
* `ibm-granite/granite-embedding-748m-vision-r2` **no se sugiere**: multi-vector, exige `custom_code`/`trust_remote_code` y produce vectores de longitud variable, incompatible con la columna single-vector; sigue **RECHAZADO** en README, sin fila de catálogo ni tabla de tiers.

## Enmienda 2026-12-07 — `MODEL_DIR`, acumulación y descarga por CLI `hf` (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (FTR del dueño concedido el 2026-12-07) — D-015/D-016/D-019 (docs/backlog/wizard-etapas-instalacion.md §6),
formalizadas en [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md), que **reemplaza la
descarga «en proceso» de ADR-020 §4.6** (la fase de modelos del wizard pasa a subprocess
`uvx --from "huggingface_hub==1.33.0" hf download …` desde `state_dir()`, ADR-017: usa el `uvx`
del host, puede correr antes de existir el venv) y **deja sin efecto el auto-GC del swap
D8.4 §5/ADR-008** (`--keep-previous` deja de necesitarce). No reabre D5/D7: sin default, gate
`test-embed`, pineo SHA de 40 hex, `trust_remote_code`, exclusiones `onnx`/`openvino`/`tf`/
`pytorch` y total desde `--dry-run` quedan intactos. La ubicación de los modelos **no vive en el
TOML**: solo `opencode.json` → `environment.MODEL_DIR` (default `.tepochcalli/models`;
spec-mcp-server §Carga de configuración). `model_store.ensure_local_model` sigue existiendo como
verificador/materializador de re-entrada del flow; el wizard ya no lo usa para descargar.

### Criterios de aceptación (2026-12-07)

* Dos corridas del mismo id+SHA con el snapshot ya en `MODEL_DIR`: la segunda es no-op incluso
  offline (bookkeeping `.cache/huggingface/` conservado) y ningún `<slug>@<sha>/` ajeno desaparece.
* `grep`: ninguna clave de ruta de modelos en `tepochcalli.toml`/`.example`; `MODEL_DIR` solo en
  el `environment` del harness.
* Cambio de modelo termina en el TOML: cero borrado automático del modelo viejo; V-17 muestra
  «índice obsoleto hasta `index_refresh`» y hasta entonces `search` responde `E_MODEL_MISMATCH`.

## Enmienda beta.17 — congelamiento de contrato

**Status: congelamiento 2026-12-14** — decisiones cerradas por el dueño el 2026-12-14 tras el
informe de campo beta.16 ([../docs/diagnosis/beta16-field-report.md](../docs/diagnosis/beta16-field-report.md)
§3/§6/§7; sus citas oficiales se reutilizan sin añadir ninguna externa nueva). Congela contrato
antes que código; **sin ADR nuevo**: no sustituye ninguna decisión D1-D8 (embeddings sin default,
selección en instalación y fronteras intactas) — solo añade el campo aditivo `api_base`, la
construcción única y el probe manual. El wizard se detalla en
[spec-installer-wizard](spec-installer-wizard.md) §Enmienda beta.17 y los errores del wire en
[spec-mcp-server](spec-mcp-server.md) §Enmienda beta.17.

### `api_base` en `[embedding]` (F1.1): URL base libre, sin presets

* La salida API del wizard (V-12) pide **tres campos libres**: URL base opcional, ID exacto de
  modelo y clave. **Sin presets** seleccionables ni preselección (coherente con ADR-020 para el
  catálogo local). Sí se permiten **ejemplos de texto** en pantalla que ayudan a rellenar y no
  pre-rellenan nada: ID `qwen3-embedding-8b` y, para OpenCode Go, base
  `https://opencode.ai/inference/go/openai/v1` (endpoint Go con embeddings OpenAI-style y ese
  modelo, según las citas del informe §3:
  <https://opencode.ai/docs/console/go#embedding-models>).
* `[embedding]` gana el campo **aditivo y opcional** `api_base` (ejemplo comentado en la
  plantilla: `# api_base = "https://opencode.ai/inference/go/openai/v1"`). El `model` guardado es
  el ID **tal cual lo espera el endpoint**: sin URL y sin prefijo `openai/` aportado por el
  usuario. Un TOML sin `api_base` sigue siendo válido y se comporta como hasta hoy.
* Validación de `api_base` (wizard: bloqueante y corregible en pantalla; loader: nunca lanza,
  valor inválido degrada con aviso y no se construye ninguna op con esa base):
  `https` obligatoria, salvo `http` en **loopback** (`localhost`, `127.0.0.1`, `::1`); sin
  userinfo (`usuario:clave@`), sin query (`?…`) y sin fragment (`#…`); **sin sufijo
  `/embeddings`** — la base termina en el nivel de API (p. ej. `…/v1`) y el sufijo lo añade la
  llamada. La clave (`api_key` en claro `600` o `env_name_api_key`) conserva su precedencia vigente
  (env > fichero) y **jamás viaja por argv** (env del subproceso o fichero `600`).

### Construcción única write/read (F1.2)

* Existe **una sola** construcción de la op API, usada igual por el write path (flow al indexar)
  y por el read path (MCP al incrustar la query) — se cierra la divergencia de ejecución del
  informe §1-R5. Regla:
  * **Con `api_base`:** modelo efectivo LiteLLM = `openai/<id>`, salvo que el id ya empiece por
    `openai/` (anti-doble `openai/openai/…`), más el kwarg `api_base`. Es el requisito documentado
    para endpoints OpenAI-compatibles («Add `openai/` prefix to the model name… Requires api_base
    parameter», informe §3: <https://docs.litellm.ai/docs/providers/openai_compatible> y
    <https://docs.litellm.ai/docs/embedding/supported_embedding>); la op instalada pasa sus kwargs
    a cada `litellm.aembedding` (`api_key`, `api_base`). El **body lleva el id sin el segmento
    interno `openai/`** (para Go: POST `…/v1/embeddings` con `qwen3-embedding-8b`).
  * **Sin `api_base`:** el id pasa **tal cual** a LiteLLM, sin prefijo añadido ni quitado — las
    rutas nativas con prefijo de proveedor (p. ej. `mistral/mistral-embed`) quedan intactas.
* La normalización vive **solo en la construcción**: el TOML guarda el id del usuario sin
  reescribirlo. Configuraciones ya escritas con `model = "openai/…"` y sin base siguen valiendo
  por la segunda rama.

### Probe manual estilo V-20 (F1.3-probe)

* En la pantalla API el usuario puede seleccionar «Probar modelo» (*Test model*) y **solo
  entonces** se hace **exactamente 1 llamada real** al endpoint con `(api_base, id, clave)`. No
  hay gate automático ni reintentos ocultos: sustituido aquí el «gate en vivo» obligatorio del
  plan F1.4 del informe (§6) por esta decisión del dueño.
* Éxito ⇒ se muestran **dimensiones y latencia** de la respuesta. Si se ejecutó y **falló** ⇒
  causa clasificada sin filtrar la clave (misma tabla del wire:
  [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.17) y **no se escribe configuración**. Si
  el usuario **lo salta** ⇒ se permite guardar con aviso visible «sin probar».
* La clave llega al probe por env o por fichero `600`, **nunca por argv**.
* **beta.19:** el texto canónico es `test` — probe manual: 1 llamada real; gate beta.19: hasta 3 intentos acotados por el umbral — [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.19 (D-GATE2).

### Excepción Azure (confirmada 2026-12-14)

* **Excepción explícita, no silenciosa:** en Azure el «ID» es un **nombre de deployment** y hace
  falta además la versión de API; ese valor **no** pasa por la ruta genérica base+ID de arriba sin
  más. Ninguna pantalla ni construcción lo trata como un `openai/<id>` cualquiera.
* **Mecanismo confirmado (dueño, 2026-12-14):** campo aditivo y opcional `api_version`
  en `[embedding]`, consumido **solo** por la ruta Azure (ausente en cualquier otra ruta; el
  wizard genérico no lo pide ni lo escribe). Kwarg exacto `api_version`; validación del
  loader: string no vacío sin espacios (inválido ⇒ degrada a `none` con aviso, nunca lanza).

### Criterios de aceptación de esta congelación

* Sin `api_base`, toda config API previa se comporta byte a byte como antes (segunda rama).
* Con `api_base`, un fake de la op aserta en write **y** en read `(model efectivo, api_base)` con
  el body sin el segmento `openai/`; id que ya trae el prefijo no se duplica.
* Probe: 0 llamadas si se salta (y guarda con aviso), 1 si se pide; fallo ⇒ cero escritura de
  config y causa sin clave; éxito ⇒ dims+latencia visibles.

## Enmienda beta.20 — refresco de pins Python (condicionada a ADR-029 Accepted)

**Status: condicionada** — sin ADR-029 *Accepted* (CP-B20-2) ningún pin de abajo se toca.
Versiones verificadas el 2026-12-16 contra PyPI/crates.io/índices PyTorch
([diagnóstico beta.19](../docs/diagnosis/beta19-field-report.md) §D; SP3/SP4/SP5). **Prevalece**
sobre el pin `huggingface_hub==1.33.0` de §Cache de modelos y §Enmienda 2026-12-07, y sobre los
rangos de versión de ADR-018/027/028 solo en lo que la tabla fija; el resto de esta spec (sin
default, gate `test-embed`, `MODEL_DIR`) queda intacto.

| Superficie (Python) | Actual (beta.19) | Destino beta.20 | Condición / fuente |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | 1.4.0 | SP4: imports privados `cocoindex._internal.deadline.DeadlineExceededError` (`app.py:62`) y `default_env_loop` (`app.py:63`) **intactos en la misma ruta** en 1.4.0, **sin shim**; efecto forzado `watchdog 6→7.1.1`; SUBIR CON TEST DIRIGIDO (PyPI, §D). Transitivos del relock (`lancedb`/`pyarrow`) suben con el diff de `uv.lock` inspeccionado completo |
| `markitdown` | 0.1.9 | 0.1.10 | Solo con `just test-converter` en verde (PyPI, §D) |
| `litellm` (constraint del payload) | `>=1.110.4,<1.111` | `>=1.113.5,<1.114` | Exige **ADR-029 *Accepted*** (revisit de ADR-018); SP3 midió que ni con 1.113.5 emerge el 429 al primer intento vía reintentos ⇒ forma **3b** en [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.20 (PyPI, §D) |
| `torch` — extra `cpu` | 2.14.1 | **2.15.0** | Índice PyTorch `cpu` (SP5); `requires_python>=3.11` en 2.15 sin impacto (payload en cp312) |
| `torch` — extra `rocm714` | 2.14.1, meta `rocm 7.14.*` | **2.15.0**, meta `rocm 7.14.*` intacta → resuelve `7.14.1` | Índice PyTorch `rocm7.14`; rama rocm con `triton-rocm ~=3.9`; `requires_python>=3.11` sin impacto en cp312 |
| `torch` — extras `cu126`/`cu130` | 2.14.1 | 2.14.1 (**sin cambio**) | **No existe 2.15.0** en los índices `cu126`/`cu130` (SP5, §D) ⇒ **divergencia por extra**; rangos CC de ADR-027 intactos (5.0 ≤ CC <7.5 → `cu126`; resto de CUDA → `cu130`) |
| `sentence-transformers` / `transformers` | vía extra `cocoindex[sentence-transformers]`, sin pin directo / transitivo | 6.3.0 / 5.27.1 | PyPI (§D); `transformers` 5.27.1 fuerza `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 (venv + `HF_PIN` en `hf_cli.rs:30`) | **2.7.0, alineado venv + `HF_PIN`** | SP4: `cocoindex` 1.4.0 **solo no** fuerza hub 2.x; lo fuerza `transformers` 5.27.1 vía `sentence-transformers` 6.3.0 en T12 — alinear `HF_PIN` es parte de esta enmienda; re-verificar `snapshot_download`/CLI contra la doc 2.x (PyPI, §D) |
| Suelos `constraint-dependencies` | `filelock>=4.2.1`, `pillow>=13.0.0`, `soupsieve>=4.0.0`, `opentelemetry-api>=1.45.2` | Suelo de `filelock`/`soupsieve`/`opentelemetry-api` a la última verificada 2026-12-16; `pillow` 13.0.0 ya última, sin cambio | PyPI (§D; el diagnóstico no fija número nuevo para estos suelos) |
| `mypy` (dev) | 1.20.2 | 2.4.1 | Major con `--strict` **intacto** (`just python-typecheck`, sin overrides); si rompe: corregir anotaciones **o revertir el pin con constancia en ADR-029** — nunca relajar el gate (PyPI, §D) |
| `ruff` | 0.17.1 **doble pin** (`pyproject.toml` dev + `uvx ruff@0.17.1` en `Justfile`) | 0.17.7 en **ambos** a la vez | Mover los dos pins en el mismo commit; un pin solo, prohibido (PyPI, §D) |
| `pytest` / `coverage` / `pytest-xdist` (dev) | sin pin / suelos | Últimas verificadas 2026-12-16 | PyPI (§D; sin número fijado en el diagnóstico) |

**Referencia cruzada Rust/maturin/uv (no se norma aquí):** vive en ADR-029/FZ-4 —
`maturin 1.16.0` ×3 sitios, `signal-hook 0.4`/`sha2 0.11`/`sysinfo 0.40`/`ureq 3.6` SUBIR CON
TEST dirigido (ruta SIGINT, verificación SHA-256 de `uv`, `just rust-smoke`) y `uv 0.13.16` en
commit separado (crates.io/PyPI/GitHub Releases, §D).

**Excepción D59 — forma 3b de `search`:** remite a [spec-mcp-server](spec-mcp-server.md)
§Enmienda beta.20. Consecuencia declarada aquí: la lectura va **sin la op compartida** cuando
clasifica un 429 (llamada directa tipo probe) y pierde a sabiendas su resiliencia transitoria
solo en ese camino.

### Huecos declarados

* Gfx compilado en `torch 2.15.0`+`rocm 7.14.*` sin verificar en hardware AMD real (G1 de SP5); cobertura CUDA/ROCm **no medible en esta máquina** — solo el extra `cpu` es verificable localmente.
* Auditoría OSV/CVE del árbol relockeado **pendiente en S-pins** (el diagnóstico §D declara el hueco y que no existe receta de auditoría).
* Riesgo gateway de batch API **no verificado** (SP1 lo ejecuta solo el dueño, con su clave; no bloquea el arranque batch 32 de FZ-2).
