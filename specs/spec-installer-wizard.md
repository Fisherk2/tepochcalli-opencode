# Spec: Wizard de instalación (TUI Rust atomico y versionado)

* **Status:** Approved (FTR Phase 3→4, 2026-10-28 — ver `docs/WORKFLOW.md` §4; deuda nueva M6/D-b/F-T20 en `docs/TECH_DEBT.md`) · **Enmienda 2026-11-13** (estado de soporte de Windows en v1, §Enmienda D-b; canal de instalación `cargo binstall` primero, §Enmienda canal) · **Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)** (§Enmienda 2026-11-18) · **Enmienda 2026-11-25 — TUI responsive y propiedad de pantalla** (§Enmienda 2026-11-25) · **Enmienda 2026-11-27 — fiabilidad de F6 y cancelación compensada** (§Enmienda 2026-11-27) · **Enmienda 2026-12-01 (Accepted) — payload embebido en la rueda** · **Enmienda 2026-12-01 (Accepted 2026-12-01) — wizard CLI de consola** (sección final) · **Enmienda 2026-12-02 (Accepted) — V-18/V-05** (§Enmienda 2026-12-02) · **Enmienda 2026-12-02 C5.5 (Accepted) — sin preselección de modelo** · **Enmienda 2026-12-04 (Accepted) — staging atómico, UI en inglés, Esc y tamaño de descarga** (§Enmienda 2026-12-04) · **Enmienda 2026-12-04 — b10: F7 sin indexación y F8 estructural** · **Enmienda 2026-12-07 (Accepted 2026-12-07) — etapas por operación, V-19, MODEL_DIR y log por niveles** (FTR del dueño concedido el 2026-12-07; ADR-023/ADR-024) · **Split 2026-12-08 (S3)** — histórico 2026-11-13…2026-12-04 (b10) movido intacto a [spec-installer-historial.md](spec-installer-historial.md) (TD-82/TD-83) · **Enmienda 2026-12-08 (S3)** — Install I1–I5 (§Enmienda 2026-12-08) · **Enmienda 2026-12-11 (Accepted) — gate tipado y reintento CPU en Install** (ADR-027 §6; fila I5) · **Enmienda beta.17 — congelamiento de contrato 2026-12-14** (§Enmienda beta.17 — congelamiento de contrato) · **Enmienda beta.18 — V-12 sin prompt duplicado y probe con progreso 2026-12-15** (§Enmienda beta.18) · **Enmienda beta.20 — extra efectivo preservado, V-19 y observabilidad** (§Enmienda beta.20) · **Enmienda beta.22 — delta V-19 y skip de sync en Update (Fix 1)** (§Enmienda beta.22)
* **Date:** 2026-10-21
* **Author:** Arquitecto (entrevista /spec)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** docs/BACKLOG.md (sección "Wizard de instalación" + deuda cognitiva 1-5), ADR-013 (canal de instalación), ADR-003 (cargo-dist como backend de release), ADR-004 (uv/venv), ADR-007 (paso "Embedding provider" D7.1 + re-entrada D7.4), ADR-008 (transparencia de hardware D8.1-D8.3 + swap atómico D8.4), specs/spec-vault-structure.md (payload), specs/spec-embeddings.md (menú y edge cases), docs/APPFLOW.md (journey d)

## Summary

`tepochcalli` es un wizard CLI en Rust distribuido con `uvx tepochcalli` (ADR-014) que materializa un
vault de Obsidian listo-para-usar: instala el payload `obsidian-workspace/` **embebido en la misma rueda** (§Enmienda 2026-12-01; espejo del modelo `template/` de Fisherk2/codice-opencode), bootea `uv`, crea el venv del proyecto, presenta el paso **"Embedding provider"** (menú de cinco salidas de ADR-007/D7.1 **sin modelo preseleccionado**: el usuario teclea un ID de HF o elige API), registra el embedder en `index-meta.json` **sin construir el índice** (§Enmienda 2026-12-04 b10: lo construye el harness con `index_refresh`) y valida/fusiona las entradas `mcp.servers` de `opencode.json`. Cada corrida es atómica con rollback en fallo; la salida 5 del menú ("Configurar después") degrada RAG honestamente sin abortar la instalación.

## Problem / Motivation

Preguntas abiertas de BACKLOG.md: ¿qué gestor de paquetes?, ¿debo registrarme en algún sitio?, ¿puede el usuario final evitar instalar dependencias nativamente? La respuesta de arquitectura: el usuario no instala Python ni Node ni bun; el wizard —un binario único descargado con un oneliner— hace todo dentro de `.tepochcalli/`.

> Como investigador sin perfil DevOps, quiero ejecutar un solo comando, responder unas pocas preguntas en una TUI y tener el vault con RAG funcionando.

## Goals and Non-Goals

### Goals

* Canal de instalación: **`uvx tepochcalli`** (ADR-014, §Enmienda 2026-11-18); `cargo binstall`
  y los scripts `install.sh`/`install.ps1` quedan como canal heredado.
* Flujo atómico de 8 fases con rollback por compensación (ver Detailed Design). *(Histórico 2026-12-09: reemplazado por etapas I/U/C/D/R, §Enmienda 2026-12-07.)*
* Idempotencia: re-ejecutar = reparación/no-op, nunca duplicados.
* Flags `--offline` (usa cachés locales, sin red — válido solo con `models/` o config API presente) y `--skip-model` (equivale a la salida 5 del menú embedder: instalar sin provider).
* UX de fallo accionable: qué fase, por qué, qué hacer, dónde está el log.

### Non-Goals

* Actualizaciones automáticas del vault del usuario (se re-ejecuta el wizard; upgrade asistido = futuro).
* Gestionar la instalación de Obsidian ni de OpenCode (solo detectar; el wizard abre instrucciones si faltan).
* Editor de la config RAG (eso es `tepochcalli.toml`, spec-embeddings).
* Gestionar el binario del host: lo gestiona `uvx` (§Enmienda 2026-11-18); `uninstall` no lo borra.

## Proposed Solution

Crate Rust `tepochcalli` (workspace con el payload `obsidian-workspace/` embebido en la **misma rueda** vía `[tool.maturin] data = "wheel-data"`, §Enmienda 2026-12-01). Modelo de instalación espejo de codice-opencode: el directorio `obsidian-workspace/` del repo ES el `template/`: se copia a la ruta del vault elegido por el usuario (fusionando, nunca sobreescribiendo archivos del usuario), y luego las fases runtime preparan `.tepochcalli/`.

## Detailed Design

> **Histórico (pre-2026-12-07):** las «8 fases F1–F8», el swap con auto-GC y `--keep-previous` describen el contrato anterior, reemplazado por las **etapas I/U/C/D/R** (§Enmienda 2026-12-07; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../docs/adr/adr-024-update-backup-merge.md)).
> Se conserva como contexto; **no es contrato vigente** (errata 2026-12-09).

### Fases (atómicas, con compensación)

> *Diagrama F1–F8 retirado en beta.18 por redundante con la tabla siguiente y con §Enmienda 2026-12-07; el histórico completo vive en [spec-installer-historial.md](spec-installer-historial.md).*

Nota D7: el paso "Embedding provider" (fase 6) va **entre** el venv sync (fase 5) y F7 para las salidas 1-4; F7 solo escribe `index-meta.json` (lo construye el harness) y la salida 5 la omite (checklist degraded). Un fallo de descarga/validación en fase 6 **no aborta**: fallback a la salida 5 (§Fases, fila 6).

| # | Fase | Compensación en fallo |
| --- | --- | --- |
| 1 | Detectar prereqs (Obsidian en rutas estándar por SO; `opencode` en PATH; memoria/disco) | sin cambios; guía de qué instalar |
| 2 | Seleccionar destino del vault (ruta nueva o vault existente) | sin cambios |
| 3 | Copiar payload (carpetas numeradas, `.opencode/` con agents/commands/skills, `AGENTS.md` del vault, `opencode.json` base, `00-resources/` con muestras md+PDF) | borrar lo copiado en esta corrida (marca `.tepochcalli/.install-intent`) |
| 4 | Descargar y verificar (SHA-256) el binario `uv`; chmod y ejecución desde `state_dir()` del SO (fuera del vault); `.tepochcalli/bin/uv` = symlink en Unix; uv asegura CPython gestionado (el usuario NO necesita Python) | eliminar `bin/` del vault y del state root y `.uv-stage` — nunca el state root (logs) |
| 5 | `uv venv .tepochcalli/venv` + `uv sync` desde `pyproject.toml` (`cocoindex[lancedb,sentence-transformers,litellm]`, `markitdown[docx,pptx,xlsx,xls,pdf]` — ADR-011) | `rm -rf venv/` |
| 6 | Paso **"Embedding provider"** (menú D7.1/ADR-007) con filas de transparencia de hardware (D8.1) y badges de detección del host (D8.2): salida 1 fila del catálogo sin preselección (p. ej. `paraphrase-multilingual-MiniLM-L12-v2`, ~470MB a `models/`), salida 2 presets `BAAI/bge-m3` / `all-MiniLM-L6-v2` de `presets.toml` con peso estimado y detección de GPU (advertencia, no bloqueo), salida 3 ID libre de HuggingFace tras el gate **test-embed** (`HF_TOKEN` opcional para gated), salida 4 API LiteLLM con clave en `.tepochcalli/tepochcalli.toml` (gitignored), salida 5 "Configurar después" | un fallo de descarga/validación **no aborta**: `rm -rf models/` parcial + fallback a salida 5 (instalación completa en estado `degraded`) |
| 7 | Escribir `.tepochcalli/db/index-meta.json` con `{model, dims}` de F6 (temp+rename; **omitida en salida 5**). **No indexa**: el harness lo hace con `index_refresh` | borrar el sidecar y su `.tmp` |
| 8 | Fusionar `mcp.servers` en `opencode.json` (ver abajo) y verificar en Rust los artefactos de arranque del MCP (sin proceso Python) | restaurar en memoria los bytes de `opencode.json` (ADR-022: sin `.bak`) |

* La fase 1 no puede "deshacerse"; las fases 3-8 crean solo artefactos propios → la compensación es puramente de archivos bajo rutas del runtime/payload de esta corrida. Nunca se tocan `.obsidian/` ni archivos previos del usuario (la merge del payload omite existentes salvo plantillas gestionadas).
* Si la fase 8 detecta una entrada `tepochcalli-rag` previa, la valida (comando apunta al venv actual) y solo la reescribe si difiere, conservando las demás servers del usuario **y las claves de `environment` que no gestiona**: solo impone `TEPOCHCALLI_ROOT`, así que `INDEXER_DIR` y `TEPOCHCALLI_TOP_K` (declaradas en el payload) sobreviven a reinstalar.
* **Contenido inicial de `00-resources/` (D22):** la fase 3 crea `00-resources/` con el case exacto que indexa el flow y deja 2 placeholders — 1 `.md` y 1 `.pdf` válido y parseable por markitdown — para que el primer `index_refresh` tenga material.
* **Materialización del modelo (T6/D59, ADR-011):** F6 no descarga desde Rust (D25). Invoca el CLI del flow `python -m tepochcalli_flow embed-check --model <id> --revision <sha>`: ese comando descarga con la revisión pineada (de `presets.toml`, o el `sha` que devuelve la API de HF para un id libre) y materializa el directorio estable `<models>/<slug>@<sha>/` (`slug` = id con `/`→`__`). Tras el gate, el wizard **verifica** que el directorio existe y no está vacío **antes** de escribir `[embedding]` (`provider`, `model`, `revision`, `device`); si no, F6 falla y compensa a la salida 5. `rag_status.embedder.model` sigue reportando el **id**. Sin SHA conocido (API caída) la verificación acepta cualquier `<slug>@*` no vacío — `shortcut:` con falso positivo posible si coexiste un snapshot viejo del mismo modelo.
* **Semántica de rollback del provider (D7.1):** si la descarga o el gate test-embed de la fase 6 fallan tras el reintento, el wizard **cae a la salida 5 en vez de abortar**: el vault se instala COMPLETO (todas las demás fases del wizard corren), F7 no escribe `index-meta.json`, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config.

### Transparencia de hardware y detección de host en el paso embedder (D8.1-D8.3/ADR-008)

#### D8.1 — Filas de requisitos visibles ANTES de seleccionar (NFR cero-sorpresas)

Cada fila del menú "Embedding provider" —presets e IDs libres de HuggingFace— muestra pre-elección `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status`, cada número con procedencia (`medido`/`estimado`/`declarado`), nunca una estimación como promesa. Fuentes, fórmula `params × 4 bytes × 1.3` y metadatos: specs/spec-embeddings.md §Tres fuentes de verdad; el RSS pico se muestrea en el gate test-embed para TODO camino local.

#### D8.2 — Secuencia de detección del host (al entrar en el paso)

1. **Sondeo base:** RAM total + disco libre vía crate `sysinfo`.
2. **Sondeo GPU (opcional):** probe de `nvidia-smi`/`rocm-smi` en PATH; ausencia silenciosa = no hay GPU, **no es un error**.
3. **Cómputo de badge por opción**, ratio = `rec_ram_gb` / RAM disponible:

| Badge | Criterio (testeable) |
| --- | --- |
| `recommended` | la opción cabe con ≥50% de margen (ratio ≤ 2/3 de la RAM disponible) |
| `viable` | cabe, con margen bajo |
| `no recomendado` | el requerimiento estimado excede la RAM disponible, **o** `gpu_recommended` && sin GPU detectada |

   Fila canónica para tests (host de 4 GB): fila MiniLM (≈0,5 GB disk, ~0,9 GB est. RAM) con badge calculado por peso+hardware, sin preselección; `BAAI/bge-m3` `no recomendado` (≈2,3 GB disk, ~2,9 GB est. RAM).
4. **Fallback:** si el sondeo falla (`/proc` ilegible, plataforma exótica) → valores declarados de `presets.toml`, **sin badge de veredicto**, y la instalación continúa — nunca un crash.

#### D8.3 — Advertir, nunca bloquear (locked)

El badge `no recomendado` es advertencia; la selección sigue siendo posible (cuantización, "sé lo que hago", la máquina más grande de mañana). No se re-regula: aplica la fila existente de la matriz de edge cases de specs/spec-embeddings.md ("GPU insuficiente para `BAAI/bge-m3` → advertencia, no bloqueo").

### Swap de modelo atómico sin reinstalar (D8.4/ADR-008)

> **Histórico 2026-12-09:** el auto-GC y `--keep-previous` de este apartado ya **no son
> contrato**; [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) los retira (modelos se
> acumulan; borrado explícito = etapa D2 o Remove, §Enmienda 2026-12-07). Se conserva como contexto.

Secuencia de estados de `tepochcalli config embedder` cuando el vault ya tiene un embedder
activo (respuesta user-facing a "cambié de opinión / elegí mal"):

1. **Mostrar estado actual:** model, dims, filas del índice, tamaño de db (lectura local con forma `rag_status`).
2. **Elegir nuevo embedder:** el mismo menú D7.1 con transparencia D8.1 y badges D8.2.
3. **Advertencia explícita de re-index:** re-index completo requerido (LanceDB no puede mezclar dimensiones — consecuencia ADR-006 §6); tiempo estimado desde el tamaño del índice actual; requiere `--confirm` (evoca el contrato D7.4: `tepochcalli reindex --confirm`).
4. **Descarga + gate test-embed** del modelo nuevo (RSS medido registrado) **→ re-index** con el nuevo embedder. **Invariante: el índice viejo permanece intacto y servable durante todo el proceso** — el target gestionado de CocoIndex construye filas nuevas; la tabla vieja **no se elimina hasta el éxito**.
5. **Éxito → conmutación atómica** de `config.model` + metadatos; **entonces** (y solo entonces) se borra el cache del modelo viejo de `models/` (auto-GC). El flag `--keep-previous` desactiva el borrado.
6. **Fallo en cualquier paso → rollback:** config, índice viejo y modelo viejo quedan intactos (cambio de estado cero); el vault nunca queda en half-state. Durante todo el flujo, `search` solo degrada para la indexación de archivos nuevos, **nunca para lecturas del índice existente**.

### Merge/validación del bloque MCP (fase 8, resultado esperado)

```jsonc
{ "mcp": { "servers": {
    "tepochcalli-rag": {
      "type": "local",
      "command": [".tepochcalli/venv/bin/python", "-m", "tepochcalli_mcp"],
      "cwd": ".",
      "environment": { "TEPOCHCALLI_ROOT": ".", "MODEL_DIR": ".tepochcalli/models" },
      "disabled": false
    }
} } }
```

La única entrada gestionada es `tepochcalli-rag` (D19): la fase 8 **no registra `mcp.servers.markitdown`** — la conversión a Markdown es **en proceso** vía `add_source` (librería `markitdown`, no server standalone), retirada del payload en `ee26073` y reforzada por `tests/unit/test_opencode_payload_registration.py` (`MANAGED_KEYS`). Si el vault del usuario trae una entrada `markitdown` previa, la fase 8 la elimina. **Enmienda beta.13 (2026-12-10):** la forma gestionada gana `"protocol": "legacy"` tras `cwd` (el snippet de arriba queda como histórico); el merge sigue tocando solo `tepochcalli-rag` — ver [`spec-mcp-server` §Enmienda 2026-12-10](spec-mcp-server.md).

El comando del MCP se **genera por SO** (D20): `.tepochcalli/venv/bin/python` en POSIX y `.tepochcalli/venv/Scripts/python.exe` en Windows, con `-m tepochcalli_mcp` en ambos casos (D17: forma `python -m`, nunca console script).

(Snippet canónico y justificación del venv en vez de `uvx`: spec-markitdown §config.)

### TUI (D23)

El wizard usa una TUI line-based con `dialoguer` (`Select` con default preseleccionado, `Input` para texto, `Confirm` para confirmaciones) — no `ratatui` full-screen. La TUI **nunca** se usa sin TTY: el modo `--non-interactive` es obligatorio en CI y falla con error tipado si le falta una respuesta.

### Flags

* `--offline`: omite fases que requieren red (modelo/wheels — el payload viaja en la rueda, §Enmienda 2026-12-01): requiere caché previa (`models/`, cache uv). Regla D7.3: `--offline` solo es válido si existe `models/` cacheado **o** una config de API externa presente; si falta lo necesario, fallo limpio con `E_OFFLINE_NO_CACHE` nombrando qué se necesita descargar.
* `--skip-model`: equivale no-interactivamente a la salida 5 del menú embedder ("Configurar después"): el vault se instala COMPLETO (todas las demás fases del wizard corren), F7 no escribe `index-meta.json`, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config. `search` responderá `E_NO_EMBEDDER` hasta completar la re-entrada.
* (v2 sugerido) `--vault <ruta>`, `--non-interactive` para CI.

### Re-entrada y superficie CLI post-instalación (D7.4/ADR-007)

* `tepochcalli config embedder` — reabre el menú "Embedding provider" (D7.1) sobre un vault ya instalado; escribe `[embedding]` en `.tepochcalli/tepochcalli.toml`, corre el gate test-embed para IDs libres, y si hay un embedder activo ejecuta el flujo completo de swap atómico D8.4 (§Swap de modelo atómico; flags `--confirm`, `--keep-previous`). *(Histórico 2026-12-09: el swap/auto-GC y `--keep-previous` los retira ADR-023; hoy `config` = Change C1–C3.)*
* `tepochcalli reindex --confirm` — swap de modelo = re-index completo **destructivo** (vacía y regenera `chunks` en `.tepochcalli/db/`); requiere confirmación explícita; procedimiento alineado con specs/spec-embeddings.md §Procedimiento de swap de modelo.
* `tepochcalli install [--resume]` — corrida atómica de 8 fases (arriba); `--resume` reusa artefactos válidos. *(Histórico 2026-12-09: hoy son las etapas Install I1–I5, §Enmienda 2026-12-07.)*
* `tepochcalli remove --vault <ruta>` — canónico (`0.1.0-beta.7` **declarado**, no publicado); `uninstall`/`desinstall` son alias deprecados que nombran `remove` y caducan en `0.1.0` estable (ADR-019 §4.5); retiro de `ratatui`/`crossterm` completado en S7, quedan `dialoguer 0.12` + `indicatif` — ver §Rollback / Monitoring.
* (P2, nice-to-have D8.4) `tepochcalli models list` / `tepochcalli models prune` — higiene de la cache `models/` tras swaps: inventario con procedencia (medido/declarado) y limpieza de modelos huérfanos.
* Checklist de re-entrada (salida 5): `tepochcalli config embedder` → provider + descarga/API → `index_refresh()` (o re-ejecutar `install --resume`) → smoke-test `search`. El wizard lo imprime al terminar la instalación degraded.

### Versionado y release (D5/ADR-003; canal superado por ADR-014)

* One-version rule: el binario y el payload comparten semver y viajan en la misma rueda
  (§Enmienda 2026-12-01); el tarball `tepochcalli-workspace-<ver>.tar.gz` del tag queda como
  compatibilidad. El detalle del canal heredado (cargo-dist/binstall) vive en §Enmienda canal
  2026-11-13 y §Enmienda 2026-11-18; ADR-003/013/014 son la fuente.

### UX de fallo

* Panel final rojo con: fase fallida, `status:` (exit code o «killed by a signal»), `detail:` (cola del stderr, 20 líneas/4 KB), comando de reintento (`tepochcalli install --resume`) y ruta del log abierto al arrancar (`$XDG_STATE_HOME/tepochcalli/install-<pid>.log` o el equivalente de `%LOCALAPPDATA%`; el log NO vive en el vault).
* Códigos de salida: 0 ok; 10-19 prereqs; 20-29 red; 30-39 disco/permisos; 40+ fallo interno del motor.

## Alternatives Considered / Trade-offs

**bunx/npm** (añade Node/bun al host, D5), **crates.io/cargo install** (toolchain Rust, ADR-003), **script bash + pip al host** (sin aislamiento ni rollback) e **instalador gráfico** (coste sin beneficio CLI) rechazados. Pros: un comando, cero prereqs Python, atómico/resumible, vault portable. Cons: primer arranque con internet, CI multi-plataforma y payload grande en la rueda.

## Testing Strategy

* Matrix + idempotencia: VM limpia por plataforma (Ubuntu latest, macOS arm64, Windows) — acceptance "clean VM → installed vault with one command incl. deps" (Phase 3 exit, docs/WORKFLOW.md); **Windows soportado con verificación pendiente** (§Enmienda D-b). `install` dos veces → mismo estado, cero duplicados en `opencode.json`/`00-resources/` (SPEC.md §Testing).
* Fallo inducido y `--offline` con/sin cachés → rollback, `.bak` intacto y `E_OFFLINE_NO_CACHE`
  (detalle en §Enmienda 2026-11-20).
* Salida 5 (y `--skip-model`): instalación COMPLETA sin fase 7 + checklist degraded + `search` → `E_NO_EMBEDDER` + `rag_status` → `degraded` con `fix_hint` (ADR-007). Gate test-embed con ID HF no-embedding → rechazo en fase 6, sin half-config, fallback a salida 5.
* D8.1/D8.2: host fixture de 4 GB → fila `BAAI/bge-m3` con badge `no recomendado` pero SELECCIONABLE; fila MiniLM con badge calculado, sin preselección; todo número muestra etiqueta `medido`/`estimado`/`declarado`.
* D8.4 swap atómico: durante el re-index una `search` resuelve contra el índice viejo (servable); tras éxito el modelo viejo no está en `models/` (sí con `--keep-previous`); descarga interrumpida a mitad del swap → cambio de estado cero (config/índice/modelo viejos byte-a-byte intactos). *(Histórico 2026-12-09: el swap/auto-GC y `--keep-previous` ya no son contrato; ADR-023.)*

## Security Considerations

* Verificación SHA-256 de los wheels de PyPI y de los assets del canal heredado; en el default el
  payload no se descarga: viaja dentro de la rueda (§Enmienda 2026-12-01). Histórico: `cargo
  binstall` y `curl | sh` con el caveat de inspección (docs/SECURITY.md).
* El modelo se descarga de HuggingFace; uv baja wheels de PyPI — ambas provenancias declaradas en SECURITY.
* El wizard solo escribe la clave API de la salida 4 (LiteLLM) en `.tepochcalli/tepochcalli.toml` (gitignored por fichero) — nunca en logs, `opencode.json` ni fuera del vault; `HF_TOKEN` vive solo en el entorno del proceso de descarga (specs/spec-embeddings.md §HF_TOKEN).

## Rollback / Monitoring

* Remove: `tepochcalli remove --vault <ruta>` elimina `.tepochcalli/` y deja notas (payload de usuario no se borra); telemetría: ninguna por default, solo logs locales para soporte.

## Open Questions

Ninguna pendiente. Resuelta (D21): `--resume` **deduce por artefactos presentes + marker `.tepochcalli/.install-state`** — no guarda el estado de fase en `bin/.install-state`; reusa artefactos válidos y reanuda desde la primera fase incompleta.

## Historial de enmiendas (movido 2026-12-08)

Las enmiendas Accepted 2026-11-13…2026-12-04 (b10) viven intactas en [spec-installer-historial.md](spec-installer-historial.md) (split TD-82/TD-83, S3); el contrato vigente empieza en la Enmienda 2026-12-07.

## Enmienda 2026-12-07 — Etapas por operación (ADR-023/ADR-024, Accepted 2026-12-07)

**Status: Accepted 2026-12-07** — **FTR del dueño concedido el 2026-12-07**. Decisiones: [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) (etapas, `MODEL_DIR` canónico, descarga por CLI de HF, log por niveles) y [ADR-024](../docs/adr/adr-024-update-backup-merge.md) (backup de Update y merge de Install — reemplazo parcial de ADR-022). Registro: [wizard-etapas-instalacion](../docs/backlog/wizard-etapas-instalacion.md) §6 (D-014…D-020 y erratas) y §7 (P1–P6). UI normativa: [wizard-cli-vistas](../docs/backlog/wizard-cli-vistas.md) (V-01…V-19 y su appflow). **No cambian** canal `uvx`, UI/UX, códigos de salida ni contrato MCP; las 8 fases F1–F8 pasan a **etapas por operación** (id interno, label en inglés) en V-06/V-09/V-13/V-15/V-16.

**Preámbulo (sin numerar, por operación):** prereqs + destino + **preflight R-offline-1 por operación** (sondea PyPI/HuggingFace según lo que necesite la operación; la sonda `--dry-run` de V-14/V-11 aporta evidencia viva) — todo **antes del primer escrito**; **V-05** confirma la acción (salir de V-05 ⇒ exit **41**, vault byte-idéntico).

### 🟦 Install — I1–I5 (V-15 → V-19 → V-15 → V-17)

| Etapa · label UI | Qué materializa | Compensación si falla/cancela | Objetivo |
| --- | --- | --- | --- |
| **I1** `install-copy-payload` · "Copying workspace files…" | Unión de árboles del payload: los ficheros gestionados del payload **ganan** en conflicto en `.tepochcalli/` y `.opencode/`, los extras del usuario sobreviven; `opencode.json` merge por clave `mcp.servers.tepochcalli-rag` — **así `MODEL_DIR` queda vivo antes de I2** (D-015, default `.tepochcalli/models`); `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` y `.obsidian/` solo si ausentes (P1); staging atómico (ADR-022); markers `.install-intent`/`.install-state` con los ids de etapa | descartar el staging y restaurar los bytes del snapshot | <1 min |
| **I2** `install-download-model` · "Downloading embedding model…" | Omitida si «Set up later» (V-14) o API (V-12). Hijo `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude "onnx/*" --exclude "openvino/*" --exclude "openvino_model.*" --exclude "*.h5" --exclude "*.onnx" --exclude "*.msgpack" --local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()` — el `uvx` del host, no el `uv` pineado de I4 (D-016; sustituye la descarga en proceso de ADR-020 §4.6). Tras el hijo: verificar snapshot presente y no vacío. tqdm del stderr alimenta la barra; el `%` sale del `--dry-run` — sin red no hay `%` (R-offline-1 ya sondeó) | `kill_group` del hijo y purga de parciales (nunca del snapshot completo) | <10 min/GB |
| **I3** `install-write-config` · "Writing configuration…" | **Solo** `.tepochcalli/tepochcalli.toml` (`600`, ADR-021) con `provider`/`model`/`revision`/`device` (+ `trust_remote_code` si hubo concesión) y la sección `[chunking]` con los defaults documentados `max_chunk_size = 1536` / `overlap = 192` (BYTES, spec-rag-engine §Chunking) | borrar el TOML escrito en esta corrida (Install sigue sin backup propio) | <10 s |
| **V-19** puerta antes de I4 · "Dependencies" | Lista solo el delta old→new desde `.tepochcalli/uv.lock` (scan `[[package]]` sin parser TOML nuevo; beta.22: nunca el lock entero; Install fresco = todo `NEW`; sin locks legibles, texto genérico); `shortcut:` tamaños por paquete omitidos, entran si se autoriza red. «No» o `Esc` ⇒ V-18 con la excepción P2; `--non-interactive` ⇒ YES implícito con WARN (P3); `--skip-model` **no** la salta | sin escrituras pendientes: V-18 compensa I1–I3 | <3 s |
| **I4** `install-create-venv` · "Creating virtual environment…" | Sub-paso bootstrap del `uv` pineado (SHA-256, `state_dir()` + symlink en el vault, ADR-017) + `uv venv` con `--clear` idempotente | retirar `venv/` y `bin/` del vault y del state root, nunca el state root (logs) | <30 s |
| **I5** `install-dependencies` · "Installing dependencies…" | `uv sync --frozen` + import check + gate `test-embed`, que **corre aquí** porque exige `sentence-transformers` del venv, tras la puerta **V‑20 opt-in**: default `Saltar` (sin responder = no correr), duración anunciada desde el presupuesto del gate; `--non-interactive` omite con el hito `gate omitted: non-interactive`; saltar **no** es fallo (`dims: null` en el meta, la verificación corre igual y V‑17 avisa «modelo sin verificar»); Esc en V‑20 ⇒ rollback V‑18. Fallo del gate si corre: con `device` CUDA se pregunta si reintentar el gate en CPU ([ADR-027](../docs/adr/adr-027-torch-por-compute-capability.md) §6) — aceptar persiste `device = "cpu"` (escritor de I3, provider/modelo intactos) y completa sin re-descargar ni re-sincronizar; declinar/Esc o un segundo fallo ⇒ `stage_failed` (rollback V‑18, exit 45, snapshot de I2 conservado, que sobrevive acumulado en todo caso). Cierra con `index-meta.json` `{model, dims, revision}` y la verificación estructural **ex-F8** (Rust, sin Python) | borrar `venv/` y `index-meta.json`; snapshot de I2 conservado | <6 min (presupuesto del gate `embed-check`: 1800 s, override `TEPOCHCALLI_GATE_TIMEOUT_SECS` — en NTFS/fuseblk en frío el arranque solo puede superar los antiguos 900 s: import-check frío 175,3 s e imports ML 269,4 s medidos en beta.11) |

* **Errata 2026-12-09 (I2 `--exclude`):** el comando canónico usa **un solo** `--exclude` con lista separada por comas (`EXCLUDE_GLOBS` en `application/hf_cli.rs:32`; [ADR-023 §4.4](../docs/adr/adr-023-instalacion-por-etapas.md)); los `--exclude` repetidos de la fila I2 son la forma histórica del borrador.

* **Regla V-18 Install (P2):** la cancelación o el fallo en I4/I5 —y el «No» de V-19— **conserva el snapshot `<slug>@<sha>` completo**; log y panel publican `Kept: embedding model <id>@<sha> — reused on next install` y solo se purgan los parciales (excepción expresa a R-offline-3, donde «documentos» = notas, PDFs y config del usuario). `--resume`: I2 hecho ⇔ snapshot materializado — no se re-baja (`hf` omite por etag; sin reanudación a nivel de byte).

### 🟩 Update — U1–U5 (V-06 → V-19 → V-06 → V-17)

| Etapa · label UI | Qué | Compensación | Objetivo |
| --- | --- | --- | --- |
| **U1** `update-backup-configs` · "Backing up configurations…" | `tepochcalli.toml` + `opencode.json` a `.tepochcalli-backup-<UTC>/` en la raíz del vault — **única ruta con backup** (ADR-024; Install y Remove siguen sin él) | borrar el backup si la operación no llega a pisar los configs | <10 s |
| **U2** `update-refresh-config` · "Refreshing configuration…" | TOML: refresh gestionado **conservando `[embedding]` y `api_key`** (P4) + migración acotada del TOML real (ADR-031: rename `api_key_env`→`env_name_api_key` y bloque `[extraction]` comentado si falta; nunca pisa valores ni crea el fichero); `tepochcalli.toml.example` se regenera solo si cambió frente a la versión instalada; `opencode.json` merge gestionado por clave | restaurar los 2 configs desde U1 | <30 s |
| **U3** `update-copy-payload` · "Copying workspace files…" | Solo `.tepochcalli/`, `.opencode/` y `opencode.json`, por fichero, excluyendo `venv`/`db`/`models`/`bin`/`tepochcalli.toml`. **Invariante: `MODEL_DIR` queda fuera del `rename`** — los modelos del usuario se conservan. `AGENTS.md` y `.gitignore` fuera de alcance, salvo las 2 líneas de gitignore si faltan (P5, ADR-024) | restaurar los 2 configs desde U1 y descartar el staging | <1 min |
| **U4** `update-create-venv` · "Updating virtual environment…" | = I4 en modo update, tras la puerta V-19 con `--confirm` gemelo y el delta ya formateado; con el skip total (beta.22) no pregunta ni recrea el venv | como I4 | <30 s |
| **U5** `update-install-deps` · "Updating dependencies…" | = I5 en modo update; decide por delta/flip/I5/`venv_ok` (beta.22), no por byte-diff del lock | como I5 | <5 min |

* **V-18 Update:** restaura los 2 configs **solo** desde el backup de U1.

> **Erratas 2026-12-09 (Update, contra el código y ADR-023/ADR-024):**
>
> * **U2 label:** el literal vigente es `Updating configuration…` ([ADR-023:91](../docs/adr/adr-023-instalacion-por-etapas.md), `domain/phase.rs:95`); la fila de arriba dice `Refreshing configuration…` (histórico del borrador).
> * **U1 backup:** el backup **no se borra** si la operación no llega a pisar los configs; `rollback_update` restaura y **conserva** el directorio (ADR-024 §4.1: los backups no se purgan solos, los gestiona el usuario). La compensación de la fila U1 queda superada.
> * **U3 granularidad:** el código publica **solo `.opencode/` y `.tepochcalli/`** por `rename`; `opencode.json` se fusiona por clave en **U2**, no en U3 («3 entradas» = superficie gestionada, no tres `rename`).
> * **Enmienda 2026-12-17 (Accepted, beta.22 — [ADR-031](../docs/adr/adr-031-migracion-toml-en-update.md)) — migración U2 del TOML real:** rename `api_key_env`→`env_name_api_key` en `[embedding]` + `[extraction]` comentada si falta (solo si cambió; escritura `600` atómica, rollback U1 si falla). Negativas conservadoras (no-UTF-8, symlink, sin `[embedding]`, secciones/claves duplicadas, líneas irreconocibles, `"""`/`'''`) ⇒ intacto + aviso por `emit_log` sin valores y el Update continúa; al día ⇒ silencio. C3/D3 preservan `[extraction]` verbatim; Re-Install (I3) sin cambios.

### 🟪 Change — C1–C3 · 🟥 Delete — D1–D3 · 🔴 Remove — R1–R4

| Etapa | Qué | Objetivo |
| --- | --- | --- |
| **C1** `change-list-models` | Inventario de `MODEL_DIR` con badge `update` (ya existe) o `install` (no) — mismo formato en los tres listados | <3 s |
| **C2** `change-download-model` | `hf download` del id nuevo, o **update al HEAD** si ya está en `MODEL_DIR`; el SHA del HEAD se resuelve con `uvx --from "huggingface_hub==1.33.0" hf models info <id> --format json`. Tras la descarga, puerta **V‑20 opt-in** (solo local): Saltar ⇒ la config nueva se aplica **sin verificar** y el resumen avisa «modelo sin verificar»; Probar ⇒ el gate corre antes de C3 y su fallo aborta sin aplicar | <10 min/GB |
| **C3** `change-write-config` | `[embedding]` del TOML, **preservando verbatim** una sección `[chunking]` existente (valores y comentarios del usuario; si no la hay, el default 1536/192 de I3); **V-17 avisa** «índice obsoleto hasta `index_refresh`» (D-019: sin re-index en el wizard) y lista los modelos de `MODEL_DIR` con su peso en GB (du propio, ~20 líneas con `std::fs`) | <10 s |
| **D1** `delete-list-models` | Inventario con badge `delete` en el modelo objetivo | <3 s |
| **D2** `delete-model` | **Único borrado de modelo fuera de Remove:** `<MODEL_DIR>/<slug>@<sha>` del activo | <2 min/GB |
| **D3** `delete-clear-config` | Deja vacías en el TOML las variables afectadas (si el activo era API: `api_key` + id de modelo/proveedor) | <10 s |
| **R1** `remove-list-models` | Inventario de `MODEL_DIR` con badge `delete` | <3 s |
| **R2** `remove-harness` | Elimina `.opencode/` y `opencode.json` | <10 s |
| **R3** `remove-models` | Elimina `MODEL_DIR` y su contenido | <2 min/GB |
| **R4** `remove-runtime` | Elimina `.tepochcalli/` y todo su contenido | <5 min |

* **V-18 Remove (P6):** sin restore — Remove borra directo (ADR-022); la cancelación deja el staging y
  el menú detecta el estado parcial y ofrece **"Finish removal"**.
* **Acumulación (D-015):** los modelos se acumulan; el auto-GC del swap D8.4 §5 y `--keep-previous`
  quedan obsoletos (borrar = D2 o Remove).

### Retiro de nomenclatura

* **F1–F8 y H5–H11 dejan de usarse en docs vivos** — las etapas I/U/C/D/R los reemplazan como contrato.
  Los textos *Accepted* anteriores y los históricos congelados (registro en `CHANGELOG.md`, columnas «Antes»,
  instantáneas) **no se reescriben**. El dominio del código pasa de `Phase*` a `Stage*`: TD nueva en
  `docs/TECH_DEBT.md` (la abre el agente de gobernanza).

### Log por niveles (D-018)

| Aspecto | Regla |
| --- | --- |
| Dependencias | `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` — autorizadas por el dueño el 2026-12-07 |
| Niveles | `TRACE` por entrada · `DEBUG` decisiones por fichero y comandos hijo · `INFO` inicio/fin de etapa con `elapsed_ms` · `WARN` degradado, gates y puertas (V-19) · `ERROR` salida tipada |
| Archivo | `state_dir()/run-<pid>.log` **unificado** — jubila `install-<pid>.log` y el fallback `install-<unix-secs>.log` |
| Pantalla | trail = una línea por evento vía `bar.println`, **sin ring buffer**; la línea banner del verbo sigue directamente al aviso ESC, sin línea placeholder de logs |
| Precedencia | `TEPOCHCALLI_LOG` > `RUST_LOG` > default por versión: `CARGO_PKG_VERSION` contiene "beta" ⇒ `DEBUG` archivo + trail; estable ⇒ `INFO` archivo / `WARN` trail |
| Secretos | redacción de `hf_…`/`sk-…` en una única garganta `MakeWriter`; el stderr del hijo pasa por la misma redacción |

### Testing exigido

* Renombre de los gates de tests (`int_architecture.rs` y los `e2e_*`) a la nomenclatura de etapas.
* El assert «sin restos» **admite el snapshot conservado** por P2: va nombrado en V-17, no es fuga.
* `--resume` evaluado por etapas I; dry-run sin red ⇒ sin `%`; U1 crea el backup y U2 conserva
  `[embedding]`; Remove cancelado a mitad ⇒ "Finish removal" en el menú.
* El `grep` que veta `journal`/`.bak` (ADR-022) **sigue vigente**, ahora permitiendo
  `.tepochcalli-backup` en la ruta de Update.

* **Enlaces:** [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) ·
  [ADR-024](../docs/adr/adr-024-update-backup-merge.md) ·
  [registro §6/§7](../docs/backlog/wizard-etapas-instalacion.md) ·
  [vistas normativas](../docs/backlog/wizard-cli-vistas.md)

## Enmienda 2026-12-08 — S3 Install I1–I5 (Phase 6.13)

**Status:** Documental S3 — implementa §Enmienda 2026-12-07 en Install (contrato allí fijado; aquí solo el parte S3). Sin tag, Release, PyPI ni push.

* **Enum/runner:** `domain/phase.rs` pasa de F1–F8 a `Stage` I/U/C/D/R (literales UI EN de ADR-023); Install recorre I1→I5.
* **I1/I2:** unión de árboles con payload ganando + merge por clave (`MODEL_DIR` vivo antes de I2; markers de etapa); `hf download` (S2) con tqdm a la barra, omitida con «Set up later»/API. *shortcut:* probe de exclusiones grueso en I2.
* **I3/V-19/I4:** escribe solo `tepochcalli.toml` (`600`); *shortcut:* concesión `trust_remote_code` previa no se migra sin `--trust-remote-code`. Puerta Dependencies (scan sin parser nuevo; No/Esc⇒V-18; `--non-interactive`⇒YES+WARN; `--skip-model` no la salta) + bootstrap `uv`/`venv`.
* **I5:** `uv sync --frozen` + import check + gate `test-embed` (fallo ⇒ `provider = none`/`degraded`, snapshot conservado); cierra con `index-meta.json` y verificación estructural ex-F8.
* **Flags:** `--skip-model` omite I2+embedder; `--resume` por etapa; `.install-state` legacy mapeado a `Stage`; V-18 conserva el snapshot (`Kept: <id>@<sha>`).
* **Evidencia S3:** 323 tests a `Stage`; `rust-ci`/`quality` verdes sobre `f279382`. Update/Remove/CUDA/log intactos.

## Excepciones a la guía visual (2026-12-10)

La guía visual vigente es `docs/backlog/wizard-cli-vistas.md` (V-01…V-20); el corrector de 2026-12-10 la implementa **con estas excepciones declaradas** (textos nuevos en inglés, equivalente EN de la guía):

* **UI en inglés (contrato):** todas las cadenas visibles van en inglés
  (`KEYS_MENU`/`KEYS_OPERATION`, estados del menú, prompts, etapas, resumen).
  La guía está en español; se conserva por decisión del dueño.
* **Barra S4 sin porcentaje/ETA fingidos:** la línea de progreso es
  `{etapa} · {n}/{total} · elapsed {reloj} · ETA {declarada|—}`. Nunca hay
  `{percent}` ni ETA calculada: sin estimación declarada se pinta `ETA —`.
* **V-19 por delta (beta.22):** la puerta lista solo los cambios old→new filtrados por extra (ADR-026/027/028), nunca el lock entero; la guía pide «todas» (`:483`).
* **Extra de torch por compute capability (ADR-027):** con CC sonda conocido
  5.0 ≤ CC <7.5 el sync usa `--extra cu126` (la rueda `+cu130` no compila esas
  arch); CC ≥7.5, desconocido o <5.0 → `cu130`; sin device CUDA → `cpu`. Las
  filas CUDA de V-08/V-10 muestran el CC medido (y «cu126 wheel» bajo 7.5); el
  filtro de V-19 discrimina los forks por extra (sufijo de torch,
  `nvidia-*-cu12`/`-cu13`, versión de `cuda-toolkit`/`cuda-bindings`, subárbol
  `rocm-sdk-*` desde ADR-028). Ausente de la guía.
* **Filas GPU por vendor con badges y bloqueo (ADR-028):** la sonda prueba
  ambas herramientas (NVIDIA y AMD) sin retorno temprano; V-08/V-10 ofrecen
  solo los bloques del vendor detectado, con badge tras el token
  (`CUDA [NVIDIA]`, `ROCm [AMD]`, `cuda:N [NVIDIA]`, `rocm:N [AMD]`) y el
  sufijo medido (CC/cu126 en NVIDIA, `(gfx…, rocm7.14 wheel)` en AMD). El
  vendor equivocado se anuncia `[Blocked option]` en el cuerpo (con la GPU
  detectada y su CC/gfx) y **nunca** entra en las opciones del `Select`.
  AMD → `--extra rocm714` (TheRock `device-all`, solo Linux; persiste
  `device = "cuda"` vía HIP). Ausente de la guía.
* **V-04 todo bloqueado salvo Exit:** con versión instalada futura solo
  queda Exit habilitado; la guía no bloquea Update (`:102,112`).
* **Salida forzada en V-18:** un segundo SIGINT durante la compensación
  puede terminar el proceso (130, ADR-019); la guía dice «sin ESC hasta
  terminar» (`:580`).
* **Fila `cuda:N` extra** en V-08/V-10/V-14 cuando hay GPU (S7), ausente
  de la guía.
* **«Configure later» pasa por Aceptar + V-05** (manda el Appflow `:586`,
  no la nota «directo a V-15» de `:443`).
* **ESC en V-11 vuelve al menú** (no sale): el input marca «volver» y el
  bucle regresa a V-01…V-04 sin escribir nada.
* **Sin línea placeholder de logs en las vistas de operación:** la guía
  reserva una línea tras el aviso ESC para el trail; el render actual no
  la pinta — la línea banner del verbo sigue directamente al aviso ESC.
* **ESC en V-20 durante Change:** pinta la pantalla V-18 honesta (sin
  cambios de config aplicados; snapshot descargado conservado en
  `MODEL_DIR`) y aborta con 41 — no hay compensación de la descarga,
  que se acumula por diseño (D-015).

## Enmienda beta.17 — congelamiento de contrato

**Status: congelamiento 2026-12-14** — decisiones cerradas por el dueño el 2026-12-14 (informe
[../docs/diagnosis/beta16-field-report.md](../docs/diagnosis/beta16-field-report.md) §3/§6/§7).
Solo congela la pantalla API **V-12** y su probe; etapas I/U/C/D/R, la guía visual V-01…V-20 y el
gate local `test-embed` quedan intactos. Contrato del campo `api_base` y de la construcción:
[spec-embeddings](spec-embeddings.md) §Enmienda beta.17. La guía `docs/backlog/wizard-cli-vistas.md`
es trabajo ajeno en curso y **no se toca** en esta ola: esta enmienda es la fuente contractual
hasta que aquella la recoja.

### V-12 API: tres campos libres, sin presets

* V-12 presenta **tres campos libres**: URL base (opcional), ID exacto de modelo (obligatorio) y
  clave (obligatoria para guardar). **Sin presets** seleccionables de ningún proveedor. Como
  ayuda sí se permiten **ejemplos de texto** junto al campo — p. ej. ID `qwen3-embedding-8b` y
  base Go `https://opencode.ai/inference/go/openai/v1` — que no pre-rellenan ni preseleccionan
  nada (misma regla «sin preselección» de ADR-020).
* Si la base queda vacía, **no se escribe** `api_base` en el TOML: ausencia = comportamiento
  previo (LiteLLM deriva por el prefijo del id). Si se rellena, se escribe tal cual en
  `[embedding].api_base`; el `model` guardado es el ID sin reescribir (la normalización
  `openai/<id>` vive solo en la construcción del embedder, spec-embeddings §Enmienda beta.17).

### Validaciones en pantalla (corregibles, nunca silenciosas)

* **Base:** `https` obligatoria, salvo `http` en loopback (`localhost`, `127.0.0.1`, `::1`); sin
  userinfo, sin query, sin fragment y **sin sufijo `/embeddings`** (la base es el nivel `…/v1`;
  el sufijo lo añade la llamada). Valor inválido ⇒ error en el campo y no se avanza.
* **ID:** tal cual lo espera el endpoint — sin URL y sin que el usuario aporte el prefijo
  `openai/` (es solo ayuda de texto; la construcción tolera un prefijo ya presente sin duplicarlo).
  Un ID que contiene **`://`** se rechaza con la guía **«separa base e ID»** (texto visible en
  inglés, contrato UI vigente): lo que parece una URL va al campo base, y el resto, al ID.

### Probe manual estilo V-20 (1 llamada, solo si el usuario la pide)

* Acción explícita «Probar modelo» (*Test model*): al seleccionarla se hace **exactamente 1
  llamada real** a `(api_base, id, clave)`. Sin selección no hay llamada alguna (ni gate
  automático ni reintentos).
* **Éxito** ⇒ se muestran dimensiones y latencia medidas. **Ejecutado y fallido** ⇒ causa
  clasificada sin filtrar la clave (misma tabla que el wire,
  [spec-mcp-server](spec-mcp-server.md) §Enmienda beta.17) y **no se escribe configuración**:
  se vuelve a V-12 a corregir. **Saltado** ⇒ guardar está permitido con aviso visible «sin
  probar» junto al resumen.
* La clave nunca viaja por **argv**: llega al proceso del probe por variable de entorno o por
  fichero `600`. Este probe es el análogo API del gate local `test-embed` de V-20, sin
  sustituirlo: lo local sigue probándose descargando y cargando el modelo.

### Criterios de aceptación de esta congelación

* `external_config` con base ⇒ TOML con `api_base` + `model` pelado; sin base ⇒ TOML sin la
  clave `api_base` (sin cambio respecto de beta.16).
* ID con `://`, base `http` no-loopback, con userinfo/query/fragment o terminada en
  `/embeddings` ⇒ rechazados en pantalla antes de escribir nada.
* Probe: contador de llamadas = 0 al saltar, = 1 al pedirlo; fallo ⇒ config intacta.

## Enmienda beta.18 — V-12 sin prompt duplicado y probe con progreso

**Status: congelamiento documental 2026-12-15** — informe de campo beta.17 del dueño
([../docs/diagnosis/beta17-field-report.md](../docs/diagnosis/beta17-field-report.md)).
Refina §Enmienda beta.17 (V-12 y su probe) sin tocar etapas I/U/C/D/R ni el gate local.

### D-UI1 — V-12: un prompt por campo, sin duplicar

* La pantalla ya **NO** pinta etiquetas de campo ni líneas falsas «▶️ Type…». Cuerpo =
  ficheros a tocar + aviso de clave (mode `600`/gitignored) únicamente.
* Cada campo se pide **UNA vez**, en orden base→ID→clave, con el prompt único de
  `dialoguer` llevando etiqueta+ejemplo+ayuda:
  1. `Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings)`
  2. `Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free)`
  3. secreto `API Key (not shown on screen)` (prompt de `input_secret`, sin eco).
* Reintentos ante inválido: repintar la pantalla con línea ⚠️ estática (sin eco de lo
  tecleado, jamás de la clave) y re-pedir el **MISMO** prompt; Esc cancela vía puerto como hoy.

### D-UI2 — Sanitización V-12 (captura)

* **Base:** reglas vigentes de `validated_api_base` (https salvo loopback http, sin
  userinfo/query/fragment/`/embeddings`, sin whitespace/control, puerto 1..65535,
  trim + sin `/` final al guardar) — sin cambio de contrato, solo se declaran vigentes.
* **ID de modelo:** trim; no vacío; sin whitespace ni control en interior; sin `://`;
  sin comillas, backslash ni backtick; no empieza por `-`; longitud ≤512. (Denylist
  deliberada: IDs libres exactos de cada proveedor, ADR-020.)
* **Clave:** trim; no vacía; sin control ni whitespace interior tras el trim; se registra
  con `note_secrets` ANTES del probe (vigente); ningún mensaje de error la contiene.
* **Cambio de comportamiento declarado:** vacío en ID/clave deja de abortar en silencio:
  bucle de re-pedido con ⚠️ (Esc sigue saliendo). El loader Python de TOML editado a mano
  NO se endurece más en beta.18 salvo paridad evidenciada.

### D-PROBE — Probe manual con progreso estilo V-13

* El probe manual se ejecuta dentro de una pantalla de operación estilo V-13 vía
  `ui.run_stages` (limpia la vista, spinner+barra, banner/stage «Testing embedded model»,
  1 hito): línea de log inicial solo-host `POST {host}/embeddings — 1 call` (host pelado
  de la base validada; sin clave, sin userinfo, sin cuerpo).
* Al salir de `run_stages`, el panel de resultado (Embedding OK dims/latency, o línea ⚠️
  por causa retenida A11y-I1/I2) se repinta limpio antes del Accept/Cancel. `Skip`/
  no-disponible quedan como hoy. En no-TTY, `run_stages` corre en línea sin ANSI
  (contrato vigente, no se toca).

### Criterios de aceptación de esta enmienda

* El render de V-12 no contiene etiquetas duplicadas ni «▶️ Type…»; los tres prompts de
  D-UI1 aparecen una vez cada uno, en orden base→ID→clave.
* ID/clave vacío o inválido ⇒ ⚠️ sin eco y re-pedido del mismo prompt; Esc sale por el
  puerto vigente. Ningún error contiene la clave.
* Probe: durante la única llamada hay progreso visible en TTY y la línea de log es
  solo-host; al terminar, panel limpio antes de Accept/Cancel; fallo ⇒ config intacta.

## Enmienda beta.20 — Extra efectivo preservado, V-19 honesta y observabilidad de etapas

**Status: enmienda beta.20 (FZ-4)** — cierra el hueco de campo beta.19 §A ([../docs/diagnosis/beta19-field-report.md](../docs/diagnosis/beta19-field-report.md) §A): un Update cobró 392,9 s por un flip `cu126 → cpu` diferido que ningún comando anterior había sincronizado. Decisiones del dueño: Update preserva el `extra`/`device` efectivo y `config embedder` nunca sincroniza el `venv`.

### Extra efectivo preservado (marker + reuso en U5)

* El wizard persiste el `extra` que el último sync instaló —marker bajo `.tepochcalli/` o derivado del `torch` presente en el venv— tras el seam `installed_extra` de la planificación (módulo nuevo `installed_extra.rs`; `installer_venv.rs`, 1226 líneas, no crece) y **U5 lo REUTILIZA** en vez de re-derivarlo del TOML/sonda.
* Re-sonda vendor/CC solo en Install, ante cambio explícito de embedder, o si el marker falta/no casa con el `torch` presente (mitigación: vault mudado a otra GPU). Con provider API (`device=None`) el `extra` queda el ya instalado y nunca se cobra un flip diferido en silencio.

### Puerta V-19: el flip se anuncia antes de cobrarse

* Si el `extra` efectivo difiere del deseado, V-19 anuncia el flip **antes** de cobrarlo («`cu126 → cpu`: se reinstala el entorno» + coste cualitativo); sin flip, texto actual. El coste deja de descubrirse en U5.

### `config embedder`: solo TOML + marker, nunca sync del venv

* `config embedder` solo actualiza `tepochcalli.toml` + marker; **NUNCA** sincroniza el venv (decisión del dueño). Invariante verificable: los únicos llamantes de `run_deps_sync` siguen siendo Install y U5 (orden de etapas vigente).

### Observabilidad de etapas U4/U5

* U4/U5 registran `elapsed` por etapa en el log del wizard (INFO inicio/fin, D-018), sin cambiar tiempos: el U4 huérfano de 122,6 s de campo queda atribuible en futuras corridas.

### `uv` 0.13.16 en commit separado

* La subida `uv 0.12.9 → 0.13.16` va en **commit separado**, tras el resto de S-pins, con re-verificación del quirk `UV_PROJECT_ENVIRONMENT` (retirarlo solo con evidencia); no se mezcla con el relock.

### Criterios de aceptación

* Vault con venv cu126 + embedder API sin device ⇒ Update sin cambio de embedder = 0 uninstall/install de torch; flip decidido ⇒ anunciado en V-19.

## Enmienda beta.22 — V‑19 por delta; U5 no-op sin cambios de dependencias

**Status: enmienda beta.22 (Fix 1)** — precisa qué lista la puerta V‑19 y cuándo U5 es no-op, dentro de ADR-023/ADR-024. Sin ADR nuevo: la UI no cambia de fase ni de alcance (U4/U5 siguen siendo las etapas); cambia el contenido de la puerta y la guarda de U5.

* **Delta puro** (`application/deps_delta.rs`): lock viejo + `old_extra` capturados antes de publicar en U3 frente al lock nuevo, filtrados por extra y colapsados por nombre PEP 503 (duplicado: gana el sufijo `+`); excluye la raíz editable y las raíces dev de `[package.dev-dependencies]` del raíz. *shortcut:* transitivas solo-dev pueden quedar en el delta. Líneas ordenadas `nombre old -> new` | `nombre -> NEW` | `nombre old -> DELETE`; sin viejo legible o sin extra fiable, todo es `NEW`; sin lock nuevo legible, texto genérico.
* **V‑19:** cabecera `(N)` con N = nº de cambios y solo esas líneas — nunca el lock entero en Update; en Install fresco todo es `NEW`; `--non-interactive` cuenta el delta en el WARN; el anuncio de flip se conserva.
* **Skip de U4/U5 solo si TODO:** delta vacío con `old_extra` explícito == destino · `derived_from_venv` == destino · I4 e I5 hechos · `verify_installation` verde antes del sync (FS puro, sin subprocess) · venv no recreado en esta corrida. Con skip: sin pregunta ni `uv sync`, `.venv` intacto y milestone INFO `U4 dependencies unchanged: sync skipped`. Si algo falla: pantalla de delta y sync como hasta ahora.
* **U5 decide** con `!delta.is_empty() || force_sync || !is_phase_done(I5) || !venv_ok` en vez del byte-diff del lock (la sola línea de versión raíz ya no dispara el sync).

### Criterios de aceptación beta.22

* beta.20→beta.21 (solo cambia la versión raíz propia): delta vacío, sin lista de ~144 líneas ni re-sync. Un pin cambiado ⇒ una línea y sync. Flip decidido ⇒ anunciado en V‑19 antes de cobrarse.

## References

* Fisherk2/codice-opencode (modelo `template/` → instalación) · uv — <https://docs.astral.sh/uv/>
* cargo-dist — <https://opensource.axo.dev/cargo-dist/> · cargo-binstall — <https://github.com/cargo-bins/cargo-binstall> · SUPPORT (`pkg-url`) — <https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md>
* ADR-003 / ADR-004 / ADR-007 (paso embedder + re-entrada) / ADR-008 (transparencia hardware + swap atómico) / ADR-013 (canal `cargo binstall`) / ADR-016 (resiliencia offline) / ADR-017 (filesystem-agnóstico) / ADR-019-020-021 (Accepted 2026-12-01); docs/APPFLOW.md journeys d, e y f
