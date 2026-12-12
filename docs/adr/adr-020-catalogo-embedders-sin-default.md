# ADR-020: Catálogo de embedders sin modelo default — el contrato no conoce el modelo

* **Status:** Accepted 2026-12-01 — el FTR lo concedió el dueño el 2026-12-01; la decisión 2
  (`custom_code`/`trust_remote_code`, incluido el bloqueo tipado bajo `--non-interactive`) queda
  **refrendada** (patrón: ADR-014/015 nacieron *Proposed* el 2026-11-18 y quedaron *Accepted* el
  2026-11-19)
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (dueño; pantallas V-10…V-13 y orden de 2026-12-01 de quitar el
  default); Arquitecto (redacción)
* **Consulted:** `obsidian-workspace/.tepochcalli/.venv/…/huggingface_hub` **1.33.0** leído en la
  fuente instalada (2026-12-01): `file_download.py:2003,2042-2045,317-321,343,377-378,441-445,488-493,182-205` ·
  `_snapshot_download.py:262-279` · `errors.py:486` · `constants.py:169,341` ·
  [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) §4 · [ADR-007](adr-007-seleccion-embedder-instalacion.md)
  D7.1 · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) §2.2/§2.3 ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.5 (un solo embedder)
* **Informed:** autor del wizard (Rust), mantenedor del flow (`tepochcalli_flow.model_store`), QA,
  autores de docs/BACKLOG.md §4 (re-numeración D-011/D-012/D-013)
* **Traceability:** [spec-embeddings](../../specs/spec-embeddings.md) §Enmienda 2026-12-01 ·
  [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Enmienda 2026-12-01 ·
  [ADR-019](adr-019-asistente-cli-consola.md) (hermana: quién pinta el progreso) ·
  [ADR-021](adr-021-config-tepochcalli-toml.md) (hermana: dónde vive `revision`/`api_key`)

> **Nota de alcance:** este ADR **REEMPLAZA el modelo default preseleccionado** de
> [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) §4 (la elección de `paraphrase-multilingual-MiniLM-L12-v2`
> como default del sistema) y la **D7.1** de
> [ADR-007](adr-007-seleccion-embedder-instalacion.md) §4.1 («menú «Embedding provider» con default
> preseleccionado»; recordatorio: ADR-007 ya reemplazó en su día solo ADR-006 §4.1). ADR-006 y ADR-007
> quedan **byte-idénticos** (no se re-editan *Accepted*): MiniLM sigue siendo **fila del catálogo**, no
> default del contrato. Consecuencia administrativa: **obliga a re-numerar D-006 y D7.1** en
> docs/BACKLOG.md §4, que escribe otro agente con el vocabulario acordado `D-011`/`D-012`/`D-013`.
> Además **refuta una afirmación del código vigente** (§4.6) sin re-escribir
> [ADR-016](adr-016-resiliencia-offline-y-rollback.md).

## 1. Context and Problem Statement

El contrato del wizard y del flow **hardcodea el modelo**: `presets.toml:9-10` fija `size_mb`/`disk_mb`,
`config/presets.toml` pinea una `revision` y la salida 1 del menú D7.1 está preseleccionada. Con ello,
los números que ve el usuario son `declarado` por un mantenedor, no `medido` por la máquina, y el
catálogo manda sobre la realidad del repo de HuggingFace.

Al preparar el flujo destino V-10…V-13 se verificó contra la fuente pineada
(`huggingface_hub` **1.33.0**, transitiva vía `uv.lock:1071-1073`, **no declarada** en el
`pyproject.toml` del vault) que tres cosas dadas por ciertas no lo son:

1. **No hay reanudación entre procesos.** El fichero parcial se llama
   `<stem>.<nonce-uuid>.incomplete` (`file_download.py:2003`) —el nonce es único por corrida— y el
   `finally` lo borra: *«On failure, do not keep a partial file around: it could not be reused anyway
   since the temporary name is unique to this download»* (`file_download.py:2042-2045`). Dentro de una
   misma corrida sí hay reintento con cabecera `Range:` hasta 5 veces
   (`file_download.py:343,377-378,467-483`). `resume_download` y `local_dir_use_symlinks` **no existen**
   en 1.33.0.
2. **El total del porcentaje puede no existir.** Si `Content-Encoding ≠ identity` el tamaño sin
   comprimir no es conocido y la librería devuelve `None` (`file_download.py:317-321`): una barra con
   `total=None` no puede imprimir porcentaje honesto.
3. **La verificación post-descarga es de tamaño, no de re-hash** (`file_download.py:441-445,488-493`);
   la integridad fuerte la da Xet (content-addressable), no `huggingface_hub`.

Falta además una definición de «default»: los mockups V-11/V-12 piden al usuario un **ID** (de HF o del
proveedor de API), así que preseleccionar MiniLM contradice la pantalla canónica.

## 2. Decision Drivers

* **El contrato no conoce el modelo:** ningún número, ni el denominador del progreso, ni el prefiltro
  de archivos, ni la cota de disco puede salir de un literal del catálogo.
* **Reproducibilidad:** `revision` SIEMPRE commit SHA de 40 hex. Con SHA, y ya cacheado, la librería
  **no hace red** (`_snapshot_download.py:262-279`: `REGEX_COMMIT_HASH.fullmatch(revision)` salta
  `repo_info`); con branch o tag el repo es mutable y el snapshot materializado puede no ser lo pineado.
* **Honestidad de cifras (ADR-008 D8.1):** `medido`/`estimado`/`declarado` etiqueta cada número.
* **Un solo embedder (ADR-011 §4.5):** cambiar dims exige re-index completo — LanceDB no mezcla
  dimensiones (consecuencia registrada en ADR-006 §6 y spec-installer-wizard §Swap).
* **Prerrequisito F1:** RAM ≥ 8 GB; si una ID escrita a mano excede el piso, la pantalla lo dice con la
  cifra medida antes de bajar el primer byte (la orientación es el badge, no una fila del catálogo).
* **Cero dependencia nueva:** `huggingface_hub` ya está en el lock como transitiva de `cocoindex`/
  `sentence-transformers`; no se declara, se lee su comportamiento.

## 3. Considered Options

* **Option A — sin default: contrato derivado del repo, IDs de ejemplo solo en el prompt (elegida).**
* **Option B — mantener MiniLM preseleccionado** (estatus quo de ADR-006/007 D7.1).
* **Option C — default derivado del hardware detectado** (elegir modelo según RAM/VRAM).
* **Option D — resolver `revision` a branch/tag `main`** y dejar que HF resuelva el SHA en runtime.

## 4. Decision Outcome

**Chosen option: A**, porque es la única que satisface a la vez la pantalla canónica (V-11/V-12 piden
un ID), el prerequisito F1 (el usuario ve qué pide el modelo antes de bajarlo) y la política de cifras:
el contrato deja de depender de literales del catálogo.

### 4.1 Sin modelo default preseleccionado

El menú de embedder **no preselecciona** ningún modelo. `paraphrase-multilingual-MiniLM-L12-v2`
(384 dims, ~470 MB, CPU) queda como **fila del catálogo** con su `revision`
`e8f8c211226b894fcb81acc59f3b34ba3efd5f42`; elegir provider/modelo es decisión explícita del usuario.
Esto **sustituye** el default de ADR-006 §4 y la preselección de ADR-007 D7.1 sin re-editarlos.

**`recommended_flag` sale del contrato** (decisión explícita del dueño el 2026-12-01; sustituye la
recomendación que la primera redacción de este ADR había dejado en su §Preguntas abiertas). Medido en
`crates/tepochcalli/src/config/presets.toml`: `:3` `name = "MiniLM multilingüe (default)"`, `:14`
`recommended_flag = true`, `:30` `recommended_flag = false`. Destino:

* Se **retira el campo `recommended_flag`** y el sufijo «(default)» del `name`: si nada marca una opción
  por omisión, no queda un segundo mecanismo de preselección disfrazado de dato.
* **ADR-007 D7.2** («`recommended_flag`: Marca RECOMENDADO / pre-seleccionado (exactamente un preset)»)
  queda **reemplazado en ese punto** por este ADR: se enlaza [ADR-007](adr-007-seleccion-embedder-instalacion.md),
  no se re-edita. Lo demás de D7.2 (catálogo como datos, `presets.toml` embebido vía `include_str!`) sigue.
* La orientación al usuario **no desaparece**: pasa a ser solo el badge `Recomendable: ✅/⚠️/⛔` de las
  pantallas, calculado con **peso medido + hardware del host** (instantánea del dueño `:172,:205,:261`),
  que es la regla D8.2/D8.3 ya vigente — advertir, nunca bloquear.

### 4.2 Los IDs citados son EJEMPLOS del prompt, no filas contractuales del catálogo

Verificado en la instantánea del dueño: `docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md:287`
dice «Ingrese ID del modelo embedder de HuggingFace (**e.g.** `mistralai/Mistral-Multimodal-Embed-1B`)» y
`:313` «Ingrese ID del modelo embedder de tu OpenAI API (**e.g.** `qwen3-embedding-8b`)». Son **texto
ilustrativo del prompt**: el contrato no exige que ninguno de los dos exista en `presets.toml`, ni que
se puedan instalar. Lo que el contrato sí fija es el camino: el usuario escribe un ID, pasa el filtro de
etiquetas y el gate `test-embed`, y los números que ve se miden en ese momento.

Si una de esas dos IDs se lista algún día como sugerencia, sus cifras van etiquetadas
`declarado (API HF, 2026-12-01)` y **sin promesa de instalabilidad**:

| ID citada como ejemplo | Parámetros / pesos (declarado) | SHA de la revisión a pinear si se adopta | Etiquetas HF | Límite que hay que decir |
| --- | --- | --- | --- | --- |
| `mistralai/Mistral-Multimodal-Embed-1B` | 1.241.620.224 params BF16 ⇒ ~2,48 GB | `bfdaf7bd6fd65a1c3c5cbb3cecf884ce153751ff` | `embeddings`, `multilingual`, `sentence-transformers`, **`custom_code`** | repo mutable (`lastModified` 2026-12-01T16:42:58Z) ⇒ SHA obligatorio; **no carga sin `trust_remote_code`** (§4.4) |
| `Qwen/Qwen3-Embedding-8B` | 7.567.295.488 params BF16 ⇒ ~15,1 GB en 4 shards; **4096 dims** | `1d8ad4ca9b3dd8059ad90a75d4983776a23d44af` | `text-embeddings-inference`, `sentence-transformers` | **excede el prerequisito F1 (RAM ≥ 8 GB: bf16 pide ~16 GB)**; con 4096 dims exige re-index completo (LanceDB no mezcla dims) |

La fórmula canónica de RAM sigue siendo `params × 4 bytes × 1.3` (ADR-008 D8.1) para fp32; en bf16 los
pesos son ~2 bytes/param, de ahí las cifras de arriba. **Ninguna fila se preselecciona** (§4.1).

### 4.3 Ningún número del contrato depende del modelo

| Superficie | Regla nueva | Fuente del número |
| --- | --- | --- |
| `allow_patterns` de la descarga | se deriva de **lo que lista el repo** (pesos + `config.json` + tokenizer); excluye duplicados `onnx/`, `openvino/`, `tf/`, `pytorch/` | `list_repo_tree(revision=<sha>)` |
| Peso total a bajar | NUNCA el `size_mb`/`disk_mb` de `crates/tepochcalli/src/config/presets.toml:9-10` | `snapshot_download(..., dry_run=True)` → `DryRunFileInfo.file_size` / `will_download` / `is_cached` (`file_download.py:182-205`) |
| Denominador del % de descarga | total = suma de `file_size` de lo que `will_download` es `True`; **si el total no existe (compresión), no hay %: se muestra estado** | `dry_run` antes del primer byte; fallback `list_repo_tree` → `size` por fichero |
| Badges 💾 / 🧠 / 🎮 para IDs fuera del catálogo | pasan de `declarado` a `medido` (RSS del gate test-embed + disco real de `models/`) | gate ya existente (spec-embeddings §Tres fuentes) |
| Nombre del directorio estable | `<models>/<slug>@<sha>/` con SHA de 40 hex exigido | invariante T6/D59, reforzada |

Dato que justifica el filtro: **el repo completo de MiniLM son 4,62 GB frente a los 470 MB del preset**
—si el patrón de descarga es «todo el repo», el `declarado` del catálogo miente por 10×.

### 4.4 Guarda de `custom_code` / `trust_remote_code` — **decidido: denegar por omisión, con advertencia y confirmación** (dueño 2026-12-01)

El filtro de etiquetas de V-11 (acepta `other=embeddings`, `other=text-embeddings-inference`,
`other=text-embeddings`, `other=embedding`) **NO es una guarda de seguridad**: un modelo etiquetado
`embeddings` puede exigir `trust_remote_code=True` y entonces **ejecuta Python escrito por el autor del
repo dentro del venv del vault**. `embeddings` ✓ no implica seguridad: el filtro decide *validez de
candidato*, no *confianza*.

Contrato del wizard y del flow:

1. **`trust_remote_code` deshabilitado por defecto** (denegar por omisión).
2. Si el repo elegido trae la etiqueta `custom_code` **o** un `auto_map` en su `config.json`, el wizard
   debe: (a) **listar los ficheros `.py` que se van a ejecutar**; (b) **exigir confirmación explícita**
   del usuario con la advertencia visible (nombra el repo, el SHA y que el código es de un tercero);
   (c) **forzar pineo por commit SHA de 40 hex** — nunca branch ni tag; (d) **dejar constancia de la
   concesión** en `.tepochcalli/tepochcalli.toml` (`[embedding] trust_remote_code = true`,
   [ADR-021](adr-021-config-tepochcalli-toml.md)) para que la re-entrada y `rag_status` la reporten.
3. La fila `custom_code` del catálogo es **bandera visible**, no metadato silencioso.

Caso concreto que motivó la decisión: `mistralai/Mistral-Multimodal-Embed-1B` define
`model_type: mistral_contrastive` con `auto_map` hacia `configuration_mistral_contrastive.py`,
`modeling_mistral_contrastive.py`, `image_processing_mistral_contrastive.py` y
`processing_mistral_contrastive.py`. **Sin `trust_remote_code` no carga**, así que una denegación absoluta
lo dejaría fuera del catálogo; el repo además es mutable (`lastModified` 2026-12-01T16:42:58Z), que es
por lo que (c) es obligatorio.

Riesgo residual **declarado con nombre**: el código del autor, una vez concedido, corre en el venv del
vault y puede leer `00-resources/` (el material del investigador), `.tepochcalli/db/` (el índice) y el
propio `.tepochcalli/tepochcalli.toml`, que lleva la **API key en claro**
([ADR-021](adr-021-config-tepochcalli-toml.md)). Por eso la advertencia **no es opcional** ni puede
sobreentenderse.

**`--non-interactive` ante un candidato que exige `trust_remote_code`: bloquear y fallar tipado**
(dueño 2026-12-01). Sin TTY no hay a quién confirmar, así que la denegación por omisión es absoluta:

* El wizard **no descarga ni materializa** ese modelo en modo `--non-interactive` (CI, re-instalación,
  `--offline` con candidato nuevo): falla con el error tipado de candidato rechazado — banda de modelos
  de `domain/error.rs:89-111`, **sin abrir código de salida nuevo** (la matriz queda intacta)— y con la
  acción correctiva explícita: volver a la corrida interactiva y ejecutar `tepochcalli config embedder`.
* **La concesión no se hereda silenciosamente:** `[embedding] trust_remote_code = true` escrito en una
  corrida interactiva previa **no** autoriza una descarga nueva en no-interactivo; esa descarga exige
  re-advertencia y, sin TTY, falla como arriba. Lo único que la constancia autoriza sin preguntar es
  **cargar el snapshot `<slug>@<sha>/` ya materializado** — es decir, el runtime del MCP (`search`,
  `index_refresh`) sigue funcionando en proceso headless; si no, la denegación rompería el vault ya
  instalado.
* Coherencia con `--non-interactive` vigente: la regla de spec-installer-wizard §TUI (D23) —«falla con
  error tipado si le falta una respuesta»— es la misma familia; `custom_code` es un caso particular.

Requisito verificable (prueba de aceptación, tajada 6 de
[ADR-019](adr-019-asistente-cli-consola.md) §4.4): un fixture con `auto_map` servido por mirror local
(sin red) corrido con `--non-interactive` ⇒ salida tipada de la banda 43-45, cero escritos en
`.tepochcalli/models/`, cero peticiones de red fuera del loopback, y el panel nombra `tepochcalli
config embedder` como re-entrada. El mismo fixture en modo interactivo, tras confirmar, sí materializa.

### 4.5 Modo API: el ID es del proveedor, no de HuggingFace

El modo API (V-12) apunta a OpenCode Go `https://opencode.ai/inference/go/openai/v1/embeddings` con
`Authorization: Bearer $OPENCODE_API_KEY`, modelos `text-embedding-3-small`, `qwen3-embedding-8b` y
`gemini-embedding-2`. Consecuencia de vocabulario: el ejemplo `qwen3-embedding-8b` de V-12 es un **ID de
Go**, no de HF — **la validación de etiquetas HF no aplica al modo API** (no hay repo que consultar; la
validación real es un test-embed contra el endpoint con la clave del usuario). La guarda anti-exfiltración
ya vigente (rechazar `://`, `http`, `@` dentro de `model`, `config.py:357-369`) sigue aplicando.

### 4.6 Refutación documentada: la caché «reanudable» es FALSA

El texto vigente afirma que la descarga sobrevive a una cancelación y reanuda:

* `flow/tepochcalli_flow/model_store.py:9-12` — «una caché ESTABLE dentro de `<models>/.cache/<slug>@<sha>/`,
  **reanudable tras una cancelación**»; y `:98` — «shortcut: la caché HF es reanudable».
* `application/embedder_gate.rs:102` («`purge_partials` la conserva para reanudar»), `:116-118`
  («Caché HF reanudable del flow … para que la próxima corrida reanude el blob parcial») y el assert de
  `:243-244` («`.cache/` se conserva **para reanudar**»).

En `huggingface_hub` 1.33.0 eso es **imposible**: el nombre del parcial lleva un nonce por corrida
(`file_download.py:2003`) y el `finally` lo elimina (`:2042-2045`). Lo que sí sobrevive es lo ya
**terminado**: los blobs completos en caché y el directorio estable `<slug>@<sha>/` no se tocan, así que
una re-ejecución **omite los ficheros ya bajados** (eso es lo que hoy se observa y se confundió con
reanudación). Corrección: la semántica canónica es **«reintentable a nivel de fichero, no reanudable a
nivel de byte»**. Esto **no reescribe** [ADR-016](adr-016-resiliencia-offline-y-rollback.md): su §2.2/§2.3
(«se eliminan los artefactos parciales», «se verifica que no quedan restos») es justo lo que la librería
hace; el ADR queda **refrendado** y es el código quien se alinea. Consecuencia viva: el progreso de V-13
no puede prometer «se reanuda», solo «lo ya bajado no se repite».

Detalle clasificado: `IncompleteSnapshotError` existe en 1.x (`errors.py:486`) y **no está nombrado** en
`_DOWNLOAD_ERROR_NAMES` (`flow/tepochcalli_flow/__main__.py:45-59`), pero la taxonomía **sí lo captura**
porque `classify_embed_error` (`:66-77`) cruza el MRO (`{base.__name__ for base in type(exc).__mro__}`) y
la clase hereda de `LocalEntryNotFoundError`, que sí está en el conjunto. Se exige **test de regresión**
de ese hecho, no añadir el nombre al frozenset.

## 5. Pros and Cons of the Options

### Option A — sin default: contrato derivado del repo, IDs de ejemplo en el prompt (elegida)

* ✅ **Pros:** el contrato es agnóstico; cifras `medido`/`dry_run` en vez de `declarado`; reproducible
  por SHA (con SHA cacheado, cero red); coherente con V-11/V-12; la guarda `custom_code` se puede auditar.
* ⚠️ **Cons:** se pierde el «ready-to-use cero-decisión» de ADR-006 (hay que elegir); obliga a
  re-numerar D-006/D7.1 en BACKLOG §4; `dry_run` añade una llamada de red antes de la descarga.
* ⚖️ **Neutral:** `presets.toml` pasa de ser **fuente de los números** a referencia curada sin cifras
  canónicas ni marca de recomendación; `size_mb`/`disk_mb` quedan como documentación humana.

### Option B — mantener MiniLM preseleccionado

* ✅ **Pros:** camino feliz cero-decisión (la razón original de ADR-007 D7.1); cero cambios.
* ⚠️ **Cons:** contradice las pantallas V-11/V-12; deja el contrato atado a `size_mb` del catálogo;
  no fuerza el pineo de SHA en repos mutables.
* ⚖️ **Neutral:** es lo que hay hoy; mantenerlo no arregla la caché «reanudable».

### Option C — default según hardware detectado

* ✅ **Pros:** «elige bien por mí».
* ⚠️ **Cons:** **rechazado ya tres veces** (ADR-007/008, ADR-015 §6 y spec-embeddings §Alternatives):
  no-determinismo del espacio vectorial del mismo vault. Volver a proponerlo exige reabrir ese rechazo.
* ⚖️ **Neutral:** la detección de hardware sigue, pero solo para badges y advertencias.

### Option D — `revision = "main"`

* ✅ **Pros:** «último» siempre, sin mantenimiento del pin.
* ⚠️ **Cons:** repo mutable (Mistral movido el mismo 2026-12-01); fuerza un `repo_info` en cada corrida
  (`_snapshot_download.py:262-279` lo omite solo con SHA); rompe `<slug>@<sha>/` y la promesa de
  reproducibilidad de docs/SECURITY.md §provenance.
* ⚖️ **Neutral:** resuelve a SHA una sola vez y pinear es equivalente con menos riesgo.

## 6. Consequences

* ✅ **Positives:** el wizard puede mostrar un porcentaje que existe; «sin restos» de ADR-016 deja de
  ser una promesa que el código tenga que implementar a mano —la da la librería—; la mutabilidad de un
  repo deja de poder cambiarle los pesos al usuario; los IDs libres obtienen badges `medido` igual que
  los presets.
* ⚠️ **Negatives / Risks:** el «ready-to-use» se pierde (la primera instalación exige decidir modelo, y
  sin GPU la elección grande está fuera de F1); con la política de §4.4 en vigor, un `embeddings` +
  `custom_code` **puede** ejecutar código de tercero — no porque la guarda falla, sino porque el usuario
  la concede informado; el total de `dry_run` es una foto del repo (un repo mutable puede cambiar entre
  la foto y la descarga — mitigado por el SHA); el ejemplo `Qwen/Qwen3-Embedding-8B` de la pantalla **no
  cabe** en el prerequisito F1, así que si el usuario lo escribe a mano el wizard debe decírselo con la
  cifra medida antes de bajar nada.
* ⚖️ **Paradigm shifts:** el modelo deja de ser configuración con default y pasa a ser identidad
  (id + SHA) declarada por el usuario; `huggingface_hub` pasa de «librería opaca» a contrato conocido
  (líneas citadas); las pantallas V-11/V-12/V-13 cambian su texto de caché (nada dice «se reanuda»).

## 7. Related Decisions

* [ADR-006](deprecated/adr-006-minilm-multilingue-default.md) — **reemplazado en su default** (§4/§4.1); sigue
  siendo la fuente de la elección técnica de MiniLM como fila y del coste del cambio de dims.
* [ADR-007](adr-007-seleccion-embedder-instalacion.md) — **reemplazada la preselección de D7.1 y el
  punto de D7.2 que exigía «exactamente un preset `recommended_flag`»**; el
  menú de cinco salidas, D7.2 (`presets.toml` como datos), D7.3 (`--offline`) y D7.4 (re-entrada) siguen.
* [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) — **refrendado y extendido**: D8.1 exigía
  procedencia por número; aquí el denominador del % pasa a `dry_run` y los badges de IDs libres a `medido`.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — **refrendado, no refutado**: R-offline-2/3
  coinciden con el `finally` de la librería; lo refutado es el comentario del código (§4.6).
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.5 — un solo embedder por índice; base del
  requisito de re-index al cambiar dims.
* [ADR-019](adr-019-asistente-cli-consola.md) — hermana: `indicatif` pinta el hook `tqdm_class` que este
  ADR define (barras agregadas «Downloading bytes»/«Reconstructing»).
* [ADR-021](adr-021-config-tepochcalli-toml.md) — hermana: `[embedding].revision`,
  `trust_remote_code` y `api_key` viven en `.tepochcalli/tepochcalli.toml`.

## 8. Compliance and Review

* **Success metrics:** un usuario puede instalar con un ID que no esté en el catálogo y ver disco y RAM
  `medido`; el % de descarga nunca aparece sin total real; dos corridas del mismo id+SHA en un vault
  nuevo no repiten red para lo ya cacheado; cero referencias a `resume_download` o
  `local_dir_use_symlinks` en el repo; cero textos «se reanuda/retoma la descarga» en docs y TUI.
* **Criterios medibles — asignados a las tajadas 5 y 6 del presupuesto de 7 de
  [ADR-019](adr-019-asistente-cli-consola.md) §4.4:** tajada 5 = `revision` no-SHA rechazado antes de
  tocar red y catálogo sin preselección (`int_embedder_menu` reescrito); tajada 6 = `dry_run` devuelve
  total antes del primer byte, `allow_patterns` derivado del listado (un repo con `onnx/`/`openvino/`/
  `flax/`/`tf/` baja solo pesos + `config.json` + tokenizer) y un fixture con `auto_map` exige
  confirmación explícita y deja constancia en el toml.
* **Otros criterios:** clasificación de `IncompleteSnapshotError` por MRO (test de regresión); el badge
  `Recomendable` sale del peso **medido** del repo consultado + RAM/VRAM del host (no de un campo del
  catálogo); escribir a mano la ID de ejemplo `Qwen/Qwen3-Embedding-8B` muestra su cifra de RAM y la
  advertencia de re-index por dims antes de bajar el primer byte.
* **Next review date:** 2027-03-01
* **Revisit triggers:** HF publica una reanudación oficial (o `hf_xet` la soporta) ⇒ reabrir §4.6; el
  dueño cambie la política de `trust_remote_code` (por omisión o sin confirmación) ⇒ reabrir §4.4;
  `huggingface_hub` suba de majors en el lock ⇒ releer las líneas citadas (R3: doc de la versión
  pineada); aparezca un modelo de catálogo con dims ≠ LanceDB del índice activo sin aviso ⇒ endurecer
  la guarda de re-index.

## Impacto verificado (2026-12-01)

| ruta:línea | qué hace | destino |
| --- | --- | --- |
| `obsidian-workspace/.tepochcalli/uv.lock:1071-1073` | pinea `huggingface-hub 1.33.0` (transitiva, no declarada) | fuente de verdad del contrato de descarga |
| `.../huggingface_hub/file_download.py:2003` | nombra el parcial con nonce uuid por corrida | prueba de que no hay reanudación entre procesos |
| `.../huggingface_hub/file_download.py:2042-2045` | `finally` → `tmp_path.unlink(missing_ok=True)` + comentario «could not be reused» | refutación de `model_store.py:9-12,98` |
| `.../huggingface_hub/file_download.py:317-321` | `Content-Encoding ≠ identity` ⇒ total `None` | reglas del % (§4.3) y su fallback |
| `.../huggingface_hub/file_download.py:343,377-378,467-483` | `_nb_retries = 5` y `Range:` intra-corrida | semántica «reintentable, no reanudable» |
| `.../huggingface_hub/file_download.py:182-205` | `DryRunFileInfo` (`file_size`, `is_cached`, `will_download`) | origen del total honesto |
| `.../huggingface_hub/file_download.py:441-445,488-493` | chequeo de consistencia **por tamaño** (no re-hash) | límite de verificación; Xet da la integridad fuerte |
| `.../huggingface_hub/_snapshot_download.py:262-279` | con SHA de 40 hex se omite `repo_info` (cero red) | exige `revision` = SHA |
| `.../huggingface_hub/errors.py:486` | `IncompleteSnapshotError(LocalEntryNotFoundError)` | capturado hoy por el MRO; exige test |
| `.../huggingface_hub/constants.py:169,341` | `HF_HOME/hub` y `HF_HOME/xet` | `models/hub/` y `models/xet/` pasan a layout documentado (hoy ausente de specs) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/model_store.py:9-12,98` | afirma caché «reanudable» | **se corrige** (docstring + `shortcut:`) |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/__main__.py:45-59,66-77` | `_DOWNLOAD_ERROR_NAMES` y clasificación por MRO | test de regresión de `IncompleteSnapshotError` |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42,46` | `CONFIG_RELPATH` y `DEFAULT_EMBEDDING_MODEL` | ruta nueva (ADR-021) y **default retirado** |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py` (cargador de `[embedding]`) | claves reconocidas: `provider`, `model`, `revision`, `device`, `api_key`, `api_key_env` | **entra `trust_remote_code`** (constancia de la concesión, §4.4); clave desconocida = aviso + default (regla ya vigente) |
| `crates/tepochcalli/src/application/embedder_config.rs` (`write_config`/`picked_config_body`) | escribe el cuerpo de `[embedding]` | escribe también la constancia cuando el usuario confirmó `custom_code` |
| `crates/tepochcalli/src/config/presets.toml:3,14,30` | `name = "MiniLM multilingüe (default)"`, `recommended_flag = true` / `false` | **`recommended_flag` retirado del contrato** y sufijo «(default)» fuera del nombre (§4.1) |
| `crates/tepochcalli/src/config/presets.toml:9-10` | `size_mb = 470` / `disk_mb = 500` | pasan a nota humana; el número canónico sale de `dry_run` |
| `crates/tepochcalli/src/config/presets.toml` (filas) | dos presets: MiniLM y `BAAI/bge-m3` | **sin filas nuevas obligatorias**: `mistralai/Mistral-Multimodal-Embed-1B` y `Qwen/Qwen3-Embedding-8B` son ejemplos del prompt (§4.2), no entradas que el catálogo deba materializar |
| `crates/tepochcalli/src/application/embedder_gate.rs:102,116-118,243-244` | conservan `.cache/` «para reanudar» | comentario y test re-escritos a «lo ya terminado no se repite» |
| `crates/tepochcalli/src/application/embedder_options.rs` / `embedder_menu.rs` | construyen el menú D7.1 con preselección y leen `recommended_flag` | menú sin default; el campo **sale** del parser y del menú (badge `Recomendable` calculado) |
| docs/backlog/wizard-cli-flujo-consola.md §Criterios (US-V11, US-V12, US-V13) | pantallas de ID libre, API y descarga | texto de caché y de etiquetas corregido (dueño: otro agente) |

## Preguntas abiertas — resueltas por el dueño el 2026-12-01/02

Ya no queda ninguna pregunta abierta. Las decisiones del 2026-12-01 quedan registradas en §4.1/§4.2/
§4.4 (filtro de etiquetas, `custom_code`/`trust_remote_code` con bloqueo tipado bajo
`--non-interactive`, salida de `recommended_flag` y del sufijo «(default)») y en la tabla de alias de
[ADR-019](adr-019-asistente-cli-consola.md) §4.5. El dueño las completa el 2026-12-02:

1. **ID canónico citado en V-10…V-13:** es **el ID que teclea el usuario**. Los nombres concretos que
   aparecen en los textos son **solo ejemplos entre paréntesis**, no un default ni una fila obligatoria
   del catálogo; no hay ID que el contrato preseleccione.
2. **IDs Mistral/Qwen:** son **ejemplos del prompt, nunca filas de `presets.toml`**. El gate
   `test-embed` decide sobre el ID del usuario (si el `sentence-transformers` pineado desconoce
   `model_type: mistral_contrastive`, rechaza con `E_MODEL_INVALID`). **Límite declarado:** no se
   descargaron los ~2,48 GB para medir `mistralai/Mistral-Multimodal-Embed-1B`, y **ninguna ID de
   ejemplo se promociona a catálogo**; no es un vacío del contrato.
3. **Variante exacta del fallo bajo `--non-interactive`:** §4.4 fija la banda (43-45, sin código nuevo);
   cuál de las tres variantes se usa **la decide la implementación de S6 con `just rust-test`**. No es
   un vacío del contrato.

> **Corrección de estado:** este ADR está **Accepted 2026-12-01** y `huggingface_hub` 1.33.0 quedó
> **autorizada por el dueño el 2026-12-01** (es transitiva en el lock; no se declara una dependencia
> nueva). No sigue «sujeta a visto bueno».

## Enmienda 2026-12-02 — ejemplo recomendado del prompt V-11

El dueño sustituye el ejemplo `mistralai/Mistral-Multimodal-Embed-1B` por
**`ibm-granite/granite-embedding-311m-multilingual-r2`** en el texto del prompt V-11, como
**modelo recomendado**, para que el usuario no elija por defecto un modelo que exige
`trust_remote_code` y cuyo objetivo declarado son imágenes/vídeo. El ID sigue siendo **texto del
placeholder**: no preselecciona fila, no crea un default y no añade una fila al catálogo. §4.2 y §4.4
se leen con esta enmienda; el registro histórico de Mistral en R-020/TD-76 y en la instantánea
congelada del dueño permanece intacto.

## Enmienda 2026-12-02 (C5.5) — retirada del fallback y Granite 748m

Orden del dueño de 2026-12-02: el **fallback de `paraphrase-multilingual-MiniLM-L12-v2` queda retirado** de los contratos y de la documentación viva —ni default ni preselección— y **no se inventa ningún modelo** cuando `tepochcalli.toml` está incompleto: RAG `degraded`, `provider none`, `E_NO_EMBEDDER`. §4.1 se lee con esta enmienda; el texto Accepted del 2026-12-01 y los registros históricos no se reescriben.

`ibm-granite/granite-embedding-748m-vision-r2` **no es una sugerencia**: es multi-vector, exige `custom_code`/`trust_remote_code` y no encaja en la columna single-vector de CocoIndex; continúa **RECHAZADO** en README, sin fila en el catálogo ni entrada en la tabla de tiers. La enmienda de hoy que propone Granite 311m como ejemplo del prompt sigue vigente y **no se extiende al 748m**.

## Enmienda 2026-12-02 (C6) — §4.4 implementado: probe, consentimiento, 43-45 y constancia

**Status: en curso / pendiente de gates** (tajada S6 de `docs/WORKFLOW.md` §6.12); no cierra la ADR
ni reescribe el texto Accepted de §4.4. El porcentaje usa el total real de
`snapshot_download(dry_run=True)` (`file_size`/`will_download`), con `allow_patterns` derivado de
`list_repo_tree(repo_id, revision=<sha>, recursive=True)` sin `onnx`/`openvino`/`tf`/`pytorch`; sin
total se muestra texto de estado, nunca un `%` inventado. La guarda de `custom_code`/`auto_map` es
**denegada por omisión**: el CLI `probe-custom-code --model <id> --revision <40-hex sha>` consulta
**solo metadatos** —sin pesos y sin red más allá del mirror configurado—, lista los `.py`, nombra
repo+SHA y explica que el código de tercero se ejecuta en el venv del vault y puede leer
`00-resources/`, `.tepochcalli/db/` y el TOML con la API key; solo un **Yes** explícito activa
`--trust-remote-code` y deja constancia `[embedding] trust_remote_code = true` en
`.tepochcalli/tepochcalli.toml` (raíz del runtime, ADR-021). Bajo `--non-interactive` ⇒ error tipado
en la banda **43-45**, cero escrituras de modelo y panel que nombra `tepochcalli config embedder`;
la constancia **no se hereda** para una descarga nueva no interactiva (solo para cargar un snapshot
`<slug>@<sha>/` ya materializado). `rag_status` expone un único campo aditivo `trust_remote_code`
(bool). **Shortcut declarado:** con `revision=None` el repo no se puede sondear — hay que pinar el
SHA. No hay reanudación entre procesos: `huggingface_hub` 1.33.0 borra los `.incomplete` en `finally`
y reintenta con `Range:` solo dentro de una corrida (§4.6 intacto).

## Enmienda 2026-12-03 — el menú no ofrece modelos: V-10 elige modo de ejecución

**Status: Accepted** (orden del dueño 2026-12-03, sobre la instantánea 2026-12-01 —eliminada por
D-020/Q7—; norma visual vigente:
[`docs/backlog/wizard-cli-vistas.md`](../backlog/wizard-cli-vistas.md) V-10/V-11/V-12).
El texto Accepted del 2026-12-01 y las enmiendas del 2026-12-02 quedan **intactos**; esta enmienda
precisa cómo se leen §4.1 y §4.2.

La instantánea fija V-10 como un selector de **modo de ejecución**, no de modelos:

| Fila V-10 | Efecto |
| --- | --- |
| `CPU — usar procesador` | camino local; el ID se teclea en V-11; `device = "cpu"` |
| `CUDA — usar GPU` | idem con `device = "cuda"`; **la fila no se ofrece si la sonda no ve GPU** |
| `API Key — usar OpenAI's Embeddings API` | V-12: ID del proveedor + API key |
| `Configurar después (sin índice, RAG degraded)` | sin embedder; `provider = none` (§4.1, C5.5) |
| `Cancelar` | aborta con exit 41, sin escrituras |

Ninguna fila queda preseleccionada (`NO_DEFAULT`) y **el ID de HuggingFace se teclea siempre** en
V-11/V-12 con el ejemplo en el texto del prompt — que es exactamente lo que §4.2 ya declaraba: los
IDs citados son ejemplos, no filas del contrato.

**Retiro del catálogo embebido.** `crates/tepochcalli/src/config/presets.toml` y sus símbolos
(`Preset`, `catalog_rows`, `parse_presets`, `EmbedderChoice::{PresetDefault, PresetLarge}`) **se
eliminan**: el menú no ofrece modelos. La tabla de tiers de `README.md` es **documentación de
compatibilidad** —qué modelos funcionan si los tecleas—, nunca la lista de opciones del wizard. El
nombre `PresetDefault` desaparece, con lo que la deuda **TD-81 queda cerrada sin rename**.

**El badge ✅/⚠️/⛔ sobrevive, con otra fuente.** No era un adorno del catálogo: es la clasificación
del modelo **que el usuario tecleó** contra el hardware del host, y se muestra en la **confirmación
previa a la descarga**. Su entrada pasa de las cifras curadas de `presets.toml` a los metadatos de
HuggingFace que el sondeo ya lee (`ram_mb = params × 4 B × 1.3`, `disk_mb` = suma de `siblings[].size`,
`gated`, `embedding_tag`), con los umbrales de D8.2 intactos (≥1.5× ⇒ ✅; ≥1× ⇒ ⚠️; por debajo ⇒ ⛔;
sin dato de RAM ⇒ `Unknown`) y D8.3 intacto (el ⛔ avisa, no bloquea). Sin estimación no se pinta una
cifra inventada. La confirmación ocurre **antes** de que el gate materialice el modelo: un «No»
aborta con exit 41 sin descargar y sin escribir config.

**Consecuencia obligatoria: un pick local sin SHA-40 no escribe config.** Con el catálogo fuera, ya
no hay revisión de reserva. Si el sondeo de metadatos no fija una revisión de 40 hex, el wizard
**falla tipado** y no escribe `tepochcalli.toml`; escribirlo sin `revision` producía un `provider =
"local"` que el lector Python degrada a `none` (`config.py:381`) mientras el panel anunciaba `local`
— una mentira de procedencia que §4.1/C5.5 prohíben. Sigue sin inventarse ningún SHA.

## Enmienda de reemplazo (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — FTR del dueño concedido el 2026-12-07 (registro D-016 en
`docs/backlog/wizard-etapas-instalacion.md`). Prevalece sobre **§4.3 y §4.6** solo donde describen el
**vehículo** de la descarga: deja de ser `snapshot_download` **en proceso** y pasa a subprocess
`uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude <globs>
--local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()`; la barra `%` consume el `tqdm` del stderr
del hijo y el total sale de `--dry-run` (sin red: `DryRunError` ⇒ sin `%`). **Errata de la orden:** el
extra `huggingface_hub[cli]` **no existe** en v1.33.0 (`click` es dependencia núcleo). Quedan
**intactos y vigentes**: `revision` SHA de 40 hex, globs de exclusión de formatos pesados, el total
real del dry-run (R-018/R-020), la **no reanudación entre procesos** (el `finally` de la librería
sigue siendo la prueba), la guarda `custom_code`/`trust_remote_code` (§4.4), el sin-default (§4.1 /
C5.5) y el contrato V-10…V-13. Decisión de fondo: [ADR-023](adr-023-instalacion-por-etapas.md) §4.4.
Este texto Accepted no se re-edita.

---
*Formato: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
