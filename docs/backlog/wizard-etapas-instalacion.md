# Wizard — orden de etapas por operación (solicitud del dueño 2026-12-07)

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md) · vistas normativas:
> [wizard-cli-vistas.md](wizard-cli-vistas.md) · flujo consola:
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md) ·
> [spec-installer-wizard.md](../../specs/spec-installer-wizard.md) · ADR-019/020/021/022.
> Estado del registro: **en curso** — preguntas abiertas hasta que el dueño responda el
> cuestionario (§5). La UI/UX (V-01…V-19) NO cambia; cambia la **mecánica interna** de las
> pantallas de operación V-06/V-09/V-13/V-15/V-16 y el contrato de instalación.

## 1. Solicitud del dueño (2026-12-07)

```text
Cambiaremos de nuevo la dinamica de instalación, esta vez, quiero establecer el orden de
instalación, actualización o desinstalación (No cambiaremos lo que establecimos en la UI/UX,
el APPFLOW seguira siendo el mismo), osea, en la parte en V-15, V-13, V-09, V-06 y V-16 que son
las parte mas criticas del wizard CLI y que requieren rollback cuando sale error o se cancela.

Quiero dividirlo en etapas, y seguiran en este orden dependiendo de la instruccion seleccionada
en el menu principal:

🔵 Install (V-15 -> V-19 -> V-15)
1. Copiar todo el contenido del obsidian-workspace/ (El payload) al directorio objetivo. En caso
   de haber contenido en el directorio objetivo, solo sobrescribir el los archivos de
   .tepochcalli/, .opencode/ y opencode.json, si existen directorios o ficheros ya existentes que
   coinciden con el payload, solo debes hacer merge, no sobrescribir o modificar los materiales
   originales del directorio objetivo, esto con el fin de que la instalación sea limpia y atomica
   (https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md) y
   solo se realicen los cambios importantes. Duracion, menos de 1 minuto
2. Descarga el modelo en el directorio destino establecido en la variable de entorno MODEL_DIR de
   opencode.json (Por default, lo estableceremos en .tepochcalli/model), debes usar el CLI de
   hugginface para descargarlo en dicho directorio. Duracion variable dependiendo del peso del
   modelo, si pesa 1 gb, debe durar menos de 10 minutos
3. Crear y configurar .tepochcalli/tepochcalli.toml (ver tepochcalli.toml.example) con el modelo
   y tipo de ejecucion selecionadas por el usuario. Duracion, menos de 10 segundos
4. Pasar la pantalla V-19, si el usuario confirma, debes generar el .venv. Duracion, menos de 30
   segundos
5. Instalar las dependencias (V-15) en el .venv, la etapa 4 y 5 es en pocas palabras el setup de
   tepochcalli. Duracion, menos de 6 minutos.
Finalizar con un resumen (V-17) de todos los cambios y decisiones realizadas.

🟣 Change Embedder - cambiar modelo (V-13)
1. Lista todo los modelos instalados, si el modelo existe en MODEL_DIR de opencode.json, añadir
   un badge en la UI que diga (update), en caso de que no exista, debera ser (install).
   Duracion, menos de 3 segundos
2. Descarga (o actualiza) el modelo en el directorio destino establecido en la variable de entorno
   MODEL_DIR de opencode.json, si el modelo que ingreso el usuario ya esta instalado en MODEL_DIR,
   simplemente actualizarlo al commit mas reciente, debes usar el CLI de hugginface.
3. Modificar .tepochcalli/tepochcalli.toml con el modelo y tipo de ejecucion seleccionados.
   Duracion, menos de 10 segundos
Finalizar con resumen (V-17) listando todos los modelos instalados en MODEL_DIR (nombre, directorio
y peso en GB). Es preferible acumular los modelos en vez de eliminar el anterior: para volver a un
modelo bastaría modificar tepochcalli.toml o volver a seleccionar Change Embedder.

🟣 Change Embedder - borrar modelo (V-09)
1. Lista todo los modelos instalados, el modelo objetivo lleva badge (delete). Duracion < 3 s
2. Eliminar el modelo activo establecido en tepochcalli.toml y almacenado en MODEL_DIR.
3. Modificar .tepochcalli/tepochcalli.toml dejando vacías las variables afectadas (si el modelo
   activo era API: borrar api_key e ID del modelo/proveedor).
Finalizar con resumen (V-17): nombrar el modelo eliminado y su ubicación, listar los modelos que
quedan en MODEL_DIR, y sugerir volver a Change Embedder o instalar manualmente (no hay modelo
activo).

🟢 Update (V-06 -> V-19 -> V-06)
1. Hacer copia de seguridad de tepochcalli.toml y opencode.json en la raiz del vault. < 10 s
2. Si tepochcalli.toml y/o opencode.json tuvieron cambios respecto a la version anterior,
   sobrescribirlos; reflejarlo en el resumen. < 30 s
3. Copiar y sobrescribir solamente los archivos de .tepochcalli/, .opencode/ y opencode.json; el
   resto del directorio objetivo queda intacto. NO borrar ni sobrescribir el MODEL_DIR original
   (conservar los modelos del usuario). < 1 min
4. Pasar la pantalla V-19; si confirma, actualizar el .venv. < 30 s
5. Actualizar las dependencias del .venv (setup). < 5 min
Finalizar con resumen (V-17) avisando que las configuraciones anteriores fueron sobrescritas y
respaldadas en [directorio backup]/.

🔴 Remove (V-16)
1. Lista todo los modelos instalados, los de MODEL_DIR con badge (delete). < 3 s
2. Eliminar .opencode/ y opencode.json. < 10 s
3. Eliminar MODEL_DIR y su contenido (1 GB < 2 min).
4. Eliminar .tepochcalli/ y todo su contenido. < 5 min
Finalizar con resumen (V-17).

Notas adicionales:
- Sigue las vistas establecidas en docs/backlog/wizard-cli-vistas.md, no inventes o elimines
  elementos, ese es el flujo definitivo del wizard CLI.
- Complementando el punto anterior, corrige todas las vistas para respetar dichas decisiones
  UI/UX.
- Añadir CUDA en la eleccion de ejecucion del modelo, porque solamente tenemos CPU.
- Logs verbosos para depuracion, tanto del .log como en el instalador: mensajes exactos de qué se
  está realizando, unicamente para versiones beta (las betas seran modo debug; release logs más
  limpios). Propone algo similar a Log4J (https://en.wikipedia.org/wiki/Log4j) pero en Rust: un
  debug trail como syslog implementado en el CLI para saber qué hace el instalador en cada fase.
- Eliminar eso de F1, F2, etc.; usar nomenclaturas más estandarizadas para instalación, las
  etapas propuestas.
- En opencode.json (configuración del MCP) establecer el directorio donde se alojarán los modelos
  embebidos; añadir una sección en README.md con tutorial manual del RAG (descargar e instalar el
  modelo en el directorio establecido usando el CLI oficial de huggingface, rellenar
  tepochcalli.toml, recomendaciones, paso por paso).
```

## 2. Contexto normativo vigente al recibir la solicitud

- Fases actuales del install: **F1–F8** (spec-installer-wizard §Fases; orden F3 payload → F4 uv →
  F5 venv → F6 embedder/descarga → F7 `index-meta.json` → F8 merge MCP + verificación).
- [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md) §4.6: descarga con
  `huggingface_hub` 1.33.0 **en proceso** (sin subproceso `hf`), sin reanudación entre procesos,
  `%` desde `dry_run=True`. La solicitud (usar el **CLI de HuggingFace**) **revierte** ese
  mecanismo: la descarga pasa a ser hijo `hf download` y ocurre **antes** de existir el venv
  (nueva etapa 2), cuando hoy `snapshot_download` corre con el Python del flow.
- [ADR-022](../adr/adr-022-instalacion-staging-atomico.md): staging atómico **sin journal ni
  backup**. La solicitud **reintroduce un backup explícito** en Update (etapa 1: copia de
  `tepochcalli.toml` y `opencode.json` a la raíz del vault). Requiere enmienda/ADR que lo
  deprecie parcialmente.
- Update vigente (H7/§Enmienda 2026-12-04): sobrescribe `.opencode/`, `.tepochcalli/`, `.gitignore`,
  `opencode.json` y `AGENTS.md`; la solicitud limita Update a los tres gestionados y deja el resto
  intacto — **retira AGENTS.md y .gitignore del alcance de Update**.
- Swap D8.4/ADR-008: al cambiar de modelo, el modelo viejo se **auto-GC** tras el éxito
  (`--keep-previous` lo desactiva) y el re-index es parte del swap. La solicitud **acumula
  modelos** (sin GC) y termina el cambio de modelo en la escritura del TOML (V-17).
- Location del modelo: código y ADRs usan `.tepochcalli/models/` (plural: `embedder_gate.rs:335`,
  `update.rs:36`, `home.rs`, `menu.rs`); **opencode.json sin commitear** del dueño fijó
  `"MODEL_DIR": ".tepochcalli/model"` (singular) y ni `mcp/` ni `flow/` **leen** `MODEL_DIR` hoy
  (grep = 0 hits). La solicitud convierte `MODEL_DIR` en fuente de verdad leída por wizard, MCP y
  flow.
- `wizard-cli-vistas.md` (2026-12-07, sin commitear) ya fija V-19 «Gestión de dependencias» y el
  grafo Install `V-14 → V-11/12 → V-05 → V-15 → V-19 → V-15 → V-17` y Update
  `V-05 → V-06 → V-19 → V-06 → V-17` — coincide con la solicitud.
- CUDA: los ADR-015/019/020 y las vistas ya contemplan CPU/CUDA (`cuda:N`); el gap que reporta el
  dueño («solamente tenemos CPU») es de implementación/verificación, no de contrato escrito.
- Logging hoy: `state_dir()/install-<pid>.log` incremental (b10, commit `7a98d14`) + hitos por
  subfase; sin niveles tipo syslog y sin crate de logging (tracing/env_logger ausentes en
  `Cargo.toml`).
- Nomenclatura F1–F8 / H5–H11 vive en APPFLOW (tabla V con columna F), spec-installer-wizard,
  PRD/TRD/TECH_DEBT/WORKFLOW y README; los históricos congelados (instantánea, BACKLOG §8,
  columnas «Antes») **no se reescriben** (regla del repo).

## 3. Opciones y recursos investigados

- **Atomicidad**: [Códice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
  (citado por el dueño; ya materializado localmente como ADR-022).
- **HF CLI**: `huggingface_hub` **v1.33.0** (versión pineada) —
  <https://raw.githubusercontent.com/huggingface/huggingface_hub/v1.33.0/src/huggingface_hub/cli/download.py>
  (leído 2026-12-07): `hf download <repo_id> [--revision <sha>] [--include/--exclude <glob>]
  [--local-dir <dir>] [--dry-run] [--force-download]`; el modo snapshot usa `snapshot_download`
  por dentro, `--dry-run` imprime ficheros y tamaño total (compatible con R-018/R-020) y
  `--local-dir` permite el layout `<MODEL_DIR>/<slug>@<sha>/`. Vía de invocación propuesta:
  `uvx --from "huggingface_hub[cli]==1.33.0" hf download …` ejecutado desde `state_dir()`
  (ADR-017) — `uv/uvx` es prerequisito del host por el propio canal `uvx tepochcalli` (ADR-004/014),
  así que funciona **antes** de crear el venv del vault.
- **Log4j→Rust**: el patrón pedido (niveles TRACE/DEBUG/INFO/WARN/ERROR, appenders consola+archivo,
  filtrado por entorno) es el que cubre en Rust el stack `tracing` + `tracing-subscriber`
  (`EnvFilter`, capas de stderr y archivo). **Dependencias nuevas → requieren visto bueno del
  dueño** (SPEC.md §Boundaries). Cita conceptual: <https://en.wikipedia.org/wiki/Log4j> (pegado del
  dueño). Las APIs exactas se verificarán con Context7/docs antes de la spec Accepted.
- **Alternativa descartada (ponytail)**: reordenar la descarga del modelo después del venv para
  seguir usando `snapshot_download` en proceso: contradice la instrucción explícita «usar el CLI de
  HuggingFace» y mezclaría dos mecanismos de descarga.

## 4. Cambios propuestos sobre los artefactos (confirmados por el dueño; FTR Accepted 2026-12-07)

1. `docs/backlog/wizard-cli-flujo-consola.md` — reglas transversales + US-V19 nueva + grafo con
   V-19 (allineado a vistas) + **etapas por operación** (nomenclatura estándar en inglés, sin
   F1–F8).
2. `docs/APPFLOW.md` — journey destino: reemplazar la columna/anclajes F1–F8 por etapas por
   operación; tablas V-06/V-15/V-13/V-09/V-16 con sus etapas, duraciones objetivo y rollback.
3. `specs/spec-installer-wizard.md` — **Enmienda 2026-12-07**: etapas I1–I5 (Install),
   C1–C3 (Change), U1–U5 (Update), R1–R4 (Remove) en lugar del orden F1–F8 para el flujo CLI;
   merge vs overwrite; V-19 como puerta del venv; backup de Update; log por niveles beta/release.
4. `specs/spec-mcp-server.md` + `specs/spec-vault-structure.md` + `specs/spec-embeddings.md` —
   `MODEL_DIR` como variable canónica del contrato (wizard + MCP + flow la leen; default único);
   acumulación de modelos en `MODEL_DIR`; layout `<MODEL_DIR>/<slug>@<sha>/`.
5. `docs/adr/` — ADR-023 (etapas y `MODEL_DIR`: reemplaza la descarga en proceso de ADR-020 §4.6 y
   fija el orden), ADR-024 o enmienda (log verboso beta/release — si el dueño autoriza deps);
   enmienda de ADR-022 (backup de Update explícito sin reintroducir journal).
6. `README.md` — sección «Manual RAG setup»: tutorial paso a paso con `hf download` CLI +
   `tepochcalli.toml` + `MODEL_DIR` en `opencode.json` (autorizada por el dueño en la solicitud).
7. `docs/BACKLOG.md` §8 — fila de registro (esta solicitud) y filas de decisión al confirmar.

## 5. Preguntas al dueño y respuestas

| # | Pregunta | Respuesta (dueño, 2026-12-07) |
| --- | --- | --- |
| Q1 | Default de `MODEL_DIR`: ¿`.tepochcalli/models` (plural, el que usa todo el código y los ADR hoy) o `.tepochcalli/model` (singular, como lo escribiste en `opencode.json` sin commitear)? | **plural `.tepochcalli/models`**; el `opencode.json` del payload (singular, sin commitear) se corrige como tarea de implementación, no documental |
| Q2 | ¿Se retira formalmente la descarga «en proceso» de ADR-020 §4.6 a favor del CLI `hf download` como subprocess (`uvx --from huggingface_hub[cli]==1.33.0` desde `state_dir()`), conservando SHA-pinned, exclusiones de formatos pesados y `%` del dry-run? | **Sí, CLI vía `uvx`**; se conservan SHA-pinned, globs de exclusión (`onnx`/`tf`/`pytorch`/`openvino`), total desde `--dry-run` y cero reanudación entre procesos |
| Q3 | Regla de merge Install: ¿`.tepochcalli/` y `.opencode/` se sobrescriben por entrada atómica, `opencode.json` se **fusiona** conservando las claves del usuario fuera de `mcp.servers.tepochcalli-rag`, y nada más se toca? | **Los 3 con merge conservador**; `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` y `.obsidian/` nunca se sobrescriben (se crean solo si ausentes) |
| Q4 | Backup de Update: ¿nombre y ubicación concretos (propuesta `.tepochcalli-backup-<UTC>/` en la raíz del vault, ya cubierta por las reglas deny del payload) y confirmas que Update **deja de tocar** `AGENTS.md` y `.gitignore`? | **Sí**: `.tepochcalli-backup-<UTC>/` con `tepochcalli.toml` + `opencode.json`; alcance de Update = solo los 3 gestionados; enmienda de reemplazo de ADR-022 solo para esta ruta (Install/Remove siguen sin backup) |
| Q5 | Change Embedder (cambiar modelo): ¿el wizard solo **advierte** en V-17 que el índice queda obsoleto hasta `index_refresh` (alineado con b10 «indexar es del MCP»), sin re-indexar dentro del wizard? | **Solo aviso en V-17**; se retira el auto-GC del swap D8.4 §5: los modelos se acumulan; borrar solo vía Delete/Remove |
| Q6 | ¿Autorizas las dependencias Rust nuevas de logging (`tracing` + `tracing-subscriber`) con niveles TRACE…ERROR, archivo en `state_dir()` + trail en pantalla, beta⇒debug automático / release⇒limpio, override por variable de entorno? | **Autorizadas** (visto bueno explícito del dueño 2026-12-07) |
| Q7 | ¿Confirmas que `wizard-cli-vistas.md` (con V-19) es la norma visual, que borramos la instantánea del dueño 2026-12-01 (hoy borrada sin commitear) y que `wizard-cli-flujo-consola.md` + APPFLOW se corrigen para reflejar las vistas sin inventar ni eliminar elementos? | **Sí**: vistas = norma definitiva (se commitean); la instantánea muere y su referencia se retira del índice del BACKLOG; flujo-consola y APPFLOW se alinean |

## 6. Decisiones registradas (aceptadas por el dueño el 2026-12-07)

- **D-014 (via ADR-023) — Etapas por operación:** el contrato vivo pasa a etapas con nomenclatura
  estándar en inglés por operación — Install: `Stage 1 · Copy workspace` → `Stage 2 · Download
  model` → `Stage 3 · Write config` → `Stage 4 · Create venv` (V-19) → `Stage 5 · Install
  dependencies`; Change Embedder: `Stage 1 · List models` (badge `update`/`install`) → `Stage 2 ·
  Download model` → `Stage 3 · Write config`; Delete model: `Stage 1 · List models` (badge
  `delete`) → `Stage 2 · Delete model` → `Stage 3 · Clear config`; Update: `Stage 1 · Backup
  configs` → `Stage 2 · Refresh managed config` → `Stage 3 · Copy payload` → `Stage 4 · Update
  venv` (V-19) → `Stage 5 · Update dependencies`; Remove: `Stage 1 · List models` → `Stage 2 ·
  Remove harness` → `Stage 3 · Remove models` → `Stage 4 · Remove runtime`. Retiro de F1–F8 /
  H5–H11 en docs vivos (históricos congelados intactos). Reubicación fijada por el análisis de
  Fase 1 (P1–P6): preflight/prereqs = preámbulo sin numerar; merge `mcp.servers` = I1 (define
  `MODEL_DIR` antes de I2); `uv` pineado = sub-paso de I4; gate `test-embed` + `index-meta.json`
  (ganando campo `revision`) + verificación estructural = final de I5; I3 escribe solo
  `tepochcalli.toml`. Cancelación en I4/I5 o «No» de V-19 **conserva el snapshot completo** del
  modelo (excepción expresa a R-offline-3); `--non-interactive` acepta V-19 implícitamente con
  WARN.
- **D-015 (via ADR-023) — `MODEL_DIR` canónico:** variable del bloque
  `mcp.servers["tepochcalli-rag"].environment` de `opencode.json`; default `.tepochcalli/models`
  (plural); la leen wizard, MCP y flow; layout de snapshot `<MODEL_DIR>/<slug>@<sha>/`; modelos
  **acumulativos** (sin auto-GC al cambiar; `Delete model` y Remove son las únicas rutas de
  borrado); Update **nunca** toca `MODEL_DIR`.
- **D-016 (via ADR-023; reemplaza ADR-020 §4.6) — Descarga por CLI de HF:** subprocess
  `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha> --exclude <globs>
  --local-dir <MODEL_DIR>/<slug>@<sha>` ejecutado desde `state_dir()` (ADR-017); tqdm del stderr
  del hijo alimenta la barra (patrón b9); `%` con total del `--dry-run` (R-018/R-020 intactos; el
  `--dry-run` lanza `DryRunError` sin red ⇒ sin red no hay %, coherente con R-offline-1); sin
  reanudación entre procesos; gate `test-embed` y `trust_remote_code` sin cambio semántico.
  *(Errata 2026-12-07, fuente v1.33.0: no existe el extra `[cli]` — la forma con extra era
  inválida; `click>=8.4.2` es dependencia núcleo. Corregido también en §3.)*
- **D-017 (via ADR-024; reemplazo parcial de ADR-022) — Backup de Update + merge Install:** Update
  crea `.tepochcalli-backup-<UTC>/` (raíz del vault) con `tepochcalli.toml` + `opencode.json` antes
  de pisarlos; alcance 3 gestionados; `MODEL_DIR` preservado; Install = overwrite por entrada de
  `.tepochcalli/`/`.opencode/` + merge de `opencode.json` + no-touch del resto; Install/Remove sin
  backup propio (staging atómico intacto).
- **D-018 (spec, deps autorizadas; sin ADR — observabilidad interna) — Log por niveles estilo
  syslog:** `tracing` + `tracing-subscriber` (EnvFilter) con dos capas: archivo en
  `state_dir()/tepochcalli/` (reemplaza/amplía el `install-<pid>.log` de b10) y trail visible
  `[HH:MM:SS.mmm LEVEL etapa] mensaje` en las vistas de operación (V-06/V-09/V-13/V-15/V-16 +
  V-18); default según versión: `*beta*` ⇒ DEBUG, estable ⇒ WARN/INFO; override `RUST_LOG` o
  `TEPOCHCALLI_LOG`; redacción obligatoria de secretos (`hf_…`, `sk-…`) del archivo y del trail.
- **D-019 (docs) — Re-index sigue siendo del harness:** el cambio de modelo termina en el TOML;
  V-17 avisa «índice obsoleto hasta `index_refresh`»; `--keep-previous` del swap D8.4 deja de
  necesitarce (la acumulación es el default).
- **D-020 (docs) — Vistas normativas:** `docs/backlog/wizard-cli-vistas.md` (V-01…V-19) manda sobre
  la UI; `wizard-cli-flujo-consola.md` (US-V + grafo + reglas transversales) y `docs/APPFLOW.md`
  (journey destino v2, tablas V) se corrigen a ella; la instantánea 2026-12-01 queda eliminada.
- **CUDA:** sin decisión nueva — ADR-015/019/020 ya lo contrataban; gap de implementación reportado
  por el dueño (hoy solo CPU visible): la ola de implementación asegura CPU/CUDA/`cuda:N` en
  V-08/V-10/V-14 y en `device` del TOML.
- **Duraciones objetivo (NFR `declarado`, no SLA):** payload <1 min; modelo <10 min por GB; config
  <10 s; venv <30 s; deps <6 min (install) / <5 min (update); listados <3 s; remove de modelos 1 GB
  <2 min y runtime <5 min.

> **Errata 2026-12-07 (post-análisis, fuente `huggingface_hub` v1.33.0 leída):** el extra
> `huggingface_hub[cli]` no existe en esa versión (`setup.py: extras = {}` sin `cli`; `click` es
> dependencia núcleo). La forma canónica de la descarga es
> `uvx --from "huggingface_hub==1.33.0" hf download …` — corrige Q2 y §3 arriba. Verificado además:
> con `--local-dir` nada toca la caché global y queda un bookkeeping `.cache/huggingface/` **dentro**
> de cada snapshot (conservar: habilita el re-download no-op offline,
> `file_download.py:1342-1360`); `--dry-run` falla sin red (`DryRunError`), así que el `%` exige
> conectividad (coherente con R-offline-1); el SHA del HEAD se consulta con
> `hf models info <id> --format json` (no existen `hf repo info`/`hf rev-parse`).

## 7. Fase 1 — hallazgos de los analistas y puntos en tensión

Análisis fan-out 2026-12-07: `software-architect` (reubicación F1–F8→etapas, riesgos, mapa ADR),
`cli-developer` (nomenclatura UI, V-19, arquitectura `tracing` verificada: `tracing 0.1.44`,
`tracing-subscriber 0.3.23`, `tracing-appender 0.2.5`; descartado `LocalTime` por
`unsound_local_offset` — timer UTC propio), `python-pro` (contrato `MODEL_DIR` + `hf download
--local-dir` + tutorial README — pendiente de volcar).

**Reubicación canónica adoptada del arquitecto** (refina D-014): preflight/prereqs y destino quedan
como **preámbulo sin numerar** antes de V-05; F8-merge `mcp.servers` vive dentro de **I1** (para que
`MODEL_DIR` exista antes de I2); F4 bootstrap `uv` = sub-paso de **I4**; gate `test-embed` +
`index-meta.json` + verificación estructural = **final de I5** (el gate exige `sentence-transformers`
del venv: es la única reinterpretación legal del orden del dueño); I2 usa el **`uvx` del host**
(prerequisito del canal), no el `uv` pineado; Update U2 = refresh de claves gestionadas del TOML
(el payload no porta el TOML real, solo `.example`).

Puntos que exigen confirmación del dueño (fusionados de ambos análisis):

| # | Tensión | Opciones |
| --- | --- | --- |
| P1 | Install sobre ficheros existentes en `.tepochcalli/`/`.opencode/`: ¿gana el payload (overwrite por entrada, unión de árboles) o el usuario (skip)? Q3 («merge conservador») vs D-017 («overwrite por entrada») | A) Unión de árboles: ficheros del payload sobrescriben; extra del usuario (skills propias, `models/`, `db/`) sobrevive; `opencode.json` merge por clave. B) Skip-if-exists en los 3 |
| P2 | Cancelación/error en I4–I5 (o «No» en V-19): ¿V-18 **conserva** el snapshot de modelo completo de esta corrida («Kept: reused on next install», coherente con acumulación D-015 y ahorro de red) o lo **borra** (R-offline-3 literal: workspace byte-idéntico, «sin restos»)? | A) Conservar snapshot completo, purgar solo parciales, y declararlo excepción escrita en ADR-023. B) Borrarlo todo (estRICTo) |
| P3 | `--non-interactive` vs V-19: ¿`--confirm` obligatorio para aceptar la puerta (sin él, usage failure tipado antes del primer escrito — patrón existente) o Yes implícito con `--non-interactive`? | A) `--confirm` requerido (gemelo en update). B) Sí implícito |
| P4 | U2 semántica: confirmar refresh gestionado del TOML conservando `[embedding]`/`api_key` + `.example` nuevo si cambió, con backup U1 | A) Sí. B) Otra (describir) |
| P5 | `.gitignore` huérfano: U3 ya no lo toca y el template del payload no ignora `.tepochcalli-staging/` ni `.tepochcalli-backup-*` — los vaults viejos acumularían basura en git | A) Corregir template + excepción única de merge de 2 líneas en Update. B) Corregir solo el template (vaults viejos viven con ello). C) V-17 informa al usuario |
| P6 | Remove R2→R3→R4 confirmado defendible (evita config-rota); la promesa V-18 en Remove debe reescribirse: no hay restore, cancelación deja staging y el menú ofrece «terminar Remove» | A) Sí, fijarlo en la spec. B) Ajustar orden |

**Respuestas del dueño (2026-12-07, tool de preguntas):** P1=**unión con payload ganando en conflicto** (los extras del usuario en `.tepochcalli/`/`.opencode/` sobreviven; `opencode.json` merge por clave; nada más se toca). P2=**conservar el snapshot completo** del modelo en cancelación de I4/I5 o «No» de V-19 (solo se purgan parciales; excepción expresa a R-offline-3 queda escrita en ADR-023). P3=**sí implícito + WARN** bajo `--non-interactive` (no rompe CI; `--skip-model` solo salta la rama del embedder). P4=**refresh gestionado**: U2 conserva `[embedding]`/`api_key` del TOML del usuario y actualiza `tepochcalli.toml.example` si cambió, todo respaldado antes en `.tepochcalli-backup-<UTC>/`. P5=**template + excepción de 2 líneas** (Update añade `.tepochcalli-staging*/` y `.tepochcalli-backup-*/` al `.gitignore` solo si faltan; payload gana además la regla `edit` deny `*.tepochcalli-staging*` como tarea de implementación). P6=**orden I1…R4 del dueño con semántica honesta de V-18 en Remove** (sin restore; menú detecta estado parcial y ofrece «Finish removal»). Aceptado tácito con el informe fusionado: **`index-meta.json` registrará `revision`** (mismatch por nombre+SHA, no solo nombre).

## 8. Mapa de redacción (borrador Fase 2, tras confirmar §7)

- `docs/adr/adr-023-instalacion-por-etapas.md` (nuevo): etapas I/U/C/D/R + `MODEL_DIR` canónico +
  descarga `uvx hf download` (reemplaza ADR-020 §4.6) + acumulación sin GC (reemplaza ADR-008 D8.4
  §5) + puerta V-19 + resolución de P1–P3; enmiendas-puntero a ADR-008/016/019/020.
- `docs/adr/adr-024-update-backup-alcance.md` (nuevo): backup `.tepochcalli-backup-<UTC>/` en
  Update + alcance 3 gestionados + merge Install (reemplazo parcial de ADR-022; reescribe su grep
  de verificación); enmienda-puntero a ADR-022.
- `specs/spec-installer-wizard.md`: Enmienda 2026-12-07 + **división exigida por umbral** (589
  líneas >500): mover §Enmiendas antiguas a `specs/spec-installer-historial.md` o crear
  `specs/spec-installer-etapas.md` con el contrato nuevo; re-indexar enlaces.
- `specs/spec-mcp-server.md` + `specs/spec-embeddings.md` + `specs/spec-vault-structure.md`:
  enmiendas `MODEL_DIR`, layout `<slug>@<sha>`, acumulación, gitignore (P5).
- `docs/backlog/wizard-cli-flujo-consola.md`: US-V19, reglas transversales (descarga CLI,
  etapas-por-operación), grafo = vistas normativo; `docs/APPFLOW.md`: journey destino v2 +
  journey (f) reescritos con etapas y sin F1–F8.
- `docs/BACKLOG.md` §8 fila de decisión + `docs/backlog/decisiones.md` filas D-014…D-020.
- `README.md`: nueva sección «Manual RAG setup» (tutorial `hf download` + TOML + `MODEL_DIR`) —
  autorización del dueño en la solicitud.
- Log por niveles (D-018): contracto en `spec-installer-wizard` §Enmienda (no lleva ADR); crates y
  formato de línea según análisis `cli-developer`.

## 9. FTR (2026-12-07)

- El dueño concedió el gate: [ADR-023](../adr/adr-023-instalacion-por-etapas.md) y
  [ADR-024](../adr/adr-024-update-backup-merge.md) **Accepted 2026-12-07**, junto con las 5
  enmiendas de spec (installer, mcp, embeddings, vault, rag) y los punteros de
  ADR-008/016/019/020/022. D-014…D-020 refrendadas (fila de gate en `docs/BACKLOG.md` §8 y
  `docs/backlog/decisiones.md`). WORKFLOW §Phase 6.13 queda **habilitada** (7 tajadas S1–S7,
  target `0.1.0-beta.11`); cero código en este ciclo — TD-83/84/85 siguen pendientes de ejecución.
