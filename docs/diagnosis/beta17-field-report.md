# Diagnosis: campo 0.1.0-beta.17 — V-12 duplicada, probe sin progreso, latencia API por proveedor

**Issue:** sesión de campo del dueño (sin issue en GitHub)
**Date:** 2026-12-15
**Severity:** media — la UI de V-12 induce a error y el probe parece colgado; la latencia API no bloquea, pero un refresh puede tardar decenas de minutos sin aviso previo
**Status:** implementado y verificado en local (2026-12-15, §8); commits, bump y publicación PyPI-only pendientes de orden
**Versión:** `0.1.0-beta.17` · rama `release/v0.1.0` · HEAD `a337c33` (dato del encargo)
**Alcance:** informe de campo del dueño del 2026-12-15 + decisiones beta.18 ya tomadas por el dueño (D-UI/D-PROBE/D-GATE). En esta fase no se toca código.

---

## 0. Método, evidencia y límites

Evidencia de este diagnóstico, sin ejecución nueva:

- Informe de campo beta.17 del dueño (2026-12-15): datos crudos de UI, probe,
  refreshes, dashboard del proveedor y búsquedas, transcritos tal cual en §1.
- La tabla local vigente en `README.md` §Performance (misma máquina): 16 págs
  ≈9,9 s de primera ingesta; 335 págs ≈159 s (extracción 50,6 s + indexado
  108,5 s); 444 págs solo extracción 95,1 s; RSS de indexado ≈1,5–1,8 GiB.
- Specs vigentes al congelar: `spec-installer-wizard` §Enmienda beta.17 (V-12
  y probe manual), `spec-mcp-server` §Enmienda beta.17 (clasificación de
  errores de proveedor), `spec-embeddings` §Enmienda beta.17 (`api_base`).
- El mock deseado por el dueño en `docs/backlog/wizard-cli-vistas.md` (V-12),
  con ejemplos OpenRouter sin commitear suyos, conservados en beta.18.

Límites declarados:

- `elapsed_ms` en los refreshes API es el wall de `index_refresh` que reporta
  la tool, no una descomposición extracción/embed/upsert: toda atribución por
  tramos en §5 va etiquetada DERIVADA.
- Las cifras del dashboard del proveedor se publican tal cual las reportó
  (97 requests, 31,0k tokens de entrada): no casan con chars/4 de los chars
  extraídos (§4) y **no se afirma ninguna causa** de esa discrepancia.
- La verificación de beta.18 es la corrida local ya ejecutada que §8
  transcribe tal cual (sin redondear ni inventar); esta fase documental no
  la re-ejecuta.

Etiquetas: **CONFIRMADO** (medido/observado en campo) · **DERIVADO**
(aritmética sobre cifras de campo, etiquetada como tal) · **DECISIÓN** (orden
del dueño ya tomada, no se re-litiga).

---

## 1. Tabla R1–R7: observación → etiqueta → lectura

### R1 — V-12 duplica los prompts (UI)

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| La pantalla pinta etiquetas y líneas «▶️ Type the…» arriba; `dialoguer` repite el prompt real abajo | CONFIRMADO | Hay dos textos de prompt por campo; el de arriba es decorativo y el real es el de `dialoguer`. El dueño creyó que debía teclear arriba |

Corrección beta.18: D-UI1/D-UI2 (§5) — un solo prompt por campo, con
etiqueta+ejemplo+ayuda dentro del prompt único.

### R2 — «Probar modelo» sin progreso durante la llamada

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Al pulsar «Probar modelo» no hay barra, spinner ni log hasta 8,3 s; al terminar aparece «Embedding OK: dims=4096, latency=8330ms» + «Download: none (API model)» + Accept/Cancel | CONFIRMADO | La llamada única del probe beta.17 funciona, pero la vista queda muda mientras dura |

Corrección beta.18: D-PROBE (§5) — operación estilo V-13 vía `ui.run_stages`,
panel de resultado limpio al salir.

### R3 — Latencia de la API de OpenCode Go en refresh y search

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Probe Go `qwen3-embedding-8b` (4096 dims, base `https://opencode.ai/inference/go/openai/v1`): 1 llamada = 8330 ms | CONFIRMADO | Una sola llamada corta ya tarda 8,3 s |
| Refresh A (16 págs + 335 págs = 351 págs): `elapsed_ms` 1472240 (24m32s) | CONFIRMADO | El wall completo incluye la extracción local |
| Dashboard del proveedor en el refresh A: 97 requests, 31,0k tokens de entrada, 0 de salida, < $0.01; latencia por request observada ≈1,5 s | CONFIRMADO | El proveedor atendió las llamadas; el tiempo se explica por request, no por coste |
| Refresh B (444 págs solas, 527068 chars extraídos): `elapsed_ms` 617656 (10m18s) | CONFIRMADO | Mismo proveedor, segunda pasada larga |
| `search` con Go: `took_ms` 2820 / 6865 / 4715 (tres consultas) | CONFIRMADO | La búsqueda API queda en 2,8–6,9 s, lejos del criterio local <500 ms |

### R4 — Coste de Go en el refresh A

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Dashboard Go: < $0.01 por el refresh A (351 págs, 31,0k tokens reportados) | CONFIRMADO | El coste no es la variable: es ≈0 en lo medido |

La regla de tres sobre esta base va etiquetada DERIVADA en §5 y en el README.

### R5 — Swap a OpenRouter free: el mismo trabajo, otro tiempo

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| OpenRouter `nvidia/nemotron-3.5-embed-8b:free` ($0, tier free): la pareja 16 págs + 444 págs + 335 págs (795 págs) reindexada con `elapsed_ms` 190292 (3m10s) tras cambiar de modelo | CONFIRMADO | Mismo pipeline y mismo material agregando las tres piezas; el proveedor nuevo tarda una fracción del tiempo Go |

Es la evidencia central de §3: idéntica pipeline, otro proveedor, otro tiempo.

### R6 — Conversión a Markdown OK

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Conversión de 444 págs → `arquitectura.md` (531077 bytes, 527068 chars) OK vía `convert_document` | CONFIRMADO | El conversor en proceso (beta.17) convierte el documento grande sin el corte de 120 s de beta.16 |

### R7 — Headings `null` en PDF, sin cambio

| Observación | Etiqueta | Lectura |
| --- | --- | --- |
| Las citas de PDF siguen con `heading: null` | CONFIRMADO | Sin cambio respecto de beta.16: el extracto markitdown de PDF no trae ATX (S9 acotó D54 por formato; en PDF sigue `null` honesto) |

---

## 2. Campo API frente a local (misma máquina)

| Medida | Local (tabla README) | API observada en beta.17 |
| --- | --- | --- |
| 16 págs, primera ingesta | ≈9,9 s | — (va incluida en los refresh Go/OpenRouter) |
| 335 págs | ≈159 s (extracción 50,6 s + indexado 108,5 s) | Go refresh A (351 págs con las 16): 1472,24 s wall |
| 444 págs, extracción sola | 95,1 s | Go refresh B: 617,66 s wall (extracción + embed/upsert) |
| RSS de indexado | ≈1,5–1,8 GiB | — (el embedder es remoto; el host no carga el modelo) |
| `search` | criterio <500 ms | Go: 2820 / 6865 / 4715 ms (`took_ms`) |
| Coste marginal | $0 | Go <$0.01 (351 págs); OpenRouter free $0 |

Lectura: con la misma pipeline, la variable que cambia entre Go y OpenRouter
es el tiempo por llamada del proveedor (y, en tiers gratuitos, sus límites),
no el coste —≈0 en ambos casos medidos— ni el diseño local.

---

## 3. Conclusión del dueño (DECISIÓN)

La latencia es del proveedor: mismo pipeline, otro proveedor = otro tiempo.
El dueño ordena dos cosas, ya tomadas y no re-litigadas aquí:

1. **Gate de latencia en `index_refresh`** — antes de indexar, UNA llamada; si
   tarda >10000 ms, cancelar sin indexar nada (D-GATE, §5).
2. **Publicar beta.18 solo en PyPI** — lo ejecuta otra sesión tras la
   implementación; este diagnóstico solo congela el contrato.

---

## 4. Bandera de honestidad: tokens reportados frente a chars

Los 31,0k tokens de entrada que reporta el dashboard de Go para el refresh A
**no casan** con chars/4 sobre los ≈1,05M chars extraídos de esas 351 págs
(≈250k por chars/4). Se publican tal cual los reportó el proveedor:

- el **coste** se extrapola sobre los tokens **reportados** por el proveedor;
- el **tiempo** se extrapola sobre páginas/chars **medidos** en el wall local.

No se afirma ninguna causa de la discrepancia (puede ser conteo del
proveedor, deduplicación, batching o muestreo del dashboard: sin evidencia,
no se elige ninguna).

---

## 5. Plan beta.18 (decisiones cerradas)

| # | Cambio | Spec que lo congela | Aceptación (resumen) |
| --- | --- | --- | --- |
| D-UI1 | V-12 sin etiquetas ni líneas «▶️ Type…»: cuerpo = ficheros a tocar + aviso de clave; tres inputs ordenados base→ID→clave con el prompt único de `dialoguer` llevando etiqueta+ejemplo+ayuda; reintentos con ⚠️ estática sin eco y mismo prompt; Esc por el puerto vigente | `spec-installer-wizard` §Enmienda beta.18 | Sin «▶️» ni etiquetas duplicadas; prompts exactos una vez cada uno |
| D-UI2 | Sanitización de captura: base = reglas vigentes de `validated_api_base`; ID sin whitespace/control/`://`/comillas/backslash/backtick, sin `-` inicial, ≤512; clave `note_secrets` antes del probe, nunca en errores; vacío en ID/clave re-pide con ⚠️ en vez de abortar en silencio (cambio declarado); el loader de TOML a mano no se endurece más salvo paridad evidenciada | `spec-installer-wizard` §Enmienda beta.18 | Inválido/vacío ⇒ ⚠️ sin eco + re-pedido; ningún error contiene la clave |
| D-PROBE | Probe manual dentro de pantalla de operación estilo V-13 vía `ui.run_stages`: vista limpia, spinner+barra, stage «Testing embedded model» (1 hito), línea de log inicial solo-host `POST {host}/embeddings — 1 call`; al salir, panel de resultado limpio (Embedding OK dims/latency o ⚠️ por causa retenida A11y-I1/I2) antes de Accept/Cancel; no-TTY en línea sin ANSI como hoy | `spec-installer-wizard` §Enmienda beta.18 | Progreso visible durante la única llamada; log solo-host sin clave/cuerpo |
| D-GATE | Gate de latencia en `index_refresh` (capa flow): solo provider `litellm`; tras el lock y antes de walk/extracción/indexación, exactamente 1 llamada probe `test` con latencia monotónica; >10000 ms ⇒ abortar sin tocar el índice con `E_PROVIDER_LATENCY` (`details: {cause: "latency_gate", latency_ms, threshold_ms: 10000}`, constante `LATENCY_GATE_THRESHOLD_MS = 10_000`); si la llamada probe falla, manda la clasificación vigente (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL` con `details.cause`); un refresh sin cambios también paga la llamada; línea de log del MCP al abortar; `search`/`add_source`/conversión sin gate en beta.18 | `spec-mcp-server` §Enmienda beta.18 + nota en `spec-rag-engine`; línea cruzada en `spec-embeddings` | Probe >10 s ⇒ `E_PROVIDER_LATENCY`, 0 ficheros, `last_refresh` intacto; local/`none` ⇒ 0 llamadas extra |
| README | Subsección API en §Performance: tabla de 3 filas (Go A, Go B, OpenRouter), regla de tres DERIVADA etiquetada con cotas ≤ (coste sobre tokens reportados; tiempo sobre páginas/chars medidos), bandera de §4, comparación local/API y mención del gate con enlace a la spec | `README.md` §Performance | Cifras = datos de este informe; `just md-lint` en 0 |

Regla de tres DERIVADA (aritmética completa en el reporte de la sesión que
congela beta.18 y en el README): Go ≤$0,01/351 págs ⇒ ≤$0,028/1000 págs a
esta densidad; ≤$0,01 por 31,0k tokens reportados ⇒ ≤$0,32/1M tokens
reportados; tiempo Go ≈4,2 s/pág wall (A) y ≈1,39 s/pág (B) incluida la
extracción local; OpenRouter ≈239 ms/pág wall, y con la extracción local de
la tabla (≈149 s para las tres piezas) el embed+upsert queda en ≈41 s ⇒
≈52 ms/pág DERIVADO.

---

## 6. Riesgos y trade-offs declarados

- **El gate se paga siempre en API:** un refresh sin cambios pendientes
  también hace su única llamada probe (trade-off declarado en la spec: no se
  pre-walkea para evitarla). Es el coste de no indexar a ciegas contra un
  proveedor lento.
- **`search` queda sin gate en beta.18:** las búsquedas Go observadas
  (2,8–6,9 s) siguen dependiendo del proveedor; el alcance beta.18 es solo
  `index_refresh`, por decisión expresa.
- **La llamada probe del gate no es gratis:** cuenta como coste aceptado y
  declarado en la spec; con APIs de pago es 1 llamada corta por refresh.
- **Headings PDF:** siguen `null` por diseño (R7); beta.18 no reabre D54/S9.

---

## 7. Decisiones tomadas por el dueño en este campo

1. V-12 pide los tres inputs ordenados, sin duplicar el prompt, con los
   ejemplos señalados en el prompt único (D-UI1/D-UI2).
2. El probe muestra progreso estilo V-13 y cierra en panel limpio estilo
   resultado antes de Accept/Cancel (D-PROBE).
3. La latencia observada es del proveedor; se instala el gate D-GATE en
   `index_refresh` (>10000 ms ⇒ cancelar sin indexar nada).
4. Beta.18 se publica solo en PyPI (ejecución posterior, otra sesión).

Ninguna de estas decisiones se re-litiga en la implementación: si el código
las contradice, manda esta sección y las specs de §5.

---

## 8. Cierre beta.18 — verificación real (2026-12-15)

**Status del hotfix:** implementado y verificado en local con las cifras de
esta sección, tal cual se ejecutaron (sin redondear en silencio); commits,
bump `0.1.0-beta.18` y publicación PyPI-only pendientes de orden — esta
sección no publica nada.

### 8.1 Tabla de verificación por frente

| Frente / suite | Resultado real | Qué aserta respecto de D-UI / D-PROBE / D-GATE |
| --- | --- | --- |
| Freeze documental | `just md-lint` **0 issues en 89 ficheros** (se mantiene 0 tras este cierre) | Contratos D-UI1/D-UI2/D-PROBE/D-GATE congelados en specs, guía V-12 y benchmarks README legibles y enlazados |
| Rust (wizard UI + corrector) | `just rust-ci` **EXIT 0**, 65 suites `test result: ok` (únicos warnings: `homepage` preexistente del manifest) | D-UI1: V-12 sin etiquetas ni «▶️ Type…», un prompt único por campo en orden base→ID→clave, reintento con ⚠️ sin eco y Esc por el puerto; D-UI2: sanitización de base/ID/clave (vacío re-pide, `note_secrets` antes del probe, clave en ningún error). D-PROBE cubierto con fakes y vía sin TTY (residual abajo) |
| Python gate D-GATE | `just python-test-file latency_gate` **12 passed** | D-GATE: solo `litellm` paga 1 llamada probe `test`; >10000 ms ⇒ `E_PROVIDER_LATENCY` con `details.cause="latency_gate"`, 0 ficheros y `last_refresh` intacto; ≤10000 ⇒ continúa; local/`none` ⇒ 0 extra; fallo del probe ⇒ clasificación vigente (`E_API_AUTH`/`E_MODEL_INVALID`/`INTERNAL`), jamás el código del gate; `locked:true` precede sin llamada |
| Python calidad | `just quality`: ruff+fmt limpios, mypy strict 44 ficheros, **899 unit passed** | Sin regresión de contratos ni de tipos en flow/MCP tras cablear `latency_gate` (`True` en `index_refresh`, `False` en el refresh interno de `add_source`) |
| Engine | `just test-engine` **85 passed (954 s)** | Gate en capa flow tras el lock y antes de caminar ningún fichero; headings PDF siguen `null` sin cambio |
| MCP tools | `just test-mcp-tools` **82 passed (1059 s)** | Cableado MCP del gate y de su payload de error; `search`/conversión sin gate y sin cambio |
| Correctores de seguridad (diff beta.18) | **0 Critical, 0 High, 3 Low, 4 Info ⇒ GO**; los 3 Low cerrados por correctores ANTES de publicar | L1: ASCII + etiquetas de host en `validated_api_base` (desviación declarada: `_` permitido en path); L2: el mensaje del proveedor ya no viaja en excepciones de dominio (`server.py`, test con marcador); L3: rechazo Cf + longitud en bytes en `validated_model_id`. Infos baratos también cerrados: esquema normalizado a minúsculas al guardar y `escape_basic_string` cubre DEL/C1 |
| Barrido final sobre el árbol completo | `just test-mcp-wire` **33 passed** (pytest 924,81 s; ≈926 s de receta —supera el límite informativo de desarrollo 600 s de TD-38, sin fallo y **sin causa verificada: no se afirma regresión**) · `just test-acceptance` **10 passed (5,20 s)** · `just bench-smoke` **PASS, Δ 2377 ms < 10000 ms** (cold index 81770 ms, scanned=50 indexed=50) · `just md-lint` **0 issues / 89 ficheros** | Shapes del wire (incluida la fila `E_PROVIDER_LATENCY`), aceptación golden y benchmark de delta en verde sobre el árbol ya corregido |

### 8.2 Residuales declarados (sin maquillar)

- **Patrón gemelo preexistente `api_cut`** (`embedder.py`): transporta aún
  `str(exc)` scrubeado en la ruta de lectura. Es el mismo patrón que el
  corrector L2 cerró en el camino del gate; queda como candidato a corrector
  análogo, **fuera de beta.18**.
- **Spinner del probe sin TTY real:** el progreso de D-PROBE se ejerció con
  fakes y con la vía sin TTY, no en una TTY real.
- **Paridad runtime de esquema/host exóticos** afirmada por lectura, no medida
  contra `litellm`/`httpx` reales; el fallo queda cerrado en cualquier caso
  (la validación de captura rechaza antes de construir nada).
- **`asyncio.run` del probe del gate en el hilo llamante:** válido en el MCP
  (vía `to_thread`) y en el CLI síncrono; un llamante síncrono con un loop en
  marcha en el mismo hilo recibiría `RuntimeError`.
- **Bandas de líneas:** `embedder_v12.rs` 553 (tramo 501–700: tablas de
  contrato), `app.py` 690 y `config.py` 669 (501–700), `server.py` 719
  (701–1000, tramo de advertencia) — la justificación de cada cifra va en los
  commits, como exige CODE_STYLE.
- **Trade-off de spec vigente:** un refresh sin cambios con provider API paga
  igualmente su única llamada probe (no se pre-walkea para evitarla).
- **Headings PDF:** siguen `null`, sin cambio en beta.18 (R7).
- **Tiempo wire:** 924,81 s de pytest (≈926 s de receta) frente al límite
  informativo de desarrollo de 600 s de TD-38, **sin causa verificada**; no
  se llama regresión.

### 8.3 Conclusión

Listo para commits + bump/publicación PyPI-only beta.18.

---

## References

- Specs: [spec-installer-wizard](../../specs/spec-installer-wizard.md)
  §Enmienda beta.18 · [spec-mcp-server](../../specs/spec-mcp-server.md)
  §Enmienda beta.18 · [spec-rag-engine](../../specs/spec-rag-engine.md)
  §Semántica incremental Δ (nota beta.18) · [spec-embeddings](../../specs/spec-embeddings.md)
  §Enmienda beta.17 (línea cruzada beta.18)
- Guía visual: [wizard-cli-vistas](../backlog/wizard-cli-vistas.md) V-12
- Diagnóstico previo: [beta16-field-report](beta16-field-report.md)
- Benchmarks públicos: `README.md` §Performance
