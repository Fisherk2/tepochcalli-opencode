"""Taxonomía de errores del server `tepochcalli-rag` — payloads canónicos (plan §5).

Dominio puro del server (hexagonal: la dependencia apunta hacia dentro): sin
`mcp` ni infraestructura — cada constructor devuelve el DICT que el handler
serializa en `content[0].text` (spec-mcp-server §Manejo de errores: «nunca
texto libre»). Dos dialectos congelados:

* **Legado** `{error:{code,message,details}}` — `VALIDATION_ERROR`,
  `INDEX_EMPTY`, `INTERNAL`, y desde T5 `ENGINE_LOCKED` y
  `SOURCE_UNREACHABLE` con esta misma forma.
* **`E_*`** `{error:{code,message,fix_hint}}` (D7.3/ADR-007) —
  `E_MODEL_MISMATCH` lleva además `details.legacy_code = "INDEX_STALE_MODEL"`,
  el alias heredado que viaja en el payload (spec-mcp-server §Códigos de error
  estructurados); desde T6 el dialecto está **5/5**: `E_NO_EMBEDDER` (T3),
  `E_MODEL_MISMATCH` (T2) y `E_API_AUTH` + `E_MODEL_INVALID` +
  `E_OFFLINE_NO_CACHE` (T6, con `FIX_*` single-homed como los dos primeros).

El orden de claves es parte del contrato (Hyrum, ADR-005): los constructores
lo fijan y los contract tests lo pinan. El traceback de un fallo inesperado
vive en el LOG del server (stderr), jamás en el payload al cliente —
`internal_guard` es quien lo garantiza (G1).
"""

from __future__ import annotations

import asyncio
import functools
import logging
from collections.abc import Awaitable, Callable
from typing import Final

from tepochcalli_flow.config import ModelDirError

from tepochcalli_mcp.paths import redact_uri

logger = logging.getLogger(__name__)

INDEX_STALE_MODEL_ALIAS: Final = "INDEX_STALE_MODEL"
"""Alias legado de `E_MODEL_MISMATCH`, viaja en `details.legacy_code` (spec §Códigos)."""

FIX_NO_EMBEDDER: Final = "Ejecuta `uvx tepochcalli config embedder` y luego `index_refresh()`"
"""Solución exacta de spec §rag_status para `E_NO_EMBEDDER` — única fuente de verdad.

La usan el payload `errors.no_embedder()` Y `health.fix_hint` de la tool
`rag_status` (T4): los textos de `fix_hint` se escriben UNA vez (D7.3 obliga
al agente a reportar este texto, no un error crudo).
"""

FIX_MODEL_MISMATCH: Final = (
    "Ejecuta `index_refresh()` para reconstruir el índice con el modelo configurado; "
    "si el modelo local no está materializado o el device es incompatible, "
    "ejecuta `uvx tepochcalli config embedder` y reintenta"
)
"""Solución de `E_MODEL_MISMATCH` (beta.23): el remedio primario es la tool MCP.

El contrato vigente (enmienda 2026-12-07) declara el índice obsoleto hasta
`index_refresh`; ningún `fix_hint` puede ordenar un CLI bare imposible tras
instalar vía `uvx`.

Misma dualidad que `FIX_NO_EMBEDDER`: payload de error Y `health.fix_hint` de
`rag_status` (T4) — un solo texto para ambas superficies.
"""

FIX_API_AUTH: Final = (
    "Ejecuta `uvx tepochcalli config embedder` y re-ingresa la clave; "
    "la clave nunca se registra en logs"
)
"""Texto LITERAL de spec-mcp-server §Códigos para `E_API_AUTH` (T6) — única fuente."""

FIX_MODEL_INVALID: Final = (
    "Verifica `[embedding].model` y materializa el snapshot con "
    "`uvx tepochcalli config embedder`; si el índice era de otro modelo, "
    "ejecuta `index_refresh()` para reconstruirlo."
)
"""Guía de `E_MODEL_INVALID` (T6).

La spec §Códigos da el SIGNIFICADO («no es embedding model / models/ corrompido»)
pero no un texto literal de `fix_hint` para este código: esta guía lo compone
accionable y directo; T8 la fija en los contract tests.
"""

FIX_OFFLINE_NO_CACHE: Final = (
    "Sin red no puedo descargar el modelo: quita el modo offline o precarga "
    "`.tepochcalli/models/` con `uvx tepochcalli config embedder`."
)
"""Guía de `E_OFFLINE_NO_CACHE` (T6) — derivada de spec-embeddings §Matriz de edge cases.

«`--offline` sin `models/` cacheado ⇒ quitar `--offline` o `uvx tepochcalli
config embedder`» — la matriz da la acción; este texto la vuelve reportable.
"""


FIX_PROVIDER_LATENCY: Final = (
    "Reintenta más tarde o cambia de proveedor/modelo en Change Embedder "
    "(`uvx tepochcalli config embedder`)."
)
"""Guía de `E_PROVIDER_LATENCY` (D-GATE beta.18, spec §Enmienda beta.18) — única fuente."""


def validation_error(message: str, details: object = None) -> dict[str, object]:
    """`VALIDATION_ERROR` legado — argumentos inválidos en el borde MCP (plan §5)."""
    return {"error": {"code": "VALIDATION_ERROR", "message": message, "details": details}}


def extraction_limit(limit_kind: str, limit_chars: int) -> dict[str, object]:
    """Límite de extracción superado: `VALIDATION_ERROR` honesto con kind/valor.

    El documento existe y es del tipo pedido, pero supera un cupo de
    `[extraction]` — no es «corrupto» ni «inaccesible»: la acción es dividir
    el documento o subir el cupo en `tepochcalli.toml`. Sin código nuevo (D39).
    """
    unit = "bytes" if limit_kind == "pdf_input_bytes" else "chars"
    return validation_error(
        f"El documento supera el límite de procesamiento de extracción "
        f"({limit_kind}: {limit_chars} {unit}); divídelo o ajusta "
        f"`[extraction]` en tepochcalli.toml y reintenta.",
        {"limit_kind": limit_kind, "limit_chars": limit_chars},
    )


def extraction_limit_from(exc: BaseException) -> dict[str, object] | None:
    """Payload de límite si `exc` lo trae tipado (`limit_kind`/`limit_chars`), si no `None`.

    Lo comparten la cola del conversor y `add_source`: el tipo puede ser el
    de `convert` en proceso o el `ConvertWorkerError` reconstruido del hijo —
    en ambos casos los atributos son los mismos y cerrados.
    """
    limit_kind = getattr(exc, "limit_kind", None)
    limit_chars = getattr(exc, "limit_chars", None)
    if (
        isinstance(limit_kind, str)
        and limit_kind
        and isinstance(limit_chars, int)
        and not isinstance(limit_chars, bool)
    ):
        return extraction_limit(limit_kind, limit_chars)
    return None


def index_empty() -> dict[str, object]:
    """`INDEX_EMPTY` legado — tabla `chunks` inexistente; la guía es `index_refresh()`."""
    return {
        "error": {
            "code": "INDEX_EMPTY",
            "message": "El índice no existe; ejecute index_refresh().",
            "details": None,
        }
    }


def model_mismatch(index_models: set[str], expected: str) -> dict[str, object]:
    """`E_MODEL_MISMATCH` (D7.3) con el alias legado en `details.legacy_code`.

    `index_models` es el conjunto de `model` de las filas: se NOMBRA, sin cruzar
    dims (spec-mcp-server §E_MODEL_MISMATCH: `search` se niega a cruzar dims).
    """
    listed = ", ".join(sorted(index_models))
    return {
        "error": {
            "code": "E_MODEL_MISMATCH",
            "message": (
                f"El índice fue construido con [{listed}] y la config actual usa "
                f"{expected!r}; no se cruzan dims de modelos distintos."
            ),
            "fix_hint": FIX_MODEL_MISMATCH,
            "details": {"legacy_code": INDEX_STALE_MODEL_ALIAS},
        }
    }


def internal(cause: str | None = None) -> dict[str, object]:
    """Devuelve el payload legado `INTERNAL`: fallo inesperado; el detalle vive en el log.

    `cause` (F1.5): token corto de la causa del proveedor (`rate_limited` /
    `timeout` / `network`) cuando el fallo viene clasificado de la API — viaja
    como `details.cause` aditivo; sin causa, la forma histórica (`details: None`).
    """
    return {
        "error": {
            "code": "INTERNAL",
            "message": "Error interno del server; revisa el log local (stderr) del proceso.",
            "details": {"cause": cause} if cause else None,
        }
    }


GUIDE_MANUAL_SAVE: Final = (
    "Guárdalo manualmente en una raíz declarada en `INDEXER_DIR` (p. ej. 00-resources/) "
    "y ejecuta `index_refresh`."
)
"""Guía de `SOURCE_UNREACHABLE` paso 3 para el fallback (ADR-010: solo se indexa
lo declarado en `INDEXER_DIR` — guardar fuera ⇒ indexar 0 silenciosamente)."""

GUIDE_OCR: Final = (
    "Sin OCR: el documento no tiene capa de texto; guárdalo como `.md` a mano o "
    "pásalo por un OCR y reintenta la conversión."
)
"""Guía de `SOURCE_UNREACHABLE` cuando la causa es un escaneado (T7, OM-11/D39).

El conversor la pasa por `guide=` sin cambiar la forma del payload: se informa al
usuario y se le ofrece el camino manual, nunca una conversión vacía.
"""

GUIDE_RETRY_SECONDS: Final = "Reintenta en segundos o ejecuta `index_refresh` después."
"""Guía de spec-mcp-server §Manejo de errores para `ENGINE_LOCKED` («reintentar en segundos»)."""

GUIDE_CONVERT_TIMEOUT: Final = (
    "La conversión se canceló al agotar el bound de 1 h y no queda nada corriendo; "
    "divide el documento en partes o reinténtala con una fuente más pequeña."
)
"""Guía de `SOURCE_UNREACHABLE` para el bound de conversión (F2.3 beta.17).

El worker ya quedó terminado antes de responder: no hay parse huérfano tras
la respuesta; el coste visible es haber ocupado el server hasta el bound."""


def source_unreachable(
    uri: str, cause: str | None = None, *, guide: str | None = None
) -> dict[str, object]:
    """`SOURCE_UNREACHABLE` legado (T5): fetch/convert falló; la guía es la literal de la spec.

    `cause` es SOLO el nombre del tipo de la excepción (nunca el traceback ni
    texto arbitrario): accionable para el agente y seguro para el cliente —
    el traceback completo vive en el log stderr del server.

    `guide` sustituye la guía por defecto por la que corresponda a la causa
    (p. ej. `GUIDE_OCR`): la forma del payload no cambia (T7 AC (g)).

    Review Phase 2 (eje 4): el URI entra REDACTADO (`paths.redact_uri`) — el
    payload es la superficie de observabilidad del fallo y jamás ecoa
    credenciales (userinfo/query secreta).
    """
    return {
        "error": {
            "code": "SOURCE_UNREACHABLE",
            "message": (
                f"No se pudo convertir {redact_uri(uri)} a Markdown. {guide or GUIDE_MANUAL_SAVE}"
            ),
            "details": {"cause": cause} if cause else None,
        }
    }


def engine_locked(details: object = None) -> dict[str, object]:
    """`ENGINE_LOCKED` legado (T5): el refresh quedó bloqueado por otro proceso en `add_source`.

    La forma de `add_source` no tiene campo `locked` (el sub-objeto `indexed`
    congela 4 campos, plan §5), así que el candado se reporta COMO ERROR con
    `details` — p. ej. `{"written_to": …}`: el archivo sí se escribió; lo que
    falló fue el ciclo Δ, reintentable.
    """
    return {
        "error": {
            "code": "ENGINE_LOCKED",
            "message": f"El refresh quedó bloqueado por otro proceso. {GUIDE_RETRY_SECONDS}",
            "details": details,
        }
    }


def no_embedder() -> dict[str, object]:
    """Devuelve `E_NO_EMBEDDER` (D7.3): sin modelo local ni API configurada (modo `none`).

    Segundo `E_*` de la serie, con la solución exacta de
    spec-mcp-server §rag_status en el `fix_hint` (la regla del vault obliga al
    agente a reportarla, no el error crudo). Sin `details`: solo
    `E_MODEL_MISMATCH` lleva el alias legado.
    """
    return {
        "error": {
            "code": "E_NO_EMBEDDER",
            "message": "No hay embedder configurado (modo `none`): no puedo incrustar ni indexar.",
            "fix_hint": FIX_NO_EMBEDDER,
        }
    }


def api_auth(env_name_api_key: str, cause: str | None = None) -> dict[str, object]:
    """`E_API_AUTH` (T6): clave ausente o rechazada al incrustar — nombra la ENV VAR.

    `env_name_api_key` es SOLO el nombre de la variable (config guarda el nombre,
    jamás el valor — spec-embeddings §Security): un valor de clave es
    estructuralmente imposible en este payload (plan §9 riesgo crítico).
    Cubre la ausencia local (chequeo sin red) y el 401/403 de la API; en ese
    último caso `cause="auth"` viaja como `details.cause` aditivo (F1.5).
    """
    payload: dict[str, object] = {
        "code": "E_API_AUTH",
        "message": (
            f"La clave de API declarada en `{env_name_api_key}` falta o fue rechazada "
            "al incrustar la query."
        ),
        "fix_hint": FIX_API_AUTH,
    }
    if cause:
        payload["details"] = {"cause": cause}
    return {"error": payload}


def model_invalid(cause: str | None = None) -> dict[str, object]:
    """`E_MODEL_INVALID` (T6): el modelo no es materializable — dos causas, una guía.

    Descarga fallida o no-es-modelo de embeddings (la causa tipada con el
    detalle vive en el log vía el guard; al cliente va la guía, no el
    traceback). Si el fallo viene del proveedor (404/BadRequest, F1.5),
    `details.cause` nombra la causa; en la vía local no hay `details`.
    """
    payload: dict[str, object] = {
        "code": "E_MODEL_INVALID",
        "message": (
            "El modelo de embeddings no es materializable (descarga fallida "
            "o no es un modelo de embeddings)."
        ),
        "fix_hint": FIX_MODEL_INVALID,
    }
    if cause:
        payload["details"] = {"cause": cause}
    return {"error": payload}


def offline_no_cache() -> dict[str, object]:
    """`E_OFFLINE_NO_CACHE` (T6): modo offline sin el modelo en cache ni config de API.

    Spec-mcp-server §Códigos + spec-embeddings §Matriz de edge cases: la
    instalación offline sin `models/` cacheado falla limpio con esta guía.
    """
    return {
        "error": {
            "code": "E_OFFLINE_NO_CACHE",
            "message": (
                "Modo offline sin el modelo en `.tepochcalli/models/` "
                "(ni config de API disponible)."
            ),
            "fix_hint": FIX_OFFLINE_NO_CACHE,
        }
    }


def provider_latency(
    latency_ms: int,
    threshold_ms: int,
    attempts_ms: tuple[int, ...] = (),
    cause: str = "latency_gate",
) -> dict[str, object]:
    """`E_PROVIDER_LATENCY` (beta.19/beta.20): lentitud o 429 en el gate.

    `cause` ∈ `{latency_gate, rate_limited}` (beta.20) según 3 intentos lentos
    o un 429 del proveedor. Aborta SIN indexar nada; `details` lleva solo la
    causa estable, los ms medidos y los intentos (aditivos `attempts_ms`/
    `attempts`; `latency_ms` es el último intento) — jamás texto del proveedor
    ni la clave.
    """
    if cause == "rate_limited":
        message = (
            f"El proveedor limitó la tasa (429) a los {latency_ms} ms: se aborta sin indexar nada."
        )
    else:
        message = (
            f"La llamada probe del proveedor tardó {latency_ms} ms "
            f"(umbral {threshold_ms} ms): se aborta sin indexar nada."
        )
    return {
        "error": {
            "code": "E_PROVIDER_LATENCY",
            "message": message,
            "fix_hint": FIX_PROVIDER_LATENCY,
            "details": {
                "cause": cause,
                "latency_ms": latency_ms,
                "threshold_ms": threshold_ms,
                "attempts_ms": list(attempts_ms),
                "attempts": len(attempts_ms),
            },
        }
    }


def internal_guard[**P](
    handler: Callable[P, Awaitable[dict[str, object]]],
) -> Callable[P, Awaitable[dict[str, object]]]:
    """Guarda compartida G1: envuelve un handler COMPLETO → fallo ⇒ `INTERNAL` canónico.

    El patrón ÚNICO de los tools del server (aplicado en `search` — fase de
    estado Y arranque de seams— e `index_refresh` desde T3; T4 y T5 lo usan en
    vez de reimplementarlo): captura `Exception` —nunca `BaseException`, para
    que Ctrl-C siga escapando—, manda el traceback al LOG vía
    `logger.exception` (stderr; stdout es solo JSON-RPC) y devuelve
    `errors.internal()`: el cliente recibe JSON parseable con `is_error = true`,
    jamás texto libre ni stack traces (spec-mcp-server §Manejo de errores).

    Única excepción traducida ANTES del `except Exception` genérico:
    `ModelDirError` (`MODEL_DIR` que escapa del vault, frontera B′/ADR-023
    §4.3) ⇒ `VALIDATION_ERROR` canónico, no `INTERNAL` — es la frontera
    compartida, así las CUATRO tools responden el código que exige la spec sin
    duplicar `try/except` en cada handler. Otros `ValueError` NO se tocan:
    siguen siendo `INTERNAL` (un `ValueError` interno no es validación de
    usuario).
    """

    @functools.wraps(handler)
    async def guarded(*args: P.args, **kwargs: P.kwargs) -> dict[str, object]:
        try:
            return await handler(*args, **kwargs)
        except asyncio.CancelledError:
            # Un cliente que abandona no recibe payload: la cancelación sigue
            # su curso (F2.3). `CancelledError` ES `Exception` desde 3.8: sin
            # esta rama, el genérico de abajo la taparía con un `INTERNAL`.
            raise
        except ModelDirError as exc:
            return validation_error(str(exc))
        except Exception:
            logger.exception("internal_guard: fallo inesperado en %s", handler.__qualname__)
            return internal()

    return guarded
