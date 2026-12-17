"""Handler de `rag_status`: diagnóstico barato de los 4 bloques (T4, plan §6).

La tool que D7.3/ADR-007 hacen obligatoria ante cualquier `E_*`: el agente la
llama SIN penalizar la conversación (§Presupuesto: <250 tokens por
construcción, ADR-030) y reporta el `fix_hint` exacto — nunca el error crudo.

El handler depende de seams/DTO (test de arquitectura T2): NO importa
`tepochcalli_flow.app`, `lancedb` ni `cocoindex`. El composition root entrega
`Config` (pereza bajo la guarda), el `IndexMeta` derivado en solo lectura y la
validez del toml. **Las decisiones de contrato, documentadas aquí y en la
descripción de la tool (lo que el agente lee):**

* **`mode`** — fuente única `embedder.mode(config)`: `litellm` ⇒ `api`,
  `local` ⇒ `local`, `none` ⇒ `none` (alcanzable vía loader desde T6/D15 —
  el valor del 3.er provider del contrato).
* **`provider`** — `null` en `local` y `none` (ejemplos LITERALES de la spec
  §rag_status); en `api` = `config.embedding.provider`, hoy solo `litellm`
  (lo único que la config D11 puede nombrar; si nombra el upstream en el
  futuro, este campo lo seguirá — T8 fija el shape, solo aditivo).
* **`trust_remote_code`** (C6 W1) — constancia del consentimiento informado
  registrado en la config; `false` por defecto. No autoriza ejecutar código
  remoto ni descargar en modo no-interactivo: solo lo reporta.
* **`dims`** — `null`: sin modelo default (ADR-020/C5.5) la tool no conoce
  las dims de ningún embedder sin cargarlo o preguntar a la red. El shape del
  campo se conserva; una futura fuente de dims lo enriquecerá sin cambiarlo.
* **`model_matches_config`** — `models ⊆ {config.model}`: índice VACÍO ⇒
  `true` (ejemplo literal de la spec: `rows: 0` con `matches: true`; sin
  filas no hay evidencia de desajuste), con filas ⇒ todas del modelo esperado
  (equivale al `==` del AC en el único caso no vacío).
* **`config.valid`** — `true` si el toml está AUSENTE (opcional: los defaults
  son canónicos) o se parseó limpio **y** no hay problemas BLOQUEANTES en
  `problems` (un aviso de ruta aceptada —`MODEL_DIR` fuera de `.tepochcalli/`—
  se publica igual pero no invalida, spec §Enmienda 2026-12-07); `false` si
  existe y no se pudo leer/parsear o si hay problemas de entorno. **No es un
  chequeo de existencia** — el loader no lanza por TOML, el campo mide PARSEO +
  coherencia de la config, y `load_config` no da señal: la checa el
  composition root (`_config_valid` + `_config_problems_seam`). Excepción:
  `MODEL_DIR` que escapa del vault ⇒ `ModelDirError` (B′, ADR-023 §4.3), que la
  guarda compartida traduce a `VALIDATION_ERROR`.
* **`config.model_dir`** — destino canónico de modelos resuelto (ADR-023 §4.3)
  en forma relativa corta (decisión del dueño): `.tepochcalli/models` por
  omisión; absoluta solo si cuelga fuera del runtime.
* **`config.problems`** — mensajes cortos de `diagnostics.config_problems`
  (raíz contractual, `MODEL_DIR`, cada raíz de `INDEXER_DIR`,
  `TEPOCHCALLI_TOP_K`), tope 3.
  Hace visible en la PRIMERA llamada lo que antes solo estallaba al indexar.
* **`config.unknown_env`** — nombres que parecen nuestros y no lo son
  (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…): una clave mal escrita no se ignora en
  silencio. Tope 3. Ninguno de los dos degrada `health` (un `INDEXER_DIR` malo
  no rompe `search`: el índice existente sigue sirviendo, D39).
* **`config.extraction`** (aditivo, beta.22; ADR-030) — límites EFECTIVOS de
  `[extraction]` post-sanitización del loader (`Config.extraction`,
  `max_file_bytes`/`max_total_chars`/`max_output_chars`, los nombres del TOML),
  siempre presente como ÚLTIMA clave de `config` (defaults del motor si la
  sección falta). Los warnings del loader ante un valor inválido NO se
  superficializan en `problems` (limitación vigente: solo viven en el log).
  Sin `[chunking]` en el wire (no pedido).
* **`health`** — precedencia `E_NO_EMBEDDER` > `E_MODEL_MISMATCH` > `ok`.
  `reason` solo admite `E_*` (spec §Códigos): un índice vacío con embedder
  sano es `ok` (ningún `E_*` aplica) y `config.valid=false` NO degrada la
  salud — es informativo (ningún `E_*` cubre un toml roto; T6 no cambia esto).
* **`last_refresh`** — `max(indexed_at)` DERIVADO en el composition root con su
  propia proyección (sin estado nuevo); `null` si el índice está vacío. Semántica
  declarada en la descripción de la tool: «última indexación efectiva».
* **`last_refresh_roots`** (T8/D42) — raíces de la última indexación **de la
  sesión**, en memoria: `[]` si aún no hubo refresh. NO se persiste (las
  raíces viven solo en la invocación, ADR-010 §4.1); el composition root las
  anota al cerrar un refresh no bloqueado y las entrega por costura.
* **`available_roots`** (T8/D67) — directorios de primer nivel del vault que
  son indexables (`paths.vault_dirs`: fuera los de punto). El agente pregunta
  qué hay en vez de adivinar qué carpeta indexar. **No es el conjunto
  configurado**: es el inventario del vault. Con tres raíces el payload
  sigue bajo el techo de 250 tokens (lo pina el test de presupuesto; ADR-030).
* **`configured_roots`** (aditivo, beta.15) — raíces declaradas en
  `INDEXER_DIR` tal cual las parsee `Config.indexer_roots` (las que
  `index_refresh` indexa de verdad). Se publica al final del bloque `index`;
  una lista patológica de raíces podría tensar el techo de 250 tokens — el
  presupuesto se pina con las listas canónicas de los tests (ADR-030).
* **`api_base_host`** (aditivo, F4.3 beta.17) — solo el host de
  `embedder.api_base` configurada (`embedder.api_base_host`); omitido sin base
  o sin host parseable. Nunca esquema/puerto/path/query (superficie mínima).
* **`last_probe`** (aditivo, F4.3) — resumen del último probe manual
  persistido en config (`last_probe_dims`/`last_probe_latency_ms` en éxito,
  `last_probe_cause` en fallo); omitido si nunca se probó o el wizard aún no
  lo persiste (slice de cierre: hoy ningún camino lo escribe).
* **`index.conversion_in_progress`** (aditivo, F4.3) — presente en `true` SOLO
  mientras una conversión bloqueante corre en este proceso (contador de la
  cola `_convert_tail`, vía costura); ausente en cualquier otro momento.
"""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from pathlib import Path
from typing import Literal, TypedDict

from tepochcalli_flow import citation
from tepochcalli_flow.config import CONFIG_RELPATH, Config

from tepochcalli_mcp import embedder, errors
from tepochcalli_mcp.diagnostics import Problem, display_model_dir


class IndexMeta(TypedDict):
    """DTO de solo lectura del índice que el composition root construye (T4).

    `models` vive DENTRO del DTO (no es JSON: se convierte en
    `model_matches_config` bool antes del payload). `rows`/`models` salen de la
    MISMA lectura cacheada que alimenta `search` (`backend._VaultSearchBackend.
    _index_state`) — no se reimplementan; `last_refresh` tiene su propia
    proyección, fuera del camino de búsqueda.
    """

    rows: int
    """Filas de la tabla `chunks` (proyección, no `stats.total`)."""

    models: set[str]
    """Conjunto de `model` de las filas — ∅ si el índice no existe."""

    last_refresh: str | None
    """`max(indexed_at)` ISO-8601 UTC derivado; `null` si no hay filas.

    Se lee con su propia proyección (`backend._VaultSearchBackend._last_refresh`),
    NO del estado cacheado de `search`: el camino de búsqueda no exige
    `indexed_at` (una tabla legacy sin la columna sigue sirviendo `search`).
    """

    db_size_bytes: int
    """Tamaño recursivo de TODO `.tepochcalli/db/` (spec §rag_status: `db/`)."""


def _provider_of(mode: embedder.EmbedderMode, config: Config) -> str | None:
    """`null` en local/none (ejemplos literales de la spec); en api, la clave de config."""
    return config.embedding.provider if mode == "api" else None


def _last_probe_of(config: Config) -> dict[str, object] | None:
    """Resumen del último probe persistido, o `None` si nunca se probó (F4.3).

    Éxito ⇒ `{dims, latency_ms}` (solo los presentes); fallo ⇒ `{cause}`.
    Los campos viven en `[embedding]` (`last_probe_*`, aditivos de S7): hoy
    ningún camino los escribe todavía — los rellena el wizard en el slice de
    cierre — así que en la práctica el campo se omite hasta entonces.
    """
    probe: dict[str, object] = {}
    if config.embedding.last_probe_dims:
        probe["dims"] = config.embedding.last_probe_dims
    if config.embedding.last_probe_latency_ms:
        probe["latency_ms"] = config.embedding.last_probe_latency_ms
    if config.embedding.last_probe_cause:
        probe["cause"] = config.embedding.last_probe_cause
    return probe or None


@errors.internal_guard
async def rag_status(
    *,
    config_factory: Callable[[], Config],
    vault_root: Callable[[], Path],
    index_meta: Callable[[], Awaitable[IndexMeta]],
    config_valid: Callable[[], bool],
    last_refresh_roots: Callable[[], tuple[str, ...]],
    available_roots: Callable[[], tuple[str, ...]],
    configured_roots: Callable[[], tuple[str, ...]],
    problems: Callable[[], tuple[Problem, ...]],
    unknown_env: Callable[[], tuple[str, ...]],
    conversion_in_progress: Callable[[], bool] | None = None,
) -> dict[str, object]:
    """`{embedder, index, config, health}` — los 4 bloques congelados de §rag_status.

    Los seams se invocan DENTRO del handler, bajo `@errors.internal_guard`
    (G1): cualquier fallo de arranque/lectura ⇒ `INTERNAL` canónico, nunca
    texto libre al cliente. Excepción única: `ModelDirError` del seam de config
    (`MODEL_DIR` que escapa, B′) ⇒ `VALIDATION_ERROR`, que la guarda compartida
    traduce antes del `except Exception` genérico. Ver decisiones de contrato en
    el docstring del módulo; las de `mode`/`last_refresh`/`config.valid` se
    repiten en la descripción de la tool porque el agente las interpreta.
    """
    config = config_factory()  # `ModelDirError` (B′) lo traduce la guarda G1
    mode = embedder.mode(config)
    model = None if mode == "none" else citation.model_id(config)
    meta = await index_meta()
    config_problems = problems()
    config_unknown = unknown_env()
    matches = meta["models"].issubset({citation.model_id(config)})
    if mode == "none":
        state: Literal["ok", "degraded"] = "degraded"
        reason: str | None = "E_NO_EMBEDDER"
        fix_hint: str | None = errors.FIX_NO_EMBEDDER
    elif not matches:
        state = "degraded"
        reason = "E_MODEL_MISMATCH"
        fix_hint = errors.FIX_MODEL_MISMATCH
    else:
        state = "ok"
        reason = None
        fix_hint = None
    embedder_block: dict[str, object] = {
        "mode": mode,
        "model": model,
        # `dims` null: sin modelo default (ADR-020/C5.5) no hay dims sin
        # cargar el embedder; el shape se conserva para una fuente futura.
        "dims": None,
        "provider": _provider_of(mode, config),
        "trust_remote_code": config.embedding.trust_remote_code,
    }
    # F4.3 aditivos, omitidos si ausentes (la forma histórica no cambia sin ellos).
    if (host := embedder.api_base_host(config)) is not None:
        embedder_block["api_base_host"] = host
    if (probe := _last_probe_of(config)) is not None:
        embedder_block["last_probe"] = probe
    index_block: dict[str, object] = {
        "rows": meta["rows"],
        "model_matches_config": matches,
        "last_refresh": meta["last_refresh"],
        "db_size_bytes": meta["db_size_bytes"],
        "last_refresh_roots": list(last_refresh_roots()),
        "available_roots": list(available_roots()),
        "configured_roots": list(configured_roots()),
    }
    if conversion_in_progress is not None and conversion_in_progress():
        index_block["conversion_in_progress"] = True
    return {
        "embedder": embedder_block,
        "index": index_block,
        # `CONFIG_RELPATH.as_posix()`: relativo POR CONSTRUCCIÓN y siempre con
        # `/` — jamás filtra el home ni cambia de forma con el SO (spec literal).
        # `model_dir` es el destino CANÓNICO resuelto (ADR-023 §4.3) en forma
        # relativa corta (decisión del dueño): `.tepochcalli/models` por
        # omisión; absoluta solo si cuelga fuera del runtime.
        "config": {
            "path": CONFIG_RELPATH.as_posix(),
            "model_dir": display_model_dir(config.models_dir, vault_root()),
            # `valid` = toml parseado y sin problemas BLOQUEANTES. La severidad
            # la declara el origen (`Problem.blocking`), no el texto: un aviso
            # de ruta aceptada (`MODEL_DIR` fuera de `.tepochcalli/`) queda en
            # `problems` con `valid: true` (spec §Enmienda 2026-12-07).
            "valid": config_valid() and not any(p.blocking for p in config_problems),
            "problems": [p.message for p in config_problems],
            "unknown_env": list(config_unknown),
            # Límites EFECTIVOS post-sanitización (`Config.extraction` ya viene
            # acotado por el loader; jamás se re-parsea el TOML aquí). Última
            # clave de `config`, siempre presente (ADR-030).
            "extraction": {
                "max_file_bytes": config.extraction.max_file_bytes,
                "max_total_chars": config.extraction.max_total_chars,
                "max_output_chars": config.extraction.max_output_chars,
            },
        },
        "health": {"state": state, "reason": reason, "fix_hint": fix_hint},
    }
