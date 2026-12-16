# Diagnosis: campo 0.1.0-beta.18 — el gate aborta con 32265 ms y el reintento tarda 28 min disfrazando la causa

**Issue:** sesión de campo del dueño (sin issue en GitHub)
**Date:** 2026-12-15
**Severity:** media — sin pérdida de datos (el índice queda intacto y el reintento
indexa), pero una indexación viable se aborta por un pico transitorio y los fallos
del proveedor se reportan como si fueran PDFs corruptos
**Status:** contrato `0.1.0-beta.19` implementado y verificado en local
(D-GATE2/D-FILE2; §8) — listo para commits + bump/publicación PyPI-only beta.19.
**Adenda post-cierre 2026-12-15 (§8.3):** evidencia de logs recibida y decisión
D-ATTEMPTS congelada e implementada y verificada en local (§8.3(c));
beta.19 commiteada en local **sin publicar** (pausa explícita del dueño);
quedan por ordenar los commits del delta corrector, el bump y la publicación.
**Versión:** campo sobre `0.1.0-beta.18` · contrato beta.19 · rama `release/v0.1.0` @ `01e6a19`
**Alcance:** informe de campo del dueño sobre beta.18 + diagnóstico de causa raíz
verificado en el código pineado. Implementación beta.19 y verificación real en §8.

---

## 0. Método, evidencia y límites

Evidencia de este diagnóstico, sin ejecución nueva:

- Informe de campo beta.18 del dueño (2026-12-15), transcrito en §1: probe
  inicial del modelo API, dos `index_refresh()` y `rag_status` antes/después.
- Diagnóstico de causa raíz **ya verificado** en el código pineado
  (`cocoindex 1.0.25`, venv del payload y wizard), citado por fichero:línea en
  §3/§4. Esta fase no lo re-deriva: lo usa como fuente y lo ordena en R1/R2.
- Specs vigentes al congelar: `spec-mcp-server` §Enmienda beta.18 (D-GATE de
  1 llamada) y `spec-rag-engine` §Semántica incremental Δ (nota beta.18).

Límites declarados:

- El reparto exacto de los ~28 min del segundo refresh **no es determinable
  desde código** (§4): hay tres sumideros posibles y ningún desglose por tramos
  en la evidencia de campo. La evidencia de log que lo cerraría se pide en §6.
- Los 32265 ms del gate son indistinguibles entre reintentos con backoff y una
  única respuesta lenta (§3): el loop pineado no loguea intentos.
- Queda una hipótesis menor abierta (memo de `embed("test")` fuera del
  `Environment`, §3): no se afirma ni se descarta sin verificar el pin, y
  D-GATE2 la convierte en requisito/residual declarado.

Etiquetas: **CONFIRMADO** (medido en campo o verificado en código) ·
**SOSPECHA DEL DUEÑO** (no verificada) · **DECISIÓN** (congelada para beta.19,
no se re-litiga).

---

## 1. Tabla R1–R2: observación → etiqueta → lectura

### R1 — El gate aborta un refresh que el probe midió sano

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Probe inicial del modelo API (OpenRouter, `nvidia/nemotron-3.5-embed-8b:free`, 4096 dims): `last_probe_latency_ms = 344` | CONFIRMADO | El modelo responde en 344 ms por la medición del wizard |
| 1.er `index_refresh()`: abortado por `E_PROVIDER_LATENCY` (`latency_ms=32265`, `threshold_ms=10000`, `cause=latency_gate`), sin indexar nada; `rag_status` pre/post sano | CONFIRMADO | El gate beta.18 (1 llamada) aborta sin tocar el índice; la instalación no está degradada |
| La medición del gate (32265 ms) no es comparable a la del probe (344 ms) | CONFIRMADO (§3) | Son dos timers sobre llamadas distintas: dentro del primero van los reintentos internos de la op pineada |

### R2 — El reintento tarda ~28 min y etiqueta mal 4 de 5 ficheros

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| 2.º `index_refresh()`: éxito tras `elapsed_ms=1,706,700` (~28 min), `scanned=5, indexed=1, skipped=4` | CONFIRMADO | La pasada completa con APIs lentas/saturadas |
| `files[]`: `00-resources/16-pages.pdf` indexado (`ms=298`); 4 PDFs grandes (335/444/952/1313 págs.) en `error/extraction_failed` con `ms=0` | CONFIRMADO | El único indexado es el PDF pequeño; los 4 grandes salen como fallo de extracción |
| «Los 4 fallos son el límite de requests del proveedor gratuito» | SOSPECHA DEL DUEÑO | Plausible (§4), pero `extraction_failed` no distingue causa: sin el tipo real del log (§6) no se puede confirmar |

Corrección beta.19: D-GATE2 (§5) para R1 — hasta 3 intentos acotados al umbral,
misma medición que el probe del wizard; D-FILE2 (§5) para R2 — `embed_failed` +
`cause` para que un fallo del proveedor no se disfrace de extracción.

---

## 2. Campo en una tabla

| Medida | Valor de campo (beta.18) |
| --- | --- |
| Probe wizard (OpenRouter `:free`, 4096 dims) | `last_probe_latency_ms = 344` |
| Gate 1.er intento | `E_PROVIDER_LATENCY`, `latency_ms=32265 > threshold_ms=10000`, 0 indexados, `rag_status` sano pre/post |
| 2.º `index_refresh()` | `elapsed_ms=1,706,700` (~28 min), `scanned=5, indexed=1, skipped=4` |
| `16-pages.pdf` | indexado, `ms=298` |
| 4 PDFs grandes (335/444/952/1313 págs.) | `error/extraction_failed`, `ms=0` en los cuatro |

---

## 3. Diagnóstico verificado — R1: el timer del gate y el del probe miden cosas distintas

**CONFIRMADO en código.** La medición del gate **no es comparable** a la del
probe del wizard:

- El timer del gate (`flow/tepochcalli_flow/app.py:235-245`) envuelve solo
  `await op.embed("test")`, pero dentro van los **reintentos internos con
  backoff de la op pineada** (`cocoindex 1.0.25`, `litellm.py:214-236` del venv:
  408/409/425/429/5xx/transporte, backoff 1→30 s, **sin cap de intentos**,
  deadline por defecto 600 s no sobreescrito en `app.py:203-208`). Una cola
  `:free` con 429s transforma «una llamada lenta» en «1+2+4+8+16 s de esperas +
  las respuestas».
- El probe del wizard con base es **un POST ureq sin reintentos**, timeout
  global 30 s (`embedder_probe.rs:63-90`, `http.rs:233-243`); sin base,
  subprocess con timer tras imports y
  `litellm.embedding(timeout=120)` (`flow/tepochcalli_flow/__main__.py:451-476`).
  Ambos timers **excluyen construcción/imports**.
- El gate construye una **instancia desechable por refresh** (`app.py:238`),
  distinta de la de escritura (`app.py:347`) y de la de lectura
  (`mcp/tepochcalli_mcp/embedder.py:241`): su primer uso paga
  cliente/DNS/TLS **dentro** del timer.
- Los 32265 ms son **indistinguibles** entre «varios 429 con backoff
  (1+2+4+8+16 = 31 s)» y «una respuesta lenta en cola `:free`»: el loop
  pineado no loguea intentos, así que ni el log actual puede separarlos.
- Hipótesis menor abierta: posible hit de memo de `embed("test")` fuera del
  `Environment` de CocoIndex. Si ocurriera, el gate mediría una caché, no al
  proveedor — en dirección contraria a observar 32 s, pero debe quedar
  excluido por diseño (D-GATE2 §5 del plan).

Conclusión R1: beta.18 comparó contra el umbral de 10000 ms una medición que
incluye reintentos sin cap y puesta en frío. El umbral no era el problema:
lo era **qué** se cronometraba.

---

## 4. Diagnóstico verificado — R2: `extraction_failed` es el cajón donde cae el embedder

**CONFIRMADO en código.** Un fallo del proveedor (429/timeout/5xx agotados, o
un error duro) termina como `error/extraction_failed`, y el `ms` reportado no
mide el trabajo que dice medir:

- El núcleo **no tiene try en el embed** (`flow/.../app_chunks.py:177`) y
  `_load_core` **colapsa toda excepción del núcleo al mismo token**
  (`app.py:428-439`); el tipo real de la excepción solo vive en una línea
  WARNING del log. Por eso el síntoma visible es «PDF corrupto» aunque la
  causa sea un rate-limit — exactamente la sospecha del dueño en R2, que el
  reporte actual no puede confirmar ni refutar.
- `ms=0`/`ms=298` miden **solo el sellado** (`app_chunks.py:300-333`, con
  `started` en `:306`), nunca extracción ni embed — contra lo que promete el
  docstring de `models.py:115-127`. Un error de núcleo que tardó minutos en
  agotar reintentos se publica como `ms=0`.
- Los ~28 min se reparten entre tres sumideros, **sin reparto determinable
  desde código**: reintentos por batch (deadline 600 s/batch de la op),
  embeds secuenciales por chunk (`app_chunks.py:176-177`) y extracción
  markitdown en proceso sin timeout ni streaming (tope único de 100 MiB en
  `source.py:72`; `parsers.py:171-182`).
- Un PDF sin capa de texto produce `ExtractionError` honesto (nunca 0 chunks
  indexados en silencio): ese caso sí es `extraction_failed` y el diseño
  beta.19 lo conserva.
- Los fallos **no se memoizan**: cada pasada reintenta el núcleo entero, así
  que un proveedor saturado se paga entero en cada refresh.

Conclusión R2: el vocabulario `files[]` de beta.17 tiene un solo token de
error de núcleo y lo usa para dos causas opuestas (extracción vs embedder);
y su `ms` mide el sellado, no el núcleo. La sospecha del dueño (límite del
tier gratuito) es compatible con el código, pero la evidencia que la cierra
es el tipo de excepción en el log (§6), no el token público.

---

## 5. Plan beta.19 (decisiones cerradas)

Congelado en [spec-mcp-server](../../specs/spec-mcp-server.md) §Enmienda
beta.19 (contrato) y [spec-rag-engine](../../specs/spec-rag-engine.md)
§Enmienda beta.19 (pipeline/núcleo). El probe del wizard **no cambia**
(`spec-installer-wizard` intacta).

| # | Decisión | Cambia respecto de beta.18 | Aceptación (resumen) |
| --- | --- | --- | --- |
| D-GATE2 | Gate de latencia acotado por intento, solo `litellm` y solo en `index_refresh` (tras lock; `add_source` sigue `latency_gate=False`): la op del gate se construye **una vez por refresh** y se reutiliza en hasta **3 intentos** secuenciales de la medición del probe del wizard (texto `test`, `embed("test")` con `perf_counter` alrededor, sin esperas propias); el `timeout` de construcción del gate = umbral (10000 ms), así que vencerlo —incluido `DeadlineExceededError`— cuenta como intento lento y acota los reintentos internos de la op (un intento = una llamada acotada, no una pasada de 600 s). Corte al primer `<=10000`; aborto solo si los 3 superan, con `E_PROVIDER_LATENCY` y `details` aditivo `{attempts_ms, attempts: 3}` (+ `latency_ms` del último intento). Fallo no-deadline ⇒ clasificación vigente, nunca `E_PROVIDER_LATENCY`. Sin memo por intento (llamada real; residual declarado si el pin no lo permite). Log por intento solo números. Escritura/lectura conservan su deadline por defecto | De «1 llamada que envuelve reintentos sin cap» a «3 intentos acotados al umbral, misma op reutilizada» | 3 lentos ⇒ aborto sin tocar índice/`last_refresh`; un intento `<=10000` (aunque sea el 3.º) ⇒ continúa; local/`none` ⇒ 0 extra; coste declarado: hasta 3 probes antes de abortar |
| D-FILE2 | Reporting por fichero: `extraction_failed` **solo** para fallos de extracción (markitdown corrupto/sin capa, UTF-8, `OSError` de lectura, TOCTOU de hash); token estable nuevo **`embed_failed`** para fallos del embedder en el núcleo (429/timeout/5xx/auth…, conversión de vectores). Campo aditivo `cause`: siempre en entradas `error` (`null` si no clasifica), ausente si no-error; vocabulario cerrado = `provider_cause_token` real del flow (`config.py:376-399`: `auth`, `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`). `ms` = extracción+chunking+embed (núcleo) + sellado; en error, hasta el fallo (sin `ms=0` espurio salvo <1 ms real) | De un token para todo el núcleo y un `ms` de solo-sellado a clasificación extracción/embed con causa y tiempo del núcleo | Fallo de proveedor ⇒ `embed_failed` + `cause` (p. ej. `rate_limited`); PDF sin capa ⇒ `extraction_failed` honesto; sin backoff nuevo de pasada ni OCR; `max_inflight_requests` fuera de beta.19 |

---

## 6. Evidencia de campo pendiente (para cerrar el caso concreto)

Para confirmar la sospecha R2 en **esta** sesión de campo hacen falta, del log
`.tepochcalli/logs/tepochcalli-rag.log`, **solo los tipos** — sin detalle de
mensajes ni claves (redactar cualquier texto libre antes de compartir):

1. Las líneas `Descartado <ruta>: extraction_failed — <Tipo>` de los 4 PDFs
   grandes (335/444/952/1313 págs.): el `<Tipo>` es la excepción real que hoy
   solo se ve en el WARNING (§4). Si son tipos de rate-limit/timeout/red ⇒
   eran fallos del embedder (la sospecha del dueño queda confirmada y
   D-FILE2 los habría publicado como `embed_failed`); si son
   `ExtractionError` ⇒ extracción honesta y el problema es otro.
2. Las líneas `extrayendo` / `extraído en <n> ms` por PDF: separan cuánto de
   los ~28 min fue extracción markitdown frente a embeds/reintentos.
3. La línea del gate del 1.er intento (veredicto con intentos tras beta.19;
   en beta.18, la línea de aborto): ancla el `latency_ms=32265` a su log.

Sin esas líneas, §4 se sostiene por lectura de código pero el caso concreto
del dueño queda **abierto**: no se afirma la causa de los 4 fallos ni el
reparto de los 28 min.

---

## 7. Riesgos y trade-offs declarados

- **Hasta 3 probes antes de abortar** (vs 1 en beta.18): un proveedor
  saturado paga las tres llamadas; a cambio, un único pico transitorio ya no
  aborta una indexación viable. Un refresh sin cambios sigue pagando el gate
  (trade-off beta.18 intacto, no se pre-walkea para evitarlo).
- **Memo residual posible:** si en `cocoindex 1.0.25` no se puede impedir
  limpiamente que un intento se sirva de memoización fuera del `Environment`,
  D-GATE2 exige declararlo residual en el diagnóstico de verificación (§8),
  no maquillarlo como llamada real.
- **Sin backoff nuevo ni concurrencia nueva en beta.19:** el backoff de la op
  pineada ya existe (acotado por deadline por batch) y
  `max_inflight_requests`/concurrencia contra el proveedor queda fuera
  (spec separada si procede). Un tier gratuito saturado seguirá siendo lento;
  beta.19 solo deja de abortarlo por un pico y de llamarlo «PDF corrupto».
- **Sin OCR:** un PDF sin capa de texto sigue `extraction_failed` honesto.
- **`search` sigue sin gate** (alcance beta.18 intacto): una query con
  proveedor lento tarda lo que tarde el proveedor.

---

## 8. Cierre beta.19 — verificación real (2026-12-15)

**Status del hotfix:** implementado y verificado en local con las cifras de
esta sección, tal cual se ejecutaron (sin redondear en silencio); commits,
bump `0.1.0-beta.19` y publicación PyPI-only pendientes de orden — esta
sección no publica nada.

### 8.1 Tabla de verificación por frente

| Frente / suite | Resultado real | Qué aserta respecto de D-GATE2 / D-FILE2 |
| --- | --- | --- |
| Freeze documental | `just md-lint` **0 issues en 90 ficheros** (se mantiene 0 tras este cierre) | Contratos D-GATE2/D-FILE2 congelados en specs y vocabulario `provider_cause_token` citado exacto |
| Python gate | `just python-test-file latency_gate` **16 passed (58,26 s)** —incluye el endurecimiento del Info de seguridad: marcador plantado en la excepción deadline y ausencia en payload/str y `caplog`— | D-GATE2: hasta 3 intentos acotados al umbral (timeout de construcción del gate = umbral de 10000 ms), op construida una vez por refresh y reutilizada; corte al primer intento `<=10000`; 3 lentos ⇒ `E_PROVIDER_LATENCY` con `attempts_ms`/`attempts: 3`; fallo no-deadline ⇒ clasificación vigente, jamás `E_PROVIDER_LATENCY`; `locked:true` ⇒ 0 llamadas; local/`none` ⇒ 0 extra; log por intento solo números; `add_source` exento (`latency_gate=False`) |
| Python files/`ms` | `just python-test-file refresh_files` **5 passed (73 s)**; engine real en subproceso: 429 ⇒ `embed_failed`/`cause="rate_limited"`/`ms≥50`, corrupto ⇒ `extraction_failed`, docx indexado con `ms` de núcleo | D-FILE2: fallo del embedder ⇒ `embed_failed` + `cause` del vocabulario cerrado; fallo de extracción ⇒ `extraction_failed` honesto; `ms` = núcleo hasta el fallo + sellado (sin `ms=0` espurio); sin `cause` en entradas no-error del wire |
| Python calidad | `just quality` verde: ruff limpio, fmt-check **328 ficheros**, mypy strict **44 ficheros**, **904 unit passed (134 s)**, rust-lint incluido sin cambios Rust | Sin regresión de contratos ni de tipos en flow/MCP tras cablear el gate de 3 intentos y el reporting `files[]` |
| Engine | `just test-engine` **85 por composición**: 1.ª corrida 83 passed / 2 failed (990,74 s pytest; 999 s receta), ambos fallos de shape intencional beta.19 (`"cause": None`; `ms` real 14 en `extraction_failed`; el skip `broken_symlink` mantiene `ms=0` porque nace en el shadow walk, `app.py:620`, fuera de núcleo/sellado); ajuste solo en `tests/integration/test_documents.py` y re-corrida focalizada de esos 2 tests: **2 passed (132,50 s)** | Shapes de `index_refresh`/`files[]` en la capa flow tras el lock y antes de caminar ningún fichero; headings PDF siguen `null` sin cambio; escritura/lectura conservan su deadline por defecto |
| MCP tools | `just test-mcp-tools` **82 passed** (pytest 1586,32 s; receta 1595 s), sin ediciones | Cableado MCP del gate de 3 intentos y de `files[]` (`embed_failed` + `cause` + `ms` de núcleo); `search`/conversión sin gate y sin cambio |
| Seguridad (diff beta.19) | **GO** — 0 Critical, 0 High, 0 Medium, 0 Low nuevos; 2 Info: (1) test del marcador tautológico en el camino de intentos ⇒ cerrado ANTES de publicar (marcador plantado en la excepción deadline + ausencia en payload/str y `caplog`); (2) este §8 pendiente ⇒ se cierra con esta tarea | El camino de intentos del gate no filtra texto del proveedor al wire ni al log vía excepción, y su test lo aserta con marcador plantado (no tautológico) |
| Memo del gate (pin cocoindex 1.0.25) | Verificado en el pin: `embed("test")` fuera del `Environment` no puede servirse de memo (`function.py`: `parent_ctx is not None` requerido) ⇒ **sin residual por esa vía** | D-GATE2 medido: cada intento del gate es una llamada real al proveedor, no una caché (§3, hipótesis menor cerrada) |
| Barrido final sobre el árbol completo | `just test-mcp-wire` **33 passed** (433,53 s pytest; 434 s receta —bajo el límite informativo TD-38 de 600 s en esta corrida, sin afirmar regresión ni mejora: la variabilidad entre corridas es conocida—) · `just test-acceptance` **10 passed (2,23 s)** · `just bench-smoke` **PASS, Δ 2566 ms < 10000 ms** (cold 34789 ms, scanned=50/indexed=50, n=1 sin percentil; JSON `bench-run-20261216T020116Z.json`) · `just md-lint` **0 issues / 90 ficheros** | Shapes del wire (incluida la fila `E_PROVIDER_LATENCY` con `attempts_ms`/`attempts`), aceptación golden y benchmark de delta en verde sobre el árbol ya corregido |
| Campo (reintento del dueño) | **No ejecutado en esta verificación** — sigue dependiendo de la evidencia de §6 | Con proveedor `:free` saturado: un pico transitorio ya no aborta si un intento entra en umbral; los fallos de proveedor se publican como `embed_failed` con su `cause` (asertado en subproceso con engine real, no en el vault de campo) |

### 8.2 Residuales declarados (sin maquillar)

- **Causa concreta de los 4 `extraction_failed` y reparto de los ~28 min
  indeterminables** sin las líneas de log de §6 (tipos de excepción y tramos
  `extrayendo`/`extraído`): la petición al dueño sigue abierta; §4 se sostiene
  por lectura de código, pero el caso concreto de campo no queda cerrado.
  **[Enmienda post-cierre 2026-12-15]** — cerrado por los logs del campo
  recibidos tras este cierre: ver §8.3 (los 4 PDFs sí se extrajeron; causa =
  cuota gratuita diaria agotada, reintentada hasta el deadline por lote). El
  texto anterior queda intacto como histórico; no se reescribe en silencio.
- **Patrón gemelo `api_cut` en la ruta de lectura intacto** (`embedder.py`):
  transporta aún `str(exc)` scrubeado fuera del camino del gate; es el mismo
  patrón que el corrector de seguridad cerró en el camino de intentos y queda
  como candidato a corrector análogo, **fuera de beta.19**.
- **WARNING local con scrub por coincidencia exacta** (log con permisos `0600`,
  nunca el wire): residual preexistente del camino de núcleo, sin cambio en
  beta.19.
- **`latency_ms` de un intento cortado por deadline es una cota temporal
  ≈ umbral por diseño**: el timeout de construcción del gate (= umbral) acota
  el intento, así que la magnitud original `>10000 ms` no se conserva en el
  valor reportado.
- **`ms=0` legítimo solo en skips del shadow walk** (p. ej. `broken_symlink`,
  que nace en `app.py:620`, fuera de núcleo/sellado); en el resto de errores
  `ms` mide el núcleo hasta el fallo.
- **A nivel flow (`asdict`) las entradas no-error también llevan
  `cause: None`**: el wire lo filtra —solo las entradas `error` lo exponen—,
  pero el dict interno no distingue «ausente» de «null».
- **`test-engine` verde por composición** (83 passed intactos + 2 focalizados
  tras el ajuste de shape en `test_documents.py`), no re-corrida entera tras
  ese ajuste: la suite completa no se re-ejecutó sobre el árbol final.
- **Tiempos de `test-engine` (999 s) y `test-mcp-tools` (1595 s) sobre el
  límite informativo TD-38** (600 s), sin fallo; y `test-mcp-wire` bajo ese
  límite en esta corrida (434 s) **sin afirmar mejora**: la variabilidad entre
  corridas es conocida.
- **`bench-smoke` con n=1 no sustituye al p95**: PASS de delta con una sola
  muestra (Δ 2566 ms, JSON `bench-run-20261216T020116Z.json`), sin percentil.
- **Headings PDF:** siguen `null` sin cambio (el PDF de markitdown no trae
  ATX; sin heurística nueva en beta.19).
- **Trade-off D-GATE2:** un refresh sin cambios con provider API paga
  igualmente hasta 3 llamadas probe en el peor caso (1 en beta.18).

### 8.3 Adenda post-cierre — evidencia de logs de campo y decisión D-ATTEMPTS (2026-12-15)

Tras el cierre de §8 llegaron los logs de campo del dueño que §6 pedía: cierran
el caso concreto (R2/§4) y motivan una adenda de política de intentos —
**D-ATTEMPTS**, aprobada por el dueño y congelada en
[spec-mcp-server](../../specs/spec-mcp-server.md) §Enmienda beta.19 (adenda
D-ATTEMPTS) y [spec-rag-engine](../../specs/spec-rag-engine.md) §Enmienda
beta.19 (adenda D-ATTEMPTS). beta.19 está commiteada en local **sin publicar**
(pausa explícita del dueño; rama `release/v0.1.0`): esta adenda se corrige en
beta.19 **antes** de publicar.

#### (a) Evidencia de logs y conclusión cerrada

Refresh fallido de `elapsed_ms=1,706,700` (~28 min; el mismo de §2):

| PDF | Extracción según log (`extrayendo`/`extraído`) | Resultado en la pasada |
| --- | --- | --- |
| 335 págs. | 230348 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 444 págs. | 427030 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 952 págs. | 422341 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 1313 págs. | 489916 ms | `Descartado … extraction_failed — DeadlineExceededError` |
| 16 págs. | 21327 ms | único indexado |

- Los 4 PDFs grandes **sí se extrajeron** (tiempos de la tabla) y fallaron
  después, en el embed: primero 429 `free-models-per-min` (límite 20/min,
  `remaining=0`) y después 429 `free-models-per-day` (límite 50/día,
  `remaining=0`; el propio error ofrece como remedy el reset diario o añadir
  créditos). Los reintentos llegaron hasta **attempt 23** y la pasada cerró
  con `DeadlineExceededError` ×4 (etiqueta beta.18; el tipo real es el
  deadline de la op alcanzado tras agotar reintentos).
- **Conclusión cerrada (CONFIRMADO):** no fue extracción ni corrupción — los
  mismos PDFs se indexaron en refreshes previos del mismo log —; fue la
  **cuota gratuita diaria agotada**, reintentada hasta el deadline por lote
  con ≤4 núcleos en vuelo. §6 queda cerrado y la sospecha R2 confirmada en
  causa (y corregida en forma por D-FILE2 + esta adenda).
- Ruido menor sin efecto: `Task was destroyed… LoggingWorker` en un refresh
  previo **exitoso** (`indexed=3`): teardown del loop del probe.

#### (b) Decisión del dueño — D-ATTEMPTS, con sus números

Hechos del pin (`cocoindex 1.0.25` / `litellm 1.110.4`, verificados en el
venv; no se re-derivan aquí): la op `LiteLLMEmbedder` no expone tope de
intentos y reintenta lo reintentable (429/408/409/425/5xx/transporte) con
backoff 1→2→4→8→16→30→30… dentro de su `timeout` (default 600 s); equivalencia
deadline→intentos máximos de capa: 30 s=5, 60 s=6, **120 s=8** (arranques 0,
1, 3, 7, 15, 31, 61, 91), 600 s=24 — el «attempt 23» del log es esa capa, y
cada intento de capa puede ser ≤3 HTTP (SDK openai, rama `openai/<id>`). El
loop no lee `Retry-After` ni `X-RateLimit-Reset` ni distingue el 429
por-minuto del diario.

- **N1 — deadline de escritura = 120 s:** la op del lifespan de escritura se
  construye con `timeout=120` vía la constante existente
  `EMBED_TIMEOUT_SECONDS=120` (`config.py:366`, sin crear otra) ⇒ máx. 8
  intentos de capa por llamada. Solo la rama `litellm` (la op local no recibe
  `timeout`); el gate conserva su deadline propio = umbral (10 s), intacto.
- **N1b — deadline de lectura = 120 s:** la op de lectura (read path MCP)
  también se construye con `timeout=120`; el bound visible del caller no
  cambia (ya 120 s), pero desaparece la corrutina zombi de hasta 600 s que
  retenía el lock tras el timeout del caller.
- **N2 — por fichero (sin cambio):** un lote embed fallido declara el
  fichero `embed_failed` (status quo D-FILE2).
- **N3 — circuit-breaker por refresh W=3:** se cuentan los núcleos (contenido
  único) con `embed_failed` en orden de finalización; un éxito resetea los
  consecutivos; al 3.er fallo consecutivo el breaker se dispara y queda
  **latcheado** el resto de la pasada (un éxito posterior en vuelo no lo
  rearma). Al inicio del cuerpo de un núcleo MISS (antes de extraer), si está
  disparado se aborta sin extracción lanzando el fallo embed con la última
  `cause` almacenada; los hits de memo no ejecutan el cuerpo y quedan
  inmunes. Los núcleos ya en vuelo no se cancelan (sin token cruzado en el
  pin) y corren hasta su deadline en paralelo; los pendientes disparados
  salen `embed_failed` con la última `cause` y `ms` ≈ 0 (solo sellado), los
  ya indexados quedan indexados y el refresh devuelve su `RefreshReport`
  normal, sin excepción nueva de tool. Vale para cualquier provider y
  también para `add_source` (misma pasada, `latency_gate=False`).
- **Gate intacto:** sin red desde el inicio, el gate aborta a los 30 s
  (3×10 s) con `E_PROVIDER_LATENCY` y cero ficheros tocados; el breaker ni se
  arma. **`cause`:** `DeadlineExceededError` hereda de `TimeoutError` ⇒
  `provider_cause_token` (`config.py:395`) ya clasifica la muerte por
  deadline como `timeout`, sin cambio de tabla — al cortar se pierde el 429
  original —; `rate_limited` solo si emerge el 429 mismo sin agotar el
  deadline. El log local conserva el detalle del proveedor (scrub
  beta.17/18 intacto).
- **Efecto esperado sobre este caso (estimación de política, no medición):**
  ruta mandante ≈ extracción más larga (489916 ms) + deadline embed nuevo
  (120 s) ≈ **610 s frente a 1706700 ms** observados: **−62 %** esperado,
  porque los pendientes ya no pagan reintentos hasta 600 s por lote tras el
  3.er fallo consecutivo.

#### (c) Corrección en beta.19 antes de publicar — verificación real del corrector

La adenda D-ATTEMPTS se implementó en el delta corrector sobre beta.19
(timeout 120 s en escritura y lectura con la constante existente + breaker
W=3: conteo en `_load_core`, chequeo pre-extracción en el cuerpo del núcleo
miss, latcheo y semántica de pendientes de §(b)) y se verificó con las
cifras siguientes, tal cual se ejecutaron. Intactos: el gate D-GATE2
(3 intentos × umbral, aborto a los 30 s sin red), D-FILE2
(`embed_failed`/`cause`/`ms` del núcleo) y el scrub de logs/payload. Las
cifras de §8.1 son las de beta.19 pre-adenda.

| Frente | Resultado real del corrector | Qué aserta |
| --- | --- | --- |
| Timeouts 120 s | `embed_breaker` **6 passed**, timeouts por captura: lifespan **120**, op real `_timeout==120s` frente a **600 s sin parámetro**, lectura **120** | Escritura y lectura quedan acotadas a 120 s (máx. 8 intentos de capa por llamada frente a 24 a 600 s), reutilizando la constante única existente |
| Breaker W=3 | `embed_breaker` **6 passed** (estado: 2 fallos no disparan / 3.º sí con última `cause` / reset sin deslatcheo; el cuerpo aborta antes de extraer) · `refresh_files` **6 passed** (engine real con embedder siempre-429 registrando en fichero lateral: 8 docs, **0 indexados**, todos `embed_failed`/`rate_limited`, llegaron al embedder entre 3 y 6 docs, ≥2 pendientes sin tocarlo y con `ms` menor que todo trabajo real) | Al 3.er fallo embed consecutivo el breaker se latchea; los pendientes salen `embed_failed` sin extracción ni llamada al embedder y con `ms` solo de sellado |
| Tests dirigidos y calidad | `latency_gate` **16 passed** · `just quality` verde: ruff limpio, fmt **329 ficheros**, mypy strict **44 ficheros**, **912 unit passed** (101 s) | El gate D-GATE2 y los contratos de tipos/estilo quedan intactos tras la adenda |
| Suites engine / MCP tools | `just test-engine`: **85 por composición** —1.ª corrida **84 passed / 1 failed** (pytest 2132 s; receta 2150 s), el fallo era el literal de fuente `_build_embedder(config)` en `test_pipeline_integration.py:470` (la adenda cambia el call del lifespan), ajustado al call completo conservando la aserción de orden y re-corrido focalizado: **1 passed (76,59 s)**— · `just test-mcp-tools`: **82 passed** (receta 1256 s), sin ediciones | Shapes del wire y del engine en verde sobre el árbol corregido; `test-engine` verde por composición, no por re-corrida entera tras el ajuste |
| Seguridad del delta | **GO, 0 hallazgos** (Critical/High/Medium/Low/Info = 0): holder de módulo restaurado en todos los caminos de `refresh_blocking` (`locked` ni crea estado; gate/cancelación/excepción vía `finally` con anterior capturado); `cause_token` solo del vocabulario cerrado o `null`; timeouts 120 reutilizando la constante única | Sin fuga de texto del proveedor al wire ni al log por la adenda, sin constantes duplicadas |
| Barrido final | `just test-mcp-wire` **33 passed** (392 s) · `just test-acceptance` **10 passed** (2 s) · `just bench-smoke` **PASS, Δ 1935 ms** (n=1, cold 26548 ms, 50/50; `bench-run-20261216T035710Z.json`) · `just md-lint` **0 issues / 90 ficheros** | Wire, aceptación golden y benchmark de delta en verde sobre el árbol final |
| Herencia por deadline (pin) | Verificado en el venv (debugger): `DeadlineExceededError` hereda de `TimeoutError` ⇒ `cause:"timeout"` en muertes por deadline **sin tocar la tabla** | La clasificación vigente cubre el deadline sin vocabulario nuevo |

**Desviación de implementación declarada:** el transporte del breaker es
un holder de módulo (`_active_breaker`, patrón `_active_roots`
preexistente) y **no** `ContextVar` como prescribía el encargo inicial — el
test de engine lo falsó (las tareas del core Rust no heredan el contexto del
hilo llamante: los 8 docs llegaron al embedder); la evidencia quedó en el
docstring del holder. Las specs congeladas no nombran el mecanismo, sin
conflicto.

**Residuales de la adenda (sin maquillar):**

- **El holder asume pasadas serializadas por el lock de refresh:** dos
  refreshes concurrentes en proceso exigirían otro transporte; hoy el lock
  lo impide.
- **La probabilidad de abortar una indexación viable** (batch salvable
  entre 120–600 s) sigue **sin cuantificar** (depende de la ventana de
  cuota).
- **`cause:"timeout"` en muertes por deadline pierde el 429 original**
  (decisión del dueño, limitación del pin); el log local conserva el
  detalle del proveedor.
- **`test-engine` verde por composición** (ver la fila de suites): el
  ajuste del literal de fuente se re-corrió focalizado, no la suite entera.
- **Ruido `Task destroyed… LoggingWorker`** puede seguir apareciendo al
  cerrar el loop del probe (observado inofensivo en campo, sin cambio en
  esta adenda).
- **`api_cut` y demás residuales de §8.2 intactos.**

La publicación sigue en pausa: beta.19 no se publica tal cual está
commiteada en local; quedan por ordenar los commits del delta corrector, el
bump y la publicación.

### 8.4 Conclusión (enmendada por §8.3)

Sustituye el cierre anterior («Listo para commits + bump/publicación
PyPI-only beta.19»): los commits locales ya existen, la publicación está en
pausa y D-ATTEMPTS ya está implementada y verificada en local (§8.3(c));
quedan por ordenar los commits del delta corrector, el bump y la
publicación.

---

## References

- Contrato: [spec-mcp-server](../../specs/spec-mcp-server.md) §Enmienda
  beta.19 · [spec-rag-engine](../../specs/spec-rag-engine.md) §Enmienda
  beta.19 y §Semántica incremental Δ (gate)
- Diagnósticos previos: [beta17-field-report](beta17-field-report.md) (D-GATE
  beta.18, §8 cerrado) · [beta16-field-report](beta16-field-report.md)
- Código citado: `flow/tepochcalli_flow/app.py:203-208,235-245,347,428-439` ·
  `app_chunks.py:176-177,300-333` · `config.py:376-399` (`provider_cause_token`)
  y `:363` (`LATENCY_GATE_THRESHOLD_MS`) · `models.py:115-127` · `source.py:72`
  · `parsers.py:171-182` · `mcp/tepochcalli_mcp/embedder.py:241` · op pineada
  `cocoindex 1.0.25` (`litellm.py:214-236`, venv) · probe del wizard
  `embedder_probe.rs:63-90`, `http.rs:233-243`, `flow/__main__.py:451-476`
