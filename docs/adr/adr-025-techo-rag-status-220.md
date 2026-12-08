# ADR-025: Techo de tokens de `rag_status` 200→220 por `config.model_dir`

* **Status:** Accepted 2026-12-08 — decisión del dueño concedida el 2026-12-08
* **Date:** 2026-12-08
* **Decision Makers:** Fisherk2 (dueño; decisión); subagente (redacción e implementación S1)
* **Consulted:** [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (MODEL_DIR canónico) ·
  `tasks/plan.md` §S1 + `tasks/todo.md` S1.1–S1.4 · medidas por estado 2026-12-08
  (sonda temporal eliminada tras medir)
* **Informed:** mantenedores de `specs/spec-mcp-server.md` (§Presupuesto, Enmienda 2026-12-07),
  `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/budget.py` y los gates de tokens
  (unit/integration/e2e)
* **Traceability:** [docs/BACKLOG.md](../BACKLOG.md) §8 (fila 2026-12-08) · decisión del dueño
  2026-12-08 (techo 220 + forma relativa corta, STOP previo con números)

## 1. Context and Problem Statement

La Enmienda 2026-12-07 de `spec-mcp-server.md` (§Presupuesto, §Criterios) fijó dos cosas en
tensión: publicar `MODEL_DIR` en el contrato y mantener `rag_status` <200 tokens por
construcción. S1 implementó la publicación como `config.model_dir` en forma relativa corta
(`.tepochcalli/models`, 20 chars) y la medición por estado dio **205 tokens en el estado
diagnóstico** (sano 157 · `none` 167 · mismatch 157 · 3 raíces 174 · diagnóstico 205), frente
al baseline pre-S1 ≈195–196. El assert es estricto (`< 200`): ni siquiera `null` cabría
(19 chars ⇒ 200). Con path absoluto eran 206; el relativo ahorra 1 token y, sobre todo, deja
el coste **independiente del vault** (los tmp de CI miden ~60 chars: en absoluto empujarían
también el estado sano de integration).

## 2. Decision Drivers

* **No falsear el contrato:** ni techo maquillado por test ni valor recortado a ciegas — la
  opción «clave de 1 letra con null» cabe pero no es «el valor resuelto».
* **D7.3 intacta:** la tool sigue siendo barata por diseño; 205 < 220 deja margen 15 con el
  shape congelado (5 claves en `config`, tope 3 en listas).
* **Alcance mínimo:** solo el techo de `rag_status`; el techo 1600 de `search`, el criterio 4
  (≤2000/consulta) y el presupuesto del conversor no se tocan.

## 3. Considered Options

* **Option A (elegida):** techo `<220` solo para `rag_status`, con constante nombrada
  `RAG_STATUS_TOKEN_CEILING` en `budget.py` y asserts actualizados (unit/integration/e2e).
* **Option B:** quitar `model_dir` del payload — rechazada: S1 y ADR-023 §4.3 exigen
  publicar el destino canónico donde el agente lo ve sin indexar.
* **Option C:** publicar vacío/`null` condicional — rechazada: oculta el valor justo en el
  caso que lo necesita (override fuera de `.tepochcalli/`) y el test lo probaría en vacío.

## 4. Decision Outcome

**Chosen option: A**, por decisión del dueño 2026-12-08.

El techo documentado y pineado de `rag_status` pasa de `<200` a **`<220` tokens** (mismo
estimador `budget.estimate_tokens`, sin tocar su fórmula). El resto de presupuestos queda
intacto: `search` 1600 (`PAYLOAD_TOKEN_CEILING`), criterio 4 ≤2000, conversor ~200/1600.

### 4.1 Confirmation

* `RAG_STATUS_TOKEN_CEILING = 220` en `tepochcalli_mcp/budget.py` (única fuente; sin
  literales 220/200 en asserts).
* Gates en verde: `test_payload_stays_under_220_tokens_in_every_state` (unit),
  `_assert_tokens_under_ceiling` (integration, 4 estados), 2 asserts del wire
  (e2e `test_mcp_contract`).
* Medidas pineadas: sano 157 · none 167 · mismatch 157 · 3 raíces 174 · diagnóstico 205.

## 5. Pros and Cons of the Options

### Option A — techo 220

* ✅ **Pros:** desbloquea S1 sin recortar información; margen 15 medido; un solo número
  con nombre, trazable a esta decisión.
* ⚠️ **Cons:** el peor caso sube de 196 a 205 reales; otro campo futuro reabrirá el debate.
* ⚖️ **Neutral:** el techo sigue siendo construcción (no depende del modelo ni de la red).

### Option B — quitar el campo

* ✅ **Pros:** cero cambio de techo.
* ⚠️ **Cons:** incumple S1/ADR-023 §4.3 (el agente no ve el destino sin indexar).

### Option C — valor condicional vacío

* ✅ **Pros:** cabe en 200.
* ⚠️ **Cons:** falsea el contrato: el gate pasaría en vacío y producción pagaría igual.

## 6. Consequences

* ✅ `spec-mcp-server.md` gana `## Enmienda 2026-12-08 (Accepted)` + puntero en §Presupuesto;
  el texto Accepted anterior no se reescribe.
* ✅ D7.3 («barata por diseño») intacta: 205 < 220 con el shape congelado.
* ⚠️ Si otro campo futuro acerca el diagnóstico a 220, subir de nuevo exige otro ADR — no
  se mueve el número en código sin decisión (revisit trigger).

## 7. Related Decisions

* [ADR-023](adr-023-instalacion-por-etapas.md) §4.3 (MODEL_DIR canónico, base del campo)
* `spec-mcp-server.md` §Presupuesto + Enmienda 2026-12-07 (techo <200 y «sin `model_dir`»,
  reemplazados por la Enmienda 2026-12-08 de este ADR)
* [docs/BACKLOG.md](../BACKLOG.md) §8, fila 2026-12-08

## 8. Compliance and Review

* **Success metrics:** gates de tokens en verde 6 meses sin tocar el número; ningún issue
  de «respuesta citada cara» atribuible a `rag_status`.
* **Next review date:** 2027-06-08
* **Revisit triggers:** un campo aditivo nuevo que mida ≥215 en el estado diagnóstico; un
  cambio de estimador en `budget.py`.
