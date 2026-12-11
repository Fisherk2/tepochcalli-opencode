# Spec: Estratégia de embeddings (sin default, cache y proveedores)

* **Status:** Approved 2026-10-23 (FTR Phase 0→1, docs/WORKFLOW.md §4) · **Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)** (§Enmienda 2026-11-18) · **Enmienda 2026-12-01 — catálogo sin default y descarga agnóstica (Accepted 2026-12-01)** (§Enmienda 2026-12-01) · **Enmienda 2026-12-02 (Accepted) — ID del usuario y concesiones por `id`+SHA** (§Enmienda 2026-12-02) · **Enmienda 2026-12-02 C5.5 (Accepted) — sin fallback de modelo** (§Enmienda 2026-12-02) · **Enmienda 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR`, acumulación y descarga CLI** (§Enmienda 2026-12-07)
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

El flow lee `[embedding]` de `tepochcalli.toml`: `provider = "local"` o `provider = "litellm"` con `model` y `api_key_env` —o `provider = "none"`, sin valor por omisión—. Para `local`, CocoIndex usa `SentenceTransformerEmbedder` con el ID elegido por el usuario, materializado en `<models>/<slug>@<revision>/`, y el entorno del venv/vault apunta `SENTENCE_TRANSFORMERS_HOME=$VAULT/.tepochcalli/models` — la descarga ocurre una vez (wizard, fase de modelos) y nunca más viaja por red. Para externo, LiteLLM resuelve el resto.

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
* API externa (OpenAI/Voyage/Cohere/etc. vía LiteLLM): `provider = "litellm"`, `model = "openai/text-embedding-3-small"` (ejemplo). La clave tiene dos fuentes, resueltas en un solo sitio (`EmbeddingConfig.resolve_api_key()`, flow y MCP comparten la regla): la variable de entorno nombrada por `api_key_env = "TEPOCHCALLI_EMBED_API_KEY"` — referenciable desde opencode.json con `{env:TEPOCHCALLI_EMBED_API_KEY}` — o la clave literal `api_key = "sk-…"` que el wizard escribe en `tepochcalli.toml` (gitignored). **Precedencia: la env var gana**; el fichero es el fallback. Coste: la indexación consume API tokens — advertencia visible en docs y en el wizard si se activa.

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

Embebido en el binario Rust del wizard vía `include_str!`. Actualizar modelos = editar datos + release por cargo-dist; la UI del wizard nunca se toca. Revisión periódica vinculada a los revisit-triggers de ADR-006 §8.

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
# presets.toml (embebido en el binario) — v2 con campos de hardware (D8.1/ADR-008), sin default (ADR-020)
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

[[preset]]
name = "BGE-M3 (GPU)"
hf_id = "BAAI/bge-m3"
dims = 1024
size_mb = 2300
disk_mb = 2300
min_ram_gb = 2.4
rec_ram_gb = 2.9
gpu_recommended = true
recommended_flag = false
```

#### Tres fuentes de verdad de los requisitos (D8.1/ADR-008)

Cada fila del menú muestra `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status` ANTES de la
selección, para presets y para IDs libres de HuggingFace. Fuentes en orden decreciente de
certidumbre; **todo número mostrado se etiqueta con su procedencia** (`medido`/`estimado`/`declarado`)
— nunca presentar una estimación como promesa (NFR cero-sorpresas).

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
| Mismatch config vs índice (`config.model` ≠ modelo del índice) | `search` se niega a cruzar dims → `E_MODEL_MISMATCH` | advierte en re-instalación/re-entrada; nunca re-indexa solo | `tepochcalli reindex --confirm` |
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
# api_key_env = "TEPOCHCALLI_EMBED_API_KEY"
# api_key = "sk-..."          # alternativa LITERAL a api_key_env (gitignored); la env var gana si existe
# provider = "none"           # D15: sin embedder — RAG en modo degraded (E_NO_EMBEDDER) hasta `tepochcalli config embedder`

[chunking]
max_chunk_size = 1536         # unidad: BYTES, no chars (el splitter mide bytes) — ver F4, spec-rag-engine.md §Chunking
overlap = 192                 # 12,5% de max_chunk_size (mismo ratio que el 128/1024 original en chars)
```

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
2. El próximo `index_refresh` detecta mismatch (campo `model` de las filas vs config) → responde `INDEX_STALE_MODEL` (spec-mcp-server §errores; dialecto D7.3: `E_MODEL_MISMATCH`) y `search` se niega a cruzar dims.
3. Ejecutar re-index completo: vaciar tabla `chunks` en `.tepochcalli/db/` y regenerar (`cocoindex update` — la CLI de v1 no tiene paso `setup`, D11). El wizard ofrece el comando destructivo con confirmación explícita `tepochcalli reindex --confirm` (D7.4, specs/spec-installer-wizard.md §Re-entrada; no se duplica el procedimiento aquí).
4. Consecuencia registrada: docs/TECH_DEBT.md TD-3 (re-index = tiempo de CPU proporcional al corpus; sin modelo externo, sin costo $).

## Alternatives Considered

* **Hardcodear un modelo sin config:** *rechazado:* responde NO a las preguntas de deuda cognitiva de BACKLOG.md (modelos locales configurables + API key externa).
* **Detección automática de GPU y selección de modelo en runtime:** *rechazado:* no-determinismo de índices (un mismo vault cambiaría de espacio vectorial según hardware) → viola el principio "un índice, un modelo".
* **Compartir cache de modelos global (`~/.cache/huggingface`):** *rechazado:* el vault debe ser autocontenido (criterio portabilidad) y `models/` bajo `.tepochcalli/` es parte de D2.

## Trade-offs

* ✅ **Pros:** offline-after-first-run; coste $0; privacidad; camino de mejora sin fork del motor.
* ⚠️ **Cons / Risks:** peso del modelo elegido + re-index al cambiar modelo; la calidad en prosa técnica depende del ID seleccionado.
* ⚖️ **Neutral:** aparece una superficie de config (`tepochcalli.toml`) que el wizard debe validar/mergear sin pisar al usuario.

## Testing Strategy

* Unit: parser de `tepochcalli.toml` (sin modelo inventado si faltan claves ⇒ `degraded`).
* Integración: fixture que cambia modelo y asserta `INDEX_STALE_MODEL` y éxito tras re-index.
* Perf: latencia de query-embed en CPU de referencia alimenta el presupuesto de spec-mcp-server (≤120ms).

## Security Considerations

* API keys: solo `tepochcalli.toml` (gitignored) o variable de entorno; nunca en opencode.json commiteado — substitution `{env:VAR}` (docs/SECURITY.md).
* La descarga del default es de HuggingFace (org `sentence-transformers`): el pin de la revisión del modelo queda documentado en SECURITY §provenance — concreta: `tepochcalli_flow.config.MODEL_REVISION` = `e8f8c211226b894fcb81acc59f3b34ba3efd5f42` (2026-10-23), **default de `[embedding].revision`** y aplicado por igual a la ruta de escritura y a la de lectura desde T6/D59 (ambas cargan el mismo directorio `<models>/<slug>@<sha>/`).

## Rollback / Monitoring

* Volver al default = restaurar la clave `[embedding]` + re-index; `models/` viejo puede purgarse para liberar disco.
* Señal de monitoreo: tamaño de `models/` y dims del índice (`search` debug reporta modelo/actual).

## Open Questions

* ¿Exponer batch-size/threads de inferencia en config v1? (propuesto: no, heurística del engine)

## Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)

**Status: Accepted 2026-11-19** — aprobada por el FTR del dueño el 2026-11-19 y **gobierna el
paso embedder de la Phase 6.5** (docs/WORKFLOW.md §Phase 6.5). Describe el destino del paso
embedder del wizard según docs/BACKLOG.md §"Wizard de instalación: flujo destino (2026-11-18)"
(H9); las secciones Accepted de arriba siguen describiendo el comportamiento vigente, que la
fase sustituye. Depende de **ADR-015** (*Accepted* 2026-11-19) y de la enmienda coetánea
(*Accepted*) en specs/spec-installer-wizard.md.

### `device` en el contrato del wizard (ref ADR-015)

* El catálogo `Preset` (`crates/tepochcalli/src/config/presets.rs:10-33`) hoy **no** tiene
  campo `device`: el contrato destino lo añade, y el wizard escribe la elección explícita del
  usuario en `[embedding].device` de `tepochcalli.toml` — la clave es **electiva**: valores
  aceptados `cpu` (preseleccionado) | `cuda` | `cuda:N` (BACKLOG.md §2 / US-H9; la clave ya existe
  en §Estructura; `mps`/otros → futuro, trigger ADR-015 §8). La
  elección aplica por igual a indexación y búsquedas: comparten el mismo embedder.
* **Enmienda 2026-12-10 ([ADR-026](../docs/adr/adr-026-torch-por-device.md), Accepted):** el `device`
  también selecciona la variante de torch en disco — el wizard sincroniza con `--extra cpu`
  (`cpu`/`mps`/`auto`/api/none) o `--extra cu130` (`cuda`/`cuda:N`) desde un único `uv.lock` con
  extras en conflicto, y el gate `embed-check` recibe `--device <persistido>` hasta
  `SentenceTransformer(device=...)`, sin fallback silencioso. El sync de usuario lleva `--no-dev`.
* **Enmienda 2026-12-11 ([ADR-027](../docs/adr/adr-027-torch-por-compute-capability.md), Accepted):**
  el mapeo anterior se refina con el compute capability de la sonda (`nvidia-smi
  --query-gpu=name,compute_cap`; sin CC en la vía rocm o ante fallo de parseo,
  `compute_capability: None`). La rueda la eligen `device` + CC: `cuda`/`cuda:N`
  con 5.0 ≤ CC <7.5 → `--extra cu126`; `cuda`/`cuda:N` con CC ≥7.5, desconocido
  o <5.0 (ninguna rueda compila esas arch) → `--extra cu130`; el resto → `--extra
  cpu`. Los tres extras conviven en conflicto por pares en el único `uv.lock`
  (180 paquetes, 2026-12-11). Esta enmienda supersede solo el mapeo de la
  anterior; todo lo demás de ADR-026 sigue vigente.
* **Enmienda 2026-12-11 (mismo [ADR-027](../docs/adr/adr-027-torch-por-compute-capability.md), §6) — gate
  tipado y reintento CPU:** el gate `embed-check` lleva un precheck puro que replica la regla
  de compatibilidad de arch de torch 2.14.1 (`DEVICE_REQUIREMENT`: intervalos por major con
  exclusiones + sets exactos) y falla con `E_DEVICE_UNSUPPORTED` antes de construir el modelo
  cuando la rueda no tiene kernels para la GPU pedida. En Install, cualquier fallo del gate con
  `device` CUDA ofrece reintentar en CPU (nunca silencioso); en Change (C2) no hay reintento:
  el fallo aborta sin aplicar. Detalle en la fila I5 de spec-installer-wizard. Con build HIP
  (ROCm, [ADR-028](../docs/adr/adr-028-rocm-amd.md) §4) el precheck compara por pertenencia la
  gfx del device (`gcnArchName`, normalizada por `:`) contra `get_arch_list()` y falla igual
  con `E_DEVICE_UNSUPPORTED`.
* **Enmienda 2026-12-11 ([ADR-028](../docs/adr/adr-028-rocm-amd.md), Accepted) — ROCm por vendor:**
  la sonda prueba ambas herramientas GPU (NVIDIA y AMD) y las filas V-08/V-10 se ofrecen
  **por vendor detectado** con badge (`CUDA [NVIDIA]`/`ROCm [AMD]`, `cuda:N [NVIDIA]`/
  `rocm:N [AMD]`); el vendor equivocado se anuncia bloqueado (`[Blocked option]`, con la
  GPU detectada entre paréntesis) en el cuerpo de la pantalla y **nunca** es seleccionable.
  Tabla de mapeo: fila ROCm/`rocm:N` persiste `device = "cuda"`/`"cuda:N"` (en torch el
  device HIP se pide como `cuda`; `rocm` no es device string válido) y el sync usa
  `--extra rocm714` (cuarto extra, conflictos por pares ×6, lock de 210 paquetes);
  la fila CUDA conserva ADR-027 (`cu126` bajo CC 7.5, `cu130` en el resto). La variante
  es **solo Linux** (0 wheels Windows en el índice): en Windows/macOS no hay fila AMD.
  El vendor elegido en memoria manda en el sync de Install; Update/resume sin elección
  resuelven por precedencia de sonda NVIDIA > AMD (atajo declarado en ADR-028 §6).
* La re-entrada `tepochcalli config embedder` **preserva el valor `device` existente** como
  preselección, para no sobrescribir una elección manual.
* Drift conocido (a corregir en la implementación FUTURA, no en esta enmienda):
  `local_config()` hardcodea `device = "cpu"` (`application/embedder_config.rs:42`) y
  `picked_config_body()` del swap (`application/swap.rs:422`) la reutiliza — hoy la re-entrada
  pisa el valor del usuario con `cpu`.
* **Reafirma el rechazo a la autoselección en runtime** (§Alternatives Considered,
  "Detección automática de GPU y selección de modelo en runtime" — no-determinismo del índice):
  NO se reabre y sigue **RECHAZADA** también con esta enmienda Accepted. La opción GPU se
  presenta como **botón deshabilitado con la razón "GPU no detectada"** cuando la sonda no la
  encuentra; si el usuario la fuerza sobre un dispositivo no
  disponible, se advierte con la cifra de procedencia `medido` y **nunca se bloquea** — el fallo
  efectivo ocurriría al cargar el modelo, no al configurar (UH §H9).

### Catálogo local ACTIVO (aclaración de `all-MiniLM-L6-v2`)

* Contradicción documentada y resuelta (corrección 2026-12-02, ADR-020; el texto anterior queda
  como histórico): el **catálogo ACTIVO es `presets.toml`**, con filas **sin preselección ni marca de
  recomendación** — IDs de ejemplo como `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) y
  `BAAI/bge-m3` (GPU recomendada, ~2300MB), reflejados en
  `crates/tepochcalli/src/config/presets.toml`. El usuario teclea un ID de HF o elige API;
  `all-MiniLM-L6-v2` queda **solo como ejemplo de la guarda `test-embed`**, no como preset
  instalado.
* La opción de **ID libre de HuggingFace** sigue vigente como salida del menú: descarga a
  `.tepochcalli/models/`, portero **test-embed** (§Gate test-embed: frase de prueba, dims,
  nombre real, rechazo de no-embeddings) y campo opcional `HF_TOKEN` para modelos gated.
* Procedencia de las cifras (`declarado` catálogo / `estimado` fórmula `params × 4 bytes × 1.3`
  / `medido` RSS del gate) y badges del host: véase §Tres fuentes de verdad y
  spec-installer-wizard.md §D8.2 — no se duplican aquí.

### Sin campo `endpoint` + guarda anti-exfiltración (LAG de documentación, comportamiento YA implementado)

* `[embedding]` **NO tiene campo `endpoint`**: LiteLLM deriva proveedor y endpoint por defecto
  del prefijo de `model` (p. ej. `openai/` → `https://api.openai.com/v1`). La API key de la
  salida externa corresponde al endpoint **preestablecido** del proveedor; ni el wizard lo pide
  ni el TOML lo escribe.
* `api_key_env` es el **NOMBRE** de la variable de entorno y gana sobre `api_key` literal
  (§Upgrade path: precedencia env-var > fichero, ya documentada).
* El loader del flow **rechaza `://`, `http` o `@` dentro de `model`** con `provider =
  "litellm"` (avisa y cae al default): un `model` con componente de endpoint haría que LiteLLM
  enviara el texto del usuario a ESA URL — exfiltración por config. Está **ya implementado** en
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:357-369`; esta enmienda lo
  eleva a contrato documentado, sin cambiar el código.
* Endpoint custom (Ollama/vLLM/proxy): se declara como **variable de entorno de LiteLLM**
  (`OPENAI_BASE_URL`, `OLLAMA_API_BASE`) en `opencode.json` — fuera del TOML y del wizard, y no
  es contrato de Tepochcalli sino de LiteLLM.

## Enmienda 2026-11-20 — descarga de embedder cancelable y sin red (ADR-016, H9)

**Status: Accepted 2026-11-20** — orden directa de Fisherk2 («orden de Fisherk2, 2026-11-20»),
registrada en docs/BACKLOG.md §2 / US-H9 y §4 / D-009. Decisión de fondo:
[ADR-016](../docs/adr/adr-016-resiliencia-offline-y-rollback.md). **Refina** ADR-007/008/015 y la
§Enmienda 2026-11-18 sin re-escribirlas. Alcance: **solo el flujo de descarga del modelo local**
en H6/H9 (y H7 si descarga algo); la rama de API externa no descarga y el modo degradado de
runtime **no cambia**.

### Preflight antes de tocar `.tepochcalli/models/`

* Antes de crear el directorio estable `<models>/<slug>@<revision>/` o escribir en la caché
  temporal de descarga, el wizard comprueba la conectividad mínima que la operación necesita
  (API/host de HuggingFace para el snapshot; proveedor LiteLLM si la salida es API externa).
* Sin red ⇒ **cancelar la operación con rollback** antes de escribir `[embedding]` en
  `.tepochcalli/tepochcalli.toml`: error tipado con razón y acción correctiva (reconectar o usar
  `--offline` con snapshot ya cacheado). No se crea ni se modifica `.tepochcalli/models/`, no se
  toca `.tepochcalli/db/` y cualquier índice previo sigue servible. No hay instalación degradada
  ni parcial por falta de red.
* `--offline` (D7.3) conserva su regla: con snapshot válido no hay preflight; sin caché,
  `E_OFFLINE_NO_CACHE` como en la matriz de edge cases.

### Cancelación en progreso y limpieza de parciales

* El botón **Cancel** del TUI y `Ctrl+C` comparten el manejador de cancelación cooperativa de
  `specs/spec-installer-wizard.md` §Enmienda 2026-11-20: detienen el stream, descartan el fichero
  en escritura y descartan el **staging atómico** de la operación
  ([ADR-022](../docs/adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04), cancelando la
  instalación completa — no solo el paso embedder.
* El directorio estable `<slug>@<revision>/` sigue publicándose por **rename atómico** solo tras
  pasar el gate `test-embed` (§Gate test-embed, T6/D59). Un snapshot cancelado no se publica: se
  borra el parcial y no queda `<slug>@*` a medias en `.tepochcalli/models/`.
* Tras la compensación se verifica «sin restos»: ni parcial, ni marker de instalación, ni
  `[embedding]` recién escrito. Los modelos locales (p. ej. `paraphrase-multilingual-MiniLM-L12-v2`) y el preset
  `BAAI/bge-m3` quedan sujetos a la misma regla que un ID libre de HuggingFace.

### Frontera con el modo degradado y con `sin dato` (R-offline-4)

* El estado `degraded` de `rag_status()` (salida 5, `--skip-model`, `provider = "none"` →
  `E_NO_EMBEDDER`) es un estado de **runtime** y **sigue vigente sin cambios**: responde honestamente
  cuando el vault no tiene embedder, también tras una elección explícita del usuario. No es la
  salida de una instalación cancelada por red.
* La frase de US-H9 «si la API no responde, se muestra `sin dato` sin fallar la instalación»
  (§Extracción de requisitos vía API pública de HuggingFace; ADR-015 §4.2) regula **únicamente la
  estimación previa** de disco/RAM/GPU del menú. Si falla la API de estimación: `sin dato` y el
  flujo continúa. Si falla la red en la **descarga real** del snapshot: cancelación con rollback
  (R-offline-1/R-offline-2). Un `sin dato` no autoriza instalar parcialmente ni degrada el RAG.
* El swap atómico D8.4 mantiene su invariante: el índice viejo permanece servable y el modelo
  viejo solo se borra tras el éxito; ante cancelación, config, índice y modelo viejos quedan
  intactos.

### Verificación exigida a la implementación

* Sin red antes del primer escrito → cancelación tipada, `.tepochcalli/models/` sin cambios y
  `.tepochcalli/tepochcalli.toml` sin `[embedding]` nuevo.
* Cancelación vía botón y vía `Ctrl+C` a mitad de descarga → cero parcial en `models/`, rollback
  aplicado y verificación «sin restos».
* No regresión: `rag_status()` con `provider = "none"` → `degraded` + `fix_hint`, `search` del MCP
  `tepochcalli-rag` → `E_NO_EMBEDDER`, y `sin dato` solo en la estimación de requisitos.
* Evidencia `declarado` hasta la implementación (ADR-016 §6).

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

| Ancla reemplazada (esta spec) | Antes | Ahora |
| --- | --- | --- |
| §Summary (`:11`) y §Goals (`:23`) | «default local con `paraphrase-multilingual-MiniLM-L12-v2`»; «default cero-configuración: el wizard descarga e instala el modelo y nada más» | **sin modelo default**: el usuario escribe un ID de HF o elige API; MiniLM queda como **una fila más del catálogo, sin marca de default** (384 dims, ~470 MB, CPU — §Ficha del modelo elegido `:43-50` conserva la ficha, no el rango) |
| §Selección de provider (D7.1), tabla de salidas (`:72-78`) | salida 1 «RECOMENDADO, pre-seleccionado» | ninguna salida preseleccionada; las cinco salidas y su rollback siguen; `presets.toml` deja de ser la fuente de los números |
| §`presets.toml` (`:88-129`) | `size_mb`/`disk_mb` alimentan la UI; `recommended_flag = true` en exactamente un preset | los números canónicos salen de `snapshot_download(..., dry_run=True)`; **`recommended_flag` se retira del esquema** (debido del dueño 2026-12-01; sustituye el punto «exactamente un preset recomendado» de ADR-007 D7.2) y `size_mb` queda como nota humana (`crates/tepochcalli/src/config/presets.toml:9-10`) |
| §Tres fuentes de verdad (`:131-142`) y §Extracción vía API HF (`:144-156`) | tamaños de blobs de `model.safetensors`; `declarado` para presets | `💾`/`🧠`/`🎮` **`medido`** también para IDs libres (RSS del gate + disco real); el prefiltro de etiquetas HF pasa a `other=embeddings`, `other=text-embeddings-inference`, `other=text-embeddings`, `other=embedding` (más los `pipeline_tag` ya listados) |
| §Cache de modelos (`:207-212`) | caché de descarga «temporal» con reanudación implícita | **sin reanudación entre procesos** en `huggingface_hub` 1.33.0: el parcial lleva nonce por corrida (`file_download.py:2003`) y el `finally` lo borra (`:2042-2045`) → semántica correcta **«reintentable a nivel de fichero»**; `HF_HOME` documenta además `models/hub/` y `models/xet/` (`constants.py:169,341`) |
| §Estructura de `tepochcalli.toml` (config/) (`:181-199`) y §HF_TOKEN (`:158-164`) | `<vault>/.tepochcalli/config/tepochcalli.toml` | `.tepochcalli/tepochcalli.toml` (raíz del runtime), gitignored **por fichero**, permisos `600` (ADR-021) |
| §Requisitos mínimos (`:214-217`) | piso 8 GB | el piso sigue y **se declara por ID medida**: si el usuario escribe un ID cuyo peso excede F1 (p. ej. `Qwen/Qwen3-Embedding-8B`, ~15,1 GB en bf16, 4096 dims), el wizard lo dice con la cifra de `dry_run` antes de bajar nada, y la adopción exige re-index completo |
| §Enmienda 2026-11-18, catálogo ACTIVO (`:295-299`) | «exactamente dos presets — MiniLM (recomendado/preseleccionado) y `BAAI/bge-m3`» | el catálogo sigue siendo `presets.toml` como datos, **sin filas nuevas obligatorias y sin campo de recomendación**: las IDs que muestran V-11/V-12 son **ejemplos del prompt** («e.g. …», instantánea `:287,:313`), no entradas que haya que materializar. MiniLM pierde el sufijo «(default)» del `name` y `recommended_flag` **sale del contrato** (sustituye ese punto de ADR-007 D7.2; se enlaza, no se re-edita). La orientación es el badge `Recomendable: ✅/⚠️/⛔` calculado con peso medido + hardware del host (instantánea `:172,:205,:261`) |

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
  que reportan la re-entrada y `rag_status`. Caso que motivó la decisión:
  `mistralai/Mistral-Multimodal-Embed-1B` declara `model_type: mistral_contrastive` con `auto_map` a
  `configuration_mistral_contrastive.py`, `modeling_mistral_contrastive.py`,
  `image_processing_mistral_contrastive.py` y `processing_mistral_contrastive.py`; sin la concesión **no
  carga**, así que la denegación absoluta lo dejaría fuera del catálogo. El filtro de etiquetas **no** es
  una guarda de seguridad: `embeddings` ✓ no implica confianza.
* **`--non-interactive` (CI, re-instalación): bloquear y fallar tipado** (dueño 2026-12-01). Sin TTY no
  hay a quién confirmar: un candidato que exija `trust_remote_code` **no se descarga ni se materializa**
  y falla con el error tipado de candidato rechazado (banda 43-45 del wizard, sin código de salida nuevo)
  más la acción correctiva explícita (`tepochcalli config embedder` en corrida interactiva). La constancia
  escrita en una corrida interactiva previa **no se hereda silenciosamente** para habilitar una descarga
  nueva sin re-advertir; lo único que autoriza sin re-preguntar es **cargar el snapshot `<slug>@<sha>/` ya
  materializado** — así el runtime headless del MCP (`search`, `index_refresh`) no se rompe.

### Criterios de aceptación medibles

* `just test-engine`/`test-mcp-tools` en verde con `model_store.py` re-escrito a «reintentable»: cero
  promesas de reanudación en código, docs o TUI (`grep -rniE "reanud|resume" flow mcp crates/tepochcalli/src`
  sin hits sobre la descarga).
* Gate `test-embed` y barra de progreso sobre un ID libre **no listada** en el catálogo: el % tiene
  denominador real o no se imprime % (fallback a estado).
* `revision` no-SHA rechazado antes de tocar red; dos corridas del mismo id+SHA no repiten descarga de
  lo ya terminado.
* Cambio de dims (384 → 4096) produce `E_MODEL_MISMATCH`/`INDEX_STALE_MODEL` y exige
  `tepochcalli reindex --confirm` (sin mezcla de vectores).
* Fixture con `auto_map` servido por mirror local, corridos los dos modos: en `--non-interactive` falla
  tipado (banda 43-45) con cero escritos en `models/` y cero red fuera del loopback; en interactivo, tras
  listar los `.py` y confirmar, materializa y deja `[embedding].trust_remote_code = true` visible en la
  re-entrada y en `rag_status`.

### Tabla de impacto (inventario anterior → destino)

| ruta:línea | qué hace hoy | destino con esta enmienda |
| --- | --- | --- |
| `specs/spec-embeddings.md:11,23,43-50,72-78,88-129,131-164,181-199,207-212,214-217,246-249,295-299` | default, preselección, cifras del catálogo, caché, ruta del toml | reemplazadas por las tablas de arriba (el texto Accepted queda como histórico) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42,46` | `CONFIG_RELPATH` con `config/`; `DEFAULT_EMBEDDING_MODEL` literal | ruta nueva; **el default y su fallback desaparecen del contrato**: si el toml está incompleto no se inventa modelo ⇒ `degraded`/`E_NO_EMBEDDER` |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/model_store.py:9-12,98` | docstring y `shortcut:` «caché reanudable» | reescritos a «reintentable a nivel de fichero» (ADR-020 §4.6) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:45-59,66-77` | taxonomía `_DOWNLOAD_ERROR_NAMES` y clasificación por MRO | test de regresión de `IncompleteSnapshotError` (`errors.py:486`) |
| `crates/tepochcalli/src/config/presets.toml:9-10` | `size_mb`/`disk_mb` como fuente de la UI | nota humana; el número canónico es `dry_run` |
| `crates/tepochcalli/src/config/presets.toml:3,14,30` | `name` con «(default)»; `recommended_flag = true`/`false` | campo retirado del esquema y del parser; nombre sin sufijo |
| `crates/tepochcalli/src/application/embedder_gate.rs:102,116-118,243-244` | comentarios y assert «para reanudar» | reescritos: `.cache/` conserva lo **terminado**, no el byte parcial |
| `tests/unit/test_config.py` | parser del toml y sus defaults | parser con la ruta nueva y sin default de modelo |

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — decisiones del dueño cerradas en C4.5 y registradas en
`docs/BACKLOG.md` §8; **prevalece** sobre la §Enmienda 2026-12-01 en los puntos que aquí se corrigen,
sin borrar su texto.

* **ID canónico en V-10…V-13:** el **ID que teclea el usuario**; los nombres concretos son solo
  ejemplos entre paréntesis, sin default ni fila obligatoria.
* **Mistral/Qwen:** **ejemplos del prompt, nunca filas de `presets.toml`**; el gate `test-embed`
  decide sobre el ID del usuario. Límite declarado: **no se descargaron los ~2,48 GB** para medir
  `mistral_contrastive`, y **ninguna ID de ejemplo se promociona a catálogo**.
* **`trust_remote_code`:** **registro por `id`+SHA** (p. ej. `[embedding.concesiones]`), no booleano
  único, para que la concesión **no se herede entre modelos** en un swap con `--keep-previous`.
  Denegación por omisión y bloqueo bajo `--non-interactive` intactos; la variante exacta del error
  en la banda 43-45 la fija la implementación de S6 con `just rust-test`.
* `huggingface_hub` 1.33.0 quedó **autorizada por el dueño el 2026-12-01** (ADR-020 Accepted): no
  está «sujeta a visto bueno».
* **C5.5 (orden del dueño 2026-12-02), retirada del fallback:** no hay modelo default ni
  preseleccionado; si `[embedding].model`/`revision` faltan **no se inventa ningún ID** ⇒ RAG
  `degraded` (`provider none`, `E_NO_EMBEDDER`). Los ejemplos anteriores de esta spec quedan como
  históricos, no como recomendación vigente.
* `ibm-granite/granite-embedding-748m-vision-r2` **no se sugiere**: es multi-vector, exige
  `custom_code`/`trust_remote_code` y produce vectores de longitud variable, incompatible con la
  columna single-vector; sigue **RECHAZADO** en README, sin fila de catálogo ni tabla de tiers.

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
