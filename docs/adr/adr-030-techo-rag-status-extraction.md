# ADR-030: Techo de tokens de `rag_status` 220→250 por `config.extraction`

* **Status:** Accepted 2026-12-17 — orden expresa del dueño en el ciclo beta.22 (Fix 3)
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (dueño; decisión); subagente (redacción e implementación)
* **Consulted:** [ADR-025](adr-025-techo-rag-status-220.md) §6/§8 (subir el techo exige ADR
  nuevo) · `ExtractionConfig`/`_resolve_extraction` de
  `flow/tepochcalli_flow/config.py` · medición Paso 0 del 2026-12-17 con el estimador
  real (`budget.estimate_tokens`) y objetos `Problem` reales (sonda temporal eliminada
  tras medir)
* **Informed:** mantenedores de `specs/spec-mcp-server.md` (§Presupuesto, §`rag_status`),
  `tepochcalli_mcp/budget.py`, `tools/rag_status.py` y los gates de tokens
  (unit/integration/e2e)
* **Traceability:** Fix 3 de beta.22 (orden del dueño 2026-12-17: `rag_status()` debe
  devolver la configuración efectiva de `[extraction]`); el pin roto del estado
  diagnóstico se corrige en este frente

## 1. Context and Problem Statement

`rag_status()` publicaba en `config` solo `path`/`model_dir`/`valid`/`problems`/
`unknown_env`: el agente no podía ver qué límites de extracción rigen de verdad en el
vault. El loader ya entrega esos límites sanitizados y efectivos
(`Config.extraction`: defaults 104857600/20000000/10000000; un valor fuera de rango o
de tipo no-`int` cae al default de su campo con warning en log, jamás lanza), así que
publicarlos no exige re-parsear el TOML ni tocar el loader.

El coste del fragmento nuevo se midió antes de fijar nada (Paso 0, estimador real,
los 5 estados canónicos de ADR-025):

| Estado | Base hoy (sin fragmento) | `+ config.extraction` (defaults) | `+ config.extraction` (override) |
| --- | --- | --- | --- |
| sano | 166 | 192 (+26) | 192 (+26) |
| `none` | 177 | 203 (+26) | 203 (+26) |
| mismatch | 189 | 215 (+26) | 215 (+26) |
| 3 raíces | 191 | 217 (+26) | 217 (+26) |
| diagnóstico | 214 | **240 (+26)** | **240 (+26)** |

Override medido: 209715200/30000000/15000000 (9/8/8 dígitos, como los defaults
104857600/20000000/10000000 — por eso el coste es idéntico). Las bases de hoy difieren
de la tabla de ADR-025 (157/167/157/174/205) porque el shape creció después
(`configured_roots` de beta.15 y el `fix_hint` vigente), no porque el estimador cambie.

**El pin del estado diagnóstico estaba roto y medía otra cosa:** el test pasaba `str`
donde el handler espera objetos `Problem` (`diagnostics.py`). El handler hacía
`AttributeError: 'str' object has no attribute 'blocking'` en `tools/rag_status.py`,
la guarda compartida lo traducía a `INTERNAL` (57 tokens) y el assert
`< RAG_STATUS_TOKEN_CEILING` pasaba midiendo el error, no el diagnóstico.
Reproducido en el Paso 0 y corregido en este frente (estado construido con `Problem`
reales: 214 sin fragmento, 240 con él).

Con el fragmento, el diagnóstico corregido mide **240 > 220**: el techo vigente no
cabe, y ADR-025 §6/§8 exige un ADR nuevo para subirlo (este).

## 2. Decision Drivers

* **Orden del dueño:** la configuración efectiva de `[extraction]` debe ser visible en
  `rag_status()` — es lo que el agente necesita para diagnosticar límites sin leer el
  TOML a mano.
* **Valores efectivos, nunca re-parseo:** se publican los enteros de
  `Config.extraction` ya sanitizados por el loader (con sus nombres del TOML); el
  handler no toca el fichero.
* **D7.3 intacta:** la tool sigue siendo barata por diseño; 240 < 250 deja margen 10
  con el shape congelado (6 claves en `config`, siempre presente).
* **Alcance mínimo:** solo el techo de `rag_status` y el campo nuevo; `search` (1600),
  el criterio 4 (≤2000) y el conversor no se tocan. Nada de `[chunking]` en el wire
  (no pedido; costaría ~13 tokens más).

## 3. Considered Options

* **Option A (elegida):** `config.extraction` siempre presente como última clave de
  `config`, techo `<250` solo para `rag_status` con la constante nombrada
  `RAG_STATUS_TOKEN_CEILING` y asserts actualizados (unit/integration/e2e).
* **Option B:** no publicar el fragmento — rechazada: es la orden expresa del dueño y
  el agente perdería la única superficie donde ve los límites efectivos.
* **Option C:** publicar el fragmento solo si `[extraction]` está escrita en el TOML —
  rechazada: oculta los defaults justo donde mandan (vaultes sin la sección) y hace
  el shape condicional sin necesidad (el loader siempre resuelve la sección).

## 4. Decision Outcome

**Chosen option: A**, por orden expresa del dueño en el ciclo beta.22.

`rag_status()` devuelve `config.extraction =
{"max_file_bytes": …, "max_total_chars": …, "max_output_chars": …}` como **última**
clave del bloque `config`, siempre presente, con los enteros efectivos de
`Config.extraction` (post-sanitización; defaults del motor cuando la sección falta o
un campo es inválido). El techo documentado y pineado de `rag_status` pasa de `<220`
a **`<250` tokens** (mismo estimador `budget.estimate_tokens`, sin tocar su fórmula;
240 medidos + margen 10, redondeado a decena). El resto de presupuestos queda intacto:
`search` 1600 (`PAYLOAD_TOKEN_CEILING`), criterio 4 ≤2000, conversor ~200/1600.

`problems[]` **no** cambia: los warnings del loader ante un valor inválido de
`[extraction]` siguen viviendo solo en el log (limitación vigente, declarada en la
spec; no se superficializan en `problems` ni invalidan `config.valid`).

### 4.1 Confirmation

* `RAG_STATUS_TOKEN_CEILING = 250` en `tepochcalli_mcp/budget.py` (única fuente; sin
  literales 250/220 en asserts — todos asertan contra la constante).
* `config.extraction` último y siempre presente en `tools/rag_status.py`, leído de
  `Config.extraction`; sin `[chunking]`.
* Gates en verde: `test_payload_stays_under_250_tokens_in_every_state` (unit, con el
  diagnóstico corregido a `Problem` reales + estados override y beta.17-con-extraction),
  `_assert_tokens_under_ceiling` (integration), asserts del wire (e2e `test_mcp_contract`)
  y `test_rag_status_beta17_budget_under_250_with_all_fields_present`.
* Medidas pineadas (defaults = override): sano 192 · none 203 · mismatch 215 ·
  3 raíces 217 · diagnóstico 240.

## 5. Pros and Cons of the Options

### Option A — techo 250 + campo siempre presente

* ✅ **Pros:** el agente ve los límites efectivos sin leer el TOML; margen 10 medido;
  un solo número con nombre, trazable a esta decisión; pin diagnóstico honesto.
* ⚠️ **Cons:** el peor caso canónico sube de 214 a 240 reales; otro campo futuro
  reabrirá el debate.
* ⚖️ **Neutral:** el techo sigue siendo construcción (no depende del modelo ni de la red).

### Option B — no publicar el fragmento

* ✅ **Pros:** cero cambio de techo.
* ⚠️ **Cons:** incumple la orden del dueño; los límites quedan invisibles en el wire.

### Option C — fragmento condicional a la sección escrita

* ✅ **Pros:** en vaultes sin `[extraction]` el payload no crece.
* ⚠️ **Cons:** el agente no ve los defaults que sí rigen; shape inestable según el TOML.

## 6. Consequences

* ✅ `spec-mcp-server.md` gana la enmienda beta.22 (esta decisión) + puntero en
  §Presupuesto; el texto Accepted anterior no se reescribe.
* ✅ D7.3 («barata por diseño») intacta: 240 < 250 con el shape congelado.
* ⚠️ Limitación vigente declarada: un `[extraction]` inválido se corrige en silencio
  al default del campo y su warning **solo** se ve en el log — `problems[]` y
  `config.valid` no lo reflejan (sin superficializar en este frente).
* ⚠️ Si otro campo futuro acerca el diagnóstico a 250, subir de nuevo exige otro ADR —
  no se mueve el número en código sin decisión (revisit trigger).

## 7. Related Decisions

* [ADR-025](adr-025-techo-rag-status-220.md) (techo 200→220; este ADR lo sustituye en
  el número y añade `config.extraction` — su §6/§8 es la vía de esta subida)
* [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (`MODEL_DIR` canónico, base de
  `config.model_dir`)
* `spec-mcp-server.md` §Presupuesto + §`rag_status` (techo y shape vigentes)
* `spec-embeddings.md`/`spec-rag-engine.md` §Fuentes F5 (sección `[extraction]`: rangos
  y defaults que el loader sanitiza — sin cambio en este frente)

## 8. Compliance and Review

* **Success metrics:** gates de tokens en verde 6 meses sin tocar el número; ningún
  issue de «respuesta citada cara» atribuible a `rag_status`.
* **Next review date:** 2027-06-17
* **Revisit triggers:** un campo aditivo nuevo que mida ≥245 en el estado diagnóstico;
  un cambio de estimador en `budget.py`; la superficialización de los warnings del
  loader en `problems[]` (hoy log-only) si se decide acometerla.
