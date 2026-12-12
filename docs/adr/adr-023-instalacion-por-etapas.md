# ADR-023: Instalación por etapas por operación con MODEL_DIR canónico y descarga vía CLI de HuggingFace (reemplaza ADR-020 §4.6 y el auto-GC D8.4 de ADR-008; reubica F1–F8)

* **Status:** Accepted 2026-12-07 — FTR del dueño concedido el 2026-12-07
* **Date:** 2026-12-07
* **Decision Makers:** Fisherk2 (dueño; orden de 2026-12-07 de reordenar el install en etapas por
  operación, respuestas Q1–Q7 del cuestionario y P1–P6 de los puntos en tensión); docs-writer
  (redacción)
* **Consulted:** [wizard-etapas-instalacion](../backlog/wizard-etapas-instalacion.md) (solicitud §1,
  decisiones D-014/D-015/D-016 §6, hallazgos y respuestas §7) · [wizard-cli-vistas](../backlog/wizard-cli-vistas.md)
  (norma visual V-01…V-19) · `huggingface_hub` **v1.33.0** fuente leída 2026-12-07:
  [cli/download.py](https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/download.py)
  (`hf download <repo_id> [--revision] [--exclude <glob>] [--local-dir] [--dry-run]`) ·
  [file_download.py](https://github.com/huggingface/huggingface_hub/blob/v1.33.0/src/huggingface_hub/file_download.py)
  (§`_hf_hub_download_to_local_dir`: con `--local-dir` no se toca la caché global y el bookkeeping
  `.cache/huggingface/` queda **dentro** del snapshot; `file_download.py:1342-1360` re-download no-op
  offline) · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) · [ADR-019](adr-019-asistente-cli-consola.md) ·
  [ADR-020](adr-020-catalogo-embedders-sin-default.md) · [ADR-021](adr-021-config-tepochcalli-toml.md) ·
  [ADR-022](adr-022-instalacion-staging-atomico.md) · [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) ·
  [ADR-015](adr-015-dispositivo-inferencia-wizard.md) · [ADR-017](adr-017-instalacion-filesystem-agnostica.md) ·
  [Códice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
* **Informed:** autor del wizard (Rust, `crates/tepochcalli/`), mantenedores de
  `specs/spec-installer-wizard.md`, `specs/spec-mcp-server.md`, `specs/spec-vault-structure.md`,
  `specs/spec-embeddings.md`, `specs/spec-rag-engine.md`, `docs/APPFLOW.md`, `README.md`, QA
* **Traceability:** [docs/backlog/wizard-etapas-instalacion.md](../backlog/wizard-etapas-instalacion.md) ·
  [CHANGELOG.md](../../CHANGELOG.md) (filas 2026-12-07) · `docs/backlog/decisiones.md` D-014/D-015/D-016 ·
  enmiendas 2026-12-07 (Accepted) de las 5 specs citadas

> **Nota de alcance:** este ADR **REEMPLAZA**: (1) el mecanismo de descarga «en proceso» con
> `snapshot_download` de [ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.3/§4.6 (la descarga
> pasa a ser subprocess del **CLI de HuggingFace**), (2) el **auto-GC del swap** de
> [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) D8.4 §5 (los modelos se acumulan;
> `--keep-previous` muere), y (3) la nomenclatura de fases **F1–F8** del flujo consola, reubicada en
> **etapas por operación** (I/U/C/D/R). Los ADR *Accepted* no se re-editan: ADR-008, ADR-019, ADR-020
> y ADR-022 reciben cada uno un párrafo «Enmienda de reemplazo (2026-12-07, Accepted)» al final. El
> staging atómico de [ADR-022](adr-022-instalacion-staging-atomico.md) sigue siendo el mecanismo de
> publicación (el backup exclusivo de Update vive en [ADR-024](adr-024-update-backup-merge.md)); el
> preflight de red (R-offline-1), la cancelación tipada con exit 41 (R-offline-2) y la frontera con
> `degraded` (R-offline-4) de [ADR-016](adr-016-resiliencia-offline-y-rollback.md) siguen vigentes.

## 1. Context and Problem Statement

El contrato vivo ordena el install como F1–F8 (spec-installer-wizard), con la descarga del modelo
**después** del venv y dentro del Python del flow, el swap D8.4 con auto-GC del modelo viejo, y el
destino de modelos fijado por literales de código (`.tepochcalli/models/`) mientras el
`opencode.json` del dueño escribió `MODEL_DIR=.tepochcalli/model` que nadie lee (grep = 0 hits en
`mcp/` y `flow/`). El dueño ordenó el 2026-12-07 reordenar la mecánica interna de las vistas
críticas (V-15/V-19/V-06/V-13/V-09/V-16) en **etapas por operación**, canónico `MODEL_DIR` leído por
todas las capas, y descarga vía **CLI de HuggingFace**; la UI/UX (V-01…V-19) NO cambia.

## 2. Decision Drivers

* **Cero asunción (AGENTS.md R2/R3):** el orden F1–F8 falló en corrida real (b10: install 22:36 con
  F7/F8 redundantes); la nueva secuencia debe reflejar dependencias reales (el `uvx` del host existe
  antes que el venv del vault — ADR-014/017).
* **Una sola fuente de verdad del destino de modelos:** hoy `MODEL_DIR` está muerto en el contrato;
  debe ser la variable canónica leída por wizard, MCP y flow.
* **Acumulación > destrucción:** volver a un modelo anterior debe costar editar el TOML, no
  re-descargar gigabytes (respuesta Q5 del dueño).
* **Conservar lo Accepted que sigue sirviendo:** SHA-pinned, exclusiones de formatos pesados, `%`
  con total real, cero reanudación entre procesos, gate `test-embed`, frontera B′, staging atómico.

## 3. Considered Options

* **Option A (elegida):** etapas por operación (I1–I5 / U1–U5 / C1–C3 / D1–D3 / R1–R4), `MODEL_DIR`
  en el `environment` de `opencode.json`, descarga subprocess `uvx --from "huggingface_hub==1.33.0"
  hf download … --local-dir`.
* **Option B:** reordenar la descarga después del venv para seguir con `snapshot_download` en
  proceso — descartada: contradice la instrucción explícita «usar el CLI de HuggingFace» y mezclaría
  dos mecanismos.
* **Option C:** `MODEL_DIR` en `tepochcalli.toml` — descartada: el TOML es del runtime Python; el
  destino lo necesita también el harness (MCP spawned por `opencode.json`) antes de existir el TOML.

## 4. Decision Outcome

**Chosen option: A**, porque es la única satisface la orden del dueño (Q1–Q7, P1–P6) sin reabrir las
D1–D8 de fondo ni la interfaz V-01…V-19.

### 4.1 Etapas por operación (nomenclatura estándar, UI en inglés)

El contrato vivo abandona F1–F8 (y H5–H11 como orden): cada operación del menú tiene sus etapas, con
el literal visible en inglés y el spinner de la vista de operación
([wizard-cli-vistas](../backlog/wizard-cli-vistas.md)):

| Operación | Etapa | Literal UI | Contenido |
| --- | --- | --- | --- |
| **Install** (V-15 → V-19 → V-15 → V-17) | **I1** | `Copying workspace files…` | unión de árboles del payload con el vault (alcance y merge: [ADR-024](adr-024-update-backup-merge.md)); incluye el merge `mcp.servers.tepochcalli-rag` del `opencode.json`, que define `MODEL_DIR` antes de I2 (ex-F8-merge) |
| | **I2** | `Downloading embedding model…` | descarga vía CLI de HF (§4.4) a `<MODEL_DIR>/<slug>@<sha>/`; omitida con `--skip-model` o «Configurar más tarde» |
| | **I3** | `Writing configuration…` | escribe **solo** `.tepochcalli/tepochcalli.toml` (modelo + `device`; ADR-021); con `--skip-model` omite la rama del embedder |
| | **I4** | `Creating virtual environment…` | puerta **V-19** primero; luego venv + bootstrap del `uv` pineado como **sub-paso** (ex-F4; ADR-017) |
| | **I5** | `Installing dependencies…` | deps en el venv; **al final**: gate `test-embed` + `index-meta.json` (gana campo **`revision`**: mismatch por nombre+SHA) + verificación estructural (ex-F7/F8; el gate exige `sentence-transformers` del venv — única reinterpretación legal del orden) |
| **Update** (V-06 → V-19 → V-06 → V-17) | **U1–U5** | `Backing up configurations…` / `Updating configuration…` / `Copying workspace files…` / `Updating virtual environment…` / `Updating dependencies…` | semántica en [ADR-024](adr-024-update-backup-merge.md); U3 **nunca** toca `MODEL_DIR` |
| **Change Embedder — cambiar modelo** (V-13) | **C1** | `Scanning installed models…` | lista `MODEL_DIR` con badge `update` (existe; re-descarga al SHA HEAD) o `install` (no existe) |
| | **C2** | `Downloading embedding model…` | nuevo directorio `<slug>@<sha>` (§4.5); el viejo queda acumulado |
| | **C3** | `Writing configuration…` | actualiza `[embedding]` del TOML; aquí termina la operación (el re-index es del harness) |
| **Change Embedder — borrar modelo** (V-09) | **D1** | `Scanning installed models…` | badge `delete` en el objetivo |
| | **D2** | `Deleting embedding model…` | borra el snapshot del modelo activo |
| | **D3** | `Clearing configuration…` | vacía las variables del TOML afectadas (si era API: `api_key` + ID/proveedor) |
| **Remove** (V-05 → V-16 → V-17) | **R1–R4** | `Scanning installed models…` / `Removing harness files…` / `Removing embedding models…` / `Removing runtime files…` | orden del dueño: R2 `.opencode/` + `opencode.json` → R3 `MODEL_DIR` → R4 `.tepochcalli/` (evita config-rota; P6) |

**Preámbulo sin numerar:** preflight de red/prereqs/destino ocurre antes de V-05 (fuera de las
etapas). Duraciones objetivo (NFR `declarado`, no SLA): payload <1 min, modelo <10 min/GB, config
<10 s, venv <30 s, deps <6 min install / <5 min update, listados <3 s, remove 1 GB <2 min y runtime
<5 min.

```mermaid
graph LR
    subgraph PRE["Preámbulo sin numerar"]
        PF["preflight de red + prereqs + destino"]
    end
    subgraph INS["Install — V-15 con V-19"]
        I1["I1 Copying workspace files…"] --> I2["I2 Downloading embedding model…"] --> I3["I3 Writing configuration…"] --> I4["I4 Creating virtual environment…"] --> I5["I5 Installing dependencies…"]
    end
    subgraph UPD["Update — V-06 con V-19"]
        U1["U1 Backing up configurations…"] --> U2["U2 Updating configuration…"] --> U3["U3 Copying workspace files…"] --> U4["U4 Updating virtual environment…"] --> U5["U5 Updating dependencies…"]
    end
    PF --> I1
    PF --> U1
```

### 4.2 Reubicación F1–F8 → etapas

| Pasaje ex-F | Destino nuevo |
| --- | --- |
| preflight/prereqs (ex-F1/F2) | preámbulo sin numerar, antes de V-05 |
| merge `mcp.servers` + `MODEL_DIR` (ex-F8) | dentro de **I1** (define `MODEL_DIR` antes de I2) |
| bootstrap `uv` pineado (ex-F4) | **sub-paso de I4** |
| gate `test-embed` + `index-meta.json` + verificación estructural (ex-F6-gate/F7/F8) | **final de I5** |
| escritura de config | **I3 solo `tepochcalli.toml`** (el resto del merge vive en I1) |

### 4.3 `MODEL_DIR` canónico

* **Ubicación:** variable de entorno en
  `opencode.json → mcp.servers["tepochcalli-rag"].environment`. **Default `.tepochcalli/models`**
  (plural, Q1); el `opencode.json` del payload con `model` singular se corrige como **tarea de
  implementación** (TD nueva en `docs/TECH_DEBT.md`), no documental.
* **NO vive en `tepochcalli.toml`** (ADR-021 no cambia su alcance).
* **Forma admitida:** ruta relativa al vault o absoluta **dentro** del vault. Validación en la
  frontera B′ (spec-mcp-server): `..` o escape por symlink ⇒ `VALIDATION_ERROR`; dentro del vault
  pero fuera de `.tepochcalli/` ⇒ **warning** en `rag_status.config.problems` (no falla).
* **Lectores:** wizard (I2/C1–C3/D/R), MCP `tepochcalli-rag` (`search`/`rag_status`) y flow
  (`model_store`) leen la misma variable.
* **Fallback:** `opencode.json` ausente o ilegible ⇒ default `.tepochcalli/models` con log DEBUG;
  nunca un fallo de arranque.
* **Layout:** cada modelo es un snapshot `<MODEL_DIR>/<slug>@<sha>/` (SHA de 40 hex, ADR-020 §4.3
  intacto).

### 4.4 Descarga vía CLI de HuggingFace (reemplaza ADR-020 §4.6)

`subprocess`:

```text
uvx --from "huggingface_hub==1.33.0" hf download <id> \
  --revision <sha-40> \
  --exclude onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack \
  --local-dir <MODEL_DIR>/<slug>@<sha>
```

* Ejecutado desde `state_dir()` (ADR-017); **`uvx` del host** — prerequisito del canal `uvx
  tepochcalli` (ADR-004/014) —, no el `uv` pineado del vault (que nace en I4).
* **Errata de la solicitud:** el extra `huggingface_hub[cli]` **no existe** en v1.33.0 (`click` es
  dependencia núcleo); la forma canónica es `--from "huggingface_hub==1.33.0"`.
* La barra `%` consume el `tqdm` del **stderr** del hijo (patrón b9); el total sale de
  `hf download … --dry-run` — `--dry-run` lanza `DryRunError` sin red ⇒ **sin red no hay %**,
  coherente con R-offline-1.
* **Sin reanudación entre procesos** (el `finally` de la librería borra los `.incomplete`; ADR-020
  §4.6 sigue siendo verdad, cambia el vehículo). Re-download al SHA HEAD = «update» del modelo (badge
  `update` en C1); el SHA del HEAD se consulta con `hf models info <id> --format json` (no existen
  `hf repo info`/`hf rev-parse` en v1.33.0).
* Con `--local-dir` **no se toca la caché global** y queda `.cache/huggingface/` de bookkeeping
  **dentro** del snapshot: **conservarlo** (corta-circuito el re-download no-op offline,
  `file_download.py:1342-1360`).
* El gate `test-embed` y la guarda `trust_remote_code` (ADR-020 §4.4) no cambian de semántica; el
  bloqueo tipado bajo `--non-interactive` sigue igual.

### 4.5 Acumulación: nunca auto-GC (reemplaza ADR-008 D8.4 §5)

Los modelos se **acumulan** en `MODEL_DIR`. `Delete model` (D2) y `Remove` (R3) son las **únicas**
rutas de borrado. `--keep-previous` del swap deja de necesitarce y **muere**; volver a un modelo
anterior = re-seleccionarlo (re-descarga al SHA HEAD) o editar el TOML si el snapshot sigue ahí.
El re-index **no es del wizard**: termina en C3/U2 con la escritura del TOML; V-17 avisa «índice
obsoleto hasta `index_refresh`» y `E_MODEL_MISMATCH` sigue siendo la señal vigente en el MCP.
`index-meta.json` registra `revision`: el mismatch se compara por **nombre + SHA**, no solo nombre.

### 4.6 Cancelación (V-18) y flags

* **Install:** V-18 **conserva el snapshot completo** del modelo descargado en esta corrida y purga
  solo los parciales. **Excepción ESCRITA a R-offline-3:** el «documentos vuelven a su estado
  original» del aviso se refiere a notas/PDFs/config, **no** a los modelos (P2 del dueño: la
  acumulación D-015 y el ahorro de red mandan).
* **`--non-interactive`:** V-19 se acepta implícitamente con **WARN** en el log (P3; no rompe CI).
* **`--skip-model`:** omite I2 y la rama del embedder de I3; **I4/I5 corren** (venv y deps se
  instalan igual).
* **Remove (R1–R4) con V-18 honesto:** **no hay restore** (no existe backup; ADR-022); la
  cancelación deja el staging pendiente y el menú principal detecta el estado parcial y ofrece
  **«Finish removal»** (P6).
* Update: rollback restaura **solo** los 2 configs desde el backup U1 ([ADR-024](adr-024-update-backup-merge.md)).

### 4.7 Log por niveles (contracto en spec, sin ADR)

D-018 (deps `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` autorizadas por
el dueño el 2026-12-07): archivo en `state_dir()/tepochcalli/` + trail `[HH:MM:SS.mmm LEVEL etapa]`
en V-06/V-09/V-13/V-15/V-16/V-18; betas ⇒ DEBUG, estables ⇒ WARN/INFO; override `RUST_LOG` /
`TEPOCHCALLI_LOG`; scrub obligatorio de secretos (`hf_…`, `sk-…`). Se redacta en
`specs/spec-installer-wizard.md` §Enmienda 2026-12-07 (no lleva ADR: observabilidad interna).

## 5. Pros and Cons of the Options

### Option A — etapas + `MODEL_DIR` + CLI HF (elegida)

* ✅ **Pros:** orden acorde a dependencias reales (el `uvx` del host precede al venv); I1 define
  `MODEL_DIR` antes de la primera escritura de modelo; acumulación = swap barato y sin datos a
  destruir; la UI V-01…V-19 no cambia; `--local-dir` aísla cada snapshot y preserva el bookkeeping
  offline.
* ⚠️ **Cons:** dos implementadores de la descarga (Rust orquesta, Python/HF baja bytes — más
  superficie de subprocess que el hook `tqdm_class` in-process); `--dry-run` exige red para dar `%`
  (sin red: estado, nunca `%` inventado — ya era así); `MODEL_DIR` fuera de `.tepochcalli/` es
  posible y solo se desaconseja con warning.
* ⚖️ **Neutral:** `presets.toml` sigue muerto (ADR-020 C6/2026-12-03); los hitos por subfase y la
  barra agregada pasan a etiquetarse con las etapas I/U/C/D/R.

### Option B — reordenar descarga tras el venv (descartada)

* ✅ **Pros:** cero subprocess; conserva el hook `tqdm_class` de ADR-019/020 tal cual.
* ⚠️ **Cons:** contradice la orden explícita del dueño; el modelo quedaría bloqueado tras ~6 min de
  venv+deps (peor perfil de fallo: la parte más larga y de red al final).

### Option C — `MODEL_DIR` en `tepochcalli.toml` (descartada)

* ✅ **Pros:** una sola ruta de config Python.
* ⚠️ **Cons:** el harness necesita el destino antes de que exista el TOML (I1 > I2/I3); reabriría la
  frontera de ADR-021 sin gana real.

## 6. Consequences

* ✅ **Positivas:** contrato de instalación legible en la UI (etapas con nombre, sin F1–F8);
  `MODEL_DIR` deja de ser una variable fantasma y pasa a ser la fuente de verdad leída por 3 capas;
  cancelar I4/I5 no desperdicia la descarga; el swap de modelo baja de «re-descarga obligatoria» a
  re-selección.
* ⚠️ **Negativas / riesgos:** la acumulación llena disco (mitigación: `Delete model`/`Remove`
  explican qué se borra; disco libre se sigue mostrando D8.2); el subprocess `uvx` añade un modo de
  fallo nuevo (hijo muerto, stderr no parseable) que debe mapearse a los códigos tipados existentes;
  la excepción escrita a R-offline-3 reabre «quedan restos» en Install — aceptada por el dueño (P2).
* ⚖️ **Cambios en docs vivos (renombre de F1–F8; lista en
  [wizard-etapas-instalacion §7–§8](../backlog/wizard-etapas-instalacion.md)):**
  `specs/spec-installer-wizard.md`, `docs/APPFLOW.md`,
  `docs/backlog/wizard-cli-flujo-consola.md`, tablas de `docs/PRD.md`/`TRD.md`/`WORKFLOW.md` y
  `README.md` pasan a etapas en la misma ola; los **históricos congelados** (registro en [CHANGELOG.md](../../CHANGELOG.md), instantánea,
  columnas «Antes», ADRs Accepted) **no se reescriben**. En el código: `domain/phase.rs` (F1–F8 →
  etapas), retirada de `application/embedder_gc.rs` (D-019) y mapeo del estado `.install-state`
  legacy (b10) a las etapas nuevas (TD-85). El assert de grep de verificación de ADR-022
  (§«Sin restos del mecanismo viejo») queda **re-escrito** por [ADR-024](adr-024-update-backup-merge.md):
  `tepochcalli-backup` permitido en la ruta update; `journal`/`.bak` siguen vetados.

## 7. Implementation/Verification

Evidencia `declarado`; pasa a `medido` con la ola de código:

* **Orden verificable:** una corrida de Install con `--skip-model` deja `MODEL_DIR` sin tocar y
  I4/I5 ejecutados; con modelo, I2 escribe exactamente `<MODEL_DIR>/<slug>@<sha>/` y `I5` final
  produce `index-meta.json` con `revision` de 40 hex.
* **`MODEL_DIR`:** un `environment.MODEL_DIR` con `..` ⇒ `VALIDATION_ERROR` antes del primer
  escrito; uno que apunta fuera de `.tepochcalli/` pero dentro del vault ⇒ `rag_status` lista el
  warning en `config.problems` y la operación continúa; borrar `opencode.json` ⇒ fallback default +
  línea DEBUG, cero fallo.
* **Descarga:** sin red, `--dry-run` falla ⇒ la barra muestra estado sin `%`; SIGINT en I2 mata el
  grupo del hijo (killpg), purga el parcial y conserva lo completo previo.
* **Acumulación:** tras Change Embedder a un SHA nuevo, el directorio viejo sigue en `MODEL_DIR`
  (grep de `embedder_gc` vacío en `crates/`).
* **Remove cancelado:** menú ofrece «Finish removal»; cero promesas de restore en V-18 de Remove.

## 8. Related Decisions

* [ADR-024](adr-024-update-backup-merge.md) — hermana de la misma orden: backup de U1, merge de I1,
  alcance 3 gestionados; reescribe el grep de verificación de ADR-022.
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — §4.3/§4.6 reemplazados en el **vehículo**
  de descarga; sin default, SHA-pinned, globs, `%` honesto y gate intactos.
* [ADR-008](adr-008-transparencia-hardware-cambio-modelo.md) — D8.4 §5 (auto-GC) reemplazado;
  D8.1–D8.3 vigentes.
* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) / [ADR-022](adr-022-instalacion-staging-atomico.md) —
  R-offline-1/2/4 intactos; R-offline-3 recibe la excepción escrita de §4.6; el staging sigue siendo
  el mecanismo de publicación.
* [ADR-019](adr-019-asistente-cli-consola.md) — interfaz consola, SIGINT/exit 41 e interfaz en
  inglés refrendados; sus referencias a F1–F8 quedan re-etiquetadas.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — el TOML no gana `MODEL_DIR`; sigue siendo config
  del runtime.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) / [ADR-017](adr-017-instalacion-filesystem-agnostica.md) —
  `device` explícito (CPU/CUDA en V-08/V-10/V-14, gap de implementación no de contrato) y `uv` desde
  `state_dir()` intactos.

---
*Formato: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
