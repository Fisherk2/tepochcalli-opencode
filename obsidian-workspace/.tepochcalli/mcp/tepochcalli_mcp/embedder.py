"""Hechos del embedder y estrategia de LECTURA inyectable — dialecto `E_*` (T6/D59).

Este módulo **no importa `cocoindex`, `litellm` ni `sentence_transformers`**
(las factories de providers se inyectan desde el adaptador `backend.py`, como
dobles/op objects: `cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`
en `local` y una op directa single-shot de `litellm.aembedding` en `api` — forma
3b, spec-mcp-server §Enmienda beta.20). El write path conserva la op de
cocoindex (`LiteLLMEmbedder`); la lectura de API es la excepción consciente a
D59. El paquete `tepochcalli_mcp` no importa el motor en dominio ni handlers.

**Una sola referencia de modelo:** ambos caminos resuelven
`config.embedding_model_path` = `<vault>/.tepochcalli/models/<slug>@<sha>/`.
El write path lo materializa (`tepochcalli_flow.model_store.ensure_local_model`);
el read path lo **exige** con `require_local_model` y NUNCA descarga: si falta,
`EmbedderModelError` → `E_MODEL_INVALID` con la guía de reconfiguración.

**Excepciones de dominio** (las que los handlers traducen al dialecto `E_*`):

* `EmbedderAuthError` → `E_API_AUTH`: clave AUSENTE (chequeo local, sin red)
  o rechazada (401/403). Transporta SOLO el nombre de `env_name_api_key`.
* `EmbedderOfflineError` → `E_OFFLINE_NO_CACHE`: carga local que falla CON
  modo offline (`HF_HUB_OFFLINE`/`TRANSFORMERS_OFFLINE`).
* `EmbedderModelError` → `E_MODEL_INVALID`: snapshot ausente, carga local
  que falla sin offline (modelo corrupto/no-embeddings) o proveedor
  404/BadRequest (`details.cause` aditivo, F1.5).
* `EmbedderMismatchError` → `E_MODEL_MISMATCH`: el rebuild tras un swap
  falló y quedan nombrados el modelo del índice y el configurado.
* `EmbedderUnavailableError` → `E_NO_EMBEDDER`: corte pedido con config
  `none` (defensa tras la costura `embedder_available`).
* `EmbedderApiError` → `INTERNAL` con `details.cause`: rate limit/timeout/red
  — con la clave SCRUBEADA (`str.replace(valor, "***")`) y elevado `from None`.

**Seguridad de la clave:** la precedencia env > fichero vive en
`EmbeddingConfig.resolve_api_key` (compartida con el flow); aquí solo se
consume para pasarla a la op y para el scrub. Jamás se concatena a mensajes.
"""

from __future__ import annotations

import asyncio
import logging
import os
import threading
from collections.abc import Callable, Coroutine, Iterable
from pathlib import Path
from typing import Any, Final, Literal, Protocol, cast
from urllib.parse import urlparse

from tepochcalli_flow.config import (
    EMBED_TIMEOUT_SECONDS,
    Config,
    litellm_model_and_kwargs,
    provider_cause_token,
)
from tepochcalli_flow.model_store import snapshot_defect

logger = logging.getLogger(__name__)

type EmbedderMode = Literal["local", "api", "none"]
"""Vocabulario D7.3/ADR-007 de `rag_status.embedder.mode` (spec §rag_status)."""

_OFFLINE_ENV_VARS = ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE")
"""Flags de modo offline de la cadena HF/transformers (spec §`--offline`, D7/ADR-007)."""


# --- excepciones de dominio: los handlers las traducen al dialecto E_* -------------------


class EmbedderAuthError(RuntimeError):
    """Clave ausente o rechazada (401/403) — transporta SOLO el nombre de la env var.

    Hereda de `RuntimeError` —NUNCA de `ValueError`—: en los handlers el
    `ValueError` de validación se captura primero y se respondería
    `VALIDATION_ERROR` en vez del dialecto `E_API_AUTH` (lección del primer
    GREEN de T6: el orden de los `except` importa tanto como las clases).
    """

    def __init__(self, env_name_api_key: str, cause: str | None = None) -> None:
        """`env_name_api_key` es el nombre de la variable (nunca un valor de clave).

        `cause` es el token corto de causa del proveedor (F1.5, p. ej. `"auth"`
        ante un 401/403 real); `None` en el chequeo local sin clave. Viaja al
        `details.cause` aditivo del payload, jamás el mensaje del proveedor.
        """
        super().__init__(env_name_api_key)
        self.env_name_api_key = env_name_api_key
        self.cause = cause


class EmbedderOfflineError(RuntimeError):
    """Carga local fallida CON modo offline y sin cache — `E_OFFLINE_NO_CACHE`."""


class EmbedderModelError(RuntimeError):
    """Snapshot ausente, carga local fallida o proveedor 404/BadRequest — `E_MODEL_INVALID`.

    `cause` (F1.5): token corto de la causa del proveedor (`"not_found"` /
    `"bad_request"`) cuando el fallo viene de la API; `None` en la vía local.
    """

    def __init__(self, message: str, cause: str | None = None) -> None:
        """`message` scrubeado por el caller; `cause` solo token estable o `None`."""
        super().__init__(message)
        self.cause = cause


class EmbedderLatencyError(RuntimeError):
    """Gate abortado (D-GATE2 beta.19, cause dual beta.20) — `E_PROVIDER_LATENCY`.

    Solo números (`latency_ms`/`threshold_ms`/`attempts_ms`), jamás texto del
    proveedor. `cause` ∈ `{latency_gate, rate_limited}` viaja a `details.cause`.
    `RuntimeError` (nunca `ValueError`): misma lección que `EmbedderAuthError`.
    """

    def __init__(
        self,
        latency_ms: int,
        threshold_ms: int,
        attempts_ms: tuple[int, ...] = (),
        cause: str = "latency_gate",
    ) -> None:
        """Solo números medidos: jamás texto del proveedor ni la clave."""
        message = (
            f"latency gate: provider rate limited at {latency_ms}ms"
            if cause == "rate_limited"
            else f"latency gate: probe {latency_ms}ms > {threshold_ms}ms"
        )
        super().__init__(message)
        self.latency_ms = latency_ms
        self.threshold_ms = threshold_ms
        self.attempts_ms = attempts_ms
        self.cause = cause


class EmbedderMismatchError(RuntimeError):
    """Rebuild ante mismatch fallido (beta.23) — `E_MODEL_MISMATCH`.

    El índice es de OTRO modelo y el subproceso fresco de reconstrucción no
    pudo completarse (snapshot ausente, device incompatible, dims): el
    seam lleva AMBOS nombres (`index_models`/`expected_model`) y el handler
    construye `errors.model_mismatch(...)` — jamás `INTERNAL` desnudo para
    un swap que el usuario puede cerrar con `uvx tepochcalli config
    embedder`. `RuntimeError` (nunca `ValueError`): misma lección que
    `EmbedderAuthError`.
    """

    def __init__(self, index_models: set[str], expected_model: str) -> None:
        """Solo nombres de modelo: jamás texto del subproceso ni la clave."""
        super().__init__(f"index models {sorted(index_models)} != configured {expected_model!r}")
        self.index_models = set(index_models)
        self.expected_model = expected_model


class EmbedderUnavailableError(RuntimeError):
    """Corte pedido con config `none` — `E_NO_EMBEDDER` (defensa tras el seam R1)."""


class EmbedderApiError(RuntimeError):
    """Fallo de proveedor (429/timeout/red u otro) — `INTERNAL` con causa (F1.5).

    El mensaje llega YA SCRUBEADO desde `api_cut` y se eleva `from None`: el
    log no puede contener la clave. `cause` es el token estable
    (`"rate_limited"`/`"timeout"`/`"network"`) o `None` si no clasifica.
    """

    def __init__(self, message: str, cause: str | None = None) -> None:
        """`message` scrubeado por el caller; `cause` solo token estable o `None`."""
        super().__init__(message)
        self.cause = cause


class AsyncEmbedder(Protocol):
    """Superficie mínima de la op de lectura que este módulo consume (D59 / 3b)."""

    async def embed(self, text: str) -> object:
        """Vector del texto (la op devuelve un `NDArray` o lista; aquí solo se itera)."""
        ...


type LocalOpFactory = Callable[[Path, str], AsyncEmbedder]
"""`(path_estable, device) -> op` — el adaptador inyecta `SentenceTransformerEmbedder`."""

type ApiOpFactory = Callable[[str, str, dict[str, str]], AsyncEmbedder]
"""`(modelo_efectivo, api_key, kwargs) -> op` — el adaptador inyecta la op 3b directa.

El modelo efectivo y los kwargs salen de `litellm_model_and_kwargs` (flow):
esta fábrica solo construye la op, nunca normaliza endpoints (F1.2).
"""


def _offline_mode() -> bool:
    """¿Modo offline declarado por el entorno? (los dos flags de la cadena HF)."""
    return any(os.environ.get(name) for name in _OFFLINE_ENV_VARS)


def mode(config: Config) -> EmbedderMode:
    """Hecho rico D7.3: el `mode` del embedder para `config` — de aquí deriva `is_available`.

    Mapeo (spec §rag_status): `provider = "litellm"` ⇒ `"api"`;
    `"local"` ⇒ `"local"`; `"none"` ⇒ `"none"`.
    """
    provider = config.embedding.provider
    if provider == "litellm":
        return "api"
    if provider == "none":
        return "none"
    return "local"


def api_base_host(config: Config) -> str | None:
    """Solo el host de `api_base` configurada (F4.3): sin esquema/puerto/path/query.

    `None` sin base o si no hay host parseable — `rag_status` omite el campo;
    jamás es un error nuevo (la validación dura vive en el loader, S3).
    """
    raw = config.embedding.api_base
    if not raw:
        return None
    return urlparse(raw).hostname or None


def is_available(config: Config) -> bool:
    """Indica si `config` tiene embedder utilizable — costura `E_NO_EMBEDDER`.

    Derivada de `mode(config)`: `none` ⇒ False; `local`/`api` ⇒ True. Desde
    D15 el loader acepta `none`, así que esta costura decide sobre configs
    REALES — `search` e `index_refresh` responden `E_NO_EMBEDDER` antes de
    tocar el índice (precedencia D7.3).
    """
    return mode(config) != "none"


def require_local_model(config: Config) -> Path:
    """Path estable exigido por el read path; inválido ⇒ `E_MODEL_INVALID` (cero red).

    NO materializa ni importa torch: valida el snapshot `<models>/<slug>@<sha>/`
    (manifiesto + pesos, y la revisión si el snapshot la declara) — el mismo que
    escribe el write path. El mensaje dice qué falta e incluye la guía
    `uvx tepochcalli config embedder` que el agente reporta.
    """
    path = config.embedding_model_path
    defect = snapshot_defect(path, config.embedding.revision)
    if defect is not None:
        raise EmbedderModelError(
            f"snapshot local inválido en {path}: {defect}; "
            "ejecuta `uvx tepochcalli config embedder`"
        )
    return path


def build_read_cut(
    config: Config,
    *,
    local_op_factory: LocalOpFactory,
    api_op_factory: ApiOpFactory,
) -> Callable[[str], list[float]]:
    """Corte texto→vector del read path con las ops inyectadas desde el root (D59).

    `local`: exige el snapshot y construye la op con el **path estable**.
    `api`: resuelve la clave ANTES de llamar a la factory (sin clave no se
    toca el proveedor); conserva el mapeo `E_API_AUTH`/scrub de la casa.
    `none`: error tipado defensivo (el seam `is_available` ya respondió antes).
    """
    provider_mode = mode(config)
    if provider_mode == "none":
        raise EmbedderUnavailableError(
            "provider='none' (D15): no hay corte de embeddings que construir"
        )
    if provider_mode == "api":
        env_name_api_key = config.embedding.env_name_api_key
        api_key = config.embedding.resolve_api_key()
        if api_key is None:
            raise EmbedderAuthError(env_name_api_key)
        # Construcción ÚNICA write/read (F1.2): mismo helper que `app.py`.
        effective_model, op_kwargs = litellm_model_and_kwargs(
            config.embedding.model, config.embedding.api_base, config.embedding.api_version
        )
        op = api_op_factory(effective_model, api_key, op_kwargs)
        return api_cut(op, api_key=api_key, env_name_api_key=env_name_api_key)
    path = require_local_model(config)
    return local_cut(local_op_factory(path, config.embedding.device))


# --- runner serializado del read path (F2.2 + bound I3): un loop, un vuelo, timeout ---

EMBED_TIMEOUT: Final = EMBED_TIMEOUT_SECONDS
"""Bound por llamada de embed en el caller (I3): 120 s compartidos con el probe.

Inyectable en tests (`monkeypatch.setattr(embedder, "EMBED_TIMEOUT", …)`): se
lee como global del módulo en cada llamada. Al vencer, el caller tipado
recibe `TimeoutError` (los cortes lo traducen como hoy) PERO la corrutina en
vuelo sigue reteniendo el lock del loop hasta terminar — nada se solapa.
"""

_embed_loop: asyncio.AbstractEventLoop | None = None
"""Loop persistente del hilo dedicado; `None` hasta el primer embed (perezoso)."""

_embed_loop_lock = threading.Lock()
"""Creación del loop dedicado, una sola vez (doble chequeo con `_embed_loop`)."""

_embed_async_lock: asyncio.Lock | None = None
"""Lock de inferencia DENTRO del loop (creado por su hilo antes de `run_forever`).

Su titularidad vive en el loop: una llamada que vence por timeout deja de
esperar, pero su corrutina sigue con el lock hasta acabar — el siguiente
embed se encola en el loop sin solapar jamás (max 1 en vuelo).
"""


def _loop_main(loop: asyncio.AbstractEventLoop) -> None:
    """Hilo del loop: crea el lock de inferencia ya dentro del loop y sirve siempre."""
    global _embed_async_lock
    _embed_async_lock = asyncio.Lock()
    loop.run_forever()


def _dedicated_loop() -> asyncio.AbstractEventLoop:
    """Loop del hilo daemon `tepochcalli-read-embed`, creado una vez bajo candado.

    Si la creación falla, la excepción propaga: jamás se traga (sin loop no hay
    embed de lectura posible, y el caller debe ver el fallo real).
    """
    global _embed_loop
    if _embed_loop is not None:
        return _embed_loop
    with _embed_loop_lock:
        if _embed_loop is None:
            loop = asyncio.new_event_loop()
            threading.Thread(
                target=_loop_main, args=(loop,), name="tepochcalli-read-embed", daemon=True
            ).start()
            _embed_loop = loop
    return _embed_loop


async def _run_embedded[ResultT](
    make_coro: Callable[[], Coroutine[Any, Any, ResultT]],
) -> ResultT:
    """El embed bajo el lock del loop: un vuelo a la vez, carga incluida (F2.2)."""
    lock = _embed_async_lock
    assert lock is not None  # creado en el hilo del loop antes de run_forever
    async with lock:
        return await make_coro()


def _run_serialized[ResultT](make_coro: Callable[[], Coroutine[Any, Any, ResultT]]) -> ResultT:
    """Envía el embed al loop dedicado (shield) y espera con bound `EMBED_TIMEOUT`.

    I3: el timeout solo suelta al CALLER (tipado `TimeoutError`, que los cortes
    ya traducen: api ⇒ cause `timeout`; local ⇒ su reintento/clasificación);
    la corrutina en vuelo conserva el lock del loop hasta terminar y la
    siguiente llamada se encola tras ella sin solapar.
    """

    async def _supervised() -> ResultT:
        return await asyncio.shield(_run_embedded(make_coro))

    future = asyncio.run_coroutine_threadsafe(_supervised(), _dedicated_loop())
    return future.result(timeout=EMBED_TIMEOUT)


def local_cut(op: AsyncEmbedder) -> Callable[[str], list[float]]:
    """Ejecuta la op local y clasifica sus fallos (offline vs inválido) — flag D7."""

    def cut(text: str) -> list[float]:
        try:
            # Runner serializado en el loop dedicado (F2.2): este callable es
            # sync por contrato del puerto y el lector lo invoca vía hilo.
            return _to_floats(_run_serialized(lambda: op.embed(text)))
        except Exception as exc:  # noqa: BLE001 — frontera: se clasifica TODO
            # Un fallo de la PRIMERA carga puede ser transitorio (carrera de
            # construcción en frío, beta.14): se reintenta UNA vez y el detalle
            # jamás se descarta en silencio — queda en el log del server.
            detail = f"{type(exc).__name__}: {exc}"
            logger.warning("local embed failed (first attempt, retrying once): %s", detail)
            try:
                return _to_floats(_run_serialized(lambda: op.embed(text)))
            except Exception as exc2:  # noqa: BLE001 — frontera: se clasifica TODO
                detail = f"{type(exc2).__name__}: {exc2}"
                logger.warning("local embed failed after retry: %s", detail)
                if _offline_mode():
                    raise EmbedderOfflineError(detail) from None
                raise EmbedderModelError(detail) from None

    return cut


def api_cut(
    op: AsyncEmbedder,
    *,
    api_key: str,
    env_name_api_key: str,
) -> Callable[[str], list[float]]:
    """Ejecuta la op de API y clasifica el fallo del proveedor (F1.5, sin códigos nuevos).

    401/403 ⇒ `EmbedderAuthError` (SOLO el nombre de la variable, causa
    `"auth"`); 404/BadRequest ⇒ `EmbedderModelError` (`"not_found"` /
    `"bad_request"`); 429/timeout/red ⇒ `EmbedderApiError` (→ `INTERNAL` con
    `details.cause`). Todo mensaje viaja scrubeado (`***`) y `from None`.
    """

    def cut(text: str) -> list[float]:
        try:
            return _to_floats(_run_serialized(lambda: op.embed(text)))
        except EmbedderAuthError:
            raise
        except Exception as exc:  # noqa: BLE001 — frontera: se traduce TODO antes de elevar
            if _is_auth_error(exc):
                raise EmbedderAuthError(env_name_api_key, cause="auth") from None
            cause = _provider_cause(exc)
            if cause in ("not_found", "bad_request"):
                raise EmbedderModelError(_scrub(str(exc), api_key), cause=cause) from None
            raise EmbedderApiError(_scrub(str(exc), api_key), cause=cause) from None

    return cut


def _to_floats(vector: object) -> list[float]:
    """Normaliza el `NDArray` de la op a `list[float]` (contrato del puerto)."""
    return [float(value) for value in cast(Iterable[float], vector)]


def _is_auth_error(exc: BaseException) -> bool:
    """401/403 por status o por nombre de clase (patrón de la fuente cocoindex)."""
    if getattr(exc, "status_code", None) in (401, 403):
        return True
    return type(exc).__name__ in {"AuthenticationError", "PermissionDeniedError"}


def _provider_cause(exc: BaseException) -> str | None:
    """Token de causa del proveedor (F1.5) vía la tabla ÚNICA del flow (corrector).

    `flow.config.provider_cause_token` es la única tabla status→token; aquí
    solo se delega (el respaldo `network`/`None` lo decide cada lado: el probe
    cae a `network`, los cortes a `INTERNAL` sin causa).
    """
    return provider_cause_token(exc)


def _scrub(message: str, secret: str) -> str:
    """Elimina el valor de la clave de cualquier texto de terceros (plan §9)."""
    return message.replace(secret, "***")
