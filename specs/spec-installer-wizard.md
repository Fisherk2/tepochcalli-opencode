# Spec: Wizard de instalación (TUI Rust atomico y versionado)

* **Status:** Approved (FTR Phase 3→4, 2026-10-28 — ver `docs/WORKFLOW.md` §4; deuda nueva M6/D-b/F-T20 en `docs/TECH_DEBT.md`) · **Enmienda 2026-11-13** (estado de soporte de Windows en v1, §Enmienda D-b; canal de instalación `cargo binstall` primero, §Enmienda canal) · **Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)** (§Enmienda 2026-11-18) · **Enmienda 2026-11-25 — TUI responsive y propiedad de pantalla** (§Enmienda 2026-11-25) · **Enmienda 2026-11-27 — fiabilidad de F6 y cancelación compensada** (§Enmienda 2026-11-27) · **Enmienda 2026-12-01 (Accepted) — payload embebido en la rueda** · **Enmienda 2026-12-01 (Accepted 2026-12-01) — wizard CLI de consola** (sección final) · **Enmienda 2026-12-02 (Accepted) — V-18/V-05** (§Enmienda 2026-12-02) · **Enmienda 2026-12-02 C5.5 (Accepted) — sin preselección de modelo** · **Enmienda 2026-12-04 (Accepted) — staging atómico, UI en inglés, Esc y tamaño de descarga** (§Enmienda 2026-12-04) · **Enmienda 2026-12-04 — b10: F7 sin indexación y F8 estructural** · **Enmienda 2026-12-07 (Accepted 2026-12-07) — etapas por operación, V-19, MODEL_DIR y log por niveles** (FTR del dueño concedido el 2026-12-07; ADR-023/ADR-024)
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
* Flujo atómico de 8 fases con rollback por compensación (ver Detailed Design).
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

### Fases (atómicas, con compensación)

```mermaid
flowchart TD
    S(["tepochcalli install --vault &lt;ruta&gt;"]) --> F1["1 Detección de prerrequisitos: Obsidian, OpenCode V2, SO/arch, RAM"]
    F1 --> F2["2 Elegir/crear directorio del vault"]
    F2 --> F3["3 Extraer payload template a &lt;vault&gt; (merge sin sobreescribir)"]
    F3 --> F4["4 uv verificado y ejecutado en el state dir del SO; el vault recibe un symlink en .tepochcalli/bin/ (uv instala CPython gestionado)"]
    F4 --> F5["5 uv venv + uv sync en .tepochcalli/venv/ (deps pineadas)"]
    F5 --> F6["6 Paso Embedding provider — menú D7.1 (preselección, presets, test-embed, API LiteLLM, Configurar después)"]
    F6 -->|"salidas 1-4"| F7["7 index-meta.json del embedder (sin indexar; index_refresh lo construye)"]
    F6 -.->|"salida 5 o fallback por fallo de descarga/validación"| F8
    F7 --> F8["8 Merge mcp.servers + verificación estructural (sin Python)"]
    F8 --> OK["Listo: abrir el vault y usar OpenCode"]
    F8 -.->|"estado degraded"| CHK["Checklist final de re-entrada: tepochcalli config embedder + index_refresh"]
    F1 -. fallo .-> X["Rollback compensado + log + exit code"]
    F4 -. fallo .-> X
    F5 -. fallo .-> X
    F7 -. fallo .-> X
    F8 -. fallo .-> X
    F2 -. usuario cancela .-> X
```

Nota D7: el paso "Embedding provider" (fase 6) va **entre** el venv sync (fase 5) y F7 para las
salidas 1-4 del menú; F7 solo escribe `index-meta.json` (el índice lo construye el harness) y la
salida 5 la omite y termina con el checklist degraded. Un fallo de descarga o validación del modelo
en la fase 6 **no aborta la instalación**: hace fallback a la salida 5 (ver §Fases, fila 6).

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

Cada fila del menú "Embedding provider" —presets y IDs libres de HuggingFace por igual— muestra
pre-elección: `💾 disk (MB) · 🧠 RAM requirement · 🎮 GPU status`, cada número con su procedencia
(`medido`/`estimado`/`declarado`) — nunca presentar una estimación como promesa. Las tres fuentes, la
fórmula `params × 4 bytes × 1.3` y la extracción de metadatos viven en specs/spec-embeddings.md
§Tres fuentes de verdad; el RSS pico se muestrea en el gate test-embed para TODO camino local.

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

El badge `no recomendado` es advertencia; la selección sigue siendo posible (cuantización,
"sé lo que hago", la máquina más grande de mañana). No se re-regula: aplica la fila existente
de la matriz de edge cases de specs/spec-embeddings.md ("GPU insuficiente para `BAAI/bge-m3` →
advertencia, no bloqueo").

### Swap de modelo atómico sin reinstalar (D8.4/ADR-008)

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
      "environment": { "TEPOCHCALLI_ROOT": "." },
      "disabled": false
    }
} } }
```

La única entrada gestionada es `tepochcalli-rag` (D19): la fase 8 **no registra `mcp.servers.markitdown`** — la conversión a Markdown es **en proceso** vía `add_source` (librería `markitdown`, no server standalone), retirada del payload en `ee26073` y reforzada por `tests/unit/test_opencode_payload_registration.py` (`MANAGED_KEYS`). Si el vault del usuario trae una entrada `markitdown` previa, la fase 8 la elimina.

El comando del MCP se **genera por SO** (D20): `.tepochcalli/venv/bin/python` en POSIX y `.tepochcalli/venv/Scripts/python.exe` en Windows, con `-m tepochcalli_mcp` en ambos casos (D17: forma `python -m`, nunca console script).

(Snippet canónico y justificación del venv en vez de `uvx`: spec-markitdown §config.)

### TUI (D23)

El wizard usa una TUI line-based con `dialoguer` (`Select` con default preseleccionado, `Input` para texto, `Confirm` para confirmaciones) — no `ratatui` full-screen. La TUI **nunca** se usa sin TTY: el modo `--non-interactive` es obligatorio en CI y falla con error tipado si le falta una respuesta.

### Flags

* `--offline`: omite fases que requieren red (modelo/wheels — el payload viaja en la rueda, §Enmienda 2026-12-01): requiere caché previa (`models/`, cache uv). Regla D7.3: `--offline` solo es válido si existe `models/` cacheado **o** una config de API externa presente; si falta lo necesario, fallo limpio con `E_OFFLINE_NO_CACHE` nombrando qué se necesita descargar.
* `--skip-model`: equivale no-interactivamente a la salida 5 del menú embedder ("Configurar después"): el vault se instala COMPLETO (todas las demás fases del wizard corren), F7 no escribe `index-meta.json`, RAG queda en estado `degraded`, y el wizard muestra el checklist final de re-entrada sin escribir half-config. `search` responderá `E_NO_EMBEDDER` hasta completar la re-entrada.
* (v2 sugerido) `--vault <ruta>`, `--non-interactive` para CI.

### Re-entrada y superficie CLI post-instalación (D7.4/ADR-007)

* `tepochcalli config embedder` — reabre el menú "Embedding provider" (D7.1) sobre un vault ya instalado; escribe `[embedding]` en `.tepochcalli/tepochcalli.toml`, corre el gate test-embed para IDs libres, y si hay un embedder activo ejecuta el flujo completo de swap atómico D8.4 (§Swap de modelo atómico; flags `--confirm`, `--keep-previous`).
* `tepochcalli reindex --confirm` — swap de modelo = re-index completo **destructivo** (vacía y regenera `chunks` en `.tepochcalli/db/`); requiere confirmación explícita; procedimiento alineado con specs/spec-embeddings.md §Procedimiento de swap de modelo.
* `tepochcalli install [--resume]` — corrida atómica de 8 fases (arriba); `--resume` reusa artefactos válidos.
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

## Alternatives Considered

* **bunx/npm (modelo de codice-opencode):** rechazado en D5 — añade Node/bun al host; **crates.io + cargo install:** exige toolchain Rust (ADR-003).
* **Script bash + pip al host:** sin aislamiento ni rollback, contamina site-packages; **instalador gráfico/app store:** coste de mantenimiento sin beneficio para el perfil CLI/TUI.

## Trade-offs

* ✅ **Pros:** un comando; cero prereqs Python; atómico/resumible; el vault resultante es portable y auditable.
* ⚠️ **Cons / Risks:** primer arranque requiere internet (wheels + modelo — límite declarado); binario multi-plataforma implica CI que mantener; un payload grande sube el tamaño de la rueda.
* ⚖️ **Neutral:** aparece un sub-proyecto Rust en el repo (crates + dist) con su propio CI.

## Testing Strategy

* Matrix + idempotencia: VM limpia por plataforma (Ubuntu latest, macOS arm64, Windows) — acceptance "clean VM → installed vault with one command incl. deps" (Phase 3 exit, docs/WORKFLOW.md); **Windows soportado con verificación pendiente** (§Enmienda D-b). `install` dos veces → mismo estado, cero duplicados en `opencode.json`/`00-resources/` (SPEC.md §Testing).
* Fallo inducido y `--offline` con/sin cachés → rollback, `.bak` intacto y `E_OFFLINE_NO_CACHE`
  (detalle en §Enmienda 2026-11-20).
* Salida 5 (y `--skip-model`): instalación COMPLETA sin fase 7 + checklist degraded + `search` → `E_NO_EMBEDDER` + `rag_status` → `degraded` con `fix_hint` (ADR-007 §8). Gate test-embed con ID HF no-embedding → rechazo en fase 6, sin half-config, fallback a salida 5.
* D8.1/D8.2: host fixture de 4 GB → fila `BAAI/bge-m3` con badge `no recomendado` pero SELECCIONABLE; fila MiniLM con badge calculado, sin preselección; todo número muestra etiqueta `medido`/`estimado`/`declarado`.
* D8.4 swap atómico: durante el re-index una `search` resuelve contra el índice viejo (servable); tras éxito el modelo viejo no está en `models/` (sí con `--keep-previous`); descarga interrumpida a mitad del swap → cambio de estado cero (config/índice/modelo viejos byte-a-byte intactos).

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

## Enmienda 2026-11-13 — estado de soporte de Windows en v1 (D-b)

**Decisión firmada (2026-11-13, `declarado`): Windows está soportado con verificación pendiente.**
Target `x86_64-pc-windows-msvc`, `install.ps1`, layout `venv/Scripts/python.exe` (D20) y ramas
`cfg!(windows)` son **código declarado**: nada de ese camino se ejecutó (instalador, smoke path-5,
matriz CI ubuntu+macos; `release.yml` nunca corrió — M6). Estado uno a uno en `docs/TECH_DEBT.md`
§D-b. `SUPPORTED_OS` incluye Windows: la coletilla es de soporte, no gate de runtime. Pasa a `medido`
con un smoke path-5 (`--non-interactive --skip-model`) en `windows-latest` sobre release real.

## Enmienda canal 2026-11-13 — `cargo binstall` como canal recomendado (ADR-013)

**Decisión del dueño (2026-11-13, `declarado`, nunca ejecutada — M6 abierto):** `cargo binstall` con
`shell`/`powershell` de fallback reemplazaba el canal de ADR-003 (cargo-dist seguía como backend), en
dos pasos porque binstall no reenvía flags. **Superado por §Enmienda 2026-11-18 / ADR-014.**

## Enmienda 2026-11-18 — flujo destino (Accepted 2026-11-19)

**Status: Accepted 2026-11-19** — aprobada por el FTR del dueño el 2026-11-19 y es el **contrato
que gobierna la Phase 6.5** (docs/WORKFLOW.md §Phase 6.5). Describe el estado **destino** del
wizard según docs/BACKLOG.md §"Wizard de instalación: flujo destino (2026-11-18)" (H5–H11 + anexo
Codice). Lo implementado hasta la fecha sigue siendo el **código vigente** descrito en las
secciones Accepted de arriba; la fase materializa el destino. **Supera** D23 (TUI), §Versionado,
el canal de la §Enmienda canal 2026-11-13 y el alcance de uninstall de §Rollback. Depende de
**ADR-014** (canal/versión, *Accepted* 2026-11-19) y **ADR-015** (embedder, *Accepted*
2026-11-19; ver specs/spec-embeddings.md §Enmienda 2026-11-18).

### Canal `uvx` (ref ADR-014)

* El instalador se publica en **PyPI** como paquete que empaqueta el binario Rust (patrón
  maturin `bindings = "bin"`). Un solo paso: `uvx tepochcalli` abre el wizard directo — sin
  binario del proyecto en PATH y sin descargas en runtime; el wheel queda en la **caché de uv**
  hasta su limpieza. Esto reemplaza conceptualmente el "dos pasos" (binstall + `tepochcalli
  install`) de Goals/§Enmienda canal y el §Versionado: la versión del binario la gestiona esa
  caché, no el host.
* `cargo binstall` / assets cargo-dist (ADR-013/003) quedan como canal heredado/fallback; la
  superación formal del canal y del backend la fija ADR-014.
* Comando de refresco a mostrar en el TUI: `uvx --refresh tepochcalli` (alternativa `uvx
  tepochcalli@latest`). Inspiración: Codice (`bunx @fisherk2-dev/codice`, `bunx --fresh`).
* Flags: `--offline`, `--skip-model`, `--vault`, `--non-interactive` conservan su semántica y
  viajan en el mismo comando `uvx tepochcalli …` (a diferencia de binstall, que no reenvía).

### Versionado (destino)

* Versión **instalada**: se lee de `.tepochcalli/pyproject.toml` (fuente canónica del destino,
  ref ADR-014).
* Versión **del wizard**: la del paquete PyPI/release publicado (la que gestiona `uvx`).
* Comparación entre ambas: semver mediante un comparador como service de `domain/`
  (anexo Codice abajo).
* Drift resuelto el 2026-11-19 (TD-45): `crates/tepochcalli/Cargo.toml` estaba en
  `0.1.0-beta.1` frente a `obsidian-workspace/.tepochcalli/pyproject.toml` = `0.1.0`; alineado
  a `0.1.0` antes de implementar.

### TUI full-screen y menú H5 (supera D23 `dialoguer`)

Botones **reales** con estado deshabilitado y razón visible (librería: **`ratatui` + `crossterm`**,
fijadas por aprobación del dueño el 2026-11-19). El H5 muestra la versión que gestiona el
wizard, detecta cómo está instalado el embedder (API key externa o modelo local en
`.tepochcalli/models/`) y ofrece cinco botones: 🟢 Update · 🟣 Change Embedder · 🔴 Desinstall ·
🔵 Install · 🟠 Exit.

| Estado (instalada vs wizard) | Habilitados | Deshabilitados (con razón visible) |
| --- | --- | --- |
| No instalado | 🔵 Install | 🟢, 🟣, 🔴 — "no hay instalación aún"; mensaje: directorio listo para instalar |
| instalada == wizard | 🟣, 🔴, 🟠 | 🔵 Install y 🟢 Update — "versión al día" |
| instalada < wizard | 🟢, 🟣, 🔴, 🟠 | 🔵 Install — "ya existe instalación" |
| instalada > wizard | solo 🟠 Exit | todo lo demás — mensaje "refresca la caché de uvx" con el comando exacto a copiar: `uvx --refresh tepochcalli` |

El TUI muestra además el link del repositorio <https://github.com/Fisherk2/tepochcalli-opencode>
y el correo `dev@fisherk2.com` para reportar bugs/issues. Los cuatro estados de H5 (no instalado,
igual, atrasada, adelantada) con sus habilitados/deshabilitados quedan definidos por la tabla
anterior; el grafo de transiciones destino vive en docs/backlog/wizard-cli-flujo-consola.md.

### Casos de uso destino (H6–H11)

* **H6 🔵 Install.** Tras confirmar el directorio destino, pasa por la fase de embedder según
  H9 (spec-embeddings.md §Enmienda 2026-11-18, ref ADR-015) con extracción de requisitos,
  detección de hardware y advertencia previas. Si se elige API key, la clave corresponde al
  endpoint **PREESTABLECIDO** del proveedor que LiteLLM deriva del prefijo de `model` — el TOML
  no tiene campo de endpoint. Mensaje de confirmación de qué y dónde se instala (incluido el
  runtime `.tepochcalli/` con el motor `cocoindex` y el convertidor `markitdown`) y barra de
  progreso de descarga e instalación.
* **H7 🟢 Update (use-case NUEVO, hoy inexistente).** Sobrescribe `.opencode/`,
  `.tepochcalli/`, `.gitignore`, `opencode.json` y `AGENTS.md`. **Supera F3** ("merge sin
  sobreescribir") en el camino Update: **backup obligatorio** de los ficheros
  existentes antes de pisarlos + advertencia visible (regla fijada en docs/CODE_STYLE.md
  §Reglas específicas del payload, enmendada 2026-11-18). Muestra el directorio objetivo y
  barra de progreso.
* **H8 🔴 Desinstall.** Remueve `.opencode/`, `.tepochcalli/` y `opencode.json` — nada más.
  **Amplía el alcance del uninstall actual** (§Rollback: hoy solo `.tepochcalli/`). El binario no
  se desinstala del host: el wheel vive en la caché de uv y se retira limpiando dicha caché.
  Advertencia:
  * directorio objetivo + backup y barra de progreso.
* **H9 🟣 Change Embedder:** remite a specs/spec-embeddings.md §Enmienda 2026-11-18 (device,
  presets, badges, gate test-embed — ref ADR-015). El menú D7.1, la transparencia D8.1-D8.3 y
  el swap D8.4 siguen vigentes presentados en la TUI full-screen.
* **H10 🟠 Exit.** Sin cambios: salir sin materializar ni modificar nada.
* **H11 Cierre.** Tras cualquier opción salvo Exit, el instalador se cierra previa
  confirmación pulsando cualquier tecla, con mensaje de agradecimiento a Tepochcalli.

### Anexo — mapeo de módulos Codice → Rust (requisito de organización, no spec nueva)

Derivado de <https://github.com/Fisherk2/codice-opencode/tree/main/src> y reproducido con su tabla en
docs/backlog/decisiones.md §Anexo (R-016). `crates/tepochcalli/src/` ya tiene forma análoga (`cli/`,
`application/`, `adapters/`, `config/`, `domain/`, `ports/`); no es un renome sino el destino de cada
responsabilidad del flujo nuevo. La fila «TUI full-screen con estados de botón» se relee para el flujo
2026-12-01 como «prompts CLI con estados de opción» ([ADR-019](../docs/adr/adr-019-asistente-cli-consola.md)):
la ubicación `adapters/` del adaptador no cambia. **Diferencia propia de Tepochcalli:** la gestión del
modelo de embeddings (selección, instalación, swap, resumen y barra) no tiene equivalente en Codice.

## Enmienda 2026-11-20 — resiliencia offline y rollback cancelable (H6/H7/H9, ADR-016)

**Status: Accepted 2026-11-20** — orden directa de Fisherk2 («orden de Fisherk2, 2026-11-20»),
registrada en docs/BACKLOG.md §2 (US-H6/H7/H9) y §4 / D-009. Decisión de fondo:
[ADR-016](../docs/adr/adr-016-resiliencia-offline-y-rollback.md). **Refina**, sin re-escribir:
la §Enmienda 2026-11-18, la fila 6 de §Fases, la §Semántica de rollback del provider (D7.1),
la §UX de fallo y el backup de H7/H8. Canal `uvx`, TUI full-screen y `device` electivo intactos.

### Contrato verificable

| Req | Regla |
| --- | --- |
| **R-offline-1** | Antes de escribir cualquier fichero, el wizard comprueba la conectividad mínima que la operación necesita. Si no hay red, cancela con rollback y deja el workspace del usuario exactamente como estaba; error tipado con razón y acción correctiva. **No hay modo degradado ni instalación parcial en tiempo de instalación.** |
| **R-offline-2** | Durante la descarga del modelo (H6/H9; y H7 si la operación descarga algo), el usuario puede cancelar en cualquier momento desde el TUI y con **Ctrl+C**: se detiene la descarga, se eliminan los parciales y se compensa todo cambio ya aplicado. No queda modelo a medias en `.tepochcalli/models/`. |
| **R-offline-3** | El rollback restaura los ficheros gestionados mediante el **backup + journal ya existentes de H7/H8**; notas, PDFs, `.obsidian/` y configuración propia del usuario nunca se tocan; tras el rollback se verifica que no quedan restos. |
| **R-offline-4** | El modo `degraded` de **runtime** (ADR-007 / `rag_status`) NO cambia: en instalación/cambio de embedder, **sin red = cancelación, no degradación**. «`sin dato` si la API no responde» (US-H9) aplica **solo a la estimación previa**, nunca a la descarga real. |

### Fases atómicas y compensación

* **Fase 0 (nueva) — preflight de red**, antes de la fase 1 y de cualquier escrito: reachability
  mínima según la operación (registro de paquetes / HuggingFace / proveedor LiteLLM). Sin red ⇒
  cancelación tipada en la banda 20-29, antes de crear `.tepochcalli/`, antes del backup de H7 y
  antes de escribir `opencode.json`. `--offline` (D7.3) conserva su semántica: con caché válida
  no hay preflight; sin ella, `E_OFFLINE_NO_CACHE` como hoy.
* **Fase 6 — descarga del modelo:** el botón **Cancel** y `Ctrl+C` comparten un manejador de
  cancelación cooperativa propagado al gate (§Materialización del modelo). Se detiene el stream,
  se descarta el fichero en escritura y se compensan las fases ejecutadas en **orden inverso**
  usando el journal de H7/H8. Resultado: cancelación de la **instalación completa**.
* **Precedencia sobre el texto previo:** la fila 6 de §Fases y la §Semántica de rollback del
  provider (D7.1) siguen vigentes para `E_MODEL_INVALID` (modelo no válido en `test-embed`) y para
  la salida 5 elegida **explícitamente** o `--skip-model`. **Cuando la causa es ausencia de red en
  H6/H7/H9, el fallback automático a salida 5 se sustituye por cancelación con rollback**: nunca
  se instala `degraded` por falta de red.

### UX de fallo ante sin red y cancelación

* Error tipado con fase, razón y acción correctiva (reconectar o usar `--offline` con caché) en la
  banda 20-29 de red; `E_CANCELLED` para cancelación del usuario; coherente con §UX de fallo y
  sin texto libre como error.
* La barra de progreso de H6/H9 muestra el botón **Cancel** activo y el hint `Ctrl+C`; tras la
  cancelación informa del rollback ejecutado y de la verificación «sin restos».
* El log sigue fuera del vault (`$XDG_STATE_HOME/tepochcalli/install-<ts>.log`).

### Testing exigido a la implementación

* **Sin red:** fixture sin conectividad en H6, H7 y H9 → el preflight cancela antes del primer
  escrito; assert de workspace byte-a-byte idéntico, sin `.tepochcalli/` nuevo y error tipado.
* **Cancelación a mitad de descarga:** botón Cancel y `Ctrl+C` por separado → stream detenido,
  cero parcial en `.tepochcalli/models/`, compensaciones en orden inverso y sin marker de
  instalación; coherente con el test de descarga interrumpida del swap D8.4.
* **Integridad:** snapshot de notas, PDFs, `.obsidian/` y config propia antes/después →
  byte-idénticos; assert de verificación «sin restos» (ni parcial, ni `.install-intent`, ni
  entrada `tepochcalli-rag` nueva en `opencode.json`).
* **No regresión:** la salida 5 explícita y `--skip-model` siguen instalando completo con
  `rag_status` → `degraded`; `sin dato` sigue siendo solo la estimación de requisitos.
* Evidencia `declarado` hasta la implementación (ADR-016 §6); este lote no añade gates.

## Enmienda 2026-11-24 — instalación filesystem-agnóstica y vault por cwd (ADR-017)

**Status: Accepted 2026-11-24** — orden del dueño; decisión de fondo: [ADR-017](../docs/adr/adr-017-instalacion-filesystem-agnostica.md). **Refina**, sin re-escribir, la fila 4 de §Fases, el layout D2 de spec-vault-structure y la ubicación física de ADR-004 §3/§4/§7. ADR-003/004/014, el contrato MCP, el canal `uvx`, el `device` electivo y ADR-016 intactos.

* **F4 — ubicación física:** el `uv` pineado se descarga, se verifica con SHA-256, se chmoddea y se ejecuta desde `application::failure::state_dir()` (`$XDG_STATE_HOME/tepochcalli` o `$HOME/.local/state/tepochcalli`; en Windows `%LOCALAPPDATA%/tepochcalli`). El vault recibe solo un **symlink Unix** en `.tepochcalli/bin/uv` (Windows conserva la copia `.exe`). `Phase4Report.uv`, F5, `resume.rs` y la ruta runtime de `opencode.json` no cambian. `compensate_phase4` retira `bin/` del vault, `bin/` del state root y `.uv-stage`, nunca el state root (logs). Limitación declarada: sin `HOME`/XDG, `state_dir()` cae a `std::env::temp_dir()`, no garantizado exec-capable.
* **F2 / flags / H5-H6:** `resolve_vault_dir` no pregunta: sin `--vault` (o en blanco) ⇒ `current_dir()` absoluto; `--vault <dir>` sigue ganando. Help: `vault directory (default: current directory)`. H5/H6 operan sobre ese destino sin prompt de ruta; la coletilla «v2 sugerido» de §Flags queda superada.
* **Progreso:** F3/F4/F5/F7 muestran la barra indeterminada existente (`Ui::run_cancellable`) con el vault destino en el título; F6 y el mirror conservan sus prompts interactivos y las líneas de estado quedan fuera de la pantalla alternativa. Salvedad histórica (token solo visual) **SUPERSEDED** por §Enmienda 2026-11-27: el token compartido ya detiene los subprocesos en F3/F4/F5/F7 y `spawn_refresh`.
* **Evidencia:** `medido` en el mount fuseblk/NTFS-3G (exit 0, F4+F5 verdes, `venv/bin/python` → CPython 3.12.14). Citas: `application/prereqs.rs:97-107`, `application/installer.rs:184-193,387-402,444-456`, `cli/install_phases.rs:150,244,266,316`.

## Enmienda 2026-11-25 — TUI responsive y propiedad de pantalla

**Status: Accepted 2026-11-25** — UX reversible sin ADR nuevo (D1-D8 intactas), registrada en `docs/WORKFLOW.md` §Phase 6.9 y `docs/BACKLOG.md` §8. Supera la §TUI (D23), el orden de H6 y la barra indeterminada de la §Enmienda 2026-11-24; sin tag/Release/PyPI.

* **Un dueño del frame (C1):** el watcher de `adapters/ui_ratatui.rs` pinta y lee; selección, entrada y panel son estado del frame con `ACTIVE_PROGRESS` (`ports/ui.rs`). `Ui::select` conserva su firma; Esc/Ctrl+C cancela y compensa con el journal. **Tres zonas y ETA (C2):** ARRIBA banner/progreso/spinner y ETA a la derecha, CENTRO mensajes/opciones y ABAJO menú H5 y contacto; wrap/elipsis y cota para Cancelar a 80×24, 40×12, 30×8 y 20×6.
* **Orden de Install (C3):** la selección de embedder es la primera interacción, antes de F3 (`run_stages`); el gate test-embed sigue tras F5 y el título nombra `<vault>/.tepochcalli/models/` (ADR-015 intacto). **Banner semántico (C4):** «listo para instalar» sin `.tepochcalli/pyproject.toml`; si lo hay, la versión instalada vía `READY_NOTICE` sin tocar `installed_version`, `home_view`, `MenuView` ni `installed_state`. **Evidencia:** `int_ui_screen_ownership`, `int_ui_layout`, `int_embedder_menu`, `int_install_f4_f5`, `e2e_install_tty` (PTY), `just ci` verde y `just comment-density` ≈7,6 %.

## Enmienda 2026-11-27 — fiabilidad de F6 y cancelación compensada (Fase 6.10)

**Status: Accepted 2026-11-27** — Fase A acordada por el dueño, registrada en `docs/WORKFLOW.md` §2,
`docs/BACKLOG.md` §8 y [fix05](../docs/diagnosis/fix05-regresiones-wizard-beta4.md). **Refina** la §UX de
fallo, R-offline-2/3 de la §Enmienda 2026-11-20 y la salvedad de token visual de la §Enmienda
2026-11-24, sin re-escribir ADRs. Sin ADR nuevo: D1-D8, ADR-005/014/016/017 y D25 intactos; canal
`uvx`, degradación de runtime y detección por `.tepochcalli/pyproject.toml` sin cambios. Sin tag,
Release ni PyPI: cambio preparado en `0.1.0-beta.5`, no publicado.

| Contrato tocado | Regla verificable |
| --- | --- |
| Timeout de gate | 300→900 s; agotamiento ⇒ `WizardError::Timeout`, salida **46**, stderr real y contexto en el panel; nunca `install phase failed (compensated)`. |
| Cancelación | Un `CancelToken` en F3/F4/F5/F7 y `spawn_refresh`; `is_cancelled()` entre fases; watcher vivo con «Cancelación registrada — aplicando compensación…». |
| SIGINT e hijos | Ctrl+C en modo raw ⇒ mismo token; `process_group(0)` + `kill(-pid)` en Unix; `signal-hook` y `libc` como dependencias directas autorizadas. |
| Caché HF | Reanudable en `.tepochcalli/models/.cache/`; sin `*.incomplete` al terminar; sin `%` de bytes (queda para 6.11). |
| Rollback | backup + journal + `verify()` intactos; borrado paralelo con `install: rollback elapsed_ms=<N>` y «instalación revertida tras cancelar — inspecciona `<vault>`». |

* **Pase corrector de Fase 5 (`4890a04`..`6eced13`, test RED previo, `rust-ci`/`quality` verdes):** (I-1) el stderr del gate vencido se drena tras `kill_group`+`wait()`, así que el panel contiene la causa real (antes «cause: : gate timeout…»); (I-2) `.cache/` no cuenta como resto en `verify()` y resume+cancel devuelve 41 con cero `leftovers`; (I-3) un SIGINT durante el rollback ya no convierte un timeout 46 en aborto 41 (motivo capturado antes); (M-1) `redact()` cubre `hf_…` con mínimo 16 caracteres para no borrar `hf_xet` y el token del gate no aparece en panel ni log; (A-1/A-2) el aviso pinta el `Notice` con «Enter = continuar» y `.wrap(Wrap { trim: true })`, legible a 40 columnas; (minor) errores de compensación con clave propia y comentarios del frame corregidos.

**Límites declarados tras el pase corrector (riesgo ACEPTADO, sin cambios):** 101.505 entradas ⇒ 12.203 / 15.285 / 15.007 ms →
**mediana 15,0 s**, NO <5 s; mensaje visible sin progreso por entrada y compensación fuera de
`work()`. Sin sondeo de socket (conexión sin bytes hasta 60 s), sidecar SHA de F3 sin token (**SUPERSEDED**
como default por §Enmienda 2026-12-01), Windows mata solo al hijo directo, handler de SIGINT solo
en `install`; descarga HF real no demostrada (demo con dobles de `CommandRunner`). Banner, `k`/`j`, `📂` y Change Embedder quedan para 6.11 (§Enmienda 2026-11-30 cierra los tres primeros).

## Enmienda 2026-11-30 — ronda QA de beta.6 (Fase B parcial)

**Status: Accepted 2026-11-30** — UX y fiabilidad reversibles, sin ADR nuevo: ADR-016 sigue cubriendo la resiliencia, D1-D8, la topología y el contrato MCP intactos. Registrada en `docs/BACKLOG.md` §8 y `docs/WORKFLOW.md` §2; sin tag, Release ni PyPI. Supera la salvedad de `k`/`j`/`📂`/banner de la §Enmienda 2026-11-27; Change Embedder y `%` de progreso HF siguen abiertos.

| Contrato tocado | Regla verificable |
| --- | --- |
| Ruta del vault | `MenuView`/`HomeView` transportan la ruta resuelta; `📂 <ruta>` en la franja inferior y `sin instalar` en el header; un solo banner, sin el placeholder «directorio listo para instalar». |
| Navegación | ↑/↓/Tab mueven; `k`/`j` retirados de la leyenda, el menú, `dialog_key` y la documentación del puerto; siguen siendo texto en los inputs. |
| Preflight (B1) | `network_preflight` usa `probe_asset` (HEAD ~8 s, status-aware) sobre el sidecar de F3; un 404 ⇒ salida **20** con `no existe el asset para esta versión: <url>` antes del primer write, sin entrar en F3 ni en rollback. No habilita Install sin asset: 404 verificado para beta.5. **SUPERSEDED en el default** por §Enmienda 2026-12-01: sin sondeo de sidecar. |
| Cancelación (B2) | `Notice` responde `Cancel ⇒ Aborted`; el watcher resuelve el aviso también con SIGINT; cuerpo multi-línea con `Clear` previo; H11 no espera tecla en fallo/cancelación. Resolución del diálogo medida: **300,7 ms**; «15 s» sigue siendo mediana de rollback, no SLA. |

## Enmienda 2026-12-01 — payload embebido en la rueda

**Status: Accepted 2026-12-01** — orden del dueño; corrige un drift frente a [ADR-014](../docs/adr/adr-014-distribucion-uvx-pypi.md) §4.2 (`:100-103`, «wizard y payload viajan en la misma rueda») y §2 (`:35-36`, «sin descargas en runtime»). No es decisión nueva: D1-D8, ADR-004/014 intactos; ADRs *Accepted* no se re-editan.
Refina §Proposed Solution, §Versionado, §Flags, §Security y la B1 de la §Enmienda 2026-11-30.

| Contrato tocado | Regla verificable |
| --- | --- |
| Empaquetado | `[tool.maturin] data = "wheel-data"` en `crates/tepochcalli/pyproject.toml`; el árbol se stagea en `crates/tepochcalli/wheel-data/data/obsidian-workspace/` con las exclusiones de `.github/workflows/release.yml:72-91` (≈2,9 MB, 974 entradas). En la rueda: `tepochcalli-<ver>.data/data/obsidian-workspace/…`; tras `uvx`: `<venv>/obsidian-workspace/…`. |
| F3 | Copia el payload embebido: sin descarga y sin sondeo del sidecar. `00-resources/` sigue creándolo el wizard en F3 (D22); no viaja en la rueda. |
| Resolución | `TEPOCHCALLI_PAYLOAD_DIR` → `current_exe().canonicalize()/../..` → `CARGO_MANIFEST_DIR/../../obsidian-workspace` (fallback de desarrollo). |
| Validación | Exigen `AGENTS.md`, `opencode.json`, `.tepochcalli/uv.lock`, `.tepochcalli/flow/` y `.tepochcalli/mcp/`; si falta algo ⇒ `PayloadCorrupt`, nunca caer a red. |
| Compatibilidad | `--payload-url`, `--payload-sha256` e `installers/install.sh` se conservan solo para releases antiguas, nunca como default. El preflight de red (ADR-016) sigue cubriendo modelo y wheels. |

Evidencia `declarado`: entrega solo documental — sin código, tag, Release ni PyPI; `0.1.0-beta.6` sin publicar.

## Enmienda 2026-12-01 — wizard CLI de consola (ADR-019/020/021)

**Status: Accepted 2026-12-01** — decisiones del dueño D-011/D-012/D-013 (docs/backlog/decisiones.md §4),
refrendadas el 2026-12-01; **el FTR lo concedió el dueño el 2026-12-01**. Decisiones de fondo: ADR-019
([interfaz](../docs/adr/adr-019-asistente-cli-consola.md)), ADR-020 ([embedders y descarga](../docs/adr/adr-020-catalogo-embedders-sin-default.md)), ADR-021 ([ruta de la config](../docs/adr/adr-021-config-tepochcalli-toml.md)). **No cambian**: el canal `uvx`, las 8 fases y su compensación, los flags y los códigos de salida (`domain/error.rs:89-111`).

### Qué cambia respecto del texto vigente

| Ancla reemplazada (esta spec) | Antes | Ahora |
| --- | --- | --- |
| §TUI (D23) `:153-156` y §TUI full-screen y menú H5 `:272-296` | `ratatui` + `crossterm` con botones «reales» (la enmienda 2026-11-18 superó D23) | **restituida D23**: consola con `dialoguer 0.12` + `indicatif` (autorizadas por el dueño el 2026-12-01, enmienda de ADR-014 §4.3; `ratatui`/`crossterm` en retiro); cinco acciones 🔵 Install · 🟢 Update · 🟣 Change Embedder · 🔴 Remove · 🟠 Exit en bloques secuenciales con limpieza entre pantallas desde el 2026-12-04 (enmienda 2026-12-04 de [ADR-019](../docs/adr/adr-019-asistente-cli-consola.md), que deroga el scroll natural); `--non-interactive` sigue «falla con error tipado si le falta una respuesta» — por eso un `custom_code` sin TTY bloquea (ADR-020 §4.4) |
| H11 Cierre `:316-317` | «se cierra previa confirmación pulsando cualquier tecla» | sin espera de tecla: bloque impreso y retorno al menú; muere `wait_key` (call sites en `cli/home.rs`) |
| §Enmienda 2026-11-25 C1/C2 `:399` y §Enmienda 2026-11-30 Navegación/Cancelación `:434,436` | un dueño del frame (watcher `adapters/ui_ratatui.rs`), tres zonas, cotas 80×24/40×12/30×8/20×6; `dialog_key`, `Notice` con `Clear` previo (B2, 300,7 ms) | un solo dibujante por construcción: sin frame, zonas ni cotas; `DialogKey`/`Dialog`/`Notice`/`Clear` mueren y el aviso es texto impreso — **la clase de bug B2 deja de ser reproducible** |
| §Enmienda 2026-11-27 Cancelación/SIGINT/Caché HF `:414-416` | watcher vivo; «Caché HF Reanudable» en `models/.cache/`; sin `%` de bytes | mismo `CancelToken`, `process_group(0)` y `kill_group` (`libc`/`signal-hook` **se quedan**); **no hay reanudación entre procesos** ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.6) y el `%` sale de `dry_run` |
| §Fases fila 6 `:79`, §Re-entrada `:163-172`, §Security `:204-211`, §Rollback `:212-214` | salida 1 MiniLM preseleccionada; clave en `config/tepochcalli.toml`; solo existe `uninstall` (`main.rs:44`, `UNINSTALL_SPEC` en `cli/commands.rs:38-43`) | **sin preselección**; `revision` SIEMPRE SHA; clave en `.tepochcalli/tepochcalli.toml` con `600`; **`remove` canónico desde `0.1.0-beta.7` (trabajo nuevo, no renombrado)**; `uninstall` y `desinstall` (etiqueta de H5, nunca argv) siguen como alias deprecados con aviso toda la serie `0.1.0-beta.x` y **caducan en `0.1.0` estable** |

### Criterios de aceptación medibles

* Cero usos de `Clear`/`EnterAlternateScreen`/`wait_key` en `crates/tepochcalli/src`; en la tajada 2 no queda **ninguna referencia** a `ratatui`/`crossterm` fuera de `Cargo.toml` (el borrado físico del crate es en **S7**, estrena `0.1.0-beta.7`); `indicatif` declarada (visto bueno del dueño 2026-12-01); `just ci` completo corre **al cierre de la fase**, no por tajada (CONTRIBUTING §5).
* Ctrl+C en prompt abierto ⇒ exit **41** sin rollback; en fase que escribe/descarga ⇒ rollback V-18 **no cancelable** + verificación «sin restos». Gate: `tests/int_architecture.rs` (`application_has_no_infra_imports:173`, `FORBIDDEN` en `:186-192`) extendido a los crates de interfaz y probado RED→GREEN.
* `install` + `remove` dejan el vault sin `.tepochcalli/config/`; el backup y sus mensajes nombran `.tepochcalli/tepochcalli.toml`; `remove --help` y los alias `uninstall`/`desinstall` muestran aviso con el canónico y su caducidad (`0.1.0-beta.7` → retiro del argv en `0.1.0` estable); presupuesto: **7 tajadas** con prueba propia, en [ADR-019](../docs/adr/adr-019-asistente-cli-consola.md) §4.4.

### Tabla de impacto (inventario anterior → destino)

| ruta:línea | qué hace hoy | destino con esta enmienda |
| --- | --- | --- |
| `specs/spec-installer-wizard.md:79,153-156,163-172,179-182,204-211,212-214,272-296,316-317,399,414-416,434,436` | TUI full-screen, preselección, `uninstall`, caché «reanudable» | reemplazadas por las filas de arriba (el texto Accepted queda como histórico) |
| `crates/tepochcalli/src/adapters/ui_ratatui.rs` (493) · `adapters/ui_selection.rs` (405) · `ports/ui.rs:106-364` · `adapters/ui.rs` (468) | watcher, diálogos, puerto `Ui` con teclas, `TtyUi` bifurcado por `is_terminal()` | 898 líneas mueren; 832 se reescriben; `dialoguer` pasa a ruta canónica |
| `crates/tepochcalli/src/adapters/std_proc.rs:29-58,103,124-131` y `domain/error.rs:89-111` | `SigintGuard`, `process_group(0)`, `kill_group`, códigos de salida | **intactos**: sostienen el rollback no cancelable y las salidas |
| `crates/tepochcalli/tests/int_architecture.rs:173,186-192` · `Cargo.toml:21-23` | gate sin vetar crates de interfaz; `ratatui`/`crossterm`/`dialoguer` declarados | gate extendido y probado RED→GREEN en la tajada 2; **borrado físico de los dos crates en S7** (estrena `0.1.0-beta.7`); entra `indicatif` (autorizada 2026-12-01), sigue `dialoguer` |
| `crates/tepochcalli/tests/{int_ui_screen_ownership,int_ui_progress,int_ui_layout,int_ui_menu,int_progress_spec,int_failure_frame_contract,int_cancel_compartido,int_cancel_scopes,int_embedder_menu,int_gate_cancel,e2e_install_tty,e2e_progress_no_tty}.rs` | 77 tests de UI, progreso y cancelación | reescritos o retirados; ~45 agnósticos sobreviven |

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — decisión del dueño en C4.5, registrada en `docs/BACKLOG.md` §8; prevalece sobre la fila 4 de §4.4 y sobre el mermaid donde dicen «no cancelable» (texto anterior conservado como historial).

* **V-18:** antes de `rollback_install` se imprime `install: no cierres la terminal durante la compensación (V-18)`; un segundo SIGINT/Esc permite **salida forzada** (`register_conditional_shutdown(SIGINT, 130, …)`, `EXIT=130` demostrado) que puede dejar restos — se disuade, no se impide; «sin restos» y `elapsed_ms ≤15 s` aplican solo a la compensación completada (**630 ms medidos**).
* **V-05:** confirmación previa a ejecutar la tarea; salir de esa pantalla no hace nada ⇒ exit **41**, sin rollback y vault byte-idéntico; la selección de embedder en `run_stages` es V-10/V-11, no V-05.

C6 (S6, **en curso**): la guarda de `custom_code`/`auto_map` deniega por omisión y solo un **Yes** explícito —tras el aviso con la lista de `.py`, repo+SHA y el riesgo de ejecutar código de tercero en el venv del vault— activa `--trust-remote-code` y escribe la constancia en `.tepochcalli/tepochcalli.toml` (raíz, ADR-021); bajo `--non-interactive` bloquea con error tipado 43-45 sin escribir modelo y sin heredar la concesión para una descarga nueva. El sondeo `probe-custom-code --model <id> --revision <40-hex sha>` es **metadata-only**: no baja pesos y no hace red más allá del mirror configurado; con `revision=None` no se puede sondear. Sin reanudación entre procesos ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.6).

## Enmienda 2026-12-03 — V-10 elige modo de ejecución; el ID se teclea (Accepted)

**Status: Accepted 2026-12-03** — orden del dueño sobre la instantánea
[`docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md`](../docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md);
prevalece sobre toda fila anterior que describa V-10 como selector de modelos.

V-10 **no ofrece modelos**. Ofrece modo de ejecución, en este orden:

| Fila | Efecto | Nota |
| --- | --- | --- |
| `CPU — usar procesador` | camino local, V-11 pide el ID, `device = "cpu"` | |
| `CUDA — usar GPU` | idem, `device = "cuda"` (`cuda:N` previo se conserva) | **omitida si la sonda no ve GPU** |
| `API Key — usar OpenAI's Embeddings API` | V-12: ID del proveedor + API key | |
| `Configurar después (sin índice, RAG degraded)` | `provider = none`, `E_NO_EMBEDDER` ([ADR-020](../docs/adr/adr-020-catalogo-embedders-sin-default.md) §4.1/C5.5) | |
| `Cancelar` | exit **41**, sin escrituras | `Esc` equivale |

* **Ninguna fila preseleccionada** (`NO_DEFAULT`); el ejemplo de ID vive en el texto del prompt de
  V-11/V-12, nunca como fila.
* **El badge ✅/⚠️/⛔ se conserva y se recalcula**: al teclear el ID, el wizard lee los metadatos de
  HuggingFace (`ram_mb`, `disk_mb`, `gated`, `embedding_tag`) y clasifica **ese** modelo contra el
  hardware del host con los umbrales de D8.2 (≥1.5× ⇒ ✅, ≥1× ⇒ ⚠️, por debajo ⇒ ⛔, sin dato ⇒
  `Unknown`); D8.3 intacto (el ⛔ avisa, no bloquea). La clasificación se muestra en la
  **confirmación previa a la descarga**, y un «No» aborta con exit **41** sin descargar ni escribir
  config.
* **El catálogo embebido `presets.toml` se retira** junto con `Preset`/`catalog_rows` y
  `EmbedderChoice::{PresetDefault, PresetLarge}`; los tiers de `README.md` son **documentación de
  compatibilidad**, no opciones del wizard. TD-81 se cierra sin rename.
* **Un pick local sin SHA-40 no escribe config**: falla tipado (banda 43-45 si el motivo es el
  modelo, la salida de red si lo es la red) y `tepochcalli.toml` queda sin tocar. Escribir
  `provider = "local"` sin `revision` degradaba el runtime a `none` mientras el panel decía `local`.
* El device **no se vuelve a preguntar** en el camino local: la fila de V-10 lo decide. `H9`/ADR-015
  se cumple con esa fila; la re-entrada `config embedder --device` conserva `cuda:N`.

## Enmienda 2026-12-04 (Accepted) — staging atómico, UI en inglés, Esc y tamaño de descarga

**Status: Accepted 2026-12-04** — orden del dueño tras probar la rueda `0.1.0b8`, registrada en
`docs/BACKLOG.md` §8 y `docs/WORKFLOW.md` §2 (ola b9). Decisiones de fondo:
[ADR-022](../docs/adr/adr-022-instalacion-staging-atomico.md) (staging) y
[ADR-019](../docs/adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04 (2) (idioma y Esc).
**Reemplaza** los anclajes que dicen «backup obligatorio», «journal» o `.bak` en §Fases (fila 8),
§Casos de uso destino (H7/H8), §Enmienda 2026-11-20 (R-offline-3), §Enmienda 2026-11-27 (fila
Rollback) y §Enmienda 2026-11-25 (C1, «Esc/Ctrl+C cancela y compensa con el journal»); esos pasajes
se conservan como historial. El resto del contrato (8 fases, preflight R-offline-1, cancelación
tipada R-offline-2 con exit 41, frontera con `degraded` R-offline-4, canal `uvx`, flags, códigos de
salida y contrato MCP) queda intacto.

| Contrato tocado | Regla verificable |
| --- | --- |
| **Staging atómico** | Install/Update materializan y validan cada entrada gestionada en `.tepochcalli-staging/` (raíz del vault, mismo filesystem) y publican con `rename` atómico por entrada; escrituras de un fichero con `<fichero>.tmp` + `rename`. **Sin journal, sin `.bak` y sin `.tepochcalli-backup-<ts>/`.** |
| **Remove** | Borra directo, sin copia previa: renombra las entradas gestionadas al staging y borra el staging; una cancelación deja el staging para borrarlo en la siguiente corrida. No toca `AGENTS.md` ni `00-resources/`. |
| **Cancelación y error** | Se borra el staging y el destino queda intacto; exit **41** (SIGINT/Ctrl+C) sin cambios. El staging sobrante se borra al inicio de la operación siguiente. |
| **Atomicidad declarada** | El `rename` es atómico **por entrada**, no un commit global del vault: una entrada publicada está completa, nunca a medias; el resto sigue en su versión anterior hasta su `rename`. |
| **Seguridad del staging** | Mientras existe, el staging contiene `.tepochcalli/tepochcalli.toml` con la `api_key`; las reglas `deny` del payload deben cubrir `.tepochcalli-staging/**` igual que la config viva. |
| **Interfaz en inglés** | Todo lo visible al usuario —pantallas V-01…V-18, menús, prompts, confirmaciones, progreso, errores y `--help`— se escribe en **inglés**; la documentación del repo sigue en español. |
| **Esc en cajas de texto** | `Esc` en un `input`/`secret` (V-11 ID, V-12 API key) **vuelve al menú principal sin cancelar la instalación** y sin escrituras; `Ctrl+C` sigue siendo la cancelación global (exit 41 en prompt; rollback V-18 en fase que escribe/descarga). En menús y vistas de operación `Esc` conserva su papel por pantalla. |
| **Tamaño antes de confirmar** | V-14 y V-11/V-12 muestran, **antes de la confirmación**, el tamaño de descarga del modelo —bytes reales de `dry_run=True` filtrados por `allow_patterns` (ADR-020)— y el espacio libre necesario, contando el staging de la operación (≈2× del tamaño descargado). **El tamaño se deriva en cada pantalla de los metadatos del modelo + revisión seleccionados**, filtrados por los formatos excluidos: **ningún modelo, tamaño ni lista de ficheros puede ser constante** en código o documentación; una cifra medida solo puede citarse como medición de referencia, nunca como valor contractual. Si la sonda de metadatos falla: `unknown (offline)`. **Nunca** un valor inventado ni un modelo por defecto. |
| **Hitos y logs** | H6/H7/H8 y la descarga del modelo emiten hitos por subfase (nombre, inicio/fin, `elapsed_ms` y bytes/ficheros cuando se conozcan) al log fuera del vault. Objetivo: **≤15 min** para instalar el modelo recomendado (repo de 4,06 GB), **pendiente de medición**; no se promete una cifra. |

* **V-05 conserva** el aviso al usuario de hacer su propio backup del vault; el wizard ya no crea un
  backup nombrado propio.
* **Evidencia `declarado`** hasta la implementación: cancelar Update/Remove deja el destino
  byte-idéntico y solo el staging pendiente; `grep` sin `journal`/`.bak`/`tepochcalli-backup` en
  `crates/tepochcalli/src` (salvo el aviso de backup del usuario); el log muestra los hitos por
  subfase; el tamaño se muestra antes de la confirmación o `unknown (offline)`.

## Enmienda 2026-12-04 — b10: F7 sin indexación y F8 estructural

**Status: Accepted 2026-12-04** — orden del dueño tras la instalación real de `0.1.0b9`; entrega
en seis commits de `fix/tui-issues` (`039bd3f`, `8cb53dc`, `4d63990`, `54712d0`, `7a98d14`,
`ab18b0b`), registrada en `docs/BACKLOG.md` §8. **Refina** las filas 7-8 de §Fases y §UX de fallo,
sin reescribir ADRs. No cambian el contrato MCP, el canal `uvx`, las 8 fases, el
preflight/cancelación (ADR-016) ni el staging (ADR-022).

| Contrato tocado | Regla verificable |
| --- | --- |
| **F7 no indexa** | No lanza Python ni importa `cocoindex`/torch: escribe `.tepochcalli/db/index-meta.json` (`{model, dims}` de `Phase6Report`, temp+rename) y muestra `Index step skipped — the harness builds the index on demand (index_refresh)`. La salida 5 no escribe sidecar. `index-meta.json` significa «embedder configurado», **no** «índice construido»: `search` sin índice responde `INDEX_EMPTY` con la guía de llamar `index_refresh()`, y el MCP reconstruye desde cero (idempotente). `resume` (F7 hecho ⇔ sidecar), rollback, `reindex` y `swap` no cambian. |
| **Aviso de re-indexado** | El panel `Embedding OK` de F6 y el éxito de `config embedder` avisan de que cambiar de modelo exige `index_refresh` desde el harness (o `tepochcalli reindex`). |
| **Panel de fallo** | Publica `status:` (exit code o `killed by a signal (no exit code)`) y `detail:` (cola del stderr de 20 líneas/4 KB, o snippet del stdout ilegible). `PhaseFailed` ya no dice `(compensated)`: el resultado de la compensación lo publica el rollback cuando lo mide. |
| **Summary** | Solo se pinta con exit code 0; tras una compensación no hay frase de éxito ni lista de rutas. |
| **Compensación** | Publica `rollback: removing <dir> (n/total entries · N%)`; un borrado fallido informa `<ruta>: <causa>`. |
| **Log incremental** | `state_dir()/install-<pid>.log` existe desde el arranque: una línea `[unix +elapsed_ms] …` por hito y sub-hito (F1, F2, barra, uv, embedder, F7 —también al fallar— y F8); el panel de fallo publica esa ruta. |
| **F8 sin Python** | Verifica en Rust: entrada gestionada de `opencode.json`, intérprete del venv ejecutable, `tepochcalli_mcp` en `site-packages`, `tepochcalli.toml` con `provider` e `index-meta.json` legible (opcional). La importabilidad real la cubre F5 (`import markitdown, tepochcalli_mcp.tools.search`). |

* **Motivos medidos (b9):** install de 22:36 hasta fallar en F7 + 4:24 de compensación; F7 pagaba
  un segundo import del stack ML (~250 s) y cargaba el modelo con 0 ficheros; F8 importaba
  `lancedb`+`pyarrow` antes de mirar si la DB existía (>300 s frente a timeout de 120 s: un install
  sano podía fallar tras escribir todo y compensar entero). F8 mide ahora **1,1 s**.
* **Objetivo temporal (declarado, no medido):** modelo <10 min y primera instalación completa
  <15 min; estimación b10 = F5 2–5,5 min + F6 5–7,5 min + F8 ~1 s ⇒ 7,3–13,5 min. La corrida real
  de b10 queda pendiente de medición; no se publica cifra de b10 hasta tenerla.

## Enmienda 2026-12-07 — Etapas por operación (ADR-023/ADR-024, Accepted 2026-12-07)

**Status: Accepted 2026-12-07** — orden del dueño 2026-12-07, **FTR del dueño concedido el 2026-12-07**. Decisiones de
fondo: [ADR-023](../docs/adr/adr-023-instalacion-por-etapas.md) (etapas, `MODEL_DIR` canónico,
descarga por CLI de HF, log por niveles) y [ADR-024](../docs/adr/adr-024-update-backup-merge.md)
(backup de Update y merge de Install — reemplazo parcial de ADR-022). Registro:
[wizard-etapas-instalacion](../docs/backlog/wizard-etapas-instalacion.md) §6 (D-014…D-020 y erratas)
y §7 (P1–P6 con las respuestas del dueño). UI normativa:
[wizard-cli-vistas](../docs/backlog/wizard-cli-vistas.md) (V-01…V-19 y su appflow). **No cambian** el
canal `uvx`, la UI/UX, los códigos de salida ni el contrato MCP; cambia la mecánica interna de
V-06/V-09/V-13/V-15/V-16: las 8 fases F1–F8 pasan a **etapas por operación** con id interno y label
en inglés.

**Preámbulo (sin numerar, por operación):** prereqs + destino + **preflight R-offline-1 por
operación** — sondea PyPI y HuggingFace según lo que la operación necesite; la sonda `--dry-run` de
V-14/V-11 aporta evidencia viva de la descarga — todo **antes del primer escrito**; **V-05** confirma
la acción (salir de V-05 ⇒ exit **41**, vault byte-idéntico).

### 🟦 Install — I1–I5 (V-15 → V-19 → V-15 → V-17)

| Etapa · label UI | Qué materializa | Compensación si falla/cancela | Objetivo |
| --- | --- | --- | --- |
| **I1** `install-copy-payload` · "Copying workspace files…" | Unión de árboles del payload: los ficheros gestionados del payload **ganan** en conflicto en `.tepochcalli/` y `.opencode/`, los extras del usuario sobreviven; `opencode.json` merge por clave `mcp.servers.tepochcalli-rag` — **así `MODEL_DIR` queda vivo antes de I2** (D-015, default `.tepochcalli/models`); `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` y `.obsidian/` solo si ausentes (P1); staging atómico (ADR-022); markers `.install-intent`/`.install-state` con los ids de etapa | descartar el staging y restaurar los bytes del snapshot | <1 min |
| **I2** `install-download-model` · "Downloading embedding model…" | Omitida si «Set up later» (V-14) o API (V-12). Hijo `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude "onnx/*" --exclude "openvino/*" --exclude "openvino_model.*" --exclude "*.h5" --exclude "*.onnx" --exclude "*.msgpack" --local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()` — el `uvx` del host, no el `uv` pineado de I4 (D-016; sustituye la descarga en proceso de ADR-020 §4.6). Tras el hijo: verificar snapshot presente y no vacío. tqdm del stderr alimenta la barra; el `%` sale del `--dry-run` — sin red no hay `%` (R-offline-1 ya sondeó) | `kill_group` del hijo y purga de parciales (nunca del snapshot completo) | <10 min/GB |
| **I3** `install-write-config` · "Writing configuration…" | **Solo** `.tepochcalli/tepochcalli.toml` (`600`, ADR-021) con `provider`/`model`/`revision`/`device` (+ `trust_remote_code` si hubo concesión) | borrar el TOML escrito en esta corrida (Install sigue sin backup propio) | <10 s |
| **V-19** puerta antes de I4 · "Dependencies" | Lista las dependencias desde `.tepochcalli/uv.lock` con scan de `[[package]]` — sin parser TOML nuevo; `shortcut:` tamaños por paquete omitidos, entran si se autoriza red. «No» o `Esc` ⇒ V-18 con la excepción P2; `--non-interactive` ⇒ YES implícito con WARN (P3); `--skip-model` **no** la salta | sin escrituras pendientes: V-18 compensa I1–I3 | <3 s |
| **I4** `install-create-venv` · "Creating virtual environment…" | Sub-paso bootstrap del `uv` pineado (SHA-256, `state_dir()` + symlink en el vault, ADR-017) + `uv venv` con `--clear` idempotente | retirar `venv/` y `bin/` del vault y del state root, nunca el state root (logs) | <30 s |
| **I5** `install-dependencies` · "Installing dependencies…" | `uv sync --frozen` + import check + gate `test-embed`, que **corre aquí** porque exige `sentence-transformers` del venv: fallo ⇒ `provider = none` con RAG `degraded` y el modelo de I2 sobrevive acumulado. Cierra con `index-meta.json` `{model, dims, revision}` y la verificación estructural **ex-F8** (Rust, sin Python) | borrar `venv/` y `index-meta.json`; snapshot de I2 conservado | <6 min |

* **Regla V-18 Install (P2):** la cancelación o el fallo en I4/I5 —y el «No» de V-19— **conserva el
  snapshot `<slug>@<sha>` completo** bajado en esta corrida; el log y el panel publican `Kept:
  embedding model <id>@<sha> — reused on next install` y solo se purgan los parciales. Excepción
  expresa a R-offline-3, donde «documentos» = notas, PDFs y config del usuario. `--resume`: I2 hecho
  ⇔ snapshot materializado — no se re-baja (`hf` omite los ficheros completos por etag; sigue sin
  haber reanudación a nivel de byte).

### 🟩 Update — U1–U5 (V-06 → V-19 → V-06 → V-17)

| Etapa · label UI | Qué | Compensación | Objetivo |
| --- | --- | --- | --- |
| **U1** `update-backup-configs` · "Backing up configurations…" | `tepochcalli.toml` + `opencode.json` a `.tepochcalli-backup-<UTC>/` en la raíz del vault — **única ruta con backup** (ADR-024; Install y Remove siguen sin él) | borrar el backup si la operación no llega a pisar los configs | <10 s |
| **U2** `update-refresh-config` · "Refreshing configuration…" | TOML: refresh gestionado **conservando `[embedding]` y `api_key`** (P4); `tepochcalli.toml.example` se regenera solo si cambió frente a la versión instalada; `opencode.json` merge gestionado por clave | restaurar los 2 configs desde U1 | <30 s |
| **U3** `update-copy-payload` · "Copying workspace files…" | Solo `.tepochcalli/`, `.opencode/` y `opencode.json`, por fichero, excluyendo `venv`/`db`/`models`/`bin`/`tepochcalli.toml`. **Invariante: `MODEL_DIR` queda fuera del `rename`** — los modelos del usuario se conservan. `AGENTS.md` y `.gitignore` fuera de alcance, salvo las 2 líneas de gitignore si faltan (P5, ADR-024) | restaurar los 2 configs desde U1 y descartar el staging | <1 min |
| **U4** `update-create-venv` · "Updating virtual environment…" | = I4 en modo update, tras la puerta V-19 con `--confirm` gemelo | como I4 | <30 s |
| **U5** `update-install-deps` · "Updating dependencies…" | = I5 en modo update | como I5 | <5 min |

* **V-18 Update:** restaura los 2 configs **solo** desde el backup de U1.

### 🟪 Change — C1–C3 · 🟥 Delete — D1–D3 · 🔴 Remove — R1–R4

| Etapa | Qué | Objetivo |
| --- | --- | --- |
| **C1** `change-list-models` | Inventario de `MODEL_DIR` con badge `update` (ya existe) o `install` (no) — mismo formato en los tres listados | <3 s |
| **C2** `change-download-model` | `hf download` del id nuevo, o **update al HEAD** si ya está en `MODEL_DIR`; el SHA del HEAD se resuelve con `uvx --from "huggingface_hub==1.33.0" hf models info <id> --format json` | <10 min/GB |
| **C3** `change-write-config` | `[embedding]` del TOML; **V-17 avisa** «índice obsoleto hasta `index_refresh`» (D-019: sin re-index en el wizard) y lista los modelos de `MODEL_DIR` con su peso en GB (du propio, ~20 líneas con `std::fs`) | <10 s |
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
  Los textos *Accepted* anteriores y los históricos congelados (BACKLOG §8, columnas «Antes»,
  instantáneas) **no se reescriben**. El dominio del código pasa de `Phase*` a `Stage*`: TD nueva en
  `docs/TECH_DEBT.md` (la abre el agente de gobernanza).

### Log por niveles (D-018)

| Aspecto | Regla |
| --- | --- |
| Dependencias | `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` — autorizadas por el dueño el 2026-12-07 |
| Niveles | `TRACE` por entrada · `DEBUG` decisiones por fichero y comandos hijo · `INFO` inicio/fin de etapa con `elapsed_ms` · `WARN` degradado, gates y puertas (V-19) · `ERROR` salida tipada |
| Archivo | `state_dir()/run-<pid>.log` **unificado** — jubila `install-<pid>.log` y el fallback `install-<unix-secs>.log` |
| Pantalla | trail "Logs del instalador" = una línea por evento vía `bar.println`, **sin ring buffer** |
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

## References

* Fisherk2/codice-opencode (modelo `template/` → instalación) · uv — <https://docs.astral.sh/uv/>
* cargo-dist — <https://opensource.axo.dev/cargo-dist/> · cargo-binstall — <https://github.com/cargo-bins/cargo-binstall> · SUPPORT (`pkg-url`) — <https://github.com/cargo-bins/cargo-binstall/blob/main/SUPPORT.md>
* ADR-003 / ADR-004 / ADR-007 (paso embedder + re-entrada) / ADR-008 (transparencia hardware + swap atómico) / ADR-013 (canal `cargo binstall`) / ADR-016 (resiliencia offline) / ADR-017 (filesystem-agnóstico) / ADR-019-020-021 (Accepted 2026-12-01); docs/APPFLOW.md journeys d, e y f
