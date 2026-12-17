# Spec: Servidor MCP `tepochcalli-rag` (capa de comunicación)

* **Status:** Approved 2026-10-27 (FTR Phase 2→3, docs/WORKFLOW.md §4) · Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · Amended 2026-11-03 (rev. 2: `index_refresh` sin argumentos, orden del dueño) · Amended 2026-11-12 (T2-bis: traza de progreso en `index_refresh` por `stderr`; contrato JSON intacto) · **Enmienda 2026-12-01 (Accepted 2026-12-01) — ruta de config y fin del default** (§Enmienda 2026-12-01) · **Enmienda 2026-12-02 (Accepted) — `trust_remote_code` en `rag_status`** (§Enmienda 2026-12-02) · **Enmienda 2026-12-02 C5.5 (Accepted) — sin modelo default en los ejemplos** · **Enmienda 2026-12-07 (Accepted 2026-12-07) — `MODEL_DIR` en `environment` y sidecar `revision`** (§Enmienda 2026-12-07) · **Enmienda beta.17 — congelamiento de contrato 2026-12-14** (§Enmienda beta.17 — congelamiento de contrato) · **Enmienda beta.18 — gate de latencia en `index_refresh` 2026-12-15** (§Enmienda beta.18) · **Enmienda beta.19 — D-GATE2/D-FILE2 2026-12-15** (§Enmienda beta.19) · **Adenda beta.19 D-ATTEMPTS 2026-12-15** (§Enmienda beta.19 (adenda D-ATTEMPTS)) · **Enmienda beta.20 — gate single-shot, bound honesto y `search` 3b (FZ-1)** (§Enmienda beta.20) · **Enmienda beta.22 — `config.extraction` en `rag_status` y techo <250 (ADR-030)** (§Enmienda beta.22)
* **Date:** 2026-10-21
* **Author:** Arquitecto (entrevista /spec)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** docs/BACKLOG.md (capa MCP Server; H1-H2 anexo 2026-10-30), ADR-005 (ports/adapters), ADR-007 (tool `rag_status` + dialecto `E_*`, D7.3), ADR-009 (conversor resumen-only), ADR-010 (índice multi-raíz), ADR-011 (dieta de dependencias), specs/spec-rag-engine.md, specs/spec-markitdown.md, specs/spec-embeddings.md, docs/WORKFLOW.md Phase 2

## Summary

`tepochcalli-rag` es un servidor MCP en Python (`.tepochcalli/mcp/`) que corre como proceso stdio local dentro del venv del proyecto y expone al harness OpenCode V2 **siete** herramientas con contrato fijo: las cuatro preexistentes `search`, `index_refresh`, `add_source` y `rag_status` (observabilidad D7.3/ADR-007), y las tres del conversor `convert_document`, `convert_base64` y `list_formats` (D28/ADR-009). Es el puerto (hexagonal) detrás del cual vive el motor CocoIndex/LanceDB; garantiza respuestas con citas estructuradas y presupuesto de tokens ≤2000 por consulta. Las cuatro preexistentes conservan su forma salvo los campos **aditivos** documentados aquí (`roots` en `index_refresh`; `last_refresh_roots`, `available_roots` y `configured_roots` en `rag_status` — este último desde `INDEXER_DIR`, con `available_roots`/D67 intacto).

## Problem / Motivation

Sin una frontera tipada, el agente leería archivos crudos del vault (tokens por los cielos, sin citas confiables) o dependería de la API interna del motor (acople que rompe prompts al migrar motor). El harness necesita herramientas estables cuyos schemas hagan imposible una consulta no citada ni fuera de presupuesto.

> Como agente de investigación, quiero una herramienta `search` que me devuelva fragmentos con su archivo, encabezado y offsets, para citar la fuente original exacta en cada afirmación.

## Goals and Non-Goals

### Goals

* Contratos D6 exactos con ejemplos JSON y errores tipados (formato único de error).
* `search` end-to-end (tool-call→respuesta) **<500ms** p95 en CPU (criterio 3); punto de medición definido.
* Presupuesto de tokens por respuesta: diseño determinista ≤~1600 tokens de payload (criterio 4, con margen).
* `index_refresh` delta-only sobre el conjunto de raíces declarado en **`INDEXER_DIR`**, con reporte `{scanned, indexed, skipped, elapsed_ms, locked, roots}` y validación atómica `fail-fast` (criterio 2; ADR-010).
* `add_source` = conversión markitdown + escritura en `00-resources/<subdir>/` + refresh (criterio 7).
* `rag_status` = diagnóstico del provider/embedder e índice (estado `ok`/`degraded`, motivos `E_*` con `fix_hint` accionable, raíces disponibles e indexadas), coste <250 tokens por forma (D7.3/ADR-007, D67; techo vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)).
* Las 3 tools del conversor devuelven **solo** el resumen de 5 claves; el cuerpo nunca cruza el wire (H1/H2, D36).

### Non-Goals

* Endpoints de red (HTTP/socket) — stdio local exclusivamente (docs/SECURITY.md).
* Generación de respuestas con LLM dentro del server (esa es la capa del agente).
* Chat de múltiples turnos, historial, o stateful sessions: las tools son stateless salvo el índice y las raíces de la última pasada.
* Convertir ≠ indexar: el conversor no indexa (D35/D49); la ingesta sigue siendo `add_source`.
* OCR de documentos escaneados: fuera de v1 (⇒ `SOURCE_UNREACHABLE` con guía).

## Proposed Solution

Un paquete `tepochcalli_mcp` instalado en `.tepochcalli/venv/` (ADR-004), lanzado por OpenCode vía `mcp.servers.tepochcalli-rag` (stdio). Usa el SDK oficial de MCP para Python; las handlers implementan la lógica fina de selección de contexto sobre la API de lectura de LanceDB del flow (spec-rag-engine).

## Detailed Design

### API / Interface Design — tool `search`

Contrato: `search(query: str, top_k: int = TEPOCHCALLI_TOP_K (5), path_filter: str | None = None)`

```jsonc
// request (arguments del tool call)
{ "query": "¿qué métricas usa el modelo X en pacientes pediátricos?",
  "top_k": 5, "path_filter": "00-resources/lit-pediatría/**/*.pdf" }

// response (content[0].text = JSON canónico)
{ "query": "…", "took_ms": 142, "truncated": false,
  "results": [
    { "text": "…fragmento…",
      "source_path": "00-resources/lit-pediatría/ruiz2024.pdf",
      "heading": "2.3 Medidas de resultado",
      "char_start": 4120, "char_end": 5088, "score": 0.87 } ] }
```

* `path_filter`: glob relativo a la raíz del vault; se aplica como pre-filtro en la query LanceDB (`WHERE source_path LIKE …` traducido de `*`→`%`).
* `top_k`: por omisión el valor de **`TEPOCHCALLI_TOP_K`** (5) — es el `default` del schema, fijado **al arrancar** el proceso MCP. El agente puede sobreescribirlo por llamada; `budget.effective_top_k` acepta 1–20 y recorta el efectivo a **8** (fuera de rango ⇒ `VALIDATION_ERROR`). Un `TEPOCHCALLI_TOP_K` no entero o fuera de `[1,20]` cae a 5.
* `source_path`: ruta POSIX **relativa al vault** (D41/ADR-010 §4.2). Con N raíces, `materiales/a.pdf` y `documentos/a.pdf` son citas distintas; el prefijo `00-resources/` solo aparece cuando el material vive ahí. Es un cambio *breaking* del campo, asumido por el dueño.
* `score`: similitud normalizada [0,1] del híbrido ANN+FTS; orden descendente garantizado.
* Campo aditivo (T7, 2026-10-23): `offsets_ref: "source" | "extract"` — `source` si el slice del archivo original reproduce `text` (`md/markdown/txt`), `extract` si los offsets citan el markdown extraído por **markitdown** (`pdf/docx/pptx/xlsx/xls`; el binario jamás es el espacio de cita). No hay Docling (ADR-011/D53).
* Campos congelados por contrato (Hyrum, ADR-005): extensiones futuras solo aditivas/opcionales.

### Tool `index_refresh`

Contrato: `index_refresh()` — **sin argumentos**. Ejecuta un ciclo de actualización delta del flow (con lock de un solo proceso) sobre el conjunto de raíces que declara el usuario en **`INDEXER_DIR`** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`; multi-valor por **comas**, `strip`, vacíos descartados; ausente o vacía ⇒ `["00-resources"]`, D32/D42). El MCP **no puede añadir ni quitar raíces**: el conjunto vive solo en esa variable —no en la llamada y no en `tepochcalli.toml`—, y cambiarlo es editar la variable y reiniciar el MCP, nunca un argumento. El resto del contrato multi-raíz (recursión, raíz-fichero, dedup de solapadas) se aplica a ese conjunto.

> **El argumento `directories` se retiró el 2026-11-03 (orden del dueño).** El argumento retirado **no tiene efecto**: el SDK valida por firma y descarta las claves desconocidas, así que la tool se ejecuta con el conjunto de `INDEXER_DIR`. No es un error — es la garantía de que el wire no puede cambiar el conjunto. Razón: con el target de CocoIndex una pasada **declara el estado completo del índice**, así que aceptar un subconjunto («indexa solo `documentos/`») **purgaría** las filas de las demás raíces — permitirlo contradecía la regla de que solo el usuario cambia el conjunto. El delta ya es memoizado, así que re-escanear el conjunto completo cuesta solo lo que cambió: no se pierde rendimiento.

```jsonc
{ "scanned": 214, "indexed": 3, "skipped": 211, "elapsed_ms": 8200, "locked": false,
  "roots": ["00-resources", "03-Citations"] }
```

* `scanned`: archivos visitados en la pasada; `indexed`: (re)escritos al índice; `skipped`: memoizados/inalterados/excluidos; `elapsed_ms`: duración de la pasada. La identidad `scanned == indexed + skipped` se mantiene en toda pasada (incluido `locked` y directorio vacío).
* `roots`: campo **aditivo** (ADR-005/Hyrum) con el conjunto completo que declara `INDEXER_DIR` para esa pasada. Añadirlo no rompe consumidores; quitarlo o renombrarlo, sí.
* **Validación en el borde, antes de la costura** (`paths.validate_roots`, puro): raíz inexistente, tipo equivocado (un documento donde se espera un directorio o viceversa), fuera del vault o con `..` ⇒ `VALIDATION_ERROR` con `details: {requested, exists, suggestions[], vault_dirs[]}`. Las `suggestions` son por similitud sin distinguir mayúsculas (`Documentos` → `documentos`). El server lee la variable de su propio entorno en cada llamada; editar `opencode.json` exige reiniciar el MCP para que el proceso reciba el valor nuevo.
* **Fail-fast atómico (D65):** se valida el conjunto **completo** antes de caminar ninguna raíz. Una raíz mala ⇒ no se indexa ninguna y el recuento del índice no cambia. Un índice parcial que nadie pidió es peor que un error corregible.
* **Directorio vacío no es error:** `{scanned: 0, indexed: 0, skipped: 0, …}` — el agente no debe leerlo como fallo.
* Raíces solapadas o repetidas del conjunto se **deduplican**; una raíz puede ser un fichero suelto (ADR-010 §4.4). La recursión y la poda de directorios de punto (`.tepochcalli/`, `.obsidian/`, `.trash/`) ya las resuelve el conector `localfs`.
* Los documentos binarios (`.pdf/.docx/.pptx/.xlsx/.xls`) quedan **fuera** del presupuesto Δ<30 s y se miden aparte (D51): el criterio 2 aplica a deltas de texto. Un delta grande puede exceder 30 s: el server responde al completar y el timeout del harness cubre 120 s (TRD).
* **Traza de progreso (T2-bis, 2026-11-12):** el JSON de esta tool **no cambia** (siguen siendo esas 6 claves y nada más). Lo que se añade es que el proceso escribe a **`stderr`** —vía `logging`, que `python -m tepochcalli_mcp` fija a `sys.stderr`— una línea al abrir el ciclo con las raíces, una línea `extrayendo` / `extraído en N ms` por **documento binario** (los únicos con coste de segundos; los `.md`/`.txt` no se trazan uno a uno: 10 000 notas serían 10 000 líneas de ruido), la traza honesta `candado retenido` cuando otro proceso tiene el lock, y las cuentas finales. Razón: un PDF de 335 páginas tarda 50,6 s solo en extraerse ([documents](../docs/acceptance/documents.md) §2) y quien llamaba veía silencio. `stdout` queda **exclusivamente** para el JSON-RPC: una línea de log ahí corrompe el protocolo, y hay test que lo afirma.

### Tool `add_source`

Contrato: `add_source(uri: str, subdir: str | None = None)` — convierte URL/archivo a Markdown (capacidad markitdown, spec-markitdown), escribe bajo `00-resources/<subdir|_inbox>/`, luego invoca el ciclo de `index_refresh` internamente.

```jsonc
{ "ok": true, "written_to": "00-resources/_inbox/paper-2026-03.md",
  "indexed": { "scanned": 215, "indexed": 1, "skipped": 214, "elapsed_ms": 2600 } }
```

* **`00-resources` debe estar declarada en `INDEXER_DIR`:** si no lo está, `add_source` rechaza con `VALIDATION_ERROR` **antes de escribir**, con `details: {requested, allowed, hint}` — `requested` = `00-resources`, `allowed` = el conjunto declarado, `hint` = añadirla a la variable o usar `convert_document` con un `output_path` dentro de una raíz indexada. Escribir un fichero que el índice no va a ver es una promesa falsa; antes la tool lo añadía a la unión del refresh de esa llamada, y con el conjunto fijado en la variable eso ya no es posible sin que el MCP modifique raíces.
* Validación en el borde: `subdir` normalizado, sin `..`, queda dentro de `00-resources/`; `uri` acepta `http(s):`, `file:` (ver advertencia de seguridad). Un `file:` **inexistente** ⇒ `VALIDATION_ERROR`: la ruta mal escrita es un argumento corregible, no un documento ilegible que merezca `SOURCE_UNREACHABLE` (D64). El shape de respuesta **no cambia**.

### Tool `rag_status` (D7.3/ADR-007)

Contrato: `rag_status()` — sin argumentos. Devuelve el diagnóstico mínimo del provider de embeddings, el índice y la config; es barato por diseño (<250 tokens, techo vigente `<250` por [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md); ver §Presupuesto de tokens) para que el agente lo llame ante cualquier `E_*` sin penalizar la conversación.

```jsonc
// request (arguments del tool call)
{ }

// response — instalación sana con modelo elegido (ejemplo; sin default ni preselección)
{ "embedder": { "mode": "local",
                "model": "paraphrase-multilingual-MiniLM-L12-v2",
                "dims": 384, "provider": null, "trust_remote_code": false },
  "index":    { "rows": 1240, "model_matches_config": true,
                "last_refresh": "2026-10-21T14:32:10Z", "db_size_bytes": 18400000,
                "last_refresh_roots": ["00-resources"],
                "available_roots": ["00-resources", "documentos", "materiales"],
                "configured_roots": ["00-resources"] },
  "config":   { "path": ".tepochcalli/tepochcalli.toml", "model_dir": ".tepochcalli/models",
                "valid": true, "problems": [], "unknown_env": [],
                "extraction": { "max_file_bytes": 104857600, "max_total_chars": 20000000,
                                "max_output_chars": 10000000 } },
  "health":   { "state": "ok", "reason": null, "fix_hint": null } }

// response — instalación con "Configurar después" (salida 5 del menú embedder)
{ "embedder": { "mode": "none", "model": null, "dims": null, "provider": null, "trust_remote_code": false },
  "index":    { "rows": 0, "model_matches_config": true,
                "last_refresh": null, "db_size_bytes": 0,
                "last_refresh_roots": [], "available_roots": ["00-resources"],
                "configured_roots": ["00-resources"] },
  "config":   { "path": ".tepochcalli/tepochcalli.toml", "model_dir": ".tepochcalli/models",
                "valid": true, "problems": [], "unknown_env": [],
                "extraction": { "max_file_bytes": 104857600, "max_total_chars": 20000000,
                                "max_output_chars": 10000000 } },
  "health":   { "state": "degraded", "reason": "E_NO_EMBEDDER",
                "fix_hint": "Ejecuta `uvx tepochcalli config embedder` y luego `index_refresh()`" } }
```

* `index.last_refresh_roots`: raíces de la última indexación **de la sesión** (D42/ADR-010 §4.1); `[]` si aún no hubo refresh. Hace observable qué dejó indexado la pasada anterior.
* `index.available_roots`: directorios de **primer nivel** del vault que son indexables; los de punto (`.tepochcalli/`, `.obsidian/`, `.trash/`) quedan fuera (D67). El agente **pregunta** qué hay en vez de adivinar qué carpeta indexar. Es el inventario del vault, **no** el conjunto configurado.
* `index.configured_roots` (aditivo, beta.15): raíces declaradas en `INDEXER_DIR` tal cual las parsee la config — el conjunto que `index_refresh` indexa de verdad. Vive al final del bloque `index`; el techo <250 tokens (ADR-030) sigue aplicando y lo pinan los tests de presupuesto con las listas canónicas (una lista patológica de raíces podría tensarlo; no se rediseña el presupuesto aquí).
* Salida 5 ("Configurar después"): el vault se instala COMPLETO (todas las demás fases del wizard corren), la indexación inicial se omite, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config.

* `embedder.mode`: `local` (peso en `MODEL_DIR` — default `.tepochcalli/models/`), `api` (LiteLLM: `provider` nombra el proveedor, `model` su id) o `none` (sin provider — salida 5).
* `embedder.trust_remote_code`: campo **aditivo**, booleano y siempre presente (`false` por omisión), leído desde `.tepochcalli/tepochcalli.toml` ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.4): `true` solo si el usuario concedió código de tercero tras el aviso con la lista de `.py`, el repo y el SHA. Se añade **al final** del bloque `embedder` —`mode`/`model`/`dims`/`provider` conservan su orden—, sin deducirlo del nombre del modelo, sin tocar la taxonomía `E_*` y sin romper el techo de <250 tokens (vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)). Con `dims: null` (sin default) sigue siendo `false`.
* `index.model_matches_config`: `false` cuando el campo `model` de los metadatos del índice ≠ `[embedding].model` de config **o** cuando `revision` ≠ `[embedding].revision` (gate anti-cruce de dims; el sidecar `db/index-meta.json` registra `model + dims + revision` en la instalación — D7.1; el matching por nombre+SHA cierra el cruce de dos modelos con las mismas dims, §Enmienda 2026-12-07).
* `health.reason` usa exclusivamente los códigos de §Códigos de error estructurados; `fix_hint` es la solución exacta para el usuario (la regla del vault en specs/spec-agent-workflow.md obliga al agente a reportarla, no el error crudo).
* `config.valid` = el toml parsea **y** no hay problemas **bloqueantes** (`valid` no es «`problems` vacío»): un aviso de `MODEL_DIR` aceptado —dentro del vault pero fuera de `.tepochcalli/`— se publica en `problems` con `valid: true` (ver §Criterios 2026-12-07 y `tools/rag_status.py`). Mide coherencia de la configuración, no existencia del fichero: ausente ⇒ `true` (los defaults son canónicos).
* `config.problems`: mensajes cortos (≤80 chars, tope 3 + `"… y N más"`) de lo que el usuario escribió mal en el `environment` — `TEPOCHCALLI_ROOT` inexistente o que no es directorio, **cada** raíz de `INDEXER_DIR` que falle (con la sugerencia cuando la hay), `TEPOCHCALLI_TOP_K` no entero o fuera de `[1,20]`, y `MODEL_DIR` que resolviendo **dentro** del vault queda **fuera de `.tepochcalli/`** (aviso: el valor se acepta, §Enmienda 2026-12-07). Es diagnóstico completo: `index_refresh` sigue siendo fail-fast y nombra solo la primera raíz mala (D65).
* `config.unknown_env`: nombres que **parecen** nuestras variables y no lo son (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…), tope 3. Es el único error de configuración que ningún validador de valor puede cazar: una clave mal escrita se ignoraría en silencio.
* `config.extraction` (aditivo, beta.22; [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)): límites **efectivos** de `[extraction]` —`max_file_bytes`/`max_total_chars`/`max_output_chars`, los nombres del TOML— leídos de `Config.extraction` post-sanitización del loader (defaults del motor 104857600/20000000/10000000 si la sección falta; nunca se re-parsea el TOML en el handler). Siempre presente, **última** clave de `config`. Limitación vigente: los warnings del loader ante un valor inválido (p. ej. `max_total_chars = -1` ⇒ default del campo) **no** se superficializan en `problems` —solo viven en el log— y no invalidan `valid`. Sin `[chunking]` en el wire (no pedido).
* Ni `problems` ni `unknown_env` degradan `health`: un `INDEXER_DIR` malo no rompe `search` (el índice ya construido sigue sirviendo) y un estado `degraded` exigiría un `E_*` nuevo, que D39 prohíbe.

### Tools del conversor (D28/ADR-009)

`convert_document(path, output_path?, format?)` y `convert_base64(data, output_path?, format?, filename?)` convierten un documento a Markdown **en proceso** y devuelven solo el resumen; `list_formats()` publica el catálogo. El cuerpo nunca viaja en `content[0].text` (H1/H2, D36). Catálogo, cadena de fallback y detalle del conversor: [spec-markitdown](spec-markitdown.md).

```jsonc
// convert_document(path, output_path?, format?)  → y convert_base64(data, output_path?, format?, filename?)
{ "written_to": "00-resources/informe-anual.md",
  "source_uri": "00-resources/fuentes/informe-anual.docx",
  "bytes": 48213, "chars": 47120,
  "preview": "# Informe anual 2026\n\n…", "truncated": true }

// list_formats()
{ "formats": [".pdf", ".docx", ".pptx", ".xlsx", ".xls", ".html", ".htm", ".csv",
              ".txt", ".md", ".markdown", ".json", ".jsonl"],
  "count": 13, "notes": "…sin OCR: un PDF escaneado no tiene capa de texto…" }
```

* **Sin clave `ok`**: el éxito es la ausencia de error; `truncated` solo aparece cuando `preview` (≤500 caracteres) se recortó. `bytes`/`chars`/`preview` se leen del fichero escrito, no del buffer en memoria.
* **B′ (D31):** entrada y `output_path` deben resolver dentro del vault; `..`, ruta absoluta externa o symlink que escapa ⇒ `VALIDATION_ERROR`. La validación corre **antes** de convertir.
* **Existencia y tipo en el borde (D64):** `path` inexistente o que es un directorio ⇒ `VALIDATION_ERROR` con `details.suggestions`, sin invocar markitdown. El padre del `output_path` debe existir como directorio dentro del vault.
* **Idempotencia (D66):** destino con los mismos bytes ⇒ misma respuesta de éxito; con bytes distintos ⇒ `VALIDATION_ERROR` («elige otro `output_path`») y nombre alternativo propuesto. Nunca se sobrescribe.
* `convert_base64` exige `format` **o** `filename`; sin pista de tipo ⇒ `VALIDATION_ERROR`. `output_path` omitido ⇒ `00-resources/<slug>.md` (`paths.slugify_uri`).
* El `.md` escrito **no** lleva frontmatter ni `converted_at`: un timestamp rompería la idempotencia (D66).

### Manejo de errores (formato único)

Toda falla → tool result con `isError` y payload JSON canónico (nunca texto libre): los códigos heredados llevan `details`; los códigos `E_*` de D7.3 llevan `fix_hint` (ver §Códigos de error estructurados).

```jsonc
{ "error": { "code": "INDEX_EMPTY",
             "message": "El índice no existe; ejecute index_refresh().",
             "details": null } }
```

| Code | Significado | Acción sugerida del agente |
| --- | --- | --- |
| `VALIDATION_ERROR` | argumentos inválidos: `top_k` fuera de rango, glob malformado, `subdir` fuera de `00-resources`, **ruta inexistente, tipo equivocado, raíz fuera del vault o con `..`, formato no soportado, base64 sin pista de tipo**, destino ocupado con contenido distinto | reintentar corrigiendo args (los `details.suggestions` bastan) |
| `INDEX_EMPTY` | tabla `chunks` inexistente **con embedder configurado** (sin embedder el estado es `E_NO_EMBEDDER`, que tiene precedencia) | invocar `index_refresh()`; si devuelve `E_NO_EMBEDDER` → `rag_status()` y reportar fix_hint |
| `INDEX_STALE_MODEL` | dims/modelo del índice ≠ config actual | avisar usuario: `index_refresh()` reconstruye con el modelo configurado (spec-embeddings; alias D7.3: `E_MODEL_MISMATCH`); si el rebuild no puede completarse (snapshot/device/dims), error tipado con guía `uvx tepochcalli config embedder` |
| `ENGINE_LOCKED` | `add_source`: su refresh interno quedó bloqueado por otro proceso (`index_refresh` **no** emite este error: devuelve `{scanned:0, indexed:0, skipped:0, locked:true}`) | reintentar en segundos |
| `SOURCE_UNREACHABLE` | **solo** el documento existe y es del tipo pedido pero no se puede leer/convertir (escaneado sin capa de texto, corrupto, cifrado); en `add_source`, fallo de fetch/convert | informar y ofrecer OCR manual o guardar el `.md` a mano |
| `INTERNAL` | **solo** bug nuestro (detalles al log, nunca al cliente) | reportar issue |

Forma de `details` cuando el error es corregible (rutas, raíces, formato):

```jsonc
{ "error": { "code": "VALIDATION_ERROR",
             "message": "La raíz no existe: 'Documentos'",
             "details": { "requested": "Documentos", "exists": false,
                          "suggestions": ["documentos"],
                          "vault_dirs": ["00-resources", "documentos", "materiales"] } } }
```

* Las `suggestions` se calculan por similitud **sin distinguir mayúsculas** (`Documentos` → `documentos`); `vault_dirs` lista lo que sí existe para que el agente corrija en un reintento.
* **La taxonomía NO crece (D39):** ningún caso nuevo introduce un código fuera de los tres de D39 —`VALIDATION_ERROR`, `SOURCE_UNREACHABLE`, `INTERNAL`— más los heredados (`INDEX_EMPTY`, `INDEX_STALE_MODEL`, `ENGINE_LOCKED`) y los `E_*` de D7.3. Un formato no soportado, una raíz mal escrita o un `file:` inexistente son `VALIDATION_ERROR`; `SOURCE_UNREACHABLE` no culpa a la ruta.
* `SYMLINK_ESCAPE` sigue siendo un skip tipado **del motor**, no un código de wire.

### Códigos de error estructurados (D7.3/ADR-007)

Además de los códigos heredados de la tabla anterior, los tools emitidos desde la frontera de provider usan el dialecto `E_*` con payload `{error:{code,message,fix_hint}}:

```jsonc
{ "error": { "code": "E_API_AUTH",
             "message": "La clave de OpenAI (LiteLLM) fue rechazada al incrustar la query.",
             "fix_hint": "Ejecuta `uvx tepochcalli config embedder` y re-ingresa la clave; la clave nunca se registra en logs" } }
```

| Código | Significado | Tools que pueden emitirlo |
| --- | --- | --- |
| `E_NO_EMBEDDER` | sin modelo local ni API configurada (modo `none`) | `search`, `index_refresh`, `add_source` (diagnóstico en `rag_status`) |
| `E_API_AUTH` | clave de API inválida/expirada — detectada al primer embed; se nombra el proveedor, la clave NUNCA se loggea | `search`, `index_refresh`, `add_source` |
| `E_MODEL_MISMATCH` | `config.model` ≠ modelo registrado en los metadatos del índice **o** `config.revision` ≠ `revision` del sidecar (matching nombre+SHA, §Enmienda 2026-12-07); `search` se niega a cruzar dims; en `index_refresh`/`add_source` el rebuild ante mismatch (subproceso fresco del flow) no pudo completarse — jamás `INTERNAL` para este swap | `search`, `index_refresh`, `add_source` |
| `E_MODEL_INVALID` | modelo custom de HuggingFace que fallaría el test-embed o no es embedding model (p.ej. snapshot de `MODEL_DIR` corrompido post-instalación) | `search`, `index_refresh`, `add_source` |
| `E_OFFLINE_NO_CACHE` | modo `--offline` sin snapshot cacheado en `MODEL_DIR` ni config API presente | `search`, `index_refresh`, `add_source` |

* Nota de compatibilidad: `E_MODEL_MISMATCH` es el término D7.3 de la condición que el código heredado `INDEX_STALE_MODEL` ya describía; mientras los contract tests de v1 lo fijan, ambos viajan en el payload (`code` = `E_MODEL_MISMATCH`, `details.legacy_code` = `INDEX_STALE_MODEL`). Los demás `E_*` son nuevos y no tienen alias.
* Regla del vault (`AGENTS.md` del workspace, specs/spec-agent-workflow.md): ante cualquier `E_*`, el agente llama `rag_status()` y reporta al usuario la solución exacta del `fix_hint`, no el error crudo.

### Presupuesto de latencia (<500ms, criterio 3)

Punto de medición: desde que el server recibe `tools/call(search)` (marca en handler) hasta que serializa la respuesta completa — excluye arranque del proceso MCP (cold start del harness, amortizado por sesión) e incluye embed de la query.

| Etapa | Presupuesto p95 |
| --- | --- |
| Embed de query (modelo local, 1 frase) | ≤120ms |
| Búsqueda ANN+FTS (≤100k chunks) | ≤200ms |
| Ensamblado/truncado/JSON | ≤30ms |
| Margen IPC/stdio | ≤150ms |
| **Total** | **≤500ms** |

### Presupuesto de tokens (≤2000, criterio 4)

Diseño determinista en el server (no depende del modelo):

* Payload máximo devuelto por `search`: `top_k` efectivo = min(solicitado, `TEPOCHCALLI_TOP_K` —5 por default—; tope duro 8) × chunk ≤1024 chars ≈ 5×~260 tokens ≈ **1300 tokens**.
* Overhead de citación por resultado ≈25 tokens (path+heading+offsets compactos) → +125 tokens.
* Techo duro: si la suma estimada (peso por carácter: CJK/emoji ⇒ 1 token/car, ES/EN ⇒ 4 chars/token — revisión Phase 2, 2026-10-27) excede 1600, se descartan resultados de menor `score` y se marca `truncated: true` — deja ≥400 tokens de margen para la pregunta del usuario y la respuesta generada dentro de los 2000 totales (criterio 4 REAL también en chino/japonés).
* Fixtures de test assertan la cota con queries adversas (unicode, listas, PDFs con tablas).
* `rag_status`: su shape fijo de cuatro bloques (`embedder/index/config/health`) lo mantiene **<250 tokens** por construcción (techo vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md): `config.extraction` añade 26 tokens medidos y el diagnóstico corregido mide 240; el `<220` de ADR-025 queda sustituido) — el coste de llamarlo ante cualquier `E_*` es despreciable (D7.3/ADR-007). Las dos listas D67 (`last_refresh_roots`, `available_roots`) son nombres de directorios de primer nivel; `configured_roots` viene de `INDEXER_DIR` (D67 intacto): ninguna rompe el presupuesto `<250`.
* Conversor: ~200 tokens típicos (resumen de 5 claves, `preview` ≤500) y techo 1600 con el **mismo estimador** de `budget.py`. El coste es constante respecto al tamaño del documento porque el cuerpo no cruza el wire (D36).

### Carga de configuración

* El server lee `.tepochcalli/tepochcalli.toml` en **cada llamada** (sin caché; así un swap de modelo se recoge sin reiniciar el server): `[embedding] provider/model/revision/device`, `[chunking] sizes`. Claves de API externas solo vía `{env:VAR}` o ese archivo (gitignored). La sección `[search]` está **jubilada**: si un toml viejo la trae, el loader avisa de sección desconocida y **no lanza** — el valor se ignora.
* Rutas derivadas de una única `TEPOCHCALLI_ROOT` (cwd del vault inyectado por `opencode.json` → `cwd`): `db/`, `flow/`, `models/`.
* Variables de entorno del harness (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`):

  | Variable | Obligatoria | Default | Validación y efecto |
  | --- | --- | --- | --- |
  | `TEPOCHCALLI_ROOT` | sí | — | raíz del vault; toda ruta del contrato se valida contra ella (B′) |
  | `INDEXER_DIR` | no | `00-resources` | split por **comas** + `strip`, vacíos descartados (nunca `os.pathsep`: `:` colisiona con `C:\`); cada raíz relativa al vault —una absoluta solo si resuelve **dentro**—, existente, sin `..`; si no, `VALIDATION_ERROR` en el borde. Ausente o vacía ⇒ `00-resources`. Es el **único** conjunto de raíces del índice: `index_refresh()` no lo recibe y el MCP no lo modifica; el proceso lo recibe al arrancar, así que editarlo exige reiniciar el MCP |
  | `TEPOCHCALLI_TOP_K` | no | `5` | entero en [1,20]; no entero o fuera de rango ⇒ `5` + `problems`. Se lee **al arrancar** el proceso: es el `default` del schema de `search` (rango efectivo 1–8) y cambiarla exige reiniciar el MCP |
  | `MODEL_DIR` | no | `.tepochcalli/models` | carpeta de snapshots `<slug>@<sha>/ (§Enmienda 2026-12-07, ADR-023/D-015)`: ruta relativa al vault, o absoluta solo si resuelve **dentro** — B′: `..` o escape ⇒ `VALIDATION_ERROR`; dentro del vault pero fuera de `.tepochcalli/` ⇒ aceptada con aviso en `config.problems`. Leída **al arrancar** el proceso (patrón de `INDEXER_DIR`, `config.py:244-254`): cambiarla exige reiniciar el MCP. La descarga es del wizard (subprocess `hf download`), nunca del server |

* Una variable **mal escrita** no se ignora en silencio: su nombre aparece en `rag_status().config.unknown_env` (el filtro es estrecho — `TEPOCH*`, cualquier nombre con `INDEXER` o el literal `MODEL_DIR`—, así que no escupe el entorno del harness; `KNOWN_ENV` de `diagnostics.py` gana `MODEL_DIR`, sin lo cual la variable bien escrita aparecería como typo — §Enmienda 2026-12-07). Un **valor** inválido aparece en `config.problems` y deja `config.valid: false`. Ambas señales llegan en la primera llamada, sin indexar nada.

### Empaquetado en el venv

* Entrypoint: el server se invoca como `python -m tepochcalli_mcp` (D17 — el bit de ejecución se pierde en NTFS/fuseblk, lección (f) de Phase 1). `opencode.json` lo lanza como `[".tepochcalli/venv/bin/python", "-m", "tepochcalli_mcp"]` con `cwd` = raíz del vault (spec-installer-wizard §merge de config); el console script `tepochcalli-mcp` sigue definido en el paquete pero **no se usa**.

## Alternatives Considered / Trade-offs

Plugin OpenCode (acople al harness) y CLI JSON vía bash (sin schema tipada) rechazados por ADR-005; delegar top-k/token budget al prompt del agente, rechazado (garantía medible → no-determinismo). Pros: contratos testeables sin LLM, criterios 2-5 centralizados, motor intercambiable. Cons: proceso extra por sesión y truncado determinista que puede cortar contexto.

## Testing Strategy

* Contract tests contra vault fixture: shape exacto de request/response, codes de error, globs de `path_filter`.
* Contract tests multi-raíz: `INDEXER_DIR` con dos raíces, dedup de solapadas, raíz-fichero; `roots` en el reporte y `scanned == indexed + skipped` en todos los casos. `index_refresh` llamado con el retirado `directories` ⇒ se indexa el conjunto de `INDEXER_DIR`, **sin error**: el SDK descarta la clave desconocida.
* Contract tests de entorno: `INDEXER_DIR` multi-valor (coma, `strip`, vacíos), fallback `00-resources` con la env vacía, y `TEPOCHCALLI_TOP_K` inválido (no entero, ≤0 o >20) ⇒ `5` con el `default` del schema de `search` igual al valor de arranque.
* Raíz inexistente en `INDEXER_DIR` ⇒ `VALIDATION_ERROR` con `details.suggestions` no vacías y **nunca** `INTERNAL`; atomicidad: el recuento de filas del índice no cambia (D65).
* `add_source` con `00-resources` fuera de `INDEXER_DIR` ⇒ `VALIDATION_ERROR` con `details: {requested, allowed, hint}` y **ningún fichero escrito** (se comprueba el árbol antes/después).
* Directorio vacío ⇒ tres ceros, **no** error. `rag_status` expone `available_roots`/`last_refresh_roots` y `configured_roots` y cabe en <250 tokens (vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)); `file:` inexistente ⇒ `VALIDATION_ERROR`.
* Contract tests de las 3 tools del conversor (mismo shape que spec-markitdown): 5 claves y orden, `preview` ≤500, cuerpo ausente de `content[0].text` con un documento ≥100 000 caracteres, idempotencia y frontera B′.
* Contract tests D7.3: `rag_status` con shape exacto de los 4 bloques y <250 tokens (vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)); los cinco códigos `E_*` (`E_NO_EMBEDDER`, `E_API_AUTH`, `E_MODEL_MISMATCH`, `E_MODEL_INVALID`, `E_OFFLINE_NO_CACHE`) con payload `{error:{code,message,fix_hint}}`; instalación degraded (salida 5) → `search` = `E_NO_EMBEDDER` + `rag_status` = `degraded` con `fix_hint`.
* Fixtures de presupuesto: asserts de tokens por la fórmula de §Presupuesto de tokens (Σ sobre resultados ≤1600, con cota de la envoltura aparte) y de `rag_status` <250 (vigente `<250`, [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md)), en `just quality` (tests unitarios). La latencia se **mide** en `tests/benchmarks/bench_search.py`: p95 <500 ms **en local**, publicando n y método de percentil (metodología TRD) — **sin aserciones de latencia en CI**, que son la regla anti-flake de la casa: un rojo que depende de la máquina no es un rojo.
* Golden answers: queries ES/EN sobre la muestra de `00-resources/` (md+PDF) verificando que cada resultado cite `source_path` real y offsets reproducibles.

## Security Considerations

* Solo stdio local; sin binding de red (docs/SECURITY.md).
* `path_filter`/`subdir`: validación de ruta (path traversal → `VALIDATION_ERROR`); el server jamás escribe fuera del **vault** (`00-resources/` es el destino por omisión de `add_source`, no el único: el conversor escribe el `output_path` que se le pide, siempre dentro del vault — B′). **`file:` en `add_source` se RECHAZA si queda fuera del vault** (D16, ratificado 2026-10-26): markitdown con `file:` leería cualquier archivo accesible al proceso (riesgo documentado del canal markitdown, docs/SECURITY.md), y la validación corre **antes** de que el conversor toque el disco (`tepochcalli_mcp.paths.validate_source_uri` / `resolve_file_uri`).
* **B′ (D31/ADR-009):** el conversor valida también el **destino**: `output_path` dentro del vault, sin `..` ni symlink que escape, evitando *arbitrary file write*. `paths.ensure_within` es la defensa en profundidad antes de `os.replace`.
* La validación de existencia y tipo (raíces, `path`, padre de `output_path`) es **pura** (`paths.py`) y corre **antes** de tocar el disco; si el motor recibiera una ruta mal escrita, el `internal_guard` la convertiría en `INTERNAL`. Por eso el borde decide `VALIDATION_ERROR` (D64).
* Errores `INTERNAL` nunca exponen stack traces al harness.
* Las claves API nunca aparecen en logs ni en payloads de error: `E_API_AUTH` nombra solo el proveedor (D7.3/ADR-007); la clave vive únicamente en `.tepochcalli/tepochcalli.toml` (gitignored por fichero) o `{env:VAR}`.

## Rollback / Monitoring

* El server es stateless: revertir = checkout + `uv sync`; el índice sobrevive. Métricas por tool-call (`took_ms`, `results_n`, `truncated`, códigos) en el log —persistente desde beta.17, §Log del MCP—.

## Open Questions

* ¿`add_source` debería deduplicar por hash de `uri` para no re-descargar lo mismo? (propuesta Phase 2: hash en `_inbox/.sources.json`)

## References

* MCP Python SDK — <https://github.com/modelcontextprotocol/python-sdk>
* OpenCode V2 MCP servers — <https://opencode.ai/v2/docs/mcp-servers/>
* ADR-005; ADR-007 (`rag_status` + dialecto `E_*`, D7.3); ADR-009 (conversor resumen-only); ADR-010 (índice multi-raíz y cita vault-relativa); ADR-011 (dieta de dependencias); specs/spec-rag-engine.md; specs/spec-markitdown.md; specs/spec-embeddings.md

## Enmienda 2026-12-01 — ruta de config en el wire y fin del default (ADR-021/ADR-020)

**Status: Accepted 2026-12-01** (FTR del dueño) — [ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) (ruta) y [ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) (sin default). **Los siete contratos, el dialecto `E_*`, el token budget y B′ quedan intactos**: en el wire cambia un valor de campo (`config.path` → `.tepochcalli/tepochcalli.toml`, desde `CONFIG_RELPATH.as_posix()`) y el cuerpo de esta spec ya incorpora el resultado (ejemplos §`rag_status`, `trust_remote_code` aditivo al final de `embedder` —concesión visible para el agente—, lectura por llamada sin caché con `api_key` en claro `600`, gitignore por fichero).

Criterios (contraídos en beta.18; detalle en ADR-020/021): `config.path == ".tepochcalli/tepochcalli.toml"` en ambos brazos; `config.valid` = parseo OK sin problemas **bloqueantes** (errata 2026-12-09); sin toml ⇒ `E_NO_EMBEDDER` (**ausencia de default no es código nuevo**) y 4096 dims sobre índice de 384 ⇒ `E_MODEL_MISMATCH`. `trust_remote_code` desde el toml (`true` solo tras advertencia, ADR-020 §4.4; ninguna tool lo deduce del nombre); ninguna respuesta contiene `config/tepochcalli.toml` ni `api_key`; `budget.py` sin cambios; `server.py`/`tools/rag_status.py` consumen `CONFIG_RELPATH`, verificado por `verify_payload_install.py` y los tests.

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** (decisión C4.5) — confirma el aditivo `trust_remote_code` de §Enmienda 2026-12-01. Precisión S6 vigente en el cuerpo: **booleano y siempre presente** (`false` por omisión, orden `mode/model/dims/provider/trust_remote_code`; `dims` sigue `null` sin modelo), registrado **por `id`+SHA** para que un swap no herede la concesión; denegación por omisión y `--non-interactive` intactos. Contratos, `E_*`, tokens y B′ sin cambio.

## Enmienda 2026-12-07 — `MODEL_DIR` en el contrato y matching nombre+SHA (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (FTR del dueño; D-014…D-020 en [wizard-etapas](../docs/backlog/wizard-etapas-instalacion.md) §6/§7; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md)). Los siete contratos, `E_*`, tokens y B′ intactos; el cuerpo ya incorpora el resultado: fila `MODEL_DIR` en `environment` (default `.tepochcalli/models`, B′, leída al arrancar), matching **nombre+SHA** (`db/index-meta.json` gana `revision`; cierra dos modelos con mismas dims y distinto commit), `KNOWN_ENV`/filtro con `MODEL_DIR`, y «`MODEL_DIR`» en vez del literal «`models/`». La descarga por CLI del wizard (I2) no cruza esta capa: el MCP nunca descarga. Criterios: typo en `unknown_env`; fuera del vault/`..` ⇒ `VALIDATION_ERROR`; dentro pero fuera de `.tepochcalli/` ⇒ válida con aviso; mismo nombre distinto SHA ⇒ `E_MODEL_MISMATCH`.

## Enmienda 2026-12-08 — techo `rag_status` 220 y `config.model_dir` (Accepted 2026-12-08)

Decisión: [ADR-025](../docs/adr/adr-025-techo-rag-status-220.md). Sustituye en su punto el «NO se añade `embedder.model_dir`» y el <200 de 2026-12-07: el destino canónico es **`config.model_dir`** (no en `embedder`; forma relativa corta, validada B′), el techo pasa a **<220 tokens** (`RAG_STATUS_TOKEN_CEILING`) —el campo añade ~9 y el estado diagnóstico mide 205 (sano 157 · `none` 167 · mismatch 157 · 3 raíces 174)— y D7.3, `search` 1600, criterio 4 y conversor quedan intactos. Gates: `test_payload_stays_under_220_tokens_in_every_state`, `_assert_tokens_under_ceiling` y los asserts del wire en `test_mcp_contract`.

## Enmienda 2026-12-10 — `protocol: "legacy"` en la entrada gestionada (beta.13)

Corrección de config, sin re-escribir el texto Accepted anterior: la entrada gestionada `mcp.servers.tepochcalli-rag` fija **`"protocol": "legacy"`** tras `cwd`. Sin el campo, OpenCode usa `auto` (sondea `server/discover` 2026-07-28) y el server dual-era rechaza el `initialize` posterior (`-32022`); `legacy` salta el probe y negocia pre-2026 (≤2025-11-25). El pin es del cliente: `tepochcalli_mcp`/`mcp==2.3.0`, las 7 tools, shapes, `E_*` y B′ intactos. `merge_mcp_config` lo escribe en Install (I1) y Update (U2: un vault beta.12 se repara sin reinstalar). Sin ADR nuevo: no toca D1-D8 ni dependencias (docs OpenCode §MCP servers / `protocol`).

## Enmienda beta.17 — congelamiento de contrato

**Status: congelamiento 2026-12-14** — decisiones cerradas por el dueño el 2026-12-14 (informe [../docs/diagnosis/beta16-field-report.md](../docs/diagnosis/beta16-field-report.md) §3/§6/§7, citas reutilizadas sin añadir externas nuevas). Todo lo de esta enmienda es **aditivo** salvo la conversión bloqueante, que revierte el abandono S4min ([spec-markitdown](spec-markitdown.md) §Enmienda beta.17): las 7 tools y la taxonomía cerrada (D39) **no crecen** — ningún código nuevo.

### Errores de proveedor: misma taxonomía, causa en `details.cause`

* El fallo del proveedor al embeber (lectura *y* en el probe del wizard) se clasifica sin código nuevo: **404 / BadRequest ⇒ `E_MODEL_INVALID`**; **401 / 403 ⇒ `E_API_AUTH`** (como hasta hoy); **429 / timeout / red ⇒ `INTERNAL` con causa**. En los tres casos la respuesta gana el campo aditivo **`details.cause`**: nombre corto de la clase de causa del proveedor (p. ej. `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`), **scrubeado** — nunca la clave, nunca el cuerpo de la petición. `fix_hint`/`message` nombran la causa; para el `INTERNAL` de proveedor la guía ya no afirma «bug nuestro»: esa frase queda acotada al `INTERNAL` sin `details.cause` de proveedor. Consumidores viejos ignoran `details` (aditivo, patrón Hyrum de ADR-005).
* Justificación (informe §1-R5/§6-F1.5): hoy todo fallo API no-auth caía a `INTERNAL` opaco vía el guard genérico; con esta tabla el agente distingue «modelo/endpoint mal» de «clave» y de «proveedor caído» sin inventar códigos (D39 intacta).

### Conversión síncrona y acotada a 1 h (revierte S4min)

* `convert_document`, `convert_base64` y `add_source` convierten de forma **síncrona y bloqueante**: el handler no abandona el parse a los 120 s ni retorna mientras este continúa. La ejecución queda acotada por **`timeout.execution` = 3600000 ms (1 h)** en la entrada gestionada `mcp.servers.tepochcalli-rag` del `opencode.json` del payload (tarea de implementación; esta enmienda lo congela). No se depende del default del host (12 h: <https://opencode.ai/docs/mcp-servers/#timeouts>, informe §3) — la frase histórica de §`index_refresh` «el timeout del harness cubre 120 s» queda superada en ese punto. Los caps de bytes de entrada vigentes se mantienen.
* **Al vencer el bound o al cancelar** (cliente/host): la ejecución del parse **se termina antes de retornar** — nada sigue en segundo plano tras la respuesta, sin huérfano invisible. La respuesta es error tipado con causa y el log del MCP (abajo) lleva una **línea obligatoria con el motivo** (`timeout` | `cancelled`). Solo se escribe `.md` si el parse terminó dentro del bound (la escritura sigue yendo tras la conversión, como hoy).
* **Código elegido para este timeout: `SOURCE_UNREACHABLE`** (existente, sin ADR). Justificación: es el código de la escalera vigente (`spec-markitdown` §Enmienda beta.17) para «el documento existe y es del tipo pedido pero no se puede convertir» — un parse que no acaba a tiempo no es un argumento inválido (`VALIDATION_ERROR` culparía a la ruta, contra D64) ni un bug nuestro (`INTERNAL` mentiría sobre la causa). Mantiene además la continuidad del mapeo previo `TimeoutError` → `SOURCE_UNREACHABLE` (informe §1-R4), ahora con `details.cause` = `timeout_execution` | `cancelled` distinguiendo el motivo.

### `index_refresh`: detalle por fichero aditivo

* La respuesta gana el campo **aditivo y opcional `files`**: cuando está presente, una entrada por fichero de la pasada `{path, status, ms, reason?}` — `path` vault-relativo POSIX (misma forma que `source_path` en `search`), `status` ∈ `indexed` | `skipped` | `error`, `ms` duración del fichero en la pasada y `reason` solo cuando aplica (error o skip tipado, texto corto sin secretos). Si no se calcula el detalle, el campo **se omite** (nunca `null` ambiguo).
* **Alcance decidido por el dueño (2026-12-14, posterior a esta congelación):** `files` NO enumera la pasada completa — lista **solo los documentos binarios** (extraídos vía markitdown) y **cualquier fichero con problema** (`skipped`/`error` con motivo). El texto sin cambios y el texto indexado normal no aparecen; sin binarios ni problemas, el campo se omite.
* Las **6 claves congeladas no cambian**: `scanned`, `indexed`, `skipped`, `elapsed_ms`, `locked`, `roots`, ni la semántica vigente de los contadores. Esto resuelve la pregunta abierta histórica (§`index_refresh`, «sin detalle por fichero») a favor de campo aditivo en la respuesta, no solo en el log.

### `rag_status` aditivo: host, conversión en curso y último probe

* Tres añadidos, **todos omitidos si ausentes** (forma actual intacta cuando no aplican): `embedder.api_base_host` — **solo el host** de `api_base` configurada (sin esquema, puerto, path, query ni userinfo; revelar el destino completo no aporta diagnóstico y sí superficie); `embedder.last_probe` — resumen del último probe manual si existe (`dims`+`latency_ms` en éxito, `cause` clasificada en fallo), ausente si nunca se probó; `index.conversion_in_progress` — bandera presente en `true` **solo mientras** una conversión bloqueante está en curso en este proceso.
* El techo [ADR-025](../docs/adr/adr-025-techo-rag-status-220.md) (`<220` tokens) **no se toca en esta congelación**: la implementación lo re-mide con los campos presentes y, si un estado lo excede, lo reporta antes de tocar el techo. `search` (1600) y el criterio 4, intactos.

### Log del MCP

* El server escribe además en `.tepochcalli/logs/` (contrato en [spec-vault-structure](spec-vault-structure.md) §Enmienda beta.17); **`stderr` se mantiene**, `stdout` sigue exclusivo JSON-RPC y la línea de terminación/tracebacks van a ese log **con secretos redactados** (ninguna clave en log ni en `details.cause`), sustituyendo el «log rotativo no persistente» histórico de §Rollback / Monitoring.

### Criterios de aceptación de esta congelación

* Contrato con fake de proveedor: 404 ⇒ `E_MODEL_INVALID`, 401 ⇒ `E_API_AUTH`, 429/timeout/red ⇒ `INTERNAL`, los tres con `details.cause` sin clave; ningún código nuevo aparece en el wire.
* Conversión de un parse más lento que el bound termina con `SOURCE_UNREACHABLE` + `details.cause`, línea en el log con el motivo y **ningún parse vivo tras la respuesta**; un parse dentro del bound escribe su `.md` como hoy.
* `index_refresh` sin detalle ⇒ shape histórico exacto; con detalle ⇒ las 6 claves idénticas más `files`. `rag_status` sin base/probe/conversión ⇒ shape histórico exacto y <220 tokens.

## Enmienda beta.19 — gate acotado por intento y clasificación por fichero (D-GATE2/D-FILE2)

**Status: congelamiento documental 2026-12-15** — campo beta.18 ([../docs/diagnosis/beta18-field-report.md](../docs/diagnosis/beta18-field-report.md) §3/§4). **Sustituye el mecanismo de beta.18** (1 llamada) y amplía `files[]` de beta.17; shapes intactos. Vigentes de beta.18: solo `litellm`, tras lock, `add_source` `latency_gate=False`, clasificación en fallo, `fix_hint`, `LATENCY_GATE_THRESHOLD_MS = 10_000`. Motor: [spec-rag-engine](spec-rag-engine.md) §Enmienda beta.19.

### D-GATE2 — hasta 3 intentos acotados de la medición del probe (solo `litellm`)

* **Orden y construcción:** tras el lock (`locked:true` precede, cero llamadas) y antes del walk, solo provider `litellm` (local/`none`: cero extra). La op del gate se construye **una vez por refresh** y se reutiliza; escritura/lectura: deadline 120 s (§Enmienda beta.19 (adenda D-ATTEMPTS)).
* **Medición:** hasta **3 intentos** secuenciales de la medición del probe del wizard: texto `test`, `embed("test")` con `perf_counter` inmediatamente alrededor, **sin esperas propias**. El `timeout` de construcción del gate = umbral (10000 ms): vencerlo cuenta como lento (incluye `DeadlineExceededError` de la op). **Corrección beta.20:** esa cota no es dura —el intento en vuelo puede exceder el umbral y la suma superar 30 s (campo beta.19: 18276 ms)—; el bound vigente es el de §Enmienda beta.20 (`wait_for(threshold)` por intento).
* **Corte/aborto y coste:** primer intento `<=10000` ⇒ continúa. Solo 3 intentos lentos ⇒ aborta sin tocar índice ni `last_refresh`, con `E_PROVIDER_LATENCY` y el `fix_hint` de beta.18 (reintentar o cambiar proveedor/modelo en Change Embedder). Proveedor saturado paga hasta 3 probes (vs 1 en beta.18); un pico único ya no aborta una indexación viable y un refresh sin cambios paga igual (no se pre-walkea para evitarlo).
* **Fallo ≠ latencia:** intento fallido **no** por deadline (auth/modelo/red no reintentable) aborta ahí con su clasificación vigente (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` + `details.cause`), nunca `E_PROVIDER_LATENCY`, sin consumir más intentos. Sin texto del proveedor en `error.code`/`message`; causa cerrada scrubeada en `details.cause`.
* **Log, excepciones y memo:** línea por intento solo números (`probe intento <i>: <ms> ms`) y veredicto existente adaptado. `ProviderLatencyGateError`/`EmbedderLatencyError` llevan `attempts_ms` aditivo; traducción `server.py`/`errors.py` intacta. `latency_gate=True` en `index_refresh`, `False` en `add_source`; `search`/conversor sin cambio. Cada intento es llamada **real** al proveedor (sin memo de `embed("test")` fuera del `Environment`): verificar el mecanismo en `cocoindex 1.0.25`; si no es evitable limpiamente, residual declarado en el diagnóstico, no maquillado.

### Tabla de errores — fila nueva y precedencias

| Código | Significado | Tools que pueden emitirlo |
| --- | --- | --- |
| `E_PROVIDER_LATENCY` | Los 3 intentos probe de `index_refresh` superaron 10000 ms (bound por intento según §Enmienda beta.20; un 429 al primer intento aborta con `cause: "rate_limited"`): se aborta sin indexar nada. `details: {cause: "latency_gate", latency_ms: <ms del último intento>, threshold_ms: 10000, attempts_ms: [<ms de cada intento, solo números>], attempts: 3}` (`attempts_ms`/`attempts` aditivos); `fix_hint` = reintentar más tarde o cambiar proveedor/modelo en Change Embedder | `index_refresh` |

* **Precedencias:** (1) `locked:true` precede (sin lock, cero llamadas); (2) fallo no-deadline manda su clasificación, nunca `E_PROVIDER_LATENCY`; (3) aborto ⇒ sin walk ni ficheros y `last_refresh` intacto. `attempts_ms`/`attempts` son aditivos.

### D-FILE2 — `files[]`: `embed_failed`, `cause` y `ms` del núcleo

* `reason: extraction_failed` **solo** para fallos de extracción (markitdown corrupto o sin capa de texto, UTF-8, `OSError` de lectura, TOCTOU de hash). Token estable nuevo **`embed_failed`** para fallos del embedder dentro del núcleo (proveedor 429/timeout/5xx/auth…, conversión de vectores): un rate-limit jamás se disfraza de «PDF corrupto».
* Campo aditivo **`cause`**: siempre en `error` (`null` si no clasifica), ausente si no-error (convención beta.17). Vocabulario cerrado `provider_cause_token` (`config.py:376-399`): `auth` · `not_found` · `bad_request` · `rate_limited` · `timeout` · `network`; sin valores nuevos.
* `ms` mide lo que su docstring promete: extracción + chunking + embed (núcleo) + sellado, por fichero; en error, tiempo hasta el fallo. Un error de núcleo ya no puede dar `ms=0` salvo fallo instantáneo real (<1 ms truncado). Resto de campos sin cambio.
* Sin backoff nuevo a nivel de pasada (el de la op pineada ya existe, acotado por deadline por batch) y sin OCR: un PDF sin capa de texto sigue `extraction_failed` honesto. `max_inflight_requests`/concurrencia contra el proveedor: fuera de beta.19. (La adenda D-ATTEMPTS de abajo acota ese deadline por batch a 120 s sin añadir backoff nuevo.)

### Criterios de aceptación de esta enmienda

* Provider `litellm` con 3 intentos >10000 ms ⇒ `E_PROVIDER_LATENCY` con `details.cause="latency_gate"`, `latency_ms` = último intento, `threshold_ms: 10000`, `attempts_ms` (3 números) y `attempts: 3`; 0 ficheros y `last_refresh` intacto.
* Un intento `<=10000` (aunque sea el 3.º) ⇒ el refresh continúa; local/`none` ⇒ 0 llamadas extra; refresh sin cambios con API ⇒ paga el gate igualmente.
* Intento fallido no-deadline ⇒ `E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` con su `details.cause` vigente, jamás `E_PROVIDER_LATENCY` y sin consumir más intentos; sin texto del proveedor en `code`/`message`; lock ocupado ⇒ `locked:true` y 0 llamadas.
* `files[]`: fallo del embedder ⇒ `reason: "embed_failed"` + `cause` del vocabulario cerrado; fallo de extracción ⇒ `extraction_failed`; `ms` cubre el núcleo hasta el fallo (sin `ms=0` espurio) y las entradas no-error no llevan `cause`.

## Enmienda beta.19 (adenda D-ATTEMPTS) — política de intentos del embedder externo

**Status: adenda de congelamiento 2026-12-15 (decisión del dueño)** — evidencia de logs de campo cerrada en [diagnóstico beta.18](../docs/diagnosis/beta18-field-report.md) §8.3. Sustituye solo el «escritura/lectura conservan su deadline por defecto» (600 s) de §Enmienda beta.19; D-GATE2, D-FILE2, shapes, taxonomía `E_*` y presupuesto intactos. Contracción editorial para mantener <500 líneas: solo se quitaron saltos de línea manuales de la prosa beta.19 anterior (texto íntegro); ninguna norma vigente se pierde.

### Hechos del pin (cocoindex 1.0.25 / litellm 1.110.4)

* La op `LiteLLMEmbedder` **no expone tope de intentos**: reintenta lo reintentable (429/408/409/425/5xx/transporte) con backoff 1→2→4→8→16→30→30… dentro del deadline `timeout` (default 600 s). Equivalencia deadline→intentos máximos de capa: 30 s=5, 60 s=6, **120 s=8** (arranques 0, 1, 3, 7, 15, 31, 61, 91), 600 s=24 — el «attempt 23» de campo lo emite esa capa. Cada intento de capa puede ser ≤3 HTTP (SDK openai, rama `openai/<id>`).
* El loop **no** lee `Retry-After` ni `X-RateLimit-Reset` y **no** distingue un 429 por-minuto de uno diario: sin acotar el deadline, una cuota agotada se reintenta hasta 600 s por lote.

### N1/N1b — deadline 120 s en escritura y lectura (solo `litellm`)

* **Escritura (N1):** la op del lifespan de escritura se construye con `timeout=120` usando la constante existente `EMBED_TIMEOUT_SECONDS=120` (`config.py:366`, sin crear otra) ⇒ máx. 8 intentos de capa por llamada. Solo la rama `litellm` recibe `timeout` (la op local no); la op del gate conserva su deadline propio = umbral (10000 ms), intacto.
* **Lectura (N1b):** la op de lectura (read path MCP, `search`) también se construye con `timeout=120`. El bound visible del caller no cambia (ya era 120 s), pero desaparece la corrutina zombi de hasta 600 s que retenía el lock tras el timeout del caller.

### N2/N3 — por fichero y breaker W=3 por refresh

* **N2 (sin cambio):** un lote embed fallido declara el fichero `embed_failed` (status quo D-FILE2 de beta.19).
* **N3 — breaker W=3:** se cuentan los núcleos (contenido único) con resultado `embed_failed` **en orden de finalización**; un núcleo con éxito resetea el contador de consecutivos; al **3.er fallo consecutivo** el breaker se dispara y queda **latcheado** para el resto de la pasada (un éxito posterior en vuelo **no** lo rearma).
* Al inicio del cuerpo de un núcleo **MISS** (antes de extraer), si está disparado se aborta **sin extracción**, lanzando el fallo embed con la **última `cause` almacenada**; los hits de memo no ejecutan el cuerpo y quedan **inmunes** (se resellan igual).
* Los núcleos **ya en vuelo no se cancelan** (sin token cruzado en el pin): terminan hasta su deadline en paralelo; los ya indexados quedan indexados. Los pendientes disparados salen `embed_failed` con la última `cause` y `ms` ≈ 0 (solo sellado), dentro de `skipped` — la identidad `scanned == indexed + skipped` y las 6 claves del `RefreshReport` (+ `files[]` aditivo) quedan intactas, **sin excepción nueva de tool**. Vale para cualquier provider y también para `add_source` (misma pasada de refresh con `latency_gate=False`).

### Gate intacto y `cause` en muertes por deadline

* **Sin red desde el inicio: sin cambios** — el gate aborta a los 30 s (3×10 s) con `E_PROVIDER_LATENCY` y cero ficheros tocados; el breaker ni se arma. La mecánica vive en [spec-rag-engine](spec-rag-engine.md) §Enmienda beta.19 (adenda D-ATTEMPTS).
* `cause` en muertes por deadline = **`timeout`**: `DeadlineExceededError` hereda de `TimeoutError` ⇒ `provider_cause_token` (`config.py:395`) ya lo clasifica `timeout` sin cambio de tabla; al cortar por deadline se pierde el 429 original (no `rate_limited`). `rate_limited` solo cuando la excepción que emerge es el 429 mismo, sin agotar deadline. El log local conserva el detalle del proveedor (scrub beta.17/18 intacto); el wire solo ve el vocabulario cerrado.

### Criterios de aceptación de esta adenda

* Construcción `litellm` de escritura y de lectura con `timeout=EMBED_TIMEOUT_SECONDS` (120); la del gate sigue en 10000 ms. Muertes por deadline ⇒ `cause: "timeout"`; 429 emergente sin agotar deadline ⇒ `cause: "rate_limited"`.
* Tras 3 `embed_failed` consecutivos de núcleos, el siguiente núcleo MISS no extrae: sale `embed_failed` con la última `cause` y `ms` ≈ 0; un hit de memo resella; un núcleo en vuelo termina por su cuenta y su éxito no rearma el breaker; el refresh devuelve su `RefreshReport` normal.
* Un éxito de núcleo antes del 3.er fallo resetea los consecutivos (2 fallos + éxito + 1 fallo no dispara); `add_source` está sujeto al breaker aunque no al gate; sin red al inicio, el gate manda (30 s, `E_PROVIDER_LATENCY`, cero ficheros).

## Enmienda beta.20 — gate single-shot ante 429, bound honesto y `search` 3b (FZ-1)

**Alcance:** `index_refresh` (gate) y `search` (lectura); shapes y taxonomía intactos, sin códigos `E_*` nuevos. Sustituye en su punto la cota D-GATE2 de §Enmienda beta.19 (el `timeout` de construcción ya no se declara cota dura) y el camino de `search` ante un 429. SP1 (gateway Go acepta lotes 128 vía curl UA-httpx) es contexto del batch ([spec-rag-engine](spec-rag-engine.md)), no contrato de esta spec.

### Gate en `index_refresh`: error de proveedor single-shot

* **429 al primer intento aborta con su causa:** un error clasificable del proveedor (429) al primer intento aborta en 1 intento, sin consumir los 3 reservados a la lentitud y sin tocar índice ni `last_refresh`, con `E_PROVIDER_LATENCY` y `details.cause = "rate_limited"` —mismo código que la lentitud: `details.cause ∈ {latency_gate, rate_limited}` según sea lentitud o 429—. Los demás errores clasificables conservan su clasificación vigente (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` + `details.cause`, beta.17/beta.19).
* **Precedencia:** `locked:true` > error de proveedor (429) > lentitud. Solo la lentitud sin error de proveedor consume los 3 intentos; 3 lentos ⇒ `details.cause = "latency_gate"` como en beta.19.

### Bound por intento (SP2)

* Cada intento de lentitud lleva `wait_for(threshold)` duro sobre el `await`: la cota prometida pasa a **suma ≤30 s + overhead declarado** de cancelación.
* SP2 sobre el pin declara **bound de ejecución** (la cancelación llega al transporte, sin zombi duradero); la anomalía de campo de 18276 ms no se reprodujo en los dobles y no se excluye una primera llamada en frío como explicación. En los fakes de regresión, `attempts_ms` no supera el umbral por intento.

### `search`: forma 3b (SP3)

* SP3 falsó la forma 3a en litellm 1.110.4 y 1.113.5: ni `num_retries=0` ni `max_retries=0` hacen emerger el 429 al primer intento. El corte de lectura de `search` usa por tanto la **forma 3b**: llamada directa única tipo probe, sin reintentos internos; el primer 429 emerge y clasifica `INTERNAL` + `details.cause="rate_limited"` en segundos, sin agotar el deadline de 120 s.
* **Coste aceptado:** se pierde la resiliencia ante un 429 transitorio por-minuto (la escritura conserva la política de la adenda D-ATTEMPTS); es excepción consciente a D59 (misma op write/read), a referenciar desde [spec-embeddings](spec-embeddings.md).

### Guardas (criterios de aceptación)

* Fake HTTP-en-vuelo >ventana (clase 18276 ms) ⇒ ningún intento excede el bound (`wait_for(threshold)`); `attempts_ms` por intento ≤ umbral.
* Fake 429 inmediato en el gate ⇒ 1 intento, `cause="rate_limited"`, 0 ficheros tocados e índice/`last_refresh` intactos.
* `search` bajo 429 (fake) ⇒ `INTERNAL` con `cause="rate_limited"` en segundos, sin agotar los 120 s; lentitud sin 429 en el gate ⇒ 3 intentos acotados, suma ≤30 s + overhead declarado.

## Enmienda — límites de extracción configurables y feedback en `files[]`

**Alcance:** aditivo; sin código nuevo (D39 intacta) ni ADR (config como `[chunking]`; límites y rangos en [spec-embeddings](spec-embeddings.md) §Estructura y [spec-rag-engine](spec-rag-engine.md) §Fuentes F5).

* **`files[]` gana campos de límite** (`size_bytes`, `limit_bytes`, `limit_kind`, `limit_chars`, todos `None` por defecto en el dataclass): en el wire solo viajan cuando aplican (valor no nulo), como `reason`/`cause`. Semántica por estado: `oversized` ⇒ `size_bytes` real + `limit_bytes` = `max_file_bytes` efectivo; `extraction_failed` por cupo PDF ⇒ `limit_kind` ∈ {`pdf_total_chars`, `pdf_output_chars`, `pdf_per_page_chars`, `pdf_input_bytes`} + `limit_chars` = valor efectivo que ligó (en `pdf_input_bytes` va en bytes) + `size_bytes` del walk, con `limit_bytes = None` (no es un descarte por tamaño); el resto de estados (`indexed`/`unchanged`/otros errores) no lleva ninguno. Nunca se inventa un conteo de chars.
* **Conversor honesto ante límite:** un `ResourceLimitExceeded` de markitdown ya no cae a `SOURCE_UNREACHABLE` («inaccesible/corrupto»): responde `VALIDATION_ERROR` con `details: {limit_kind, limit_chars}` y mensaje «supera el límite de procesamiento … (kind: valor)» en `convert_document`, `convert_base64` y `add_source`. Es el código fiel disponible sin crecer la taxonomía: el documento existe y es del tipo pedido, pero viola un cupo de entrada configurable —la acción del agente es dividirlo o ajustar `[extraction]`—; el detalle vive en `details`, no en texto libre.

## Enmienda beta.22 — `config.extraction` en `rag_status` y techo <250 (Accepted)

**Status: Accepted 2026-12-17** (orden expresa del dueño, ciclo beta.22 — Fix 3) — [ADR-030](../docs/adr/adr-030-techo-rag-status-extraction.md). Sustituye en su punto el techo `<220` de ADR-025 (§Presupuesto y cuerpo ya incorporan el resultado): `config` gana **`extraction`** como última clave, siempre presente, con los enteros efectivos de `[extraction]` (`max_file_bytes`/`max_total_chars`/`max_output_chars`, nombres del TOML, post-sanitización del loader; defaults 104857600/20000000/10000000 si la sección falta). El fragmento añade **26 tokens medidos** en cada estado canónico (sano 192 · `none` 203 · mismatch 215 · 3 raíces 217 · diagnóstico 240, defaults = override) y el techo pasa a **`<250`** (`RAG_STATUS_TOKEN_CEILING`): el pin del diagnóstico se corrigió a objetos `Problem` reales (con `str` medía el `INTERNAL` de 57 tokens, no el diagnóstico). `problems[]` intacto —los warnings del loader ante un `[extraction]` inválido siguen solo en el log (limitación vigente)—, sin `[chunking]` en el wire, y `search` (1600)/criterio 4 (≤2000) intactos.
