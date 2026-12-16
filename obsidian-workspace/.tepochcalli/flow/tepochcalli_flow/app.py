"""Entrada del flow CocoIndex: N raíces del vault → chunks citados con embedding en LanceDB.

Sirve specs/spec-rag-engine.md §Proposed Solution (esqueleto v1 corregido en D11)
y tasks/todo.md → T6 AC:

* **Lifespan** que inyecta la conexión LanceDB
  (`.tepochcalli/db/tepochcalli.lance`, §Target) y el `SentenceTransformerEmbedder`
  con `model`/`device` de `tepochcalli.toml` (E1, default `"cpu"`); ANTES de
  construir el embedder llama a `config.apply_model_cache_env()` (T3/E1).
* **Trío F2 de la purga automática** (condiciones 3/3, ninguna opcional):
  target gestionado (`lancedb.mount_table_target`), fan-out `coco.mount_each`
  (un componente por archivo ⇒ ruta estable) e ids `IdGenerator.next_id(chunk.text)`.
* **Índices ANN + FTS** declarados sobre la tabla: `declare_vector_index(column="embedding")`
  y `declare_fts_index(column="text")` (§Target LanceDB + índices).
* **Sin `cocoindex setup`** (no existe en la CLI v1): el entrypoint es
  `app.update_blocking()` en proceso o la CLI `cocoindex update <este archivo>`.
* **Δ con lock de un solo proceso y métricas (T8):** `refresh_blocking()` es el
  entrypoint que Phase 2 invocará en `index_refresh` —adquiere
  `.tepochcalli/db/refresh.lock` (candado del SO; ver constante), corre el
  update sobre el loop de fondo de cocoindex y devuelve el `RefreshReport`
  tipado de `models` (`{scanned, indexed, skipped, elapsed_ms, locked}`).
  Los fallos por fichero (no-UTF-8, TOCTOU classify→read) quedan AISLADOS y
  CONTADOS: el exception handler del lifespan los localiza en el log y la
  cuenta `scanned == indexed + skipped` los absorbe en `skipped`
  (https://cocoindex.io/docs/advanced_topics/exception_handlers/).

Sin reimplementación: el walk y los skips F5 salen de `source.build_path_matcher`
+ `source.classify_file`, el particionado y la cita derivada de
`parsers.chunk_document` y la forma canónica de la ruta de `citation` (T4/T5).

**Alcance de provider (spec-embeddings §Embeddings + D15/T6):** Strategy en el
lifespan vía `_build_embedder` — `local` ⇒ `SentenceTransformerEmbedder`
pineado; `litellm` ⇒ `LiteLLMEmbedder(model, api_key=…)` con la clave leída de
`api_key_env` (sin clave ⇒ error tipado ANTES de cualquier llamada, con un
mensaje que nombra solo la variable); `none` (D15) ⇒ `EmbedderNotConfiguredError` — el MCP
responde `E_NO_EMBEDDER` ANTES de llegar aquí con sus costuras `is_available`.
«No se construye a medias» sigue siendo la regla: cada provider o se cablea
completo o lanza su error tipado.

**Raíz del vault:** `TEPOCHCALLI_VAULT_ROOT` si está definida (pruebas y vaults
alternativos); en caso contrario la derivada de este archivo
(`<vault>/.tepochcalli/flow/tepochcalli_flow/app.py` ⇒ el vault). El estado
del engine se fija en `<vault>/.tepochcalli/db/cocoindex/` — artefacto
derivado, gitignored y junto a LanceDB para que un solo `rm -r .tepochcalli/db/`
reconstruya todo (D14; spec-rag-engine §Rollback)— salvo que `COCOINDEX_DB`
esté definida, que manda (precedencia documentada en
https://cocoindex.io/docs/programming_guide/app/#lifespan-optional).
"""

from __future__ import annotations

import asyncio
import logging
import os
import time
from collections.abc import AsyncIterator, Sequence
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Final, Protocol, cast

import cocoindex as coco
from cocoindex._internal.deadline import DeadlineExceededError
from cocoindex._internal.environment import default_env_loop
from cocoindex.connectors import lancedb
from cocoindex.ops.sentence_transformers import SentenceTransformerEmbedder

from . import config as flow_config
from . import progress, source
from .app_chunks import (
    _ChunkPayload,
    _clear_pass_outcomes,
    _CoreFailure,
    _CoreResult,
    _EmbedBreaker,
    _EmbedPhaseError,
    _extract_and_embed,
    _FileWork,
    _pass_breaker,
    _pass_lock,
    _pass_outcomes,
    _pass_outcomes_snapshot,
    _pass_starts,
    _reset_pass_breaker,
    _seal_consuming_cores,
    _SealWork,
    _set_pass_breaker,
    _sha256_file_or_empty,
    index_file,
)
from .app_chunks import _sha256_file as _sha256_file  # noqa: F401  # re-export para tests (I6: vive en app_chunks)
from .app_chunks import _verify_content_hash as _verify_content_hash  # noqa: F401  # re-export para tests
from .citation import SOURCE_OFFSETS_DOC_KINDS
from .config import VAULT_ROOT_ENV as VAULT_ROOT_ENV  # noqa: F401  # re-export explícito (mypy): tests y wiring consumen los nombres vía app (S2: la definición vive en config, sin motor)
from .config import resolve_vault_root as resolve_vault_root
from .layout import DB_RELPATH, ENGINE_STATE_RELPATH, LOCK_RELPATH, TABLE_NAME  # noqa: F401  # re-export: tests y wiring del flow consumen los nombres vía app
from .model_store import ensure_local_model
from .models import EMBEDDER, LANCE_DB, ROOT_KEY, ChunkRow, FileDetail, RefreshReport
from .refresh_lock import acquire_refresh_lock as _acquire_refresh_lock
from .refresh_lock import release_refresh_lock as _release_refresh_lock
from .roots import DEFAULT_ROOTS

logger = logging.getLogger(__name__)

FILE_PROCESSOR: Final = "index_file"
"""Nombre del componente por fichero: de SUS stats sale `indexed` (data plane).

Nunca `stats.total`: la traversa `build_flow` reporta `reprocess=1` por diseño
(E2) y contaminaría la idempotencia (hallazgo del T8; spec-rag-engine §Semántica
incremental).
"""

_active_roots: tuple[str, ...] = DEFAULT_ROOTS
"""Raíces de la pasada en curso (T2, ADR-010 §4.1).

Las raíces son un ARGUMENTO de `refresh_blocking`, pero el `coco.App` de
`cocoindex==1.0.25` fija los argumentos de su main function al construirse.
El lock del refresh serializa las pasadas y `build_flow` se re-ejecuta en cada
update (E2), así que el valor se fija antes del update y se restaura después:
sin estado que sobreviva a la llamada.
"""


class EmbedderNotConfiguredError(NotImplementedError):
    """`provider = "none"` (D15/T6): sin embedder que construir — estado VÁLIDO de config.

    El MCP nunca debe llegar aquí con un config sano: sus costuras
    (`embedder.is_available` en `search`/`index_refresh`) responden
    `E_NO_EMBEDDER` ANTES de invocar el flow (precedencia D7.3). Este error
    es la defensa para llamadas DIRECTAS al flow (verify/CLI/tests): nada se
    construye a medias.
    """


class _EmbedOp(Protocol):
    """Superficie mínima de la op de embeddings que consume el probe (beta.18)."""

    async def embed(self, text: str) -> object:
        """Vector del texto (se descarta: el probe solo mide latencia)."""
        ...


class ProviderLatencyGateError(RuntimeError):
    """Los intentos acotados del probe superaron el umbral (D-GATE2 beta.19).

    Solo números (`latency_ms`/`threshold_ms`/`attempts_ms`): jamás texto del
    proveedor ni la clave. El MCP lo traduce a `E_PROVIDER_LATENCY`.
    """

    def __init__(
        self, latency_ms: int, threshold_ms: int, attempts_ms: tuple[int, ...] = ()
    ) -> None:
        """Solo números medidos: jamás texto del proveedor ni la clave."""
        super().__init__(
            f"latency gate: probe {latency_ms}ms > {threshold_ms}ms — aborted before indexing"
        )
        self.latency_ms = latency_ms
        self.threshold_ms = threshold_ms
        self.attempts_ms = attempts_ms


class EmbeddingApiKeyMissingError(ValueError):
    """`provider = "litellm"` sin clave en NINGUNA de las dos fuentes (T6).

    Se detecta ANTES de cualquier llamada a la API (chequeo local, cero red:
    `EmbeddingConfig.resolve_api_key()`). El mensaje nombra SOLO el nombre de la
    variable y el campo del toml — nunca un valor de clave (plan §9 riesgo
    crítico: «el traceback de litellm filtra la clave»; docs/SECURITY.md) — y el
    nombre viaja además en el atributo `api_key_env`, que el composition root
    del MCP (`server._refresh_once`) traduce a `E_API_AUTH` sin parsear mensajes.
    """

    def __init__(self, api_key_env: str) -> None:
        """`api_key_env` es SOLO el nombre de la variable (jamás un valor)."""
        super().__init__(
            f"falta la clave del embedder: ni la variable de entorno {api_key_env!r} "
            "ni `api_key` en [embedding] de tepochcalli.toml la definen — "
            "define la clave para provider='litellm'"
        )
        self.api_key_env = api_key_env


def _build_embedder(config: flow_config.Config, *, timeout_seconds: float | None = None) -> object:
    """Strategy/Factory de provider (T6, plan §6): la ÚNICA puerta de construcción.

    * `local` ⇒ materializa el snapshot `<models>/<slug>@<sha>/` (idempotente;
      descarga con `revision` SOLO si falta) y construye
      `SentenceTransformerEmbedder(<path>, device)` — la op acepta «name or
      path» (firma instalada `ops/sentence_transformers.py:59-65`). Ambos
      caminos (write y read) usan el MISMO path ⇒ mismo binario (D59).
    * `litellm` ⇒ `LiteLLMEmbedder(model, api_key=…)` con la clave de
      `EmbeddingConfig.resolve_api_key()` (env var `api_key_env` si existe;
      si no, la `api_key` literal del toml gitignored que escribe el wizard —
      misma precedencia que el reader del MCP, una sola implementación). Fuente
      instalada `cocoindex==1.0.25/ops/litellm.py`: los kwargs pasan «to every
      ``litellm.aembedding`` call (e.g., ``api_key``…)» y el constructor es
      INERTE — sin clave ⇒ error tipado local, jamás una llamada con la pata
      caída; la dim se descubre con un embed real dentro de
      `__coco_vector_schema__`, durante el update.
    * `none` (D15) ⇒ `EmbedderNotConfiguredError`: nada a medias.

    `LiteLLMEmbedder` se importa perezosamente: `litellm` pesa y solo lo paga
    quien configura el proveedor de API.
    """
    provider = config.embedding.provider
    if provider == "litellm":
        from cocoindex.ops.litellm import LiteLLMEmbedder

        api_key = config.embedding.resolve_api_key()
        if api_key is None:
            raise EmbeddingApiKeyMissingError(config.embedding.api_key_env)
        _remember_write_api_key(api_key)
        # Construcción ÚNICA write/read (F1.2): prefijo OpenAI/Azure y kwargs
        # de endpoint salen de `litellm_model_and_kwargs`, nunca de aquí.
        effective_model, op_kwargs = flow_config.litellm_model_and_kwargs(
            config.embedding.model, config.embedding.api_base, config.embedding.api_version
        )
        # La firma instalada tipa `**kwargs` como passthrough sin anotar a
        # `litellm.aembedding` (api_base/api_version): borde acotado, no global.
        # `timeout_seconds` acota los reintentos internos de la op: el gate
        # beta.19 le pasa el umbral y la escritura la adenda D-ATTEMPTS (120 s).
        # Parámetro `timeout` real del pin (`timedelta | float | None`).
        call_kwargs: dict[str, object] = {**op_kwargs, "api_key": api_key}
        if timeout_seconds is not None:
            call_kwargs["timeout"] = timeout_seconds
        return LiteLLMEmbedder(effective_model, **call_kwargs)  # type: ignore[arg-type]
    if provider == "none":
        raise EmbedderNotConfiguredError(
            "provider='none' (D15): sin embedder configurado — el MCP lo reporta "
            "como E_NO_EMBEDDER ANTES de llegar aquí"
        )
    # La DESCARGA de aquí nunca honra el TOML (`trust_remote_code`): sin
    # consentimiento por corrida, un repo que exija código remoto falla y el
    # usuario debe pasar por el wizard (`config embedder`), que sí lo pide —
    # ADR-020 §4.4. La CARGA de un snapshot ya materializado sí lo honra: ese
    # código está en disco porque alguien consintió al descargarlo.
    model_path = ensure_local_model(config)
    return SentenceTransformerEmbedder(
        str(model_path),
        device=config.embedding.device,
        trust_remote_code=config.embedding.trust_remote_code,
    )


_LATENCY_GATE_MAX_ATTEMPTS: Final = 3
"""Intentos acotados del probe del gate (D-GATE2 beta.19)."""


def _latency_gate_probe(threshold_ms: int) -> None:
    """Gate beta.19 (D-GATE2): hasta 3 intentos acotados, solo si `litellm`.

    La op del gate se construye UNA vez con `timeout` = umbral (verificado en
    el pin `cocoindex==1.0.25` `ops/litellm.py`: segundos como número, los
    reintentos internos corren DENTRO de ese deadline y su expiración lanza
    `DeadlineExceededError`). Cada intento mide `embed("test")` con
    `perf_counter` alrededor, sin esperas propias: primer intento
    `<= umbral` ⇒ continúa; intento que agota el deadline cuenta como LENTO
    con su elapsed medido; 3 lentos ⇒ `ProviderLatencyGateError` con
    `attempts_ms`. Cualquier otra excepción del proveedor aborta propagando
    tal cual (su clasificación vigente en la capa MCP manda, nunca latencia).
    `local`/`none` ⇒ cero llamadas extra, comportamiento vigente bit a bit.

    Sin memo por intento: en el pin (`_internal/function.py`, `__call__` async)
    el memo solo aplica con contexto de componente
    (`if self._memo and parent_ctx is not None`); aquí no hay `Environment`,
    así que cada intento es una llamada real al proveedor.
    """
    config = flow_config.load_config(resolve_vault_root())
    if config.embedding.provider != "litellm":
        return
    # El pin exige timeout positivo; un umbral inyectado <=0 (seam de tests
    # heredado de beta.18) se acota a 1 ms: todo intento real lo supera.
    timeout_seconds = max(threshold_ms, 1) / 1000.0
    op = cast(_EmbedOp, _build_embedder(config, timeout_seconds=timeout_seconds))

    async def _run_attempts() -> tuple[bool, tuple[int, ...]]:
        attempts: list[int] = []
        for attempt in range(1, _LATENCY_GATE_MAX_ATTEMPTS + 1):
            started = time.perf_counter()
            try:
                await op.embed("test")
            except DeadlineExceededError:
                # Agotar el deadline acotado = intento lento, jamás un fallo
                # clasificado: se anota su elapsed y se sigue al siguiente.
                latency_ms = int((time.perf_counter() - started) * 1000)
                attempts.append(latency_ms)
                progress.refresh_latency_gate_attempt(attempt, latency_ms)
                continue
            latency_ms = int((time.perf_counter() - started) * 1000)
            attempts.append(latency_ms)
            progress.refresh_latency_gate_attempt(attempt, latency_ms)
            if latency_ms <= threshold_ms:
                return True, tuple(attempts)
        return False, tuple(attempts)

    passed, attempts_ms = asyncio.run(_run_attempts())
    if passed:
        return
    progress.refresh_latency_gate_aborted(attempts_ms[-1], threshold_ms, attempts_ms)
    raise ProviderLatencyGateError(attempts_ms[-1], threshold_ms, attempts_ms)


def _embed_phase_error_from(exc: BaseException) -> _EmbedPhaseError | None:
    """Busca el `_EmbedPhaseError` en la cadena de causas (D-FILE2 beta.19).

    El componente memoizado puede emerger envuelto por el engine: la fase se
    detecta en la cadena (`__cause__`/`__context__`), no solo en el tipo
    superficial — evidencia por el test de engine de beta.19.
    """
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if isinstance(current, _EmbedPhaseError):
            return current
        current = current.__cause__ or current.__context__
    return None


_WRITE_API_KEY: str | None = None
"""Clave API resuelta por `_build_embedder` (M1): solo para scrubar logs.

Se fija UNA vez por construcción del embedder de escritura; sin provider
`litellm` queda `None` y el scrub es no-op. Jamás se loguea el valor.
"""


def _remember_write_api_key(api_key: str) -> None:
    """Fija la clave resuelta para el scrub de logs del write path (M1)."""
    global _WRITE_API_KEY
    _WRITE_API_KEY = api_key


def _scrub_secret(text: str) -> str:
    """Sustituye la clave resuelta por `***` (no-op sin clave configurada)."""
    if not _WRITE_API_KEY:
        return text
    return text.replace(_WRITE_API_KEY, "***")


def _scrub_exception_chain(exc: BaseException) -> None:
    """Scrubea los `args` (lo que `str()` y el traceback imprimen) de la cadena.

    M1: el traceback con `exc_info` conserva líneas y tipos, pero ningún
    mensaje de la cadena puede llevar la clave que el proveedor ecoara.
    """
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if current.args:
            current.args = tuple(
                _scrub_secret(arg) if isinstance(arg, str) else arg for arg in current.args
            )
        current = current.__cause__ or current.__context__


def _observe_component_failure(exc: BaseException, ctx: coco.ExceptionContext) -> None:
    """Exception handler global: el fallo de UN fichero no aborta el delta (F5/T8).

    Registrado en el lifespan; sustituye el log por defecto del engine con la
    misma severidad (ERROR) y añade `stable_path` para localizar el fichero —
    es lo que hace visibles el no-UTF-8 y el TOCTOU classify→read que solo
    aparecían en un log (hallazgo #5 de CP-B).

    Devuelve SIEMPRE `None`: si una excepción escapara de aquí, se propagaría
    por `handle.ready()` y rompería el aislamiento por fichero que el engine
    aplica a los `mount_each` en segundo plano
    (https://cocoindex.io/docs/advanced_topics/exception_handlers/).
    """
    _scrub_exception_chain(exc)  # M1: ni el mensaje ni el traceback llevan la clave
    logger.error("component build failed: %s (%s)", exc, ctx.stable_path, exc_info=exc)
    # F4.2: el fallo queda también como outcome `error` de la pasada (la clave
    # del mount es la ruta vault-relativa); `reason` = SOLO el tipo (sin texto
    # libre del engine, que podría traer rutas absolutas o contenido).
    # El `stable_path` del engine cita el componente: `/@index_file/"<ruta>"` —
    # la cita del detalle es la ruta vault-relativa entrecomillada.
    raw_path = str(ctx.stable_path)
    quoted = raw_path.split('"')
    outcome_path = quoted[1] if raw_path.startswith("/@") and len(quoted) > 2 else raw_path
    with _pass_lock:
        started = _pass_starts.pop(outcome_path, None)
        # La capa fina ya pudo registrar el error con el tipo del núcleo (F5.3):
        # su outcome manda; este es el respaldo para fallos sin pre-registro.
        _pass_outcomes.setdefault(
            outcome_path,
            FileDetail(
                path=outcome_path,
                status="error",
                ms=int((time.monotonic() - started) * 1000) if started is not None else 0,
                reason=type(exc).__name__,
            ),
        )


@coco.lifespan
async def provide_resources(builder: coco.EnvironmentBuilder) -> AsyncIterator[None]:
    """Provee conexión LanceDB y embedder al Environment (§Proposed Solution; E1/T6).

    Orden obligatorio: resolver config → `apply_model_cache_env()` →
    construir el embedder POR PROVIDER con `_build_embedder` (Strategy T6:
    `local` | `litellm`; `none` ⇒ error tipado D15). El cache de modelo se
    fija ANTES de instanciar embedder alguno (T3/E1 — irrelevante para
    litellm e inocuo, pero la regla no se relaja). El exception handler
    global (T8) asegura que un fallo por fichero quede aislado y localizado en
    el log sin abortar nunca el delta (F5).
    """
    vault_root = resolve_vault_root()
    config = flow_config.load_config(vault_root)
    config.apply_model_cache_env()
    if "COCOINDEX_DB" not in os.environ:
        builder.settings.db_path = vault_root / ENGINE_STATE_RELPATH
    builder.provide(LANCE_DB, await lancedb.connect_async(str(vault_root / DB_RELPATH)))
    builder.provide(ROOT_KEY, vault_root)
    # Adenda D-ATTEMPTS (N1): la op de escritura litellm nace acotada a 120 s
    # (= máx. 8 intentos de capa del pin); la rama local ignora el parámetro.
    builder.provide(
        EMBEDDER, _build_embedder(config, timeout_seconds=flow_config.EMBED_TIMEOUT_SECONDS)
    )
    builder.set_exception_handler(_observe_component_failure)
    yield


@dataclass(frozen=True)
class _ScanTally:
    """Tally del pase de clasificación: lo que `build_flow` devuelve a `refresh_blocking`.

    Cruza la frontera del engine como resultado de la main function (serde
    msgspec de dataclass, mismo camino que `DocumentChunk`); `refresh_blocking`
    lo combina con `UpdateStats` para armar el `RefreshReport`.
    """

    scanned: int
    """Entradas de ruta visitadas: candidatos entregados + descartes + silenciosas."""

    candidates: tuple[tuple[str, bool], ...] = ()
    """Indexables como `(cita, es_binario)`: el merge de F4.2 solo lista binarios."""

    skips: tuple[FileDetail, ...] = ()
    """Descartes de clasificación ya como detalle `skipped` con su `SkipReason`."""


@coco.fn
async def build_flow() -> _ScanTally:
    """Monta target gestionado, walk multi-raíz, fan-out por archivo e índices (T2/T6).

    El trío F2 queda completo aquí: `mount_table_target` (gestionado),
    `coco.mount_each` (ruta de componente por archivo) y —en el sellado—
    `IdGenerator.next_id(chunk.text)`.

    Las raíces de la pasada viven en `_active_roots` (argumento de
    `refresh_blocking`); cada archivo se monta con una clave vault-relativa
    (`file.file_path.as_posix()`), así que dos raíces con el mismo nombre de
    fichero no colisionan en `mount_each`.

    Devuelve el `_ScanTally` del pase (T8): `refresh_blocking` lo lee del
    resultado de la main function para armar `RefreshReport.scanned`. La
    traversa se re-ejecuta SIEMPRE (reprocess=1 por diseño, E2), así que el
    tally refleja el pase actual aunque nada haya cambiado.
    """
    vault_root = resolve_vault_root()
    config = flow_config.load_config(vault_root)
    table = await lancedb.mount_table_target(
        LANCE_DB,
        TABLE_NAME,
        table_schema=await lancedb.TableSchema.from_class(ChunkRow, primary_key=["id"]),
    )
    items, scanned, candidates, skips = await _indexable_items(vault_root, _active_roots)

    # F5.3: el núcleo caro se monta UNA vez por contenido único como componente
    # propio (`use_mount` con subpath = hash): su identidad estable entre
    # pasadas es lo que hace hit tras renombrar — un memo llamado desde otro
    # componente no cruza (sonda: el memo de CocoIndex es por componente padre).
    # Un contenido que falla no aborta el pase: su causa viaja a la capa fina,
    # que la registra como outcome `error` de cada fichero afectado.
    def _core_key(work: _FileWork) -> str:
        # I2 corrector: el SUFIJO forma parte de la identidad del núcleo —
        # mismos bytes `.pdf`→`.md` NO comparten payload (doc_kind distinto).
        if not work.content_hash:
            return f"missing:{work.relative_path}"
        return f"{work.content_hash}:{Path(work.relative_path).suffix.lower()}"

    exemplars: dict[str, _FileWork] = {}
    works_by_key: dict[str, list[_FileWork]] = {}
    for _mount_key, work in items:
        key = _core_key(work)
        works_by_key.setdefault(key, []).append(work)
        exemplars.setdefault(key, work)

    async def _load_core(work: _FileWork) -> tuple[str, _CoreResult | _CoreFailure]:
        key = _core_key(work)
        started = time.monotonic()
        try:
            result = await coco.use_mount(
                coco.component_subpath("_extract_and_embed", key),
                _extract_and_embed,
                work.content_hash,
                vault_root / work.relative_path,
                config,
            )
        except asyncio.CancelledError:
            raise
        except Exception as exc:  # noqa: BLE001 — frontera por contenido (ver arriba)
            # Clasificación por fases (D-FILE2 beta.19): embed ⇒ `embed_failed`
            # + token cerrado de la causa; el resto del núcleo sigue
            # `extraction_failed` como hasta ahora. El tipo y el detalle
            # viven solo en este log (sin texto del proveedor en el wire).
            core_ms = int((time.monotonic() - started) * 1000)
            embed_exc = _embed_phase_error_from(exc)
            if embed_exc is not None:
                # D-ATTEMPTS: el token prefijado del breaker manda sobre la tabla.
                cause = embed_exc.cause_token or flow_config.provider_cause_token(
                    embed_exc.__cause__ or embed_exc
                )
                breaker = _pass_breaker()
                if breaker is not None:
                    breaker.observe_failure(cause)
                logger.warning(
                    "Descartado %s: embed_failed — %s: %s",
                    work.relative_path,
                    type(exc).__name__,
                    _scrub_secret(str(exc))[:300],
                )
                return key, _CoreFailure(reason="embed_failed", cause=cause, core_ms=core_ms)
            logger.warning(
                "Descartado %s: extraction_failed — %s: %s",
                work.relative_path,
                type(exc).__name__,
                _scrub_secret(str(exc))[:300],
            )
            return key, _CoreFailure(reason="extraction_failed", cause=None, core_ms=core_ms)
        # D-ATTEMPTS: éxito observado (incluido hit de memo: el cuerpo no corrió,
        # pero `_load_core` sí ve el resultado) resetea los consecutivos; el
        # latcheo, si lo hay, manda (nunca se desarma desde aquí).
        breaker = _pass_breaker()
        if breaker is not None:
            breaker.observe_success()
        core_ms = int((time.monotonic() - started) * 1000)
        return key, replace(result, core_ms=core_ms)

    async def _seal_batch(key: str, result: _CoreResult | _CoreFailure) -> None:
        if isinstance(result, _CoreFailure):
            payloads: tuple[_ChunkPayload, ...] | None = None
            failure_reason: str | None = result.reason
            failure_cause: str | None = result.cause
            core_ms = result.core_ms
            payload_digest = ""
        else:
            payloads = result.payloads
            failure_reason = None
            failure_cause = None
            core_ms = result.core_ms
            payload_digest = result.digest
        seal_items = [
            (
                work.relative_path,
                _SealWork(
                    file=work,
                    payloads=payloads,
                    failure_reason=failure_reason,
                    cause=failure_cause,
                    core_ms=core_ms,
                    payload_digest=payload_digest,
                ),
            )
            for work in works_by_key[key]
        ]
        await coco.mount_each(index_file, seal_items, table, config)
        # I4: `result` deja de retenerse aquí (salvo los args ya montados).

    await _seal_consuming_cores(list(exemplars.values()), _load_core, _seal_batch)
    table.declare_vector_index(column="embedding")
    table.declare_fts_index(column="text")
    # Los outcomes de componente se cosechan en `refresh_blocking` tras cerrar
    # el update: el `mount_each` puede retornar antes de que el engine termine
    # los componentes montados, y un snapshot aquí los perdería.
    return _ScanTally(scanned=scanned, candidates=candidates, skips=skips)


async def _indexable_items(
    vault_root: Path, roots: Sequence[str | Path] | None
) -> tuple[list[tuple[str, _FileWork]], int, tuple[tuple[str, bool], ...], tuple[FileDetail, ...]]:
    """Walk multi-raíz + clasificación F5; SOLO indexables + total visitado (T2).

    `source.scan_items` valida y deduplica las raíces (D44/D46/D47) y decide qué
    archivo entra: symlinks que escapan del vault (frontera de confianza),
    ilegibles, oversized y rutas fuera de la whitelist nunca montan componente
    — se loguean como descarte sin abortar el delta (§Fuentes).

    Cada item lleva `(ruta relativa, sha256 del contenido)` (F5.3): la clave de
    `mount_each` es la ruta relativa al vault —estable aunque el vault se mueva
    (D62) y el CWD jamás entra— y el hash alimenta las dos claves de memo
    (capa fina por ruta+hash; núcleo solo por hash). El hash se calcula aquí,
    en hilos, porque la capa fina memoizada lo necesita como ARGUMENTO.

    Devuelve `(items, scanned, candidatos, skips)`: además de los candidatos
    entregados (indexables y descartes con motivo), `scanned` cuenta las
    entradas que el conector traga en silencio y `source.unvisited_skips`
    recupera — symlink roto y directorio ilegible—, de modo que la identidad
    `scanned == indexed + skipped` del `RefreshReport` no mienta (hallazgo #5
    de CP-B; spec-mcp-server §`index_refresh`).
    """
    walked, scanned = await source.scan_items(vault_root, roots)
    entries = [entry for entry in walked if isinstance(entry, source.SourceEntry)]

    async def _hash_bounded(entry: source.SourceEntry) -> str:
        # I4 corrector: el hashing también va acotado (semáforo), no un hilo
        # desbocado por fichero del vault.
        async with _hash_semaphore:
            return await asyncio.to_thread(_sha256_file_or_empty, entry.path)

    _hash_semaphore = asyncio.Semaphore(8)
    hashes = await asyncio.gather(*(_hash_bounded(entry) for entry in entries))
    items: list[tuple[str, _FileWork]] = []
    candidates: list[tuple[str, bool]] = []
    skips: list[FileDetail] = []
    hash_by_path = {
        entry.path: content_hash for entry, content_hash in zip(entries, hashes, strict=True)
    }
    for entry in walked:
        if isinstance(entry, source.SourceEntry):
            relative = entry.path.relative_to(vault_root)
            items.append(
                (
                    relative.as_posix(),
                    _FileWork(
                        relative_path=relative.as_posix(),
                        content_hash=hash_by_path[entry.path],
                        absolute_path=str(entry.path),
                    ),
                )
            )
            # F4.2: binario = extraído vía markitdown (fuera de los kinds de texto).
            candidates.append((relative.as_posix(), entry.doc_kind not in SOURCE_OFFSETS_DOC_KINDS))
        else:
            logger.warning("Descartado %s: %s — %s", entry.source_path, entry.reason, entry.detail)
            skips.append(
                FileDetail(
                    path=entry.source_path,
                    status="skipped",
                    ms=0,
                    reason=str(entry.reason),
                )
            )
    return items, scanned, tuple(candidates), tuple(skips)


def _relevant_file_details(
    candidates: tuple[tuple[str, bool], ...],
    skips: tuple[FileDetail, ...],
    outcomes: tuple[FileDetail, ...],
) -> tuple[FileDetail, ...]:
    """Merge F4.2 (puro): solo binarios y problemas, ordenado por cita.

    * Descartes de clasificación: siempre (son el problema).
    * Candidato CON outcome: entra si es binario o si no indexó (error); el
      texto indexado normal queda fuera.
    * Candidato SIN outcome: fue omitido por el memo — entra solo si es
      binario (`skipped`/`unchanged`); el texto sin cambios queda fuera.
    * Outcome `error` sin candidato (fichero caído del walk): entra igual.
    """
    by_path = {outcome.path: outcome for outcome in outcomes}
    candidate_paths: set[str] = set()
    details: list[FileDetail] = list(skips)
    for path, is_binary in candidates:
        candidate_paths.add(path)
        outcome = by_path.get(path)
        if outcome is not None:
            if is_binary or outcome.status != "indexed":
                details.append(outcome)
        elif is_binary:
            details.append(FileDetail(path=path, status="skipped", ms=0, reason="unchanged"))
    details.extend(
        outcome
        for outcome in outcomes
        if outcome.path not in candidate_paths and outcome.status == "error"
    )
    return tuple(sorted(details, key=lambda detail: detail.path))


app = coco.App(coco.AppConfig(name="tepochcalli"), build_flow)
"""Entrypoint v1: `app.update_blocking()` o `cocoindex update <archivo>` (sin `setup`)."""


def _update_blocking_with_stats() -> tuple[_ScanTally, coco.UpdateStats]:
    """Corre el update bloqueantemente y devuelve (tally del pase, stats finales).

    `app.update_blocking()` no expone stats y `app.update()` exige `await` en
    el MISMO loop del environment de cocoindex. Se programa la consumición en
    el loop de FONDO compartido (`default_env_loop`, el mismo que usan las
    rutas síncronas como `update_blocking` — pin interno `cocoindex==1.0.25`
    de pyproject) porque allí vive el environment y porque pasadas sucesivas en
    el mismo proceso así funcionan: un `asyncio.run` por pasada cierra su loop
    y la segunda falla con «Event loop is closed» (sonda T8).

    `handle.stats()` tras `handle.result()` devuelve el snapshot FINAL, con
    `by_component["index_file"]` en el data plane
    (https://cocoindex.io/docs/advanced_topics/progress_monitoring/).
    """
    handle = app.update()

    async def _consume() -> tuple[_ScanTally, coco.UpdateStats]:
        await coco.default_env()  # asegura el env en ESTE loop antes del await del handle
        result = await handle.result()
        stats = handle.stats()
        if stats is None:  # inalcanzable: stats() post-result siempre snapshota
            raise RuntimeError("el update terminó sin stats del engine")
        return result, stats

    return asyncio.run_coroutine_threadsafe(_consume(), default_env_loop()).result()


def _roots_for(directories: Sequence[str] | None) -> tuple[str, ...]:
    """Raíces de la pasada: `None` ⇒ `Config.indexer_roots` (ADR-010 §4.1, D32).

    El default sale de `INDEXER_DIR` (`opencode.json` → entorno del proceso),
    por omisión `("00-resources",)`. Se relee en cada pasada: cambiar la
    variable no exige reiniciar el proceso.
    """
    if directories is None:
        return flow_config.load_config(resolve_vault_root()).indexer_roots
    return tuple(directories)


def refresh_blocking(
    directories: Sequence[str] | None = None,
    *,
    latency_gate: bool = True,
    latency_gate_threshold_ms: int = flow_config.LATENCY_GATE_THRESHOLD_MS,
) -> RefreshReport:
    """Ejecuta un ciclo Δ del flow con lock de un solo proceso y devuelve su reporte (T2/T8).

    Entrypoint del criterio 2 (spec-rag-engine §Semántica incremental) y de la
    tool `index_refresh` de Phase 2, que lo invoca y serializa este retorno
    TAL CUAL (spec-mcp-server §Tool `index_refresh`).

    * **Raíces (ADR-010 §4.1):** `directories=None` indexa `Config.indexer_roots`
      (`INDEXER_DIR`, por omisión `00-resources/`); una
      secuencia indexa esas raíces **recursivamente** y el reporte las declara
      en `roots`. Viven solo en la llamada (D32): no se escriben en
      `tepochcalli.toml` ni sobreviven al proceso. La validación de borde
      (existencia, tipo, `suggestions`) es de T7; aquí `source.normalize_roots`
      falla ruidosamente antes de caminar (D65).
    * **Lock:** si OTRO proceso retiene `.tepochcalli/db/refresh.lock` NO se
      arranca update alguno y el reporte es cero con `locked=True` — ni una
      escritura (doble-write que ADR-002 §6 acepta como riesgo, cerrado aquí).
      Un lock file residual de un crash no retiene: ver `LOCK_RELPATH`.
    * **Cuenta honesta:** `indexed` sale del data plane (`index_file`
      `num_adds + num_reprocesses`, nunca el total) y `skipped = scanned -
      indexed`; la identidad `scanned == indexed + skipped` es por construcción
      y absorbe en `skipped` los fallos por fichero (no-UTF-8, TOCTOU) y los
      silencios del conector (symlink roto, directorio ilegible) — ver
      `models.RefreshReport`.
    * **Fallo por fichero:** aislado (engine + exception handler del lifespan);
      solo una raíz rota —ausente o no-listable— propaga excepción: eso SÍ es
      una instalación rota y debe ser ruidoso (F5).
    * `elapsed_ms` mide adquisición del candado + update con `time.monotonic()`.
    * **Gate de latencia (D-GATE2 beta.19):** con el candado ya adquirido y
      ANTES de caminar ningún fichero, si `latency_gate` y el provider es
      `litellm` se construye la op del gate UNA vez (con `timeout` = umbral)
      y se hacen hasta 3 intentos probe `test` sin esperas propias; primer
      intento `<= latency_gate_threshold_ms` (o deadline agotado = lento)
      ⇒ continúa o, tras 3 lentos, `ProviderLatencyGateError` con
      `attempts_ms` sin escrituras; fallo no-deadline ⇒ su excepción cruda.
      `add_source` pasa `latency_gate=False` (su fichero se indexa siempre).
    """
    roots = _roots_for(directories)
    start = time.monotonic()
    progress.refresh_started(roots)
    lock_fd = _acquire_refresh_lock(resolve_vault_root())
    if lock_fd is None:
        progress.refresh_locked()
        return RefreshReport(
            scanned=0,
            indexed=0,
            skipped=0,
            elapsed_ms=int((time.monotonic() - start) * 1000),
            locked=True,
            roots=roots,
        )
    global _active_roots
    previous_roots = _active_roots
    _active_roots = roots
    _clear_pass_outcomes()  # F4.2: el registro es de ESTA pasada (lock ya adquirido)
    previous_breaker: _EmbedBreaker | None = None
    breaker_armed = False
    try:
        if latency_gate:
            _latency_gate_probe(latency_gate_threshold_ms)
        # D-ATTEMPTS: breaker nuevo por pasada, armado tras el gate (sin red al
        # inicio el gate aborta antes y el breaker ni se arma). El camino
        # `locked` ya retornó sin crear estado. Se restaura siempre
        # (finally), incluido aborto del gate y cancelación.
        previous_breaker = _set_pass_breaker(_EmbedBreaker())
        breaker_armed = True
        tally, stats = _update_blocking_with_stats()
    finally:
        if breaker_armed:
            _reset_pass_breaker(previous_breaker)
        _active_roots = previous_roots
        _release_refresh_lock(lock_fd)
    file_stats = stats.by_component.get(FILE_PROCESSOR)
    indexed = 0 if file_stats is None else file_stats.num_adds + file_stats.num_reprocesses
    report = RefreshReport(
        scanned=tally.scanned,
        indexed=indexed,
        skipped=tally.scanned - indexed,
        elapsed_ms=int((time.monotonic() - start) * 1000),
        locked=False,
        roots=roots,
        files=_relevant_file_details(tally.candidates, tally.skips, _pass_outcomes_snapshot()),
    )
    progress.refresh_finished(report)
    return report
