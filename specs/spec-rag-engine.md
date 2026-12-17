# Spec: Motor RAG — flujo CocoIndex multi-raíz sobre el vault

* **Status:** Approved 2026-10-23 (FTR Phase 0→1, docs/WORKFLOW.md §4); Amended 2026-11-02 (Phase 3.5; ADR-009/010/011 Accepted 2026-11-03) · **Enmienda 2026-12-07 (Accepted 2026-12-07) — etapas I4/I5 del wizard y `MODEL_DIR`** (§Enmienda 2026-12-07) · **Enmienda beta.17 — congelamiento de contrato 2026-12-14 (nota bench-first de headings)** (§Enmienda beta.17 — congelamiento de contrato) · **Nota beta.18 — gate de latencia tras el lock** (§Semántica incremental Δ) · **Enmienda beta.19 — D-GATE2/D-FILE2** (§Enmienda beta.19) · **Adenda beta.19 D-ATTEMPTS 2026-12-15** (§Enmienda beta.19 (adenda D-ATTEMPTS)) · **Enmienda beta.20 — batch de embeddings en escritura (FZ-2)** (§Enmienda beta.20)
* **Date:** 2026-10-23 (original: 2026-10-21)
* **Author:** Arquitecto (entrevista /spec)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** docs/BACKLOG.md (capa RAG Engine), ADR-001 (motor), ADR-002 (almacén), ADR-006 (embeddings), ADR-009 (conversor separado del índice), ADR-010 (multi-raíz y cita vault-relativa), ADR-011 (dieta de dependencias y embedder único), docs/ARCHITECTURE.md, docs/WORKFLOW.md Phase 1

## Summary

Define el flujo de indexación declarativo de CocoIndex que vive en `.tepochcalli/flow/`: recibe el **conjunto de raíces que declara el usuario** (`INDEXER_DIR`) cada vez que el agente llama `index_refresh()`, extrae texto con markitdown de ocho formatos (texto plano y ofimáticos; Docling ya no participa), particiona con `RecursiveSplitter`, genera embeddings con el modelo que elige el usuario (sin default) y materializa un índice LanceDB embebido en `.tepochcalli/db/` con índices vectorial (ANN) y full-text. `00-resources/` es el valor de omisión de esa variable, no una imposición (D32, ADR-010). Es la Capa de Procesamiento del sistema y garantiza la semántica incremental "solo delta" exigida por BACKLOG.md.

## Problem / Motivation

Un investigador deposita PDFs y notas con su propia organización arbitraria: por convención en `00-resources/`, pero también en carpetas propias (`materiales/`, `documentos/`) que no quiere duplicar ni mover. El sistema debe indexar lo que se le pide, sin LLM por chunk (presupuesto de tokens) y sin demonios que interfieran con Obsidian.

> Como investigador, quiero que lo que ponga en mis carpetas quede indexado buscable en segundos, sin configurar nada y sin mover archivos, para poder preguntar a OpenCode y obtener respuestas citadas.

## Goals and Non-Goals

### Goals

* Flujo incremental sobre **N raíces** del vault, recursivo a cualquier profundidad (ADR-010).
* Delta de texto (≤~50 archivos md/txt típicos) indexado en **<30s** cuando `index_refresh()` es invocado (criterio 2); los documentos binarios se miden aparte (D51).
* Extracción con `markitdown` de `md/markdown/txt/pdf/docx/pptx/xlsx/xls`; metadatos de cita por chunk.
* Índice LanceDB con ANN (384 dims) + FTS para búsqueda híbrida <500ms (criterios 3 y 6).
* Presupuesto de escala documentado para 10k notas + 1k PDFs.

### Non-Goals

* Indexar fuera del **vault** (frontera B′, D16/D47): las raíces son configuración del usuario, el límite de confianza no.
* OCR de PDFs escaneados o imágenes (fuera de scope v1).
* Un índice/tabla por raíz (opción D descartada en ADR-010: rompe el ranking único).
* Búsqueda multi-usuario o servidor central.
* Entrenamiento/fine-tuning de modelos.

## Proposed Solution

Un módulo Python declarativo `tepochcalli_flow` (en `.tepochcalli/flow/`) que recibe el conjunto de raíces de la pasada —el que declara `INDEXER_DIR`—, monta un `localfs` source por raíz con clave de memo estable, transformaciones memoizadas con `@coco.fn(memo=True)` y un target `LanceDB`. La incrementalidad es estructural: CocoIndex firma el contenido de cada etapa y solo recomputa lo cambiado; los chunks hijos de un documento inmutable se reutilizan por memoización.

**Versión pineada (spike verificado 2026-10-21):** `cocoindex==1.0.25` — extras `cocoindex[lancedb,sentence-transformers]`; entorno resuelto `lancedb==0.40.0`, `sentence-transformers==6.2.0`, `torch==2.14.1`, CPython 3.12.14. La CLI de v1 **no tiene paso `setup`**: subcomandos `drop, init, ls, show, update`, con el estado del engine en `COCOINDEX_DB`. La idempotencia se afirma sobre las estadísticas del data plane (`process_file: unchanged=N, adds=0, deletes=0, reprocess=0`), porque los componentes de traversa `app_main` reportan `reprocess=1` por diseño (E2).

```python
# .tepochcalli/flow/tepochcalli_flow/app.py (esqueleto; cocoindex==1.0.25)
import os
from collections.abc import AsyncIterator
from pathlib import Path

import cocoindex as coco
from cocoindex.connectors import lancedb, localfs
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder
from cocoindex.ops.text import RecursiveSplitter
from cocoindex.resources.file import PatternFilePathMatcher
from markitdown import MarkItDown

# D59: el modelo se referencia por RUTA LOCAL materializada, nunca por nombre ("main").
MODEL_PATH = ".tepochcalli/models/<id-elegido>@<sha>"
DEVICE = "cpu"  # [embedding] device en tepochcalli.toml (default "cpu", E1)
DB_PATH = ".tepochcalli/db/tepochcalli.lance"
# D43: whitelist de 8 en un solo lugar; DocKind espeja el mismo conjunto cerrado.
WHITELIST_PATTERNS = (
    "**/*.md",
    "**/*.markdown",
    "**/*.txt",
    "**/*.pdf",
    "**/*.docx",
    "**/*.pptx",
    "**/*.xlsx",
    "**/*.xls",
)
EXCLUDED_PATTERNS = ("**/.*", "**/.git/**")  # el conector PODA el subárbol (ADR-010 §4.9)

SPLITTER = RecursiveSplitter()
LANCE_DB = coco.ContextKey[lancedb.LanceAsyncConnection]("tepochcalli_db")
EMBEDDER = coco.ContextKey[SentenceTransformerEmbedder]("embedder", detect_change=True)
# Una ContextKey[Path] por posición de raíz, creada UNA vez (el registro de claves es de
# proceso): su valor es la raíz de la pasada y su clave es ESTABLE ⇒ mover el vault no
# invalida el índice; un Path pelado se resolvería contra el CWD (D62).
ROOT_KEYS: tuple[coco.ContextKey[Path], ...] = ...


@coco.lifespan
async def provide(builder) -> AsyncIterator[None]:
    builder.provide(LANCE_DB, await lancedb.connect_async(DB_PATH))
    builder.provide(EMBEDDER, SentenceTransformerEmbedder(MODEL_PATH, device=DEVICE))  # D59
    # Las ROOT_KEYS se proveen con los valores de la pasada (build_flow), no aquí: la clave
    # sobrevive a la mudanza del vault, el valor es la ruta de hoy (D62).
    yield


@coco.fn.as_async
def _markitdown_extract(path: Path) -> str:
    """Extractor de todo lo que no es texto plano (D48/D53); as_async no bloquea el loop (D60)."""
    return MarkItDown().convert(path).markdown


@coco.fn
async def extract_text(file: localfs.File, kind: DocKind) -> tuple[str, str]:
    """Devuelve (texto, offsets_ref). `@coco.fn` sin memo: editar el parser invalida el memo (D58)."""
    if kind in ("md", "markdown", "txt"):
        return await file.read_text(), "source"  # UTF-8 estricto; offsets del ORIGINAL
    return await _markitdown_extract(Path(file.file_path)), "extract"  # offsets del extracto


@coco.fn
def chunk_document(text: str, source_path: str, offsets_ref: str) -> list[DocumentChunk]:
    """Chunking 1536/192 + metadatos de cita; `source_path` YA es relativo al vault (D41)."""
    ...


@coco.fn(memo=True)
async def index_file(file: localfs.File, table: lancedb.TableTarget[ChunkRow], key) -> None:
    path = Path(os.fspath(file.file_path))  # ruta absoluta que entrega el walk
    text, offsets_ref = extract_text(file, doc_kind_for(path))
    source_path = normalize_source_path(path.relative_to(VAULT_ROOT))  # D41: relativo al VAULT
    chunks = chunk_document(text, source_path, offsets_ref)
    await coco.map(write_chunk, chunks, IdGenerator(), table)


async def build_flow(roots: list[str]) -> _ScanTally:
    table = await lancedb.mount_table_target(LANCE_DB, "chunks", table_schema=...)
    for position, root in enumerate(dedup_roots(roots)):  # D46: solapadas se deduplican
        key = ROOT_KEYS[position]
        if is_file_root(root):
            # Raíz-fichero: entrada propia, NUNCA walk_dir (ValueError si no es dir, _source.py:109).
            await coco.mount(index_file, single_file_entry(root, key), table, key)
            continue
        walker = localfs.walk_dir(
            key,  # ContextKey: base_dir estable (D62), no un Path pelado
            recursive=True,
            path_matcher=PatternFilePathMatcher(
                included_patterns=list(WHITELIST_PATTERNS),
                excluded_patterns=list(EXCLUDED_PATTERNS),
            ),
        )
        async for _, file in walker.items():
            await coco.mount(index_file, file, table, key)
    table.declare_vector_index(column="embedding")
    table.declare_fts_index(column="text")
```

## Detailed Design

### Fuentes (sources)

* **N raíces, declaradas por el usuario:** `index_refresh()` no recibe argumentos; el conjunto sale de `INDEXER_DIR` (env del harness, multi-valor por comas; fallback `00-resources`). Las raíces viven **solo** en el entorno del proceso: no hay `index.roots` en `tepochcalli.toml`, no tocan el wizard, no sobreviven al proceso y el MCP no puede añadirlas ni quitarlas — cambiarlas es editar la variable y reiniciar el MCP (ADR-010 §4.1, D32/D42). La recursión, la raíz-fichero y el dedup se aplican a **ese** conjunto.
* **Validación en el borde MCP, antes de tocar el disco:** cada raíz del conjunto declarado se valida en `paths.py` (existe, es directorio o fichero con extensión soportada, dentro del vault, sin `..`) y un fallo devuelve `VALIDATION_ERROR` con `details.suggestions` (D64, ADR-010 §4.8). Motivo verificado: `localfs.walk_dir` lanza `ValueError("Path is not a directory: …")` (`connectors/localfs/_source.py:109-110`) y el `internal_guard` lo convertiría en un falso «fallo interno» por una carpeta mal escrita.
* **Recursión a cualquier profundidad:** `localfs.walk_dir(..., recursive=True)` con `**/*` ya la ofrece; la multi-raíz no añade límite. El anidamiento dentro de una raíz es libre.
* **Raíz-fichero (D46):** una raíz puede ser un **fichero suelto**. El motor NO lo pasa a `walk_dir` (que exige un directorio) sino que lo entrega como una entrada única, ya validada por el borde (existencia + extensión en la whitelist).
* **Dedup de raíces solapadas (D46):** una raíz dentro de otra —o repetida— se deduplica antes de caminar; sin dedup el mismo fichero contaría dos veces y `scanned == indexed + skipped` mentiría.
* **Whitelist ampliada a 8 (D43):** `md`, `markdown`, `txt`, `pdf`, `docx`, `pptx`, `xlsx`, `xls` en un solo lugar (`WHITELIST_PATTERNS`); `DocKind` espeja el mismo conjunto cerrado. Sin OCR y sin audio/vídeo: el catálogo es dato curado, no la lista de extras del lock (ADR-011).
* **Frontera de los symlinks = el VAULT, no la raíz (D47):** `classify_file` rechaza el link cuyo target **resuelto** sale del vault. Con una raíz ambos límites coincidían; con N, un link de `documentos/` a `materiales/x.pdf` es legítimo (ambos dentro del vault y ambos indexables).
* **Exclusiones globales con poda:** `PatternFilePathMatcher` con `**/.*` + `**/.git/**`. El conector comprueba `is_dir_included` **antes de encolar** el subdirectorio (`_source.py:136-138`): lo excluido no se recorre ⇒ indexar la raíz del vault no baja a `.tepochcalli/venv/` (2,4 GB), `.obsidian/` ni `.trash/`. No hacen falta patrones nuevos (ADR-010 §4.9).
* **F3 (trampa verificada):** `included_patterns=["**/*.md"]` por sí solo **NO excluye directorios-punto** — el globset de Rust hace casar `*` con segmentos iniciales `.` (control: `.oculto/ignorar.md` queda INCLUIDO). La exclusión exige `excluded_patterns=["**/.*"]` explícito; los globs son relativos al root del walk y usan barras normales.
* **F5 (regla nuestra, no del conector):** `walk_dir` no ofrece límite de tamaño ni hook de errores; un symlink roto se omite en silencio y un directorio ilegible también (`except PermissionError: continue`). La regla «> `max_file_bytes` efectivo (default 100 MiB, `[extraction]`) / roto / ilegible → `skipped` con motivo, sin abortar el delta» se implementa en `source.py` con `SkipReason` tipado, y su recuento entra en `scanned` (ADR-010 §4.9: lo que falta es **contar**, no recorrer). El re-chequeo TOCTOU classify→read usa el mismo cap efectivo.
* **`source_path` es relativo al vault**, no a la raíz pedida (§Target, D41): con dos raíces, el relativo a la raíz colisiona.

### Chunking

* `RecursiveSplitter` con separators en orden: heading Markdown (`#`), párrafo (`\n\n`), oración (`.`), palabra.
* **F4 — el splitter mide en BYTES, no en chars** (verificado empírico con `chunk_size=200`: texto CJK cortado a 65 chars / **195 bytes**; español con `ñ` a 167 chars / **195 bytes** — la longitud en bytes sigue a `chunk_size`, la de chars no). Presupuesto reescrito en bytes, decisión de usuario 2026-10-21: **`chunk_size=1536`, `chunk_overlap=192`** — conserva la intención original de ~1024 caracteres de prosa española (1536 bytes con holgura para la expansión UTF-8 de acentos y `ñ`) y el ratio de overlap declarado (192/1536 = 128/1024 = **12,5%**; ~14% de chunks adicionales). El overlap cubre frases cortadas entre chunks sin inflar el índice. Fuente: [ops/text.md](https://cocoindex.io/docs/ops/text.md). **Rangos del loader** `[chunking]` (mismo patrón que `[extraction]`: tipo + rango, warning+default por campo, nunca lanza): `max_chunk_size` ∈ [256, 32768] bytes, `overlap` ∈ [0, 32767] bytes, con guarda de pareja `overlap < max_chunk_size` efectivos — si no se cumple, warning y restauración de AMBOS defaults (1536/192), sin valores intermedios (cifras idénticas en `config.py` y en `tepochcalli.toml.example`).
* Por chunk se derivan metadatos de cita: `source_path` (POSIX **relativo al vault**, D41),
  `heading` (último heading ATX padre; `null` en documentos extraídos), `char_start`/`char_end`
  (offsets en el espacio que declare `offsets_ref`), `doc_kind` (`md|markdown|txt|pdf|docx|pptx|xlsx|xls`)
  y `model` (nombre del embedder, para detección de índice mixto — ADR-006). `offsets_ref`
  (`source|extract`) **no se persiste**: se deriva de `doc_kind` al leer (§Target).
* **F1 — offsets citables exactos:** `Chunk` (`from cocoindex.resources.chunk import Chunk`) es un dataclass congelado con `text: str` y `start`/`end: TextPosition` (`byte_offset`, `char_offset`, `line` 1-based, `column` 1-based). La cita se toma de `chunk.start.char_offset` / `chunk.end.char_offset`, sobre los que se cumple exactamente `text[chunk.start.char_offset : chunk.end.char_offset] == chunk.text` al indexar sobre la salida del extractor de §Ruta de documentos (verificado 51/51 filas sobre md). **`heading` NO es campo de `Chunk`** — se deriva escaneando las líneas previas a `char_start` para el texto plano (en un documento extraído no hay jerarquía que derivar; ver §Ruta de documentos). Fuente: [ops/text.md](https://cocoindex.io/docs/ops/text.md), [common_resources/data_types.md](https://cocoindex.io/docs/common_resources/data_types.md).

### Ruta de documentos (extractor: markitdown)

`markitdown` es el extractor de **todo lo que no es texto plano** (D48/D53); Docling está fuera
del venv y del flow (ADR-011 §4.3). `parse_document` despacha por `doc_kind`:

| `doc_kind` | Extractor | `offsets_ref` | `heading` |
| --- | --- | --- | --- |
| `md` · `markdown` · `txt` | lectura UTF-8 estricta del original | `source` | derivado del propio texto (F1) |
| `pdf` · `docx` · `pptx` · `xlsx` · `xls` | `MarkItDown().convert(Path).markdown` | `extract` | `null` |

* **Texto plano** → `FileLike.read_text()` en UTF-8 estricto (un fichero no-UTF-8 falla aislado y
  cuenta como `skipped`, sin abortar el delta). Los offsets citan el **original**:
  `original[char_start:char_end] == text`.
* **Binarios** → markitdown en proceso. Los offsets citan el **texto extraído**
  (`offsets_ref="extract"`): el binario no es espacio de cita porque no es texto. El slice del
  extracto reproduce `text`; el del binario, no.
* **El PDF pierde la jerarquía de headings (D54).** El extracto markitdown es texto plano ⇒
  `heading` `null` en citas PDF, sin disimularlo con el título (un heading inventado es cita
  falsa): el criterio 5 se apoya en `source_path` + `doc_kind` + offsets y `text` persistido
  hace la cita **reproducible**. Recuperarla exige revertir ADR-011 (225 MB, 2,0 GB RSS pico).
* **El texto extraído se persiste en la fila (`text`)** ⇒ la cita sobrevive a una actualización
  de markitdown: se cita el texto indexado, no el que el extractor produciría hoy.
* **Documentos binarios fuera del Δ de 30 s (D51):** markitdown tarda segundos por documento
  (un `.docx` de 200 págs. no cabe en el presupuesto de 50 md/txt): Δ de **texto** (contrato
  de 30 s) y Δ de **documentos** se publican aparte.
* **Sin OCR:** PDF escaneado ⇒ skip tipado con motivo (el conversor responde `SOURCE_UNREACHABLE`, ADR-009); nunca fila vacía.
* **La extracción es síncrona:** `MarkItDown().convert` va tras `@coco.fn.as_async` (o un hilo), no directo en el event loop (D60).
* **Memoización:** el parse de un documento inmutable no se repite; la firma incluye la **lógica** del parser vía `@coco.fn` (§Semántica incremental, D58).

### Embeddings

* Sin default: `SentenceTransformerEmbedder` con el ID local elegido por el usuario (o LiteLLM para
  API) — ADR-020. El cache vive en `.tepochcalli/models/`.
* **D59 — un solo embedder para write y read.** Ambos usan **la misma** implementación
  (`cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`) por **ruta local**
  `<models>/<slug>@<sha>/` (la op acepta «name **or path**» ⇒ la ruta es el pin, sin inventar
  API): cierra que write (sin `revision` ⇒ «main») y read (`revision=MODEL_REVISION`) indexen
  con ficheros distintos si upstream mueve `main`. Snapshot ausente ⇒ `E_MODEL_INVALID`; **nunca**
  descarga silenciosa de otro modelo.
* **D60 — `as_async` + batching:** los embeddings se calculan con `@coco.fn.as_async` y se agrupan
  en lotes según la op. El event loop del server no se bloquea durante el refresh, y el batching es
  del backend, no código nuestro (no hay saltos a hilo manuales).
* **D61 — sin memo de embeddings por chunk:** ~6 KB/vector ⇒ ~600 MB por 100k chunks para cubrir
  reruns raros, cuando el memo por fichero ya cubre el caso estable. Se re-embebe el chunk cuando
  cambia el fichero; sale más barato que mantener una caché coherente.
* **E1 — `device` explícito (decisión de usuario 2026-10-21):** el flow lee la clave `device` de `[embedding]` en `tepochcalli.toml`, **default `"cpu"`**, y la pasa a `SentenceTransformerEmbedder(..., device=...)`. El GPU local de esta host (GTX 1050, `sm_61`) no tiene kernels en el `torch 2.14.1+cu130` resuelto; el default CPU es coherente con ADR-006 (local-first) y ADR-008 (hardware transparente y sobre-escribible por el usuario).
* **F6 — corrección de doc-drift (source instalada manda sobre la página de docs):** a `cocoindex==1.0.25`, `SentenceTransformerEmbedder.__init__` solo acepta `model_name_or_path`, `device` y `trust_remote_code`; `normalize_embeddings` es parámetro de `embed()` (default `True`), no del constructor — el snippet de la página de docs lanzaría `TypeError`. Fuente: [ops/sentence_transformers.md](https://cocoindex.io/docs/ops/sentence_transformers.md).
* Opcional: `LiteLLMEmbedder` (op de cocoindex, 100+ proveedores) configurable en `.tepochcalli/config/tepochcalli.toml`; el flow lee proveedor/modelo de ahí, nunca hardcodea (spec-embeddings, ADR-011 §4.6).
* Cambio de modelo ⇒ re-index completo: el flow versiona el modelo en los datos; mismatch ⇒ `search` degrada con error tipado (ADR-006 §Consequences).

### Target LanceDB + índices

* Base: `.tepochcalli/db/tepochcalli.lance`, tabla `chunks` (una sola tabla para todas las raíces:
  el ranking híbrido es único — ADR-010 §5, opción D descartada).
* Índice vectorial: ANN sobre 384 dims (IVF_PQ por default en LanceDB; para corpus <200k chunks el brute-force ya cumple <500ms — se configura ANN cuando el bench lo exija).
* Índice FTS: sobre el campo `text` (tokenizador por defecto de LanceDB) para la parte léxica de la búsqueda híbrida; ideal para términos técnicos exactos.
* **`source_path` es relativo al VAULT (D41):** `materiales/a.pdf`, `documentos/a.pdf`,
  `00-resources/nota.md`. Con N raíces, dos raíces distintas pueden contener el mismo relativo;
  guardar el relativo a la raíz colapsaría ambas filas en `a.pdf` y la cita dejaría de localizar
  nada. `normalize_source_path` deja de prefijar `00-resources/`. Es un cambio **breaking** de
  `search` asumido por el dueño: `path_filter` pasa a interpretarse contra el vault.
* **`doc_kind` gana `docx/pptx/xlsx/xls`** como columna de texto (aditivo, sin migración de
  esquema ni enum de base de datos); `DocKind` es el conjunto cerrado compartido con la whitelist.
* **`offsets_ref_for` (D50):** `{md, markdown, txt} → "source"`; el resto (`pdf/docx/pptx/xlsx/xls`)
  → `"extract"`. **No es una columna de la fila**: se deriva de `doc_kind` al leer (en
  `ports.CitedChunk` y en `adapters/lancedb_reader.py`), para que `search` diga siempre contra qué
  se citan los offsets sin persistir un dato redundante.
* Esquema por fila: `{id, source_path, doc_kind, heading, char_start, char_end, text, vector[384], model, indexed_at}`. **Nulabilidad (D13):** `heading` es **nullable** — su valor es `null` cuando el documento no tiene heading padre (`.txt` plano, nota suelta, **cualquier documento extraído**) pero el campo **siempre está presente** (ADR-005: la cita es estructural, no opcional); `source_path`, `char_start`, `char_end` y `doc_kind` son **no nulos**. `offsets_ref` **no está en el esquema**: es derivado en lectura (D50).
* Ejemplo de fila del puerto `ChunkReader` (las 6 claves congeladas, D41 + F1):

```json
{
  "text": "La aridez del altiplano condiciona el calendario agrícola…",
  "source_path": "materiales/1-geografia/clima.pdf",
  "heading": null,
  "char_start": 120,
  "char_end": 1450,
  "score": 0.83
}
```

`offsets_ref` **se deriva en lectura** de `doc_kind` (no es columna; campo **aditivo** junto
a las seis claves, Hyrum): solo el `source_path` vault-relativo localiza el PDF sin ambigüedad entre raíces.

### Semántica incremental Δ (criterio 2)

```mermaid
flowchart LR
    W["index_refresh()"] --> D{"firma de contenido cambio?"}
    D -- no --> S["skipped (memo)"]
    D -- si, nuevo/modificado --> P["parse -> chunk -> embed (solo este doc)"]
    D -- si, borrado --> R["purgar chunks del doc en LanceDB"]
    P --> U["upsert a LanceDB"]
    S --> OK["delta completado"]
    R --> OK
    U --> OK
```

* Disparo: la herramienta MCP `index_refresh()` (no un cron ni un watcher residente del vault; Obsidian-safe) ejecuta un ciclo de actualización de CocoIndex estilo `cocoindex update` sobre el delta acumulado.
* Budget de aceptación: delta de ≤50 archivos pequeños (md/txt) en <30s medidos desde inicio de `index_refresh()` hasta commit en LanceDB. **Los documentos binarios se miden aparte** (D51, §Ruta de documentos): no entran en esa cifra.
* **D58 — `@coco.fn` en los helpers de parseo y cita:** `extract_text`, `chunk_document` y los helpers de cita se decoran con `@coco.fn` (sin `memo=True`). Sin el decorador, un helper es **invisible** al fingerprint: cambiar el parser **no invalida** el memo del fichero y el índice queda obsoleto en silencio. Con el decorador, nuestra lógica entra en la identidad del memo.
* **D62 — identidad de memo por raíz:** cada raíz se materializa como `ContextKey[Path]` con clave **estable**, y todos los `FilePath` de esa raíz se construyen con `base_dir=` esa clave — **nunca** con un `Path` pelado. Verificado en el pin `1.0.25`: `to_file_path` resuelve un `Path` contra el **CWD del proceso** (`connectors/localfs/_common.py:69-75`), de modo que la clave de memo dependería de dónde se lanzó el server. Con la clave explícita, **mover el vault no invalida el índice**.
* **Cada pasada declara el conjunto completo de raíces** —el que fija `INDEXER_DIR`—: el target de CocoIndex reconcilia el estado declarado, así que una pasada que declarara un subconjunto purgaría las filas del resto. Por eso no hay override por llamada: el agente no puede ampliar ni reducir el alcance, y el reporte gana `roots` (aditivo) con `rag_status` publicando `last_refresh_roots`/`available_roots` para que vea qué está indexado en vez de adivinarlo (ADR-010 §4.1).
* Concurrencia: un lockfile de un solo proceso en `.tepochcalli/flow/`; una segunda invocación devuelve `{scanned:0, indexed:0, skipped:0}` con nota `locked` en vez de correr dos escrituras (riesgo asumido en ADR-002 §6).
* **Gate beta.19 (D-GATE2, solo API; sustituye el de 1 llamada de beta.18):** tras el lock y antes del walk, solo provider `litellm`: hasta 3 intentos secuenciales de `embed("test")` cronometrado, cada uno acotado al umbral (`LATENCY_GATE_THRESHOLD_MS = 10_000`); primer intento `<=10000` ⇒ continúa, 3 lentos ⇒ aborto sin tocar el índice (`E_PROVIDER_LATENCY`, spec-mcp-server §Enmienda beta.19). Local/`none`: skip, cero llamadas extra. La cota «cada intento acotado al umbral» queda corregida por §Enmienda beta.20 (bound medido del pin + `wait_for` duro).

### Presupuesto de escala (criterio 6)

| Concepto | Estimación 10k notas + 1k PDFs |
| --- | --- |
| Chunks totales | ~100k (notas ≈6, PDFs ≈40 promedio) |
| Vectores | 100k × 384 × 4B ≈ **154MB** (+ overhead LanceDB ≈300MB total) |
| RAM de búsqueda ANN | <1GB (índice mapeado, sin servidor) |
| Latencia target | <500ms p95 CPU, sin degradación reportada hasta 200k chunks |
| Índices FTS+ANN rebuild | amortizado en refresh incremental |

### Escape hatch de migración de motor

* Todo acoplamiento motor↔vault está en `tepochcalli_flow/`; el contrato `search/index_refresh` (ADR-005) no menciona CocoIndex.
* Opciones documentadas si el motor cambia: LEANN (ADR-001 §revisit; aprovecha `leann_mcp`) o cambio de target (pgvector/Qdrant/ChromaDB/SQLite — todos soportados por CocoIndex, ADR-002).
* Trigger de re-evaluación: API-inestabilidad de CocoIndex entre pineos, o almacenamiento dominante en disco.

## Alternatives Considered

* **Alternative A:** LEANN como motor — *Reason for rejection:* latencia de recomputación en CPU con riesgo >500ms y metadatos de cita delgados (ADR-001).
* **Alternative B:** LightRAG/RAG-Anything — *Reason for rejection:* LLM obligatorio por chunk indexado (viola presupuesto de tokens) + daemon en puerto.
* **Alternative C:** PageIndex — *Reason for rejection:* LLM por consulta y falla de escala multi-documento.
* **Alternative D:** RAG propio con LangChain/LlamaIndex — *Reason for rejection:* BACKLOG.md pide explícitamente incorporar un motor comunitario, no construir uno.
* **Alternative E:** Docling como extractor de PDF (mantener el stack anterior) — *Reason for rejection:*
  cuesta **≈225 MB** (`opencv` 153, `docling_parse` 33, `rapidocr` 32) y **≈2,0 GB de RSS pico** en el
  ciclo Δ (medido en ADR-011 §4.3) para una jerarquía de headings que el criterio 5 **no exige**; y
  deja dos caminos de parseo que producen texto distinto para el mismo fichero.
* **Alternative F:** un índice (tabla LanceDB) por raíz — *Reason for rejection:* multiplica el coste
  de búsqueda (N ANN + N FTS + fusión entre tablas), rompe el ranking único ANN+FTS que sostiene
  <500 ms, y la lista de tablas se vuelve estado que mantener (ADR-010 §5, opción D).

## Trade-offs

* ✅ **Pros:** Incremental real sobre cualquier carpeta del vault, cero LLM, cero puertos, targets intercambiables, flujo declarativo versionado; los ofimáticos entran sin paso de conversión previo.
* ⚠️ **Cons / Risks:** **El PDF pierde la jerarquía de headings** (D54): la cita se apoya en `source_path` + offsets, no en el heading. **Los documentos binarios quedan fuera del Δ de 30 s** (D51): un vault lleno de `.docx` tendrá refreshes lentos y visibles, medidos aparte. **El conjunto de raíces lo declara el usuario** en `INDEXER_DIR`: el agente no puede ampliarlo ni reducirlo por llamada, y cambiar de carpeta exige editar la variable y reiniciar el MCP (si el usuario no la declara, se indexa `00-resources/`). `source_path` vault-relativo es un cambio breaking para `path_filter` y prompts. Dependencias de versiones tempranas de CocoIndex (pinea `pyproject.toml`).
* ⚖️ **Neutral:** Modelo mental de "flujos" para quien mantenga el pipeline; la raíz pasa de constante del producto a dato de configuración del usuario.

## Testing Strategy

* Unit: transformaciones puras (normalizador de ruta **vault-relativo**, `doc_kind_for` con las 8
  extensiones, `offsets_ref_for`, derivación de `heading`) sin red ni modelos.
* Integración — recursión a **2 niveles**: raíces `materiales/` y `documentos/` con
  `materiales/1-geografia/x.pdf` y `documentos/pdf/y.pdf` ⇒ dos filas con
  `source_path == "materiales/1-geografia/x.pdf"` y `"documentos/pdf/y.pdf"`.
* Integración — **raíz-fichero**: con `INDEXER_DIR=notas/suelta.md` se indexa exactamente una
  entrada y el motor no la pasa por `walk_dir`.
* Integración — **dedup de raíces solapadas**: `INDEXER_DIR="00-resources,00-resources/sub"` ⇒
  `scanned == indexed + skipped` y ninguna entrada duplicada; también `"x,x"`.
* Integración — **identidad del reporte**: `scanned == indexed + skipped` en el 100 % de los
  refreshes de la suite (incluye oversized, symlink roto, directorio ilegible).
* Golden-vault: 1 md + 1 PDF + 1 docx. Para el md, `original[char_start:char_end] == text` de la
  fila; para el docx, `doc_kind == "docx"`, `offsets_ref == "extract"` y `heading` derivado del
  escáner sobre el extracto (F3.1: `None` en el docx sin ATX; poblado donde el extracto trae ATX).
* **PDF sin headings, afirmado**: un `.pdf` con títulos visibles produce filas con
  `heading is None` porque su extracto no trae ATX — el test fija el alcance real de D54 (F3.1) en
  vez de ocultarlo: sin ATX en el extracto no hay heading que derivar.
* **Poda**: un `.md` dentro de `.tepochcalli/` y otro en `.obsidian/` no producen filas ni skips al
  indexar la raíz del vault, y el tiempo del pase no escala con el tamaño de esos árboles.
* **Cambio de parser invalida el memo (D58):** editar `parsers.extract_text`, repetir el refresh ⇒
  el fichero se re-indexa (`indexed > 0`).
* **Embedder único (D59):** write y read resuelven **el mismo path** de modelo (`Path.resolve()`).
* Performance: bench del delta de texto <30s (M1) y stress 10k/1k del TRD §metodología; el Δ de
  documentos se publica como medida aparte (D51), no se suma al de texto.

## Security Considerations

* Nunca se invocan LLM externos en el flujo default (ADR-006 local first); si el usuario configura LiteLLM, la clave vive en `config/tepochcalli.toml` (gitignored) o env var (docs/SECURITY.md).
* Archivos fuente se tratan como datos, no como instrucciones: el parse no ejecuta nada del contenido. Los extractores de `pdf/docx/pptx/xlsx/xls` (markitdown y sus dependencias) son decodificadores de entrada no confiable y por eso la **whitelist es dato curado**: cada formato admitido es superficie de ataque declarada (ADR-011 §4.3/§5).
* La frontera de contención sigue siendo el **vault** (D16/D47): ninguna raíz, symlink ni `file:` puede hacer que el índice ingiera material de fuera.

## Rollback / Monitoring

* El índice es derivado: borrar `.tepochcalli/db/` y re-ejecutar la indexación inicial lo reconstruye entero (sin pérdida de datos fuente).
* Métricas por refresh: `scanned/indexed/skipped/elapsed` (contractuales en MCP, spec-mcp-server) + `roots` aditivo con las raíces de la pasada; log de errores por archivo sin abortar el delta. El Δ de texto y el de documentos se reportan como medidas separadas (D51).

## Open Questions

* ¿Umbrales de re-ranking híbrido (peso vector vs FTS) se exponen en `tepochcalli.toml` o quedan fijos en v1? (propuesto: fijos, afinar en Phase 6)
* ¿El Δ de documentos se publica como campo del reporte o solo en el bench? (propuesto: solo bench en v1; el reporte no crece sin necesidad)

## References

* CocoIndex docs — <https://cocoindex.io/docs/>
* markitdown — <https://github.com/microsoft/markitdown>
* LanceDB — <https://lancedb.github.io/lancedb/>
* ADR-001 / ADR-002 / ADR-004 / ADR-006 / ADR-009 / ADR-010 / ADR-011 (docs/adr/)

## Anexo A — Alternativas externas consultadas (2026-10-28)

> Anexo informativo, no normativo — no altera las secciones anteriores ni el status Approved. Origen: análisis externo 2026-10-28. Registra veredictos ya tomados para no repetir la investigación; toda adopción futura exige ADR nuevo (nunca re-editar un ADR Accepted).

### A) opendataloader-pdf — <https://github.com/opendataloader-project/opendataloader-pdf>

* **Qué es + veredicto VIGILAR — no adoptar:** parser PDF→Markdown/JSON/HTML (Java local, orden XY-Cut++, bounding boxes) + modo `hybrid` con backend **literalmente Docling** (`docling-fast`; OCR EasyOCR/Tesseract/RapidOCR vía ese backend, no en local). Desde ADR-011 el PDF ya pasa por markitdown: su ventaja en headings (0.824 vs 0.821) sería real, pero exige **Java 11+ en el host** (viola ADR-003/004: el investigador no instala nada) y un **servidor en el puerto 5002** (viola ADR-002/005), por una jerarquía que el criterio 5 no exige.
* **Trigger/coste:** revisitar si el criterio 5 exige headings en PDFs o se activa OCR v1 (con benchmark replicado); coste = ADR nuevo + cambio de §Ruta de documentos + reindex completo (los offsets F1 cambian) + revalidación de benches M1/M2 y golden-vault.

### B) PixelRAG — <https://github.com/StarTrail-org/PixelRAG>

* **Qué es + veredicto DESCARTAR (vigilar solo la captura visual):** framework de **RAG visual** (PixelRAG, SkyLab — misma org que LEANN): renderiza páginas/PDF a **tiles JPEG** (Chromium headless) y recupera con embedding VLM `Qwen3-VL-2B` (FAISS/Qdrant + FastAPI con puerto). **No produce markdown** y su JPEG no es indexable por CocoIndex + embedder de texto: segundo stack RAG que choca con ADR-001/002, ADR-005 y ADR-006. Gap que destapa: **rendering JS** (markitdown no ejecuta JS) — vía ADR de herramienta focalizada captura→markdown, no PixelRAG.
* **Revisit trigger:** caso de uso "tabla/gráfico que el markdown pierde" o SPA pesada problemática → ADR nuevo de captura puntual.

### C) book-to-skill — <https://github.com/virgiliojr94/book-to-skill>

* **Qué es + veredicto NO INSTALAR:** skill instalable (`~/.agents/skills/`) que destila libros → skill (`SKILL.md` + `chapters/`) con extracción Docling (fuera de nuestro stack desde ADR-011) + síntesis LLM (~$1/libro), filosofía *"extract structure, never raw text"* sin índice vectorial ni citas offset-level. Gate: `obsidian-workspace/.opencode/` congelado hasta Phase 4 (spec-payload-vault); redundante (ya hay skill `markitdown/` y `add_source`); choca con el criterio 5 (síntesis sin citas verificables).
* **Revisit trigger:** si el usuario pide un workflow de "destilación de libros en síntesis reutilizables" → decisión de blueprint en Phase 4, no instalación casual.

### D) Cross-reference — opendraft

`opendraft` (<https://github.com/federicodeponte/opendraft>) se consultó por su workflow (no por motor): sus hallazgos ya viven en specs/spec-payload-vault.md / specs/spec-agent-workflow.md (§Origen de las enmiendas 2026-10-28) y docs/TECH_DEBT.md TD-13…TD-16 — ver esos documentos, no duplicarlos aquí.

## Enmienda 2026-12-07 — materialización del modelo por etapas del wizard (Accepted 2026-12-07)

**Status: Accepted 2026-12-07** (FTR del dueño) — D-014/D-016 (docs/backlog/wizard-etapas-instalacion.md §6/§7),
formalizadas en [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md). Enmienda **mínima**: el
flow no se reescribe; Δ<30 s, Δ de documentos aparte (D51) y benches M1 intactos.

* Las referencias **F5/F7 del wizard** (venv → materialización/`index-meta.json`) quedan
  **re-etiquetadas I4/I5** (spec-installer-wizard §Enmienda 2026-12-07, ADR-023); los **F1–F6
  de esta spec** son hallazgos del spike, no fases: no se re-etiquetan.
* El snapshot se lee de `<MODEL_DIR>/<slug>@<sha>/` (env del harness, default
  `.tepochcalli/models`; spec-mcp-server §Carga de configuración); el literal `MODEL_PATH`
  de §Proposed Solution queda como **el default** de esa ruta.
* `model_store.ensure_local_model` queda como **verificador/materializador de re-entrada**
  (ruta manual, README §Manual RAG setup); el wizard ya no descarga con él: la bajada es el
  subprocess `uvx --from "huggingface_hub==1.33.0" hf download … --local-dir` de I2 (D-016/ADR-023), antes del venv.
* El gate `test-embed` de I5 corre en **modo cache-hit** sobre `MODEL_DIR`: carga el snapshot
  pineado, **no re-descarga** (SHA de 40 hex cacheado ⇒ cero red, `_snapshot_download.py:262-279`).
* `db/index-meta.json` gana el campo `revision`; el matching del mismatch pasa a **nombre + SHA**
  (spec-mcp-server §Enmienda 2026-12-07).

## Enmienda beta.17 — congelamiento de contrato

**Status: nota de decisión 2026-12-14** (informe [beta16](../docs/diagnosis/beta16-field-report.md) §4/§6-F3/§7.5) — **mínima y sin contrato nuevo**: ninguna dependencia de layout se decide sin el bench `just python-bench-pdf-heading --phase report` publicado (fracción con heading + coste); solo con esa cifra se reabre, y una dependencia nueva exigiría ADR contra ADR-011. El «D54 intacta» de esta nota queda sustituido por S9 abajo.

## Enmienda S9 (beta.17) — implementación F3.1/F5.3

**Status: decisión del dueño 2026-12-14** con el bench ya hecho (informe §4: PDF 0/47 chunks con
heading aun levantando D54; docx sintético 3/4 con heading si se levanta). Sin dependencia nueva.

### F3.1 — D54 acotado por formato

* El `heading` se deriva con el `HeadingScanner` real sobre el extracto para **todos** los
  `doc_kind` extraídos (`pdf/docx/pptx/xlsx/xls` además de `md/markdown/txt`): hay heading **solo
  donde el extracto emite ATX** (Office emite `#`); el extracto PDF no trae ninguno (0 medido) ⇒
  `null` honesto. Prohibido inventar headings por heurística de líneas (la muestra numerada eran
  referencias al pie: una cita falsa). `offsets_ref` y la identidad F1 no cambian. Esto sustituye,
  en ese punto, el «D54 intacta» de la nota mínima anterior.

### F5.3 — Memo por contenido con re-sellado de ruta

* La parte cara (extracción + chunking + embed) se memoiza por **contenido** —sha256 en streaming
  del fichero— más la config relevante; la ruta **no** forma parte de la clave de ese núcleo. El
  núcleo devuelve payload **sin ruta** y una capa fina por fichero re-sella la ruta **actual** al
  upsertar (las citas de un fichero renombrado llevan la ruta nueva, jamás la vieja).
* Mismos bytes con otra ruta = hit del núcleo (sin re-parseo ni re-embed; solo re-sellado);
  contenido distinto con la misma ruta reindexa. Coste por pasada: leer cada fichero una vez para
  hashear (streaming), no parsearlo.
* **Reindex único por cambio de clave:** la primera pasada tras actualizar materializa la clave
  nueva (una reindexación completa) y las siguientes ya hitan; no se maquilla. Los hits acotan a
  idénticos bytes+config — un cambio de un byte es un miss nuevo, como manda el contenido.

## Enmienda beta.19 — gate acotado por intento y clasificación del núcleo (D-GATE2/D-FILE2)

**Status: congelamiento documental 2026-12-15** — campo beta.18 ([beta18](../docs/diagnosis/beta18-field-report.md) §3/§4). Sustituye el mecanismo beta.18 de §Semántica incremental Δ; contrato completo en [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.19.

* **Pipeline del gate:** tras el lock y antes del walk, solo `litellm`. La op del gate se construye **una vez por refresh** y se reutiliza en hasta 3 intentos secuenciales de `embed("test")` con `perf_counter` alrededor, sin esperas propias; su `timeout` de construcción = umbral (10000 ms; vencerlo, incl. `DeadlineExceededError`, cuenta como lento y acota los reintentos internos de la op): un intento = una llamada acotada, no una pasada de 600 s. Primer `<=10000` ⇒ continúa; 3 lentos ⇒ `E_PROVIDER_LATENCY` sin tocar índice; fallo no-deadline ⇒ clasificación vigente, nunca `E_PROVIDER_LATENCY`. Sin memo por intento: llamada real (residual declarado si el pin no lo permite). Escritura/lectura: deadline 120 s (adenda D-ATTEMPTS abajo).
* **Núcleo y `ms`:** extracción (markitdown/UTF-8) → chunking → embed → sellado de ruta. `extraction_failed` solo si falla la extracción; **`embed_failed`** si falla el embedder en el núcleo (ya no se disfraza un rate-limit). `files[].ms` = núcleo + sellado (en error, hasta el fallo) y `cause` solo en entradas `error`, del vocabulario `provider_cause_token` (spec-mcp-server §Enmienda beta.19). Sin backoff nuevo ni OCR (sin capa ⇒ `extraction_failed`); `max_inflight_requests` fuera de beta.19.

## Enmienda beta.19 (adenda D-ATTEMPTS) — dónde vive el breaker y el deadline de la op de escritura

**Status: adenda de congelamiento 2026-12-15 (decisión del dueño)** — contrato observable en [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.19 (adenda D-ATTEMPTS); evidencia de campo en [diagnóstico beta.18](../docs/diagnosis/beta18-field-report.md) §8.3. Contracción editorial para mantener <500 líneas: solo se quitaron saltos de línea manuales de §Semántica incremental Δ y de §Enmienda beta.19 anterior (texto íntegro, salvo el deadline corregido); ninguna norma vigente se pierde. El pin (`cocoindex 1.0.25` / `litellm 1.110.4`) no expone tope de intentos ni cancelación cruzada: el deadline de la op es la única cota por llamada (120 s = máx. 8 intentos de capa; detalle en la spec MCP).

* **Deadline de la op de escritura (N1):** el lifespan de escritura construye la op `litellm` con `timeout=EMBED_TIMEOUT_SECONDS` (120, constante existente, sin crear otra); la rama local no recibe `timeout`. La op del gate es otra construcción, con su `timeout` = umbral (10000 ms) intacto; escritura y lectura comparten el valor 120 (la de lectura vive en la capa MCP, N1b).
* **Estado del breaker (por pasada, en memoria):** al inicio de cada pasada de refresh se crean contador de consecutivos, bandera de latcheo y última `cause`; no persiste entre pasadas. Se arma tras pasar el gate (sin red al inicio ⇒ aborto del gate a los 30 s, cero ficheros, breaker ni armado) y aplica a cualquier provider, también a la pasada interna de `add_source` (`latency_gate=False`).
* **Conteo en `_load_core` (N3):** cuando un núcleo (contenido único) termina, `_load_core` registra el resultado **en orden de finalización**: `embed_failed` incrementa los consecutivos y guarda su `cause` como última; un núcleo con éxito los resetea a 0. Al 3.er consecutivo se dispara el breaker y queda **latcheado** para el resto de la pasada: un éxito posterior en vuelo **no** lo rearma (el reset solo limpia consecutivos, nunca el latcheo).
* **Chequeo pre-extracción en el cuerpo del núcleo MISS:** antes de extraer, el cuerpo consulta el estado; si está disparado aborta **sin extracción** lanzando el fallo embed con la última `cause` almacenada, que `_load_core` publica como `embed_failed` con esa `cause` y `ms` ≈ 0 (solo sellado). Los hits de memo no ejecutan el cuerpo (sin chequeo, inmunes) y resellan por el camino habitual.
* **En vuelo y cierre de pasada:** los núcleos ya iniciados **no se cancelan** (sin token cruzado en el pin) y corren hasta su deadline de 120 s en paralelo; sus éxitos quedan indexados sin rearmar el breaker. La pasada cierra con su reporte normal (`scanned/indexed/skipped/elapsed_ms/locked/roots` + `files[]`), sin excepción nueva: los pendientes disparados cuentan en `skipped` como el resto de errores.
* **`cause` (sin cambio de tabla):** `DeadlineExceededError` hereda de `TimeoutError` ⇒ `provider_cause_token` (`config.py:395`) ya clasifica toda muerte por deadline como `timeout` — el 429 original se pierde al cortar — y `rate_limited` solo aparece si emerge el 429 mismo. Un lote embed fallido sigue declarando su fichero `embed_failed` (N2, sin cambio).

## Enmienda beta.20 — batch de embeddings en escritura sobre el batcher interno de la op (FZ-2)

**Status: enmienda beta.20 (T07/FZ-2)** — campo beta.19 ([beta19](../docs/diagnosis/beta19-field-report.md) §B); contracción editorial previa: solo saltos de línea manuales unidos en §Fuentes y §Semántica incremental Δ (texto íntegro, ninguna norma vigente se pierde).

* **Batch en escritura:** `_extract_and_embed` lanza los `embed()` del documento **sin await inmediato** y cosecha los resultados **en el orden de chunks**, sobre el batcher interno de la op pineada. Hecho SP4 medido: en `cocoindex 1.4.0` el batching es interno y fijo (`@coco.fn.as_async(batching=True, max_batch_size=64)` en `ops/litellm.py:530`; el constructor público **no** expone `max_batch_size`) ⇒ el tamaño de lote efectivo es el de la op (**64**) **sin parámetro nuevo** en nuestro código; ante un rechazo del proveedor la op parte el lote (comportamiento ya presente en el pin). La serialización por documento (decisión del dueño) se preserva lanzando en ventanas del tamaño de lote de la op (64): un lote en vuelo por documento.
* **Evidencia SP1 (contexto):** el gateway OpenCode GO de campo acepta lotes de 64 y 128 vía `curl` con UA `httpx` (200, dims 1536); la vía `litellm` batched queda cubierta por `test-engine` con fakes en la implementación, no por más probes en vivo. OpenRouter free queda como caso de cuota por requests/día que el batch reduce ~64×.
* **Invariantes intactos:** chequeo del breaker **antes de la extracción**, digest incremental por chunk **en orden**, `_EmbedPhaseError` ⇒ `embed_failed` con `cause`, `max_inflight=4` entre ficheros **sin cambio**; el camino local también atraviesa `embed_texts` (ventanas sobre su batcher interno) con invariantes de resultado intactos y coste/tokens invariantes (mismo texto embebido).
* **Breaker por lote:** el breaker W=3 cuenta **fallos por lote consecutivo** (un lote fallido = 1 fallo del breaker), no por chunk; los pendientes siguen saliendo `embed_failed` sin trabajo nuevo.
* **Cota del gate corregida:** sustituye la afirmación «un intento = una llamada acotada al umbral» de §Enmienda beta.19 —la cota vigente es el **bound de ejecución medido en el pin (SP2) + `wait_for` duro en el gate**—; la anomalía de campo de 18276 ms, no reproducida en dobles, queda **declarada, no maquillada**.
* **Aceptación:** golden secuencial-vs-batched (orden, digest y payloads idénticos), inputs por request ≤64, concurrencia máxima 1 (serializado) y requests del transporte medidos sobre la op real: el batcher de 1.4.0 corre inline el primer `embed` de cada ventana y agrupa el resto (`[1,63]` por ventana; 150 chunks ⇒ 6 requests `[1,63,1,63,1,21]`; fuente: `BatchingOptions` del pin — inline first call — y test `tests/unit/test_batch_embed_beta20.py`) — corrige la expectativa previa `ceil(n/64)`; objetivo de campo requests ≤~160 con tokens invariantes.
* **Chunking cocoindex 1.4.0 (nota beta.20):** el `RecursiveSplitter` de 1.4.0 hace empezar cada chunk en la línea ATX (doc oficial <https://cocoindex.io/docs/ops/text/>, 2026-12-16); la derivación de `heading` incluye el ATX que abre `char_start` (`HeadingScanner.heading_for_chunk`) y el resto de `heading_before` queda intacto.
* El troceo cambia respecto a 1.0.25 (cortes en headings y solape solo dentro de prosa) ⇒ **reindex completo requerido al actualizar**.
* **Cupos de extracción configurables (`[extraction]`, nota beta.20 + frente de límites):** el pin impone `max_total_chars=2_000_000` glifos por defecto (~1M de salida por doble pasada pdfplumber+pdfminer); el payload construye `PdfLimits(max_input_bytes=max_file_bytes, max_total_chars, max_output_chars)` desde `[extraction]` en `parsers.py` y en los tres sitios de `convert.py` (defaults del motor 104857600 / 20000000 / 10000000 intactos sin TOML; `max_chars_per_page=100000` interno no configurable; rangos y sanitización warning+default en [spec-embeddings](spec-embeddings.md) §Estructura). `ResourceLimitExceeded` se reporta como límite —token cerrado del cupo que ligó y su valor efectivo— en `files[]` y en el conversor, nunca como corrupción; `max_input_bytes` sigue a `max_file_bytes` para que el guard de la librería (128 MiB) no ligue por debajo de un cap subido por el usuario.
