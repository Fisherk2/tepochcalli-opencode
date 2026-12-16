# Diagnosis: campo 0.1.0-beta.19 — Update cobra un flip de `extra` diferido, el indexado API paga un request por chunk y el gate 429 miente al tardar

**Issue:** sesión de campo del dueño (sin issue en GitHub)
**Date:** 2026-12-16
**Severity:** media-alta — sin pérdida de datos en ninguno de los cuatro síntomas
(el índice queda intacto y el `search` no finge resultados), pero hay 392,9 s de
Update atribuibles a un cambio de entorno diferido, 43,5 min de indexado API con
5327 requests evitables en su inmensa mayoría, y un gate/`search` que queman
decenas de segundos y reportan `timeout` donde la causa real es un 429
**Status:** diagnosed — Phase 1 de este diagnóstico; sin código, sin commits
todavía; fixes para Phase 2 (A/B/C) y refresco de pins para Phase 3 (D)
**Version:** campo sobre `0.1.0-beta.19` @ `413c5f9`
**Alcance:** informe de campo beta.19 + causa raíz verificada en el código
pineado (`cocoindex 1.0.25`, `litellm 1.110.4`), siguiendo
[diagnosis-template](diagnosis-template.md). Pins de la §D verificados contra
fuentes externas el 2026-12-16.

> Decisiones del dueño (cabecera, literales para las fases siguientes):
>
> - Pins: **TODO** (Python + Rust + maturin) — Phase 3, con procedimiento y ADR
>   propio antes de tocar una sola versión (§D).
> - Update **preserva el `extra`/`device` efectivo** y el sync pasa a ser
>   incremental: nunca se cobra en un Update un flip de entorno que ningún
>   comando anterior sincronizó (§A).
> - **Batch + 429 honesto sin concurrencia nueva:** se aprovecha el batcher que
>   ya trae la op pineada sin fan-out nuevo (`max_inflight` intacto) y el 429 se
>   reporta como 429, no como lentitud ni como `timeout` (§B/§C).
> - Flujo completo hasta preparar `0.1.0-beta.20`; la **publicación solo con OK
>   expreso final** del dueño.

---

## Summary

Cuatro síntomas de campo sobre beta.19, ninguno de pérdida de datos. A — un
`Update` de 392,9 s cuyo coste no viene de los pins (el diff b18→b19 es una
línea) sino de un `torch` CUDA instalado en su día y nunca desinstalado al pasar
el vault a API: el flip `cu126 → cpu` se difiere hasta el primer Update que
sincroniza. B — el indexado API de 5 PDFs (3060 pp) tarda 43m28s y emite 5327
requests (`2.0M` input tokens, `$0.04` en el panel del proveedor) porque el
bucle embebe chunk a chunk en secuencial y el batcher de la op pineada nunca
llega a agrupar nada, aunque sí sabe batchar. C — el gate de latencia tarda
38,3 s en vez de los 30 s prometidos y un `search` bajo 429 quema ~120 s para
responder `INTERNAL` con `cause=timeout`: la lentitud disfraza al rate-limit en
los dos caminos. D — los pins pineados están atrasados en casi todas las
superficies (Python, Rust y maturin), con dos subidas que son major con
superficie propia (`huggingface-hub` vía `sentence-transformers`,
`mypy`) y una (`torch` 2.15) que no existe para las variantes CUDA, así que el
refresco va por extra y con ADR-029 nuevo delante.

| Síntoma | Observación de campo | Duración / coste | Datos |
| --- | --- | --- | --- |
| A — Update 392,9 s | flip `cu126 → cpu` cobrado en el primer Update con sync | 392,9 s (113 s uninstall + 265 s install + 14,9 s residual) | seguros |
| B — Indexado API | 5327 requests ≈ 1 por chunk nuevo | 43m28s (2607,5 s); 2.0M tokens; $0.04 | seguros |
| C — Gate 429 + `search` | `attempts_ms` suma 38 303 ms > 30 000 ms; `search` responde `timeout` | ~38 s de gate + ~120 s de `search` quemados | seguros (índice intacto) |
| D — Pins | decisión del dueño: TODO | procedimiento Phase 3 con ADR-029 previo | n/a |

## Symptoms

### A — `Update` tarda 392,9 s sin cambiar ningún pin

- El `Update` de campo totaliza **392,9 s**: **uninstall 113 s (28,8 %)**,
  **install 265 s (67,4 %)** — copia en NTFS sin hardlinks — y **14,9 s**
  residuales. El diff de pins b18→b19 es ≈0 % (`git diff uv.lock` = 1 línea
  editable `b18→b19`): ni re-sonda de GPU ni cambio de pins explican el tiempo.
- El tramo **U4 (122,6 s) queda sin atribuir**: no es falsable sin timestamps
  por línea — se declara como tal y no se le asigna causa en este diagnóstico.
- Estado de campo previo: `tepochcalli.toml` con provider `litellm` y modelo
  `text-embedding-3-small` **sin línea `device`** (claves no secretas citadas,
  credenciales redactadas); el `venv` previo traía `torch` **cu126** (21
  paquetes `nvidia`/`cuda`).

### B — Indexado API: 43,5 min y 5327 requests para 4983 chunks nuevos

- Refresh de 5 PDFs (16+335+444+952+1313 = 3060 pp): `elapsed` **43m28s
  (2607,5 s)**, **4983 new rows** (1315→6298). El panel del proveedor
  (OpenCode AI) reporta **5327 requests, 2.0M input tokens, 0 output, $0.04**
  — fuente de campo de esta sección.
- 5327 ≈ **4983 chunks nuevos + ~344 otros**: prácticamente **un request por
  chunk** (≈401 tokens/chunk), pese a que el payload no cambia al batchar.
- Reparto en core-time: extracción `markitdown` **1730 s (25 %)** concurrente;
  embed + chunking + sellado **≈5062 s (75 %)**.
- El intento 1 del gate en esta corrida midió **1313 ms** (log), no los **461 ms**
  del probe persistido en disco: la premisa «el proveedor va rápido» no se
  sostuvo dentro del refresh.

### C — Gate que tarda 38,3 s prometiendo 30 s, y `search` que llama `timeout` a un 429

- Gate con 429 del proveedor: `attempts_ms = [18276, 10006, 10021]`, suma
  **38 303 ms** frente a los **30 s** (3× umbral) que promete la spec — la cota
  no es dura. El daño declarado: **~38 s de gate quemados** (media: sin pérdida
  de datos, índice intacto).
- `search` bajo el mismo 429: quema **~120 s** y responde `INTERNAL` con
  `cause=timeout` — el 429 se pierde por el camino y el síntoma visible es el
  engañoso «timeout genérico» (~120 s de `search` quemados).

### D — Pins atrasados en las tres superficies

- Decisión del dueño: **TODO** (Python + Rust + maturin). La tabla completa
  actual → última verificada el 2026-12-16, con fuentes y procedimiento `just`,
  va en [§D de Proposed Solution](#d--pins-todo-python--rust--maturin-phase-3).

## Root Cause

### A — El flip de `extra` se difiere hasta el primer Update que sincroniza

CONFIRMADO en código. La cadena completa:

- `sync_args` = `uv sync --frozen --no-dev --extra <extra>`
  (`crates/tepochcalli/src/application/installer_venv.rs:107-122`), ejecutado
  en `:132-167` con `UV_LINK_MODE=copy` (sin hardlinks sobre NTFS: de ahí el
  install de 265 s).
- `sync_extra` (`installer_venv.rs:84-103`): el `device` sale del TOML
  (`embedder_config.rs:235-266`); para provider API el `device` es `None`
  (`embedder_types.rs:78-79`), así que el `extra` es **`cpu` siempre** (forma
  uniforme, `:80-83`) — correcto en sí mismo: el import-check y los imports del
  flow asumen `torch` presente siempre.
- El problema es el **momento**: `config embedder` **nunca sincroniza el
  `venv`**. Los únicos llamantes de `run_deps_sync` son Install
  (`cli/install_venv_deps.rs:125`) y Update U5 (`update.rs:379`). Cambiar el
  embedder a API dejó el `venv` con `torch` cu126 intacto, y el primer Update
  con `lock_changed` (`update.rs:248,370-372`) cobró el flip completo:
  desinstalar 21 paquetes CUDA (113 s) e instalar el árbol `cpu` por copia
  (265 s). Cuantificación: uninstall 113 s (28,8 %), install 265 s (67,4 %),
  residual 14,9 s; el diff de pins b18→b19 aporta ≈0 %.

### B — El bucle embebe en secuencial y el batcher de la op nunca agrupa

CONFIRMADO en código pineado (`cocoindex 1.0.25`):

- `_extract_and_embed` hace `await` **secuencial por chunk**
  (`obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/app_chunks.py:276-277`);
  su propio docstring lo declara (`:244-245`: «Los embeddings de un documento
  van secuenciales en el miss»).
- La op pineada **sí batcha**: `@coco.fn.as_async(batching=True,
  max_batch_size=64)` emite un `litellm.aembedding` por lote — pero el batcher
  solo agrupa llamadas **concurrentes**, y un bucle `await` tras otro nunca
  solapa ninguna. Entre ficheros sí hay concurrencia (`max_inflight=4`,
  `app_chunks.py:469-495`), que no ayuda dentro del documento.
- Evidencia de campo coherente con esa lectura: 5327 requests ≈ 4983 chunks
  nuevos + ~344 otros; extracción `markitdown` 1730 s core-time (25 %),
  concurrente; embed+chunking+sellado ≈5062 s core-time (75 %); el gate
  midió 1313 ms en su intento 1 frente a los 461 ms del probe persistido — la
  hipótesis H4 («el proveedor es rápido, el coste está en otro sitio») queda
  falsada para esta corrida.
- Estimación con los límites documentados de la API de embeddings (vía
  Context7/OpenAI: `input` como array de **≤2048 ítems**, **≤300 000
  tok/request**, 8192 tok/input; chunk ≈401 tok): cada lote de 64 cabe
  holgadamente en un solo request ⇒ **78 requests (−98,5 %)** sobre los 5327,
  **tokens idénticos (2.0M)** y **coste invariante ($0,04)** — se paga igual,
  se espera menos: wall estimado **~10–15 min**. Es estimación, no medición:
  los límites del gateway `opencode.ai` **no están documentados en el repo**
  (riesgo declarado; ver Verificaciones obligatorias).

### C — Un 429 dentro del `await` no es interrumpible al deadline y `search` lo mapea a `timeout`

CONFIRMADO en código pineado y en la spec vigente:

- El gate no lleva `wait_for` propio (`app.py:275-295`); su única cota es el
  `timeout` de construcción = umbral (`app.py:272-273,222-225`). Dentro de ese
  `await`, la op reintenta el 429 con backoff 1→2→4→8→16→30 **sin leer
  `Retry-After`** ([spec-mcp-server](../../specs/spec-mcp-server.md):463-464).
- El deadline de `cocoindex` es **cooperativo entre reintentos** (Context7,
  doc de `cocoindex`): el intento de capa en vuelo no se interrumpe, así que
  cada intento puede pasarse del umbral por lo que dure su HTTP en curso.
  Resultado de campo: `attempts_ms=[18276,10006,10021]`, suma **38 303 ms vs
  los 30 s prometidos** ([spec-mcp-server](../../specs/spec-mcp-server.md):480).
  La afirmación D-GATE2 de que el `timeout` de construcción «acota» cada intento
  a una llamada ([spec-mcp-server](../../specs/spec-mcp-server.md):430,
  [spec-rag-engine](../../specs/spec-rag-engine.md):482) queda **falsada como
  cota dura**.
- La suite no lo ve porque su fake lanza `DeadlineExceededError` al instante
  (`test_latency_gate_beta18.py:56-62`): ningún test ejercita un 429 cuya HTTP
  en vuelo dure más que la ventana.
- `search` pierde la causa por otro camino: `tools/search.py:127` →
  `lancedb_reader.py:226` (`to_thread`) → `api_cut` (`embedder.py:369-380` /
  `:322-326`, con `shield`); la op de lectura trae `timeout=120`
  (`backend.py:268-273`) y el caller otros 120 s, así que lo que emerge es
  `DeadlineExceededError`, que `provider_cause_token`
  (`config.py:385-399`) mapea a **`timeout`** (`:395-396`), perdiendo el 429 —
  `rate_limited` (`:393-394`) solo saldría si el 429 mismo emergiera sin agotar
  el deadline. El wire ve `INTERNAL` con `cause=timeout` vía
  `search.py:137-141` / `errors.py:131-144`.
- Severidad **media**: sin pérdida de datos (el índice queda intacto y el
  `search` no finge resultados); el daño es de integridad diagnóstica — el
  sistema miente sobre la causa — más 38 s de gate y ~120 s de `search`
  quemados por refresco/consulta bajo rate-limit.

### D — Pins: la foto actual y las últimas verificadas (2026-12-16)

La tabla completa vive en Proposed Solution §D (es propuesta de Phase 3, no
causa raíz en sí): el síntoma es que las tres superficies están atrasadas y
simples lecturas no bastan — `torch` 2.15 no existe para CUDA y
`sentence-transformers` 6.x fuerza un major de `huggingface-hub`. Las
hipótesis falsadas del frente de performance están en su propia sección
(H1–H5), tras Impact y Environment.

## Impact

| Dimension | Assessment |
| --- | --- |
| Users affected | subset — quien usa embedder API y/o actualiza un vault cuyo `venv` no coincide con el `device` del TOML; en local puro, el síntoma B no aplica y el A solo si el `extra` efectivo difiere del instalado |
| Functionality | degraded — todo funciona, pero Update paga un flip de entorno (A), el indexado API paga un request por chunk (B) y el 429 se reporta como lentitud/`timeout` (C) |
| Data integrity | safe — ningún síntoma toca el índice de forma incorrecta: el gate aborta sin tocar ficheros, el breaker corta sin indexar a medias y `search` no devuelve citas falsas |
| Reproducibility | environment-specific — A exige `venv` con `extra` distinto al del TOML a Update con `lock_changed`; B siempre que el provider sea API; C bajo rate-limit del proveedor |

Por síntoma: A es coste de tiempo único y evitable (392,9 s en el caso de
campo; a la larga, NTFS y árboles CUDA lo hacen el caso caro). B es coste de
tiempo repetido en cada indexación API grande (43,5 min → ~10–15 min
estimados) con el coste en tokens invariante. C es daño diagnóstico con
tiempo quemado (38 s + ~120 s). D es riesgo de mantenimiento: pins viejos
arrastran deuda de seguridad y bloquean fixes de dependencias.

## Environment

- **Platform:** Linux; vault sobre montaje fuseblk/NTFS-3G (copia sin
  hardlinks: `UV_LINK_MODE=copy`); comparación de referencia btrfs/NVMe en
  README §Performance (no comparable con la foto de campo, ver la nota
  propuesta en Proposed Solution).
- **Version:** `0.1.0-beta.19` @ `413c5f9`; pins de campo `cocoindex 1.0.25`,
  `litellm 1.110.4` (constraint `<1.111`), sin cambios entre b18 y b19 salvo la
  línea editable del lock.
- **Configuration:** `tepochcalli.toml` sobre el vault con provider `litellm`,
  modelo `text-embedding-3-small` (1536 dims) **sin línea `device`**;
  credenciales presentes en el fichero gitignored (valores **no citados** en
  este diagnóstico, solo claves no secretas); `venv` previo con `torch` cu126
  (21 paquetes `nvidia`/`cuda`) heredado de una configuración local anterior.

## Hipótesis falsadas (frente performance, H1–H5)

| # | Hipótesis | Veredicto | Evidencia |
| --- | --- | --- | --- |
| H1 | El Update tarda por re-sonda de GPU o por cambio de pins b18→b19 | **FALSA** | Diff de pins ≈0 % (1 línea editable); cuestan el uninstall/install del flip `cu126→cpu` diferido (§A) |
| H2 | La op de `cocoindex 1.0.25` no sabe batchar y 5327 requests es el suelo | **FALSA** | La op batcha (`batching=True, max_batch_size=64`); el bucle secuencial nunca concurrente deja el batcher sin nada que agrupar (§B) |
| H3 | D-GATE2: el `timeout` de construcción acota cada intento del gate al umbral (30 s totales) | **FALSA como cota dura** | `attempts_ms=[18276,10006,10021]` suma 38 303 ms > 30 000 ms; el deadline es cooperativo entre reintentos y la HTTP en vuelo no se interrumpe (§C) |
| H4 | El probe persistido (461 ms) prueba que el proveedor responde rápido y el coste está en otro sitio | **FALSA en esta corrida** | El intento 1 del gate midió 1313 ms (log) dentro del refresh (§B/§C) |
| H5 | `cause=timeout` en `search` describe fielmente un timeout del proveedor | **FALSA** | Lo que emerge es `DeadlineExceededError` tras agotar reintentos de un 429; `provider_cause_token` lo mapea a `timeout` sin ver el 429 (§C) |

## Proposed Solution

Pasos sin código, por síntoma y fase. Ninguno de estos pasos se ha ejecutado
todavía: este fichero es Phase 1 (diagnóstico) y no autoriza por sí solo cambio
alguno de código, spec ni pins.

### A — Phase 2: Update preserva el `extra` efectivo (sync incremental)

1. **Persistir el `extra` efectivo del sync que instaló el `venv`** (marker en
   el runtime o derivarlo del `torch` presente) y **reutilizarlo en U5**: el
   Update sincroniza contra lo instalado, no contra lo que el TOML declare
   hoy. Riesgo declarado: un marker rancio si el vault se mueve a otra GPU —
   mitigación: **re-sondar si el marker falta** o no casa con el `torch`
   presente.
2. **Mostrar el flip en la puerta V-19 si difiere**: hoy `update.rs:328-329`
   lista solo el `extra` nuevo; la puerta debe enseñar «`cu126 → cpu`: se
   reinstala el entorno» antes de cobrarlo, no descubrirlo en U5.
3. **Decidir en spec** si `config embedder` re-sincroniza el `venv` al cambiar
   de provider/`device` o si solo actualiza el marker/TOML y deja el flip para
   el siguiente sync explícito — en cualquier caso, el flip deja de ser
   sorpresa diferida.
4. **Re-sonda de vendor/CC solo en Install o cambio explícito**
   (`update.rs:332-334,376-378` quedan fuera del Update ordinario): un Update
   sin cambio de embedder no re-sonda hardware.
5. Aceptación: Update sobre un vault de campo como el de §A sin cambio de
   embedder ⇒ 0 uninstall/install de `torch`; con flip decidido por el usuario
   en puerta ⇒ el coste se anuncia en V-19.

### B — Phase 2: aprovechar el batcher sin concurrencia nueva

1. **Lanzar el `embed()` del documento sin `await` inmediato y cosechar los
   resultados en orden**, reutilizando el batcher que ya trae la op pineada
   (`batching=True, max_batch_size=64`): las llamadas se solapan en el
   batcher, no en un fan-out nuevo. **`max_inflight=4` intacto** entre
   ficheros (sin concurrencia nueva contra el proveedor).
2. **Preservar intactos** el breaker previo al núcleo (`app_chunks.py:252-254`),
   el digest incremental por chunk (`app_chunks.py:280-284`) y el contrato de
   error `_EmbedPhaseError`/`embed_failed` (`app_chunks.py:297-298`,
   `app.py:508-523`): el resultado por chunk y su orden no cambian, solo el
   transporte.
3. **Probe de validación batch-64 contra el gateway `opencode.ai` antes de
   fijar el tamaño**, con fallback a 32: los límites reales del gateway **no
   están documentados en el repo** — riesgo declarado; si el gateway rechaza
   arrays, el tamaño baja o se mantiene secuencial con el rechazo visible, no
   silencioso.
4. **Decidir el alcance local** por separado: el camino local
   (`SentenceTransformer`) no se degrada ni se toca en este cambio; `bench-smoke`
   sigue midiendo el delta local como hoy.
5. **El breaker cuenta fallos por lote**, no por chunk: un lote fallido es un
   fallo de núcleo a efectos de W=3, igual que hoy un chunk fallido aborta el
   documento.
6. Aceptación: sobre la fixture de los 5 PDFs — requests **≤~160** (estimación
   batch-64: 78), input tokens **≈2,0M invariantes**, coste **$0,04
   invariante**, y `elapsed` antes/después publicado con el método.

### C — Phase 2: 429 honesto (gate single-shot + `search` que no miente)

Precondición: **enmienda de spec previa a beta.20** — no se toca el gate sin
congelar el contrato nuevo. Sin códigos `E_*` nuevos.

1. **Probe single-shot**: un error clasificable **429 al primer intento aborta
   con su causa**, sin consumir los 3 intentos de lentitud. Forma recomendada
   si se adopta: `E_PROVIDER_LATENCY.details.cause ∈ {latency_gate,
   rate_limited}` — el mismo código, la causa honesta en el detalle aditivo.
2. **Gate single-shot con patrón probe del wizard**: POST directo tipo probe
   (`crates/tepochcalli/src/application/embedder_probe.rs:63-90`,
   `http.rs:233-238`) o llamada `litellm` directa
   (`__main__.py:464-468`), más un **bound duro** `wait_for(threshold)` sobre
   el `await` — **verificando en el pin que la cancelación mata la HTTP en
   vuelo** (si el pin solo deja de esperar sin cancelar, el bound es de
   respuesta, no de ejecución: declararlo).
3. **`search`, decisión de Phase 2** entre dos formas, a cerrar en la enmienda:
   **(3a)** el primer 429 clasifica como `rate_limited` sin agotar los 120 s si
   el passthrough admite `num_retries=0` — **NO confirmado en el pin
   `litellm 1.110.4`: verificación obligatoria antes de elegir**; o **(3b)**
   llamada directa tipo probe, perdiendo la resiliencia transitoria y la
   excepción D59 a sabiendas.
4. **Guardas nuevas**: fake con HTTP en vuelo más allá de la ventana (clase
   18276 ms: el intento no debe exceder el bound duro) y fake 429 inmediato
   (1 intento, `cause=rate_limited`, 0 ficheros tocados). El fake actual de
   `DeadlineExceededError` instantáneo no basta (Root Cause §C).
5. Aceptación: gate bajo 429 sostenido ⇒ aborta en el primer intento con su
   causa; gate bajo lentitud sin 429 ⇒ los 3 intentos acotados por el bound
   duro (suma ≤30 s + overhead de cancelación declarado); `search` bajo 429 ⇒
   clasificación `rate_limited` en segundos, no `timeout` a los 120 s.

### D — Pins TODO (Python + Rust + maturin): Phase 3

Decisión del dueño: **TODO**. Últimas verificadas el **2026-12-16** contra
PyPI/crates.io/índices PyTorch. «SUBIR CON TEST» = subir solo con su test
dirigido en verde en la misma entrega.

| Componente | Actual (beta.19) | Última verificada 2026-12-16 / acción | Fuente / nota |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | **1.4.0 — SUBIR CON TEST DIRIGIDO/spike** | PyPI. Usa imports privados **sin verificar en 1.4.0**: `cocoindex._internal.deadline.DeadlineExceededError` (`app.py:62`) y `default_env_loop` (`app.py:63`) |
| `mcp` | 2.3.0 | 2.3.0 — mantener | PyPI (última de la serie) |
| `markitdown` | 0.1.9 | 0.1.10 — con `test-converter` en verde | PyPI |
| `litellm` | constraint `>=1.110.4,<1.111` | **1.113.5** — dispara revisit de ADR-018 (`docs/adr/adr-018-…:71-72,141-142` exige ADR nuevo al cambiar el rango) | PyPI |
| `torch` (extras `cpu`, `rocm714`) | 2.14.1 | **2.15.0** | Índices PyTorch (cpu / rocm7.14) |
| `torch` (extras `cu126`, `cu130`) | 2.14.1 | **Sin 2.15 en los índices cu126/cu130** ⇒ pin divergente por extra (CUDA se queda en 2.14.1) o CUDA intacto hasta que exista | Índices PyTorch verificados: no hay 2.15 para cu126/cu130 |
| `rocm` (extra `rocm714`) | 7.14.* | 7.14.1 — ya última | Índice rocm7.14 |
| `pillow` | `>=13.0.0` (constraint) | 13.0.0 — ya última | PyPI |
| `filelock`, `soupsieve`, `opentelemetry-api` | suelos en constraint-dependencies (`obsidian-workspace/.tepochcalli/pyproject.toml:110`) | subir suelo a la última | PyPI |
| `sentence-transformers` | vía extra `cocoindex[sentence-transformers]` (sin pin directo) | **6.3.0** | PyPI; fuerza `transformers` 5.27.1 |
| `transformers` | transitivo | **5.27.1** | PyPI; fuerza `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 (pineado por `HF_PIN`) | **2.7.0 (major)** — alinear el venv con `HF_PIN` (`hf_cli.rs:30`, tests `:337,359,379`) y re-verificar `snapshot_download`/doc nueva | PyPI; la guía 1.33.0 citada en AGENTS.md ya no aplica tal cual |
| `lancedb` | 0.42.1 (transitivo vía extra) | subir con el relock | PyPI (transitivo) |
| `pyarrow` | 26.0.1 (transitivo) | subir con el relock | PyPI (transitivo) |
| `mypy` (dev) | 1.20.2 | **2.4.1 (major)** — `just python-typecheck` con `--strict` | PyPI |
| `ruff` | 0.17.1 — **DOBLE pin** (`pyproject.toml` dev + `Justfile:46-47` vía `uvx ruff@0.17.1`) | **0.17.7** — mover los dos pins a la vez | PyPI |
| `pytest`, `coverage`, `pytest-xdist` (dev) | sin pin / suelos | subir a últimas | PyPI |
| `dialoguer`, `tar`, `tracing*` (Rust) | `0.12`, `0.4`, `0.1`/`0.3` en rango | **últimos en rango** (0.12.1, 0.4.47, tracing últimos) — `cargo update` sin tocar `Cargo.toml` | crates.io |
| `indicatif`, `libc`, `thiserror`, `tempfile` (Rust) | en rango | ya últimas en rango | crates.io |
| `signal-hook` (Rust) | 0.3 | **0.4.6 — SUBIR CON TEST** (ruta SIGINT: exit 41 / rollback) | crates.io (major) |
| `sha2` (Rust) | 0.10 | **0.11.3 — SUBIR CON TEST** (verificación SHA-256 de `uv`; elimina el duplicado que hoy deja el lock) | crates.io (major) |
| `sysinfo` (Rust) | 0.36 | **0.40.5 — SUBIR CON TEST** | crates.io (major) |
| `ureq` (Rust) | 3 (lock 3.6.0) | 3.6.0 — **SUBIR CON TEST + `just rust-smoke`** | crates.io |
| `maturin` | 1.15.0 en 3 sitios (`crates/tepochcalli/pyproject.toml:9`, `Justfile:463`, `wheels.yml:69`) | **1.16.0** en los tres, re-probando el shortcut de `Justfile:458-462` | PyPI |
| `uv` | 0.12.9 | **0.13.16** — slice separado (quirk `UV_PROJECT_ENVIRONMENT`, `Justfile:23-27,41-42`) | GitHub Releases de astral-sh/uv |

Licencias de las directas, sin copyleft en ninguna: `cocoindex` Apache-2.0;
el resto MIT / MIT-or-Apache. **Huecos declarados**: auditoría OSV/CVE del
árbol relockeado sin verificar; toolchain Rust/Actions sin verificar.

Procedimiento Phase 3 (solo recetas `just`, en este orden):

1. **ADR-029 nuevo de refresco de pins** (refina ADR-011/018/020/027/028;
   ADR-018 exige ADR nuevo al cambiar el rango de `litellm`) **antes** de
   tocar una sola versión.
2. `just payload-lock` (`Justfile:349-350`) e inspeccionar el diff de
   `uv.lock` completo (transitivos incluidos).
3. `just rust-update <crate>` (`Justfile:341-342`) **una crate por llamada**,
   mirando el delta de `Cargo.lock` en cada una.
4. `just python-sync`, y gates en cadena: `just quality` → `just
   test-converter` → `just test-engine` → `just test-mcp-tools` / `just
   test-mcp-wire` → `just test-acceptance` → `just bench-smoke` → `just
   rust-ci` → `just rust-wheel-verify` → `just third-party`.
5. **Hueco**: no existe receta de refresco transitivo total ni de auditoría
   OSV — si se quieren en este cambio, se añade la receta en el mismo cambio
   que la usa (regla Justfile-first), no se ejecuta `uv`/`cargo` a mano.

### Benchmarks README pendientes (texto exacto propuesto — NO aplicado)

El [README](../../README.md) suma estas filas solo cuando el dueño autorice
editarlo (§Performance, tras las filas API actuales de `README.md:563-565` y
el bullet de `README.md:568`); este diagnóstico **no toca el README**:

Fila propuesta (tras `README.md:565`):

```markdown
| OpenCode AI `text-embedding-3-small` (1536 dims), beta.19 | Refresh: 5 PDFs (16+335+444+952+1313 = 3060 pp), 4983 new rows (1315→6298) | 43m28s (2607.5 s) | 5327 requests; 2.0M input tokens; 0 output | $0.04 |
```

Bullet propuesto (tras `README.md:568`):

```markdown
- **Field note (beta.19, NTFS-3G/FUSE):** persisted probe 461 ms vs gate attempt 1 at 1313 ms in the same run; `markitdown` extraction ran concurrently at 19.7–520.9 s per PDF (25% core-time, 1730 s total) while embed+chunking+sealing took ≈75% core-time (≈5062 s). ≈1 request per chunk (≈401 tok/chunk, 4983 new chunks ⇒ 5327 requests incl. probes/retries): the pinned `cocoindex` op batches 64/input when calls overlap, but the per-document loop awaits sequentially, so nothing grouped. The btrfs/NVMe table above is therefore **not comparable** to this NTFS field run; tokens/cost are provider-reported (panel: 5327 requests, 2.0M input, $0.04) and invariant under batching.
```

## Workarounds

Sin workaround aplicado ni probado en campo para A/B/C; mitigaciones
operativas conocidas, a sabiendas de su coste:

> ⚠️ **WORKAROUND (temporal, sin garantía)**
>
> - A: aceptar el coste una vez — tras ese Update el `venv` ya es uniforme
>   `cpu` y los siguientes no pagan el flip; no hay flag para saltárselo.
> - B: ninguna que reduzca requests sin tocar código; indexar de noche o por
>   tandas no cambia el total (4983 chunks nuevos se pagan igual).
> - C: reintentar fuera de la ventana de rate-limit del proveedor; el error
>   reportado (`timeout`/`latency_gate`) no debe leerse como causa raíz.

## Recurrences

El gate 429 disfrazado es **recurrencia** del caso beta.18: se cita, no se
reescribe. La evidencia y la política de intentos quedaron cerradas en
[beta18-field-report §8](beta18-field-report.md) (en especial §8.3(b/c),
D-ATTEMPTS) y en [spec-mcp-server](../../specs/spec-mcp-server.md):481 — allí
ya constaba que `DeadlineExceededError ⇒ timeout` pierde el 429 y que la op
reintenta sin leer `Retry-After`. Lo **nuevo** en beta.19 es doble: (1) los
`attempts_ms` **superan el deadline prometido** (38 303 > 30 000 ms), y
(2) **`search` miente además de tardar** (antes solo tardaba).

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-12-15 | [beta18-field-report §8](beta18-field-report.md) (D-ATTEMPTS, §8.3) | Mismo 429 perdido por deadline y mismos reintentos sin `Retry-After`; en beta.19 el gate además excede su cota prometida y `search` clasifica `timeout` un 429 |
| 2026-12-16 | Este diagnóstico (§C) | La cota D-GATE2 falsada como dura y el fake instantáneo que la ocultaba quedan declarados; fix propuesto single-shot con bound duro verificado en el pin |

## Verificaciones obligatorias (Phase 2/3)

Nada de lo siguiente está verificado todavía; cada punto bloquea la decisión
que lo cita hasta cerrarse con evidencia (probe, test dirigido o API del pin):

- **Batch contra el gateway `opencode.ai`**: ¿acepta `input` como array de
  64 ítems y con qué límites reales? (Los de OpenAI — ≤2048 ítems, ≤300 000
  tok/request — no son los del gateway.) Probe batch-64 antes de fijar tamaño,
  fallback 32 (§B paso 3).
- **Cancelación real del pin**: ¿`wait_for(threshold)` sobre el `await` del
  gate cancela la HTTP en vuelo en `cocoindex 1.0.25`, o solo abandona la
  espera? (§C paso 2.)
- **`num_retries=0` en el passthrough de `litellm`**: ¿admite la versión
  pineada (1.110.4) desactivar reintentos por llamada? Sin confirmar, la
  forma 3a de `search` no es elegible (§C paso 3).
- **Imports privados de `cocoindex` 1.4.0**: `cocoindex._internal.deadline.DeadlineExceededError`
  y `default_env_loop` ¿siguen existiendo con esa ruta/firma? Spike o test
  dirigido antes de subir desde 1.0.25 (§D).
- **METADATA de `torch` 2.15 + textos `rocm 7.14` y conjuntos CC**: confirmar
  en los índices (no en agregadores) que `cpu`/`rocm714` tienen 2.15 y que
  `cu126`/`cu130` no, y los rangos de compute capability que cada extra cubre,
  antes de fijar el pin divergente por extra (§D).

## References

- Diagnósticos previos: [diagnosis-template](diagnosis-template.md) (formato) ·
  [beta18-field-report §8](beta18-field-report.md) (D-GATE2/D-FILE2 +
  D-ATTEMPTS §8.3: el 429 perdido y los reintentos sin `Retry-After` ya
  declarados) · [beta17-field-report](beta17-field-report.md)
- Specs: [spec-mcp-server](../../specs/spec-mcp-server.md):430 (D-GATE2),
  :463-464 (backoff sin `Retry-After`), :480-481 (gate 30 s y
  `cause=timeout` al perder el 429) ·
  [spec-rag-engine](../../specs/spec-rag-engine.md):482 (misma afirmación de
  cota) · [spec-installer-wizard](../../specs/spec-installer-wizard.md) (V-19)
- Código citado (wizard): `crates/tepochcalli/src/application/installer_venv.rs:84-103`
  (`sync_extra`), `:107-122` (`sync_args`), `:132-167` (`run_deps_sync`) ·
  `embedder_config.rs:235-266` · `embedder_types.rs:78-83` ·
  `cli/install_venv_deps.rs:125` · `application/update.rs:248,328-334,370-379` ·
  probe del wizard `embedder_probe.rs:63-90`, `http.rs:233-238`
- Código citado (flow/MCP):
  `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/app_chunks.py:244-245,252-254,276-284,297-298,469-495`
  · `app.py:222-225,262-295,508-523` · `config.py:385-399`
  (`provider_cause_token`) · `mcp/tepochcalli_mcp/tools/search.py:127,137-141` ·
  `embedder.py:322-326,369-380` · `errors.py:131-144` · `backend.py:268-273` ·
  `lancedb_reader.py:226` · `__main__.py:464-468`
- Pins: `obsidian-workspace/.tepochcalli/pyproject.toml:14,21,26,42-48,110,114` ·
  `crates/tepochcalli/Cargo.toml:20-38` · `crates/tepochcalli/pyproject.toml:9`
  · `Justfile:23-27,41-47,341-342,349-350,458-463` · `wheels.yml:69` ·
  `hf_cli.rs:30` (+ tests `:337,359,379`) · ADR-011/018/020/027/028
  (`docs/adr/`)
- Campo beta.19 (fuente §B): panel del proveedor — 5327 requests, 2.0M input
  tokens, $0.04; log local del gate (intento 1: 1313 ms;
  `attempts_ms=[18276,10006,10021]`); probe persistido 461 ms. Tabla API
  vigente: [README §Performance](../../README.md)
- Fuentes externas 2026-12-16: PyPI (cocoindex 1.4.0, mcp 2.3.0, markitdown
  0.1.10, litellm 1.113.5, sentence-transformers 6.3.0, transformers 5.27.1,
  huggingface-hub 2.7.0, mypy 2.4.1, ruff 0.17.7, maturin 1.16.0) · crates.io
  (signal-hook 0.4.6, sha2 0.11.3, sysinfo 0.40.5, ureq 3.6.0) · índices
  PyTorch cpu/cu126/cu130/rocm7.14 (torch 2.15.0 solo donde existe) · límites
  de la API de embeddings de OpenAI vía Context7 (≤2048 ítems, ≤300 000
  tok/request, 8192 tok/input) · deadline cooperativo de `cocoindex` vía
  Context7

## 9. Cierre beta.20 — resultado y verificación

Causa raíz original: sobre pins envejecidos, Update sincronizaba el venv aunque el embedder
no cambiara (flip de `extra` no anunciado), el indexado API emitía un request por chunk y el
gate/`search` no trataban con honestidad un 429 (intentos ≥30 s y `cause=timeout`).

- **Solución por frente:** Update conserva el `extra` efectivo (marker `.installed-extra` o
  derivado del `torch-*.dist-info`), U5 lo reutiliza sin sonda y el flip se anuncia dentro de
  V-19; `config embedder` solo toca TOML+marker. Batch de embeddings en ventanas de 64 sobre
  el batcher de la op (transporte `[1,63]`×ventana, 150 chunks ⇒ 6 requests; tokens/coste
  invariantes). Gate single-shot con bound duro: 429 al primer intento ⇒ `rate_limited` en 1
  intento; solo la lentitud consume 3 intentos (suma ≤30 s + overhead). `search` en forma 3b
  directa (`_DirectLiteLLMOp`) emite el 429 en segundos. Pins refrescados (ADR-029 *Accepted*,
  FTR 2026-12-16: cocoindex 1.4.0, markitdown 0.1.10, litellm 1.113.5, torch divergente
  `cpu`/`rocm714` 2.15.0 vs `cu126`/`cu130` 2.14.1, hub 2.7.0, mypy 2.4.1, ruff 0.17.7,
  maturin 1.16.0, uv 0.13.16) y chunking 1.4.0 con `heading_for_chunk` (reindex requerido).
- **Serie de cierre:** `4bb5aee` bump, `1ee8113` docs T26, `1d9b769` Rust corrector (F-1
  flip→U5, a11y V-19, symlink, marker, tests), `4db3332` Python corrector (gate headroom,
  pre-import, tests G1/G2/G5/G6/G14/G16/G12, spec local; G15 es Rust), `5e10eff` docs
  corrector, `ae85c0f` T27 parcial. HEAD `ae85c0f`.
- **Reviews 2.ª pasada:** code-reviewer GO (0 Critical/0 Important), security-auditor GO
  (0 Critical/High/Medium; 1 Low preexistente), test-engineer GO (gaps cubiertos),
  dependency-manager GO (OSV 0/213 Python + 0/180 Rust), a11y GO consola.
- **Gates:** `just quality` 957 passed (ruff/fmt/mypy 46/clippy), `rust-ci` EXIT 0,
  `rust-smoke` EXIT 0, `test-engine` 85, `test-converter` 12, `test-mcp-tools` 82,
  `test-mcp-wire` 33 (composición desde CP-B20-4), `test-acceptance` 10, `bench-smoke` PASS
  Δ2591 ms (índice frío 167 426 ms, scanned=50 indexed=50), `md-lint` 0/92, `mermaid-check`
  OK, `rust-wheel-verify` OK (rueda local 14.924.359 B, payload 956 = `git ls-files`, uvx OK).
- **Publicación:** `0.1.0-beta.20` solo en PyPI (`just pypi-publish-beta`, confirmación
  stdin) — `tepochcalli-0.1.0b20-py3-none-manylinux_2_39_x86_64.whl`, 14 924 359 B,
  `upload_time` 2026-12-16T22:38:31Z, sha256
  `7037f830dd673a99876ec922750906e57007d0d4cbd9a4fb8f6451f55fb45e05`; probe
  `uvx --refresh --from tepochcalli==0.1.0b20 tepochcalli --version` → `tepochcalli
  0.1.0-beta.20` (1.ª falló por propagación, 2.ª OK tras 20 s). Cero tag, cero GitHub
  Release, cero push.
- **Residuales honestos:** `just ci` completo y `just coverage` **no ejecutados** (decisión
  expresa del dueño al autorizar publicación PyPI-only; suites de módulo verdes por
  composición a lo largo del hotfix); Low preexistente (traceback local MCP en excepción no
  clasificada); `search` 3b pierde resiliencia ante 429 transitorio; marker no gitignored en
  vaults viejos; TOCTOU teórico del marker; `verify_installation` fallido post-sync sin test;
  `installer_venv.rs` 1226 líneas (deuda); artefactos posteriores al FTR fuera de alcance
  (torch 2.16.0+cpu, mypy 2.5.0, litellm 1.114.0).

---

*Diagnosis created by `/diagnosis` (Phase 1). Update this file if the fix reveals additional insights.*
