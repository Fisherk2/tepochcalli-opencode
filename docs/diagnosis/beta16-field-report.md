# Diagnosis: campo 0.1.0-beta.16 — fiabilidad, headings PDF, observabilidad, rendimiento

**Issue:** sesión de campo del dueño (R1–R5, sin issue en GitHub)
**Date:** 2026-12-14
**Severity:** high
**Status:** implementado — hotfix beta.17 implementado y verificado en local (2026-12-15); commits y despliegue pendientes de orden
**Versión:** `0.1.0-beta.16` · rama `release/v0.1.0` · HEAD `6dc167c` (árbol limpio al empezar, verificado)
**Alcance:** diagnóstico original (2026-12-14) + cierre documental de la implementación beta.17 (§8, 2026-12-15). Cero commits, cero push en esta fase de cierre.

---

## 0. Método, evidencia y límites

Método (skills `debugging-and-error-recovery`, `find-docs`,
`source-driven-development`, `security-and-hardening`, `codebase-memory`):
hipótesis falsables contra código pineado + fuente instalada en el venv del
payload + docs oficiales citadas; ninguna afirmación externa de memoria.

Evidencia producida en esta sesión:

- Lectura directa con `file:line` de las rutas calientes: fábrica embedder,
  `search`/`errors`, transporte stdio (server + SDK `mcp==2.3.0` y `anyio`
  instalados), conversor (guarda de 120 s), `parsers`/`citation`, builders del
  wizard Rust y `embed-check`.
- Specs vigentes: `spec-mcp-server`, `spec-rag-engine`, `spec-embeddings`,
  `spec-markitdown`.
- Docs oficiales: OpenCode Go/Console y LiteLLM (URLs en §3).
- Bench real ejecutado (receta `just`, primer plano):
  `just python-bench-pdf-heading --phase extract --pdf <16-pages.pdf>` →
  `headings_in_extract: 0`, `chunks_with_heading_if_policy_allowed: 0`
  (53.568 chars en 4,7 s). Es la única ejecución de proyecto de la sesión.

Límites declarados (honestidad de diagnóstico):

- El grafo `codebase-memory` (proyecto `tepochcalli-flow`) está
  **desactualizado** (conserva `SearchConfig`, sección `[search]` y firmas
  previas a ADR-020/021): no sirvió para trazar; el trazado se hizo por lectura
  directa con `file:line`.
- **Prueba API mínima: OMITIDA** (veredicto completo en §3): las vars de la
  plantilla (`API_MODEL_ID`/`API_KEY_MODEL`, `.env.example:16-17`) no están en
  el entorno del proceso (booleano comprobado: UNSET) y el fichero gitignored
  que las contiene está vedado a shell/`read` por las reglas `deny *.env` del
  propio payload (`obsidian-workspace/opencode.json:1534-1546,1568-1576`).
  Leerlo habría impreso el secreto en la transcripción. **Ningún valor de
  secreto aparece en este informe ni salió por la terminal; ninguna clave se
  envió a host alguno.**
- Modelo agente de campo = Pickle (gama media-baja): su paralelismo y sus
  lecturas se etiquetan RUIDO-PICKLE como *disparador*, nunca como causa raíz.

Etiquetas: **CONFIRMADO** (código/medición/doc oficial lo prueban) ·
**CÓDIGO** (evidente en el código, sin medición de campo) ·
**HIPÓTESIS** (plausible, falsable, sin evidencia suficiente) ·
**RUIDO-PICKLE** (artefacto del agente de campo).

---

## 1. Tabla R1–R5: observación → etiqueta → causa raíz

### R1 — `index_refresh` de `335-pages.pdf` (262.935 s, rows 42→894)

| Observación | Etiqueta | Causa raíz (`file:line`) |
| --- | --- | --- |
| 262,9 s para un PDF | CÓDIGO | D51: los binarios quedan **fuera** del Δ<30 s por spec (`spec-rag-engine.md:223-225,360`). Cuellos: extracción markitdown en proceso (`parsers.py:170`) — Phase 6 midió 50,6 s solo de extracción en este mismo PDF (`progress.py:5-6`) — + embed por chunk en el write path (`app.py:243`). |
| `heading: null` siempre | CONFIRMADO | Diseño D54: `parsers.py:253-255` fuerza `None` si `doc_kind ∉ {md,markdown,txt}`; spec lo fija (`spec-rag-engine.md:215-216,274`) y hay test que lo pina (`spec-rag-engine.md:377-379`). Ver §4. |
| Sinopsis con chunks sueltos, metadatos incompletos | CÓDIGO | Consecuencia de D54: sin heading, la cita cuelga de `source_path`+offsets (`offsets_ref="extract"`, `citation.py:71-85`). No es corrupción: es el contrato vigente. |

### R2 — `444-pages.pdf` (249.207 s), 9 searches en paralelo, crash MCP

| Observación | Etiqueta | Causa raíz (`file:line`) |
| --- | --- | --- |
| 249,2 s | CÓDIGO | Idem R1 (D51 + extracción + embed). |
| 9 searches en paralelo → «Connection closed», proceso exit 1 (`anyio.BrokenResourceError`) | RUIDO-PICKLE (disparador) + CÓDIGO (causa) | El agente paralelizó; el server no serializa el embed de lectura: cada `search` entra en `asyncio.to_thread` (`lancedb_reader.py:226`) y allí `asyncio.run(op.embed(...))` con loop nuevo por llamada e hilo (`embedder.py:190,224`). Nueve primeros embeds concurrentes sobre la misma op (la carga perezosa del modelo no está bajo candado: el `RLock` de `server.py:106-114` solo cubre la *construcción* del backend/reader, `backend.py:224-235`). Cadena completa en §2. |
| Una query falló también en secuencial | HIPÓTESIS | Compatible con server caído/rearrancado en frío (recarga del modelo en la primera búsqueda) o con el reintento-unavez de `local_cut` (`embedder.py:197-204`). Sin log persistente no es verificable — ese es justamente el frente de observabilidad. |
| Query TOC a `16-pages.pdf`: `took_ms: 212286`, `truncated: true` | CÓDIGO | `took_ms` incluye el embed **por construcción** (`search.py:142-144`, spec §Presupuestos): mide engine frío + contención concurrente, no la búsqueda caliente que el criterio 3 (<500 ms p95) presupone. |

### R3 — Lote de 4 PDF renombrados (3.121.576 ms ≈ 52 min)

| Observación | Etiqueta | Causa raíz (`file:line`) |
| --- | --- | --- |
| 52 min de pasada; renombrar = reindexar todo | CÓDIGO | La clave de memo de `index_file` es `(FilePath con base vault-relativa, config)` (`app.py:250-270`, D62): un renombrado es un fichero nuevo ⇒ re-extracción + re-embed completos. Sin deduplicación por contenido en el contrato. |
| `scanned=5/skipped=1` sin detalle por fichero | CÓDIGO | `RefreshReport` no tiene detalle por fichero por diseño (`models.py:108-162`): el detalle vive solo en stderr (`progress.py:45-75`, `app.py:195`). La spec deja abierta si el Δ de documentos debe ser campo (`spec-rag-engine.md:402`). |
| `heading: null` en TODOS los chunks PDF | CONFIRMADO | D54 (`parsers.py:253-255`). Además, medido: el extracto markitdown de estos PDF no contiene ATX (§4), así que ni levantando D54 habría headings en PDF. |
| Chunk de `952-pages.pdf` corrupto/ilegible | CÓDIGO | `parsers.py:175-180`: único gate de calidad = «no vacío tras strip». Texto basura de extracción (ligaduras/codificación pdfminer) se indexa tal cual; no hay heurística de legibilidad ni cuarentena. |

### R4 — `convert_document`: OK 16 págs; 1313 págs `SOURCE_UNREACHABLE` a ~120 s

| Observación | Etiqueta | Causa raíz (`file:line`) |
| --- | --- | --- |
| 16 págs OK (53.743 B) | CONFIRMADO | El conversor en proceso funciona en documentos pequeños. |
| 1313 págs: error a los ~120 s, sin `.md` | CONFIRMADO | **Origen del 120 s localizado**: constante propia `CONVERT_TIMEOUT = 120.0` en `tools/_convert_tail.py:27`, aplicada con `asyncio.wait_for(..., timeout=CONVERT_TIMEOUT)` en `:101` (y en `add_source.py:135`). Al expirar: `TimeoutError` → `errors.source_unreachable(..., "TimeoutError", guide=GUIDE_PARSE_TIMEOUT)` (`_convert_tail.py:104-109`). La escritura (`write_atomic`, `:119`) nunca se alcanza ⇒ no hay `.md`. **No es el timeout del host**: el de ejecución MCP de OpenCode vale 12 h por defecto (§3). |
| «El parse parecía seguir en segundo plano huérfano» | CONFIRMADO | Diseño S4min declarado: el hilo de `asyncio.to_thread` es ininterrumpible y **no se cancela** (`_convert_tail.py:30-32`; guía literal en `errors.py:154-163`: «el parse en proceso NO se cancela: sigue en segundo plano y puede ocupar el server»); riesgo aceptado en `spec-markitdown.md:125`. El dueño ordenó lo contrario (conversión síncrona bloqueante, 2026-12-14): es una decisión de spec a revertir, no un descuido. |
| Sin estado de jobs; `rag_status` no expone conversiones | CONFIRMADO | No existe estado de conversiones: los handlers son stateless y los seams de `rag_status` (`server.py:618-628`) no incluyen ningún conversor. |

### R5 — Cambio a API (`litellm` + `qwen3-embedding-8b`): índice «ok», todo `search` INTERNAL

| Observación | Etiqueta | Causa raíz (`file:line`) |
| --- | --- | --- |
| Wizard escribe `provider/model/api_key` pelados | CONFIRMADO | `external_config` (`crates/.../embedder_config.rs:284-294`) emite solo esas tres claves + `[chunking]`. **No pide ni escribe `api_base`** (cero ocurrencias de `api_base` en todo el payload Python y en el wizard). |
| Gate `test-embed` no cubre el camino API | CONFIRMADO | V-20 solo corre si `provider == Local` (`embedder_stages.rs:199-203`); `embed-check` es solo SentenceTransformer local (`flow/__main__.py:392-394`). Una config API inválida (modelo sin proveedor, endpoint inexistente, clave rechazada) se escribe **sin ninguna prueba en vivo**. |
| Reindex 557.966 s «5/5», rows 6298 constantes, DB 100→152 MB, `model_matches_config: true` | HIPÓTESIS | El mecanismo exacto del write path no es concluyente con la evidencia disponible (sin log, no se puede saber si hubo HTTP, a qué host, o qué devolvió). Hechos sólidos: (a) **cero consumo en el panel Go** ⇒ ninguna llamada llegó al endpoint Go; (b) en la versión pineada de LiteLLM, un modelo pelado desconocido sin `api_base` ni prefijo no resuelve proveedor y falla **en local** con `BadRequestError` («LLM Provider NOT provided…»), sin tocar la red (`litellm/.../get_llm_provider_logic.py:577-591`; el ID pelado no existe en el cost-map embebido, solo variantes con prefijo `scaleway/…`, `novita/…`); (c) el sello `model` de fila es un string de config (`citation.py:291-296`), no prueba de qué embedder calculó el vector. `rag_status` ok solo afirma config+filas, nunca hace un embed de prueba (§3). |
| Todo `search` → `INTERNAL` («revisa el log local (stderr)») | CONFIRMADO | Cadena: `api_cut` (`embedder.py:227-230`) traduce todo fallo API no-auth a `EmbedderApiError`; el handler `search` **no lo captura** (solo Auth/Offline/Model/Unavailable, `search.py:127-135`, con el comentario explícito en `:135-136`) ⇒ `@internal_guard` lo convierte en `INTERNAL` canónico (`errors.py:284-314`). Un fallo de proveedor nunca es `E_API_AUTH` ni `E_MODEL_INVALID` por esta vía: siempre `INTERNAL`, y la taxonomía dice que `INTERNAL` es «solo bug nuestro» (`spec-mcp-server.md:190`) — el mensaje miente sobre la causa. |
| Sin fichero de log del MCP en el vault; traceback ausente en el log de OpenCode | CONFIRMADO | `__main__.py:20-21`: `logging.basicConfig(stream=sys.stderr)` y `server.run()` sin más. Todo el diagnóstico (tracebacks del guard, `progress.py`, `_observe_component_failure`) va a un stderr de hijo stdio que el host no persiste en el vault. No hay fichero de log en `.tepochcalli/`. |

Divergencia write/read (pregunta central del encargo): **no divergen en
construcción** — ambos caminos hacen `LiteLLMEmbedder(model, api_key=…)`
pelado (`app.py:163` en el flow; `backend.py:259` vía `embedder.py:177` en
lectura) y comparten `resolve_api_key()` (precedencia env > fichero,
`config.py:248-259`) — pero **sí divergen en ejecución**: el write corre
dentro del engine CocoIndex (loop persistente, batching de 64 de la op,
`ops/litellm.py:417,460` instaladas) mientras el read hace un
`asyncio.run(op.embed(text))` con loop nuevo por query (`embedder.py:224`),
fuera del batcher del engine. Y divergen en clasificación de errores: el
write aísla el fallo por fichero en el log (`app.py:182-195`); el read lo
surfaca como `INTERNAL` opaco.

---

## 2. Cadenas causales

### 2.1 Transporte: timeout/contención → disconnect → crash (R2)

```text
agente lanza 9 searches en paralelo (RUIDO-PICKLE)
  → 9 hilos × asyncio.run(op.embed) sobre la MISMA op local sin serializar
    (lancedb_reader.py:226 ∥ embedder.py:190; primera carga sin candado)
  → embeds concurrentes lentos/contendidos (took_ms 212 s medido)
  → el cliente abandona/cancela o el proceso muere bajo presión
  → pipe stdout roto: stdout_writer.write/flush lanza
    anyio.BrokenResourceError (mcp/server/stdio.py:204-205 del SDK pineado)
  → NO se captura: stdio.py:206-207 solo captura ClosedResourceError, y en
    anyio instalado BrokenResourceError y ClosedResourceError son clases
    HERMANAS (ambas heredan directamente de Exception:
    anyio/_core/_exceptions.py:12 y :71)
  → la excepción sube por el task group (stdio.py:209-212)
  → server.run() en __main__.py:21 sin try/except
  → traceback a stderr + exit 1 → el host ve «Connection closed»
```

El timeout de ejecución del host **no** es el disparador: OpenCode MCP usa
12 h por defecto para `execution` (docs oficiales, §3) y el payload no lo
sobrescribe (`opencode.json:110-122` sin campo `timeout`). El disparador es
la contención (o una muerte del proceso bajo la misma); el mecanismo de
salida con código 1 está CONFIRMADO en código. Defensa correcta en beta.17:
capturar `BrokenResourceError` en `__main__` (salida limpia sin traceback) +
serializar el embed de lectura (un solo loop persistente y un candado de
inferencia), que elimina a la vez la contención y la causa del pipe roto.

### 2.2 Conversión: 120 s → `SOURCE_UNREACHABLE` → huérfano (R4)

```text
convert_document(1313-pages.pdf)
  → asyncio.wait_for(to_thread(markitdown), 120 s)   [_convert_tail.py:27,101]
  → TimeoutError NO porque el host corte (12 h), sino por la guarda propia
  → SOURCE_UNREACHABLE + GUIDE_PARSE_TIMEOUT        [_convert_tail.py:104-109]
  → return inmediato; el hilo de parse SIGUE (ininterrumpible, :30-32)
  → sin .md (la escritura va tras el convert, :119)
  → el hilo huérfano compite por el GIL/proceso hasta terminar solo;
    rag_status no lo muestra (no hay estado) ⇒ invisible para el agente
```

---

## 3. Veredicto API (R5)

**El endpoint existe y soporta el modelo.** Documentación oficial:

- OpenCode Go expone embeddings OpenAI-style en
  `https://opencode.ai/inference/go/openai/v1/embeddings` y lista
  `qwen3-embedding-8b` entre sus modelos de embedding (con clave Go; los
  clientes RAG pueden llamar sin header de sesión):
  <https://opencode.ai/docs/console/go#embedding-models>
- OpenCode Console/Zen sirve el mismo modelo en
  `https://opencode.ai/inference/openai/v1/embeddings`:
  <https://opencode.ai/docs/zen/> (§«Embedding models»: «Call them on
  OpenAI's Embeddings API with a Console key»). Su API de modelos declara
  para `qwen3-embedding-8b`: `api.embeddings.base_url =
  https://opencode.ai/inference/go/openai/v1`.
- Requisito LiteLLM para endpoints OpenAI-compatibles: prefijo `openai/` en
  el modelo **y** `api_base` obligatorio:
  <https://docs.litellm.ai/docs/embedding/supported_embedding> y
  <https://docs.litellm.ai/docs/providers/openai_compatible>
  («Add `openai/` prefix to the model name… Requires api_base parameter»).
- La op instalada lo confirma: `LiteLLMEmbedder(model, **kwargs)` pasa sus
  kwargs a cada `litellm.aembedding` («e.g., `api_key`, `api_base`»,
  `cocoindex/ops/litellm.py:292-294` instaladas) — el producto nunca los pasa.
- Timeout del host (descarta la hipótesis «el harness cortó a 120 s»):
  `execution` MCP por defecto = 12 horas; configurable por servidor con
  `timeout.execution` en ms:
  <https://opencode.ai/docs/mcp-servers/#timeouts>
  (la suposición de la spec «el timeout del harness cubre 120 s»,
  `spec-mcp-server.md:87`, está obsoleta frente a esta doc).

**Por qué `search` devuelve INTERNAL con índice «ok» y cero consumo en Go:**
sin `api_base` ni prefijo, LiteLLM no puede rutear `qwen3-embedding-8b` al
endpoint Go (en la versión pineada el ID pelado ni siquiera resuelve
proveedor: falla en local antes de la red — consistente con el cero de
consumo). Ese fallo cae en `api_cut` → `EmbedderApiError` → no capturado en
`search` → `INTERNAL` genérico, mientras `rag_status` (que jamás incrusta)
sigue diciendo ok porque el sello `model` de las filas coincide con la
config. El «índice ok» del reindex es HIPÓTESIS (§1-R5): o hubo HTTP a otro
destino con una clave válida allí, o el reporte no implicó embed nuevo; el
panel Go vacío descarta el destino Go en ambos casos.

**Prueba API mínima: omitida con motivo exacto** (§0): condición (b)
cumplida (Go soporta embeddings, cita arriba); condición (a) no ejecutable
sin violar la política `deny *.env` ni exponer el secreto. No se envió la
clave a ningún host.

**Qué debería escribir el wizard** (decisión del dueño: cualquier ID
OpenAI-style vía cualquier proveedor): `api_base` configurable en
`[embedding]` y, al construir la op, `model` con prefijo `openai/` + ese
`api_base` (p. ej. para Go: `api_base =
"https://opencode.ai/inference/go/openai/v1"`, modelo efectivo
`openai/qwen3-embedding-8b` → POST `…/v1/embeddings` con el ID pelado, que
es el ID oficial en ese endpoint). Detalle en el plan (§6-F1).

---

## 4. Headings `null` en PDF

Dos capas distintas (la bench de la casa ya las separa,
`tests/benchmarks/bench_pdf_heading.py`):

1. **Política (nuestra):** D54 fuerza `heading=None` en todo documento
   extraído (`parsers.py:253-255`); la spec lo declara y los tests lo pinan
   (`spec-rag-engine.md:215-216,377-379`). Es decisión deliberada («un
   heading inventado sería una cita falsa», `parsers.py:17-19`).
2. **Extracción (markitdown):** medido en esta sesión sobre
   `16-pages.pdf`: el extracto **no contiene ninguna línea ATX**
   (`headings_in_extract: 0`; tampoco setext). markitdown saca texto plano
   del PDF (pdfminer), sin jerarquía. Para `.docx`/`.pptx` sí emite `#`
   (docstring `parsers.py:17-19`).

Consecuencia: levantar D54 sin más daría headings en Office y **seguiría
dando cero en PDF**. Headings PDF reales exigen estructura del extractor
(tamaño de fuente/layout: p. ej. PyMuPDF/pdfplumber) — dependencia nueva
(decisión ADR-011) y coste de extracción mayor. Las heurísticas por línea
numerada son peligrosas como cita: en la muestra medida las líneas
numeradas eran referencias al pie, no secciones (falsas citas). El frente
«headings PDF» de beta.17 necesita decisión del dueño (§7), no solo código.

---

## 5. Rendimiento: campo vs criterios y cuellos localizados

| Criterio (spec/BACKLOG) | Campo beta.16 | Veredicto |
| --- | --- | --- |
| C2: Δ «<30 s» | Solo aplica a texto (D51 excluye binarios, `spec-rag-engine.md:223-225`). PDFs: 249–263 s/fichero; lote 52 min | Fuera de contrato por D51, pero sin cota publicada: el Δ de documentos se mide en bench (`just python-bench-documents`), no en campo |
| C3: `search` <500 ms p95 | Query con `took_ms: 212286` (frío + 9 en paralelo) | El criterio presupone caliente; en frío/concurrente incumple por 400×. El embed va dentro de `took_ms` por construcción (`search.py:142-144`) |
| C5: citas precisas | `heading: null` en todo PDF; 1 chunk corrupto indexado | Contrato vigente (D54) pero insuficiente para el dueño; calidad de extracción sin gate (`parsers.py:175-180`) |

Cuellos de botella localizados en código (por orden de impacto esperado):

1. **Extracción markitdown en proceso, síncrona por fichero** (`parsers.py:170`;
   50,6 s medidos para 335 págs en Phase 6, `progress.py:5-6`). Es el suelo
   de R1/R3; el embed solo puede empezar cuando el texto está entero
   (`app.py:287-291`).
2. **Recarga del embedder por pasada**: el lifespan construye el embedder en
   cada `index_refresh` (`app.py:210-218`); en local, la primera inferencia
   de cada pasada paga la carga del modelo. En lectura, la recarga es por
   proceso (backend cacheado, `server.py:201-228`) — tras un crash, la
   primera `search` paga todo el frío (R2).
3. **Embed de lectura 1-a-1 con `asyncio.run` por llamada** (`embedder.py:190,224`):
   sin batching entre queries y con loop nuevo por llamada; en paralelo,
   N inferencias concurrentes sin serializar ni agrupar. El write path sí
   usa el batching de 64 de las ops (`ops/litellm.py:417`, instalada).
4. **Memo por ruta** (D62): renombrar/mover un PDF = re-extraer + re-embeder
   entero (R3).
5. **Reintento ciego del corte local** (`embedder.py:197-198`): ante un
   fallo transitorio de primera carga reintenta una vez — correcto contra
   la carrera de beta.14, pero duplica el coste de cualquier fallo real.
6. **Sin detalle por fichero en el reporte**: `elapsed_ms` total es la única
   cifra; saber qué fichero tardó/falló exige el stderr que el host no
   persiste (§1-R3/R5).

Nota de ruido: el modelo de campo es Pickle; sus 9 searches en paralelo
son un disparador del agente, no un uso razonable que beta.17 deba
optimizar — pero el server debe *sobrevivirlos* (serializar y no morir).

---

## 6. Plan beta.17 (P0/P1 por frente)

P0 = bloquea el uso real o rompe el proceso. P1 = mejora necesaria tras P0.
Cada cambio: ficheros · spec/ADR · test de aceptación · riesgo. Recetas vía
`just` siempre (`just quality`, `just ci`, suites por capa).

### F1 — Fiabilidad API (`api_base`, routing, clasificación) · P0

| # | Cambio | Ficheros | Spec/ADR | Aceptación | Riesgo |
| --- | --- | --- | --- | --- | --- |
| F1.1 | Campo aditivo `api_base` en `[embedding]` (opcional): validación https-sin-userinfo (http solo loopback), sin query/fragment | `flow/config.py` (dataclass + `_resolve_embedding`), plantilla `tepochcalli.toml.example` | Enmienda `spec-embeddings` (estructura toml) | `just python-test-file api_base` (nuevo) + `just quality` | Bajo: aditivo; `api_base` malformado degrada a `none` con warning, nunca lanza (política del loader) |
| F1.2 | Construcción única de la op API: si hay `api_base`, effective model = `openai/<id>` (si no trae prefijo) + `api_base=…` kwarg; si no hay base, pasar el ID tal cual (prefijos de proveedor conocidos siguen funcionando). **Misma función en write y read** | `flow/app.py:_build_embedder`, `mcp/backend.py:_api_op` (+ firma `ApiOpFactory` en `mcp/embedder.py`) | Enmienda `spec-embeddings` §API externa (hoy `spec-embeddings.md:37,66` asume «LiteLLM resuelve el resto» sin base) | Test con fake op que aserta `(model, api_key, api_base)` en ambos caminos; `just test-mcp-tools`, `just test-engine` | Medio: normalización de prefijo puede duplicar (`openai/openai/…`) si el usuario ya lo trae — cubrir con test |
| F1.3 | Wizard: pedir `api_base` (opcional; presets Go/Zen + libre), escribirlo en `external_config`, avisar si modelo pelado + sin base + sin prefijo conocido (irroutable) | `crates/.../embedder_config.rs`, `embedder_menu.rs`/`embedder_flow.rs`, `ui_wizard.rs` | Enmienda `spec-installer-wizard` + `spec-embeddings` | `just rust-ci` (tests de builder con/sin base) + `just rust-smoke` | Medio: UX nueva en menú API; no bloquear (permitir vacío = comportamiento actual) |
| F1.4 | Gate en vivo para API (equivalente a `test-embed` local): un embed real contra `(api_base, model, clave)` ANTES de escribir la config; fallo ⇒ no se escribe, con causa clasificada sin filtrar la clave | `crates/.../embedder_gate.rs`, `flow/__main__.py` (subcomando probe litellm) | Enmienda `spec-embeddings`/`spec-installer-wizard` | Test con endpoint falso en loopback (costura `TEPOCHCALLI_RELEASE_BASE_URL` ya usada por instaladores) en `just rust-ci` | Alto en UX/diseño: gasta una llamada real por cambio de embedder; la clave viaja al subproceso por env/fichero 600, jamás por argv |
| F1.5 | Clasificación de fallos de proveedor en lectura: `BadRequestError`/404 ⇒ `E_MODEL_INVALID`; 401/403 ⇒ `E_API_AUTH` (ya); 429/timeout/red ⇒ `INTERNAL` **con el nombre de la causa en `details` aditivo**. No crear códigos nuevos (D39) | `mcp/embedder.py:api_cut`, `mcp/tools/search.py`, `mcp/errors.py` | Enmienda `spec-mcp-server` §errores (taxonomía intacta, `details` aditivo) | Contract tests en `just test-mcp-tools` | Bajo: `details` es aditivo; scrub de clave ya existe (`embedder.py:247-249`) |

Recorte si hay que reducir: F1.4 (gate en vivo) puede bajar a P1; F1.1–F1.3
y F1.5 son el mínimo para que el camino API funcione y se diagnostique.

### F2 — Fiabilidad de transporte y conversión síncrona · P0

| # | Cambio | Ficheros | Spec/ADR | Aceptación | Riesgo |
| --- | --- | --- | --- | --- | --- |
| F2.1 | `__main__`: capturar `BrokenResourceError` (y `ClosedResourceError`) alrededor de `server.run()` → salida 0 limpia, sin traceback | `mcp/__main__.py` | Sin cambio de contrato (supervivencia de proceso) | Test e2e que cierra el pipe del cliente con una llamada en vuelo y aserta exit 0 (`just test-mcp-wire`) | Bajo |
| F2.2 | Embed de lectura serializado en **un** loop persistente dedicado (hilo con su `run_forever`) + candado de inferencia: nada de `asyncio.run` por llamada; la primera carga ocurre una vez bajo candado | `mcp/embedder.py` (`local_cut`/`api_cut`), `flow/adapters/lancedb_reader.py:226` | Sin cambio de contrato | Test de 9 `search` concurrentes en frío sin crash ni timeouts (`just python-test-file concurrent`) | Medio: toca el camino caliente; vigilar que `rag_status` no se bloquee tras el candado |
| F2.3 | Conversión **síncrona bloqueante**: eliminar la espera con abandono (`wait_for` 120 s) en `convert_document`/`convert_base64`/`add_source`; el handler espera al parse (el host da 12 h de ejecución por defecto; aun así, fijar `timeout.execution` explícito en el `opencode.json` del payload, p. ej. 1 h, para no depender del default) | `mcp/tools/_convert_tail.py` (fuera `CONVERT_TIMEOUT` como abandono), `mcp/tools/add_source.py`, `mcp/errors.py` (fuera `GUIDE_PARSE_TIMEOUT`), `obsidian-workspace/opencode.json` (timeout MCP) | **Enmienda que revierte S4min** en `spec-markitdown.md:125` + `spec-mcp-server.md:87` (dueño, 2026-12-14) | `just test-converter` + test nuevo: PDF grande falso que tarda >120 s termina y escribe el `.md` | Medio: un parse hostil ocupa el server hasta acabar (riesgo ya aceptado en S4min, ahora sin huérfano invisible); caps de bytes existentes se mantienen |
| F2.4 | Si F2.3 se acepta, la guía de timeout desaparece: un parse que nunca acaba solo muere con el proceso o con el timeout de ejecución del host — declararlo en la spec | `spec-markitdown`, `spec-mcp-server` | (incluido en F2.3) | Revisión de spec | Bajo |

Fuera de beta.17 si hay recorte: nada de F2 — es el frente que mata procesos.

### F3 — Headings PDF · P1 (con decisión previa del dueño, §7)

| # | Cambio | Ficheros | Spec/ADR | Aceptación | Riesgo |
| --- | --- | --- | --- | --- | --- |
| F3.1 | Levantar D54 **solo donde el extractor emite ATX** (docx/pptx/xlsx/xls): `scanner.heading_before` también para `doc_kind` extraídos con markdown estructurado; PDF sigue `None` | `flow/parsers.py:253-255` | Enmienda `spec-rag-engine` (D54 acotado por formato) | `just test-engine` (docx con `#` ⇒ heading poblado) + `just python-bench-pdf-heading --phase extract` | Bajo: headings reales del extracto, sin inventar |
| F3.2 | (Opcional, solo con OK del dueño) Extractor PDF con layout (PyMuPDF/pdfplumber) como fuente de headings: derivar heading por bloque/tamaño y mapear offsets al texto extraído | `flow/parsers.py`, `citation.py` (scanner por bloques), `pyproject.toml` | **ADR nuevo** (nueva dependencia; toca la política ADR-011 de dos librerías) + enmienda `spec-rag-engine` | `just python-bench-pdf-heading --phase report` con fracción de chunks con heading medida + `just test-engine` | Alto: coste de extracción (¿×2–3?), offsets extract deben seguir siendo exactos (F1); falsas jerarquías = citas falsas |
| F3.3 | Gate de legibilidad mínimo al indexar binarios: si la fracción de caracteres «basura» (controles/reemplazo) supera un umbral, el fichero se cuenta `skipped` con motivo en el detalle (F4.1) en vez de indexar basura | `flow/parsers.py:_extract_markdown` | Aditivo (sin cambio de contrato MCP) | Test con fixture corrupta en `just test-engine` | Bajo: umbral conservador; nunca descartar texto bueno por heurística agresiva |

### F4 — Observabilidad · P0 (mínimo) / P1 (detalle por fichero)

| # | Cambio | Ficheros | Spec/ADR | Aceptación | Riesgo |
| --- | --- | --- | --- | --- | --- |
| F4.1 | Log persistente del server MCP: `logging` a fichero en `.tepochcalli/` (gitignored, rotación simple) además de stderr; el traceback del guard y los eventos de `progress` quedan en disco en el vault | `mcp/__main__.py`, `flow/layout.py` (ruta) | Aditivo (sin contrato MCP); enmienda menor `spec-vault-structure` (layout) | `just test-mcp-wire`: tras un fallo forzado, el fichero de log existe y contiene el traceback sin clave | Bajo: cuidar permisos si el log pudiera contener URIs (ya redactados en handlers) |
| F4.2 | Detalle por fichero en el reporte de refresh: campo aditivo opcional (nombre + estado + ms por binario) sin tocar las 6 claves congeladas | `flow/models.py:RefreshReport`, `flow/app.py`, `mcp/tools/index_refresh.py`, `mcp/tools/rag_status.py` (¿resumen?) | Enmienda `spec-mcp-server` §`index_refresh` + `spec-rag-engine:402` (resuelve tu pregunta abierta: sí, como campo aditivo) | Contract test en `just test-mcp-tools` (forma antigua sigue válida para lectores viejos) | Medio: `RefreshReport` se serializa «tal cual» (Hyrum); campo nuevo = None/lista vacía por defecto |
| F4.3 | `rag_status`: exponer (a) estado de conversión en curso (bandera «ocupado hasta HH:MM» mientras F2.3 bloquea) y (b) resultado del último probe de embedder si existe (F1.4) | `mcp/tools/rag_status.py`, `server.py` (seams) | Enmienda `spec-mcp-server` §`rag_status` (aditivo; techo de tokens ADR-025 a revisar: <220) | `just test-mcp-tools` + medir coste en tokens | Medio: cada campo nuevo come el techo de 220; pódalo antes de añadir |

### F5 — Rendimiento de indexación · P1

| # | Cambio | Ficheros | Spec/ADR | Aceptación | Riesgo |
| --- | --- | --- | --- | --- | --- |
| F5.1 | Medir antes de optimizar: `just python-bench-documents` y `just python-bench-pdf-heading --phase report` sobre las 5 fixtures, con desglose extracción/embed/escritura publicado (TRD §6.1) | — (solo bench) | Sin cambio | Cifras en el PR de beta.17 | Nulo |
| F5.2 | Embedder del flow construido una vez por proceso en vez de por pasada (lifespan persistente entre `refresh_blocking` si el proceso ya lo tiene) o, si CocoIndex no lo permite sin refactor, documentar el coste de recarga y mantenerlo | `flow/app.py` | Sin cambio de contrato | `just test-engine` + bench Δ antes/después | Medio: el entorno CocoIndex se crea por `update` (`app.py:391-401`); tocarlo puede romper el memo — solo con bench que lo justifique |
| F5.3 | Memo por contenido además de por ruta (hash del fichero como parte de la clave de `index_file`) para que renombrar no reindexe | `flow/app.py`, `flow/source.py` | Enmienda `spec-rag-engine` §Δ (semántica de memo) | Test: copiar PDF con otro nombre ⇒ segunda pasada `indexed=0` | Medio: hashear 5 MB por fichero cuesta ms; el beneficio es en renombrados (caso R3) |
| F5.4 | `search` en frío: precarga opt-in del embedder al arrancar el server (`tools/list` ya paga poco; la primera búsqueda no debe pagar 200 s) — solo si F5.1 muestra que la carga domina | `mcp/__main__.py`, `mcp/backend.py` | Sin cambio | `just python-bench-search` (primera query en frío medida) | Medio: arrancar torch siempre encarece el arranque (30 s de `startup` del host) |

Orden sugerido de ejecución: F2.1 → F2.2 → F1.1/F1.2/F1.5 → F4.1 (P0 mínimo
viable: el server no muere, el camino API enruta, los fallos se leen) →
F2.3 → F1.3/F1.4 → F4.2/F4.3 → F3.1 → F5.1 → resto P1 según bench.

---

## 7. Decisiones que quedan abiertas para el dueño

1. **`api_base`**: ¿https estricto (recomendado) con excepción loopback http,
   o libertad total? ¿El wizard ofrece presets (Go
   `https://opencode.ai/inference/go/openai/v1`, Zen
   `https://opencode.ai/inference/openai/v1`) o solo texto libre? ¿Se expone
   `api_base` en `rag_status` (no es secreto, pero revela el destino) o solo
   un booleano «configurado»? `[F1]`
2. **Normalización de prefijo**: ¿el wizard reescribe el ID del usuario a
   `openai/<id>` cuando hay `api_base`, o se guarda tal cual y la
   normalización vive solo en la construcción de la op? `[F1.2]`
3. **Gate en vivo API (F1.4)**: ¿se gasta una llamada real al cambiar de
   embedder API? ¿Con qué timeout y cuántas reintentos?
4. **Conversión bloqueante (F2.3)**: valor del `timeout.execution` MCP en el
   payload (¿1 h?). ¿Se mantiene algún cap de bytes/tamaño por conversión
   además de los actuales (fetch 105 MB / base64 140M)?
5. **Headings PDF (F3.2)**: ¿se autoriza evaluar una dependencia de layout
   (ADR nuevo contra la política de dos librerías, ADR-011) o se acepta
   «heading poblado solo en Office» (F3.1) y PDF con cita por offsets? La
   bench `python-bench-pdf-heading --phase report` debe dar la cifra antes
   de decidir.
6. **Log persistente (F4.1)**: ¿ruta en `.tepochcalli/logs/`? ¿retención
   (últimos N MB / rotación por tamaño)? ¿Se incluye en el backup de Update?
7. **Detalle por fichero (F4.2)**: ¿campo aditivo en el reporte de
   `index_refresh`, o solo en el log (F4.1) y en `rag_status`? Ocupa techo
   de tokens (ADR-025: 220) si va en `rag_status`.
8. **Taxonomía (F1.5)**: ¿se acepta mapear «proveedor/modelo no enrutable»
   a `E_MODEL_INVALID` con `details.cause`, o prefieres un código nuevo
   (exige ADR y rompe D39)?
9. **Write path de R5**: para cerrar la HIPÓTESIS del reindex «ok» sin
   consumo Go haría falta el stderr de aquella sesión (inexistente). ¿Se
   repite la secuencia histórica (swap local→API, reindex, search) con el
   log de F4.1 ya presente antes de dar F1 por verificado en campo?

---

## 8. Cierre beta.17 — implementación y verificación (2026-12-15)

**Status del hotfix:** implementado y verificado en local; commits y despliegue
pendientes de orden expresa. Sin bump de versión ni sección de release en esta
fase: la preparación de release es un paso aparte, no ordenado aquí.

### 8.1 Qué se implementó (S1–S9 + correctores)

Las tajadas S1–S9 cubrieron, por frentes:

- **Supervivencia del transporte y log:** captura del cierre del pipe del MCP
  `tepochcalli-rag` (salida limpia, sin traceback) y log persistente rotado
  5 MB × 3 bajo `.tepochcalli/`, además de `stderr`.
- **Embed de lectura serializado:** un único loop dedicado y candado de
  inferencia; fuera el `asyncio.run` por llamada en el camino caliente.
- **`api_base`/`api_version` y construcción única:** campo aditivo en
  `[embedding]` (con la excepción Azure acotada a su ruta), una sola
  construcción write/read de la op API y errores de proveedor tipados con
  `details.cause` sin código nuevo.
- **V-12 y probe manual:** campo URL base opcional con ejemplos de texto (sin
  presets), probe manual de exactamente una llamada solo si el usuario lo pide
  y `last_probe` persistido tras un probe OK.
- **Conversión cancelable sin huérfanos:** conversión en subproceso, acotada a
  1 h, con `timeout.execution` fijado en el payload; al vencer o cancelar, el
  parse termina antes de responder.
- **Reporting:** `index_refresh.files` solo con binarios/problemas y
  `rag_status` aditivo (`api_base_host`, conversión en curso, último probe).
- **Headings ATX y memo por contenido:** heading derivado solo donde el
  extracto trae ATX; memo por sha256 de contenido con re-sellado de la ruta
  actual al upsertar (un renombrado no re-extrae ni re-embede).
- **Correctores:** pase corrector tras la review (Critical C1 y menores) con
  los gates re-verdes antes del rerun final.

### 8.2 Verificación (cifras locales, primer plano vía `just`)

- **Composición completa pre-corrector:** 9/9 en 65m30s.
- **Gates del corrector, verdes:** `just test-engine` 85 tests,
  `just test-converter` 12, `just test-mcp-tools` 82,
  `just quality` 886 unit y `just rust-ci` completa.
- **Rerun post-corrector, verde:** `just test-mcp-wire` 33 tests en 351 s,
  `just test-acceptance` 10 tests y bench de delta (`bench-smoke`) Δ 1917 ms.
- El detalle de comando, conteo y tiempo de cada tramo queda en el registro de
  la ejecución; ninguna cifra de esta sección viene de CI ni de campo.

### 8.3 Ship Decision

1. **NO-GO inicial** tras la primera review: Critical C1 abierto.
2. **Corrector aplicado** sobre ese hallazgo (y menores de la misma review).
3. **GO condicionado** a re-verificar lo corregido con gates + rerun.
4. **Condición cumplida:** el rerun post-corrector de §8.2 salió verde
   (wire 33 en 351 s, acceptance 10, Δ 1917 ms) ⇒ decisión revisada **GO**
   para el cierre local. El GO no publica nada: commits y despliegue siguen
   pendientes de orden.

### 8.4 Riesgos residuales (declarados, sin maquillar)

- **Spawn de conversión sin probar en Windows:** el subproceso de conversión
  se verificó en Linux; CI también es Linux. Windows queda sin evidencia.
- **Combo patológico de `rag_status` contra el techo 220 sin medir:** los
  campos aditivos nuevos no se midieron en su combinación máxima; el techo de
  ADR-025 no se tocó y el riesgo queda abierto.
- **`asyncio.run` del verificador CLI intacto por diseño:** el serializado
  cubre el embed de lectura del server MCP; el CLI de verificación conserva
  su forma previa deliberadamente.
- **CVEs no verificados:** no hay escáner en el entorno; ninguna afirmación
  de ausencia de vulnerabilidades en dependencias se deriva de esta entrega.
- **Minor `anyio` transitiva usada directa:** `__main__.py` importa
  `anyio` (dependencia transitiva del SDK `mcp`) de forma directa; conocido.
- **`ui_wizard.rs` en 983 líneas:** tramo 701–1000 de CODE_STYLE; la
  justificación se deja en el commit del wizard, como exige la convención.
- **Headings PDF siguen `null` por diseño:** el extracto markitdown de PDF no
  trae ATX (0 medido, §4); solo hay heading donde el extracto lo emite.
- **Primera `search` en frío ~25 s aceptada:** F5.4 quedó sin código por
  decisión; el coste de la primera búsqueda tras arrancar se asume.
- **Primera pasada tras el memo por contenido reindexa una vez:** el cambio
  de clave por contenido materializa la clave nueva con una reindexación
  completa única; las siguientes ya hitan (§Enmienda S9 de `spec-rag-engine`).

---

## References

- Código: `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/{embedder.py,server.py,__main__.py,backend.py,errors.py,convert.py,tools/search.py,tools/index_refresh.py,tools/convert_document.py,tools/add_source.py,tools/_convert_tail.py}`,
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/{app.py,config.py,models.py,parsers.py,citation.py,progress.py,adapters/lancedb_reader.py,__main__.py}`,
  `crates/tepochcalli/src/application/{embedder_config.rs,embedder_stages.rs,embedder_gate.rs}`,
  `obsidian-workspace/opencode.json:108-122` (MCP sin `timeout`).
- SDK pineado (venv del payload): `mcp/server/stdio.py:196-212`,
  `anyio/_core/_exceptions.py:12,71`, `cocoindex/ops/litellm.py:292-294,417,460`,
  `litellm/litellm_core_utils/get_llm_provider_logic.py:577-591`.
- Specs: `specs/spec-mcp-server.md:87,190,203,227-237`,
  `specs/spec-rag-engine.md:215-216,223-225,360,377-379,402`,
  `specs/spec-embeddings.md:37,66,186-193`, `specs/spec-markitdown.md:125`.
- Docs oficiales: [OpenCode Go — embedding models](https://opencode.ai/docs/console/go#embedding-models) ·
  [OpenCode Console/Zen](https://opencode.ai/docs/zen/) ·
  [OpenCode MCP servers — timeouts](https://opencode.ai/docs/mcp-servers/#timeouts) ·
  [LiteLLM — supported embedding](https://docs.litellm.ai/docs/embedding/supported_embedding) ·
  [LiteLLM — openai_compatible](https://docs.litellm.ai/docs/providers/openai_compatible)
