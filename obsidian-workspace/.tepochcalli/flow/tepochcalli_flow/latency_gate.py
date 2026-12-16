"""Gate de latencia single-shot de `index_refresh` (spec-mcp-server §Enmienda beta.20).

Solo provider `litellm`, tras el lock y antes del walk. Cada intento es UNA
llamada directa a `litellm.aembedding` (forma 3b, sin la op `LiteLLMEmbedder`
de cocoindex: SP3 falsó `num_retries=0`/`max_retries=0` sobre la op, cuyos
reintentos internos tragan el 429 hasta el deadline) acotada con
`asyncio.wait_for(threshold)` duro (SP2: la cancelación llega al transporte).

* 429 del proveedor (cause `rate_limited`) ⇒ aborto en ese intento con
  `E_PROVIDER_LATENCY` y `details.cause = "rate_limited"`.
* Otros errores clasificables (401/404/400/timeout/red) se propagan crudos:
  la capa MCP conserva su clasificación vigente, nunca latencia.
* Solo la lentitud (vencimiento de `wait_for`, sin error de proveedor) consume
  los 3 intentos; 3 lentos ⇒ `E_PROVIDER_LATENCY` con `details.cause =
  "latency_gate"`. Cota prometida: suma ≤ 30 s + overhead declarado de
  cancelación (event-loop + teardown de `wait_for`).

Solo números viajan en las excepciones (`latency_ms`/`threshold_ms`/
`attempts_ms`): jamás texto del proveedor ni la clave.
"""

from __future__ import annotations

import asyncio
import time
from typing import Final

from . import config as flow_config
from . import progress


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


class ProviderLatencyGateError(RuntimeError):
    """El gate abortó antes del walk (D-GATE2 beta.19, cause dual beta.20).

    Solo números (`latency_ms`/`threshold_ms`/`attempts_ms`): jamás texto del
    proveedor ni la clave. `cause` ∈ `{latency_gate, rate_limited}`. El MCP lo
    traduce a `E_PROVIDER_LATENCY` con ese mismo `details.cause`.
    """

    def __init__(
        self,
        latency_ms: int,
        threshold_ms: int,
        attempts_ms: tuple[int, ...] = (),
        cause: str = "latency_gate",
    ) -> None:
        """Solo números medidos: jamás texto del proveedor ni la clave."""
        if cause == "rate_limited":
            message = (
                f"latency gate: provider rate limited at {latency_ms}ms — aborted before indexing"
            )
        else:
            message = (
                f"latency gate: probe {latency_ms}ms > {threshold_ms}ms — aborted before indexing"
            )
        super().__init__(message)
        self.latency_ms = latency_ms
        self.threshold_ms = threshold_ms
        self.attempts_ms = attempts_ms
        self.cause = cause


_LATENCY_GATE_MAX_ATTEMPTS: Final = 3
"""Intentos de lentitud (3 lentos ⇒ aborto); un 429 aborta en el intento en que emerge."""


async def _single_shot_embed(config: flow_config.Config, timeout_seconds: float) -> None:
    """UNA llamada directa a `litellm.aembedding` — sin reintentos de cocoindex.

    Seam monkeypateable en tests. Mismo patrón que `__main__.cmd_embed_probe`
    (resolución de clave y normalización de modelo compartidas con el write
    path); `max_retries=0` desactiva también los reintentos del SDK OpenAI.
    `litellm` se importa perezoso: solo lo paga quien configura el proveedor.
    """
    api_key = config.embedding.resolve_api_key()
    if api_key is None:
        raise EmbeddingApiKeyMissingError(config.embedding.api_key_env)
    effective_model, op_kwargs = flow_config.litellm_model_and_kwargs(
        config.embedding.model, config.embedding.api_base, config.embedding.api_version
    )
    import litellm

    await litellm.aembedding(
        model=effective_model,
        input="test",
        api_key=api_key,
        timeout=timeout_seconds,
        max_retries=0,
        **op_kwargs,
    )


async def _attempt(config: flow_config.Config, timeout_seconds: float) -> BaseException | None:
    """Corre una llamada directa y devuelve la excepción del proveedor, o `None`.

    Captura `Exception` para que el `TimeoutError` de `asyncio.wait_for` sea
    solo el suyo (vencimiento del bound) y no un timeout clasificable del
    proveedor; `CancelledError` (BaseException) sigue propagándose.
    """
    try:
        await _single_shot_embed(config, timeout_seconds)
    except Exception as exc:  # noqa: BLE001 — se re-lanza o clasifica en el probe
        return exc
    return None


def _latency_gate_probe(threshold_ms: int) -> None:
    """Gate beta.20: single-shot por intento con `wait_for(threshold)` duro.

    `local`/`none` ⇒ cero llamadas extra, comportamiento vigente bit a bit.
    Un 429 (cause `rate_limited`) aborta en ese intento; los demás errores
    clasificables se propagan crudos con su clasificación vigente. Solo la
    lentitud (vencimiento de `wait_for`) consume los 3 intentos.
    """
    config = flow_config.load_config(flow_config.resolve_vault_root())
    if config.embedding.provider != "litellm":
        return
    # El pin exige timeout positivo; un umbral inyectado <=0 (seam de tests)
    # se acota a 1 ms: todo intento real lo supera.
    timeout_seconds = max(threshold_ms, 1) / 1000.0

    async def _run_attempts() -> tuple[bool, tuple[int, ...]]:
        attempts: list[int] = []
        for attempt in range(1, _LATENCY_GATE_MAX_ATTEMPTS + 1):
            started = time.perf_counter()
            try:
                failure = await asyncio.wait_for(
                    _attempt(config, timeout_seconds), timeout=timeout_seconds
                )
            except TimeoutError:
                # Vencimiento del bound duro = intento lento, jamás un fallo
                # clasificado: se anota su elapsed y se sigue al siguiente.
                latency_ms = int((time.perf_counter() - started) * 1000)
                attempts.append(latency_ms)
                progress.refresh_latency_gate_attempt(attempt, latency_ms)
                continue
            latency_ms = int((time.perf_counter() - started) * 1000)
            attempts.append(latency_ms)
            progress.refresh_latency_gate_attempt(attempt, latency_ms)
            if failure is not None:
                if flow_config.provider_cause_token(failure) != "rate_limited":
                    raise failure
                attempts_tuple = tuple(attempts)
                progress.refresh_latency_gate_aborted(latency_ms, threshold_ms, attempts_tuple)
                raise ProviderLatencyGateError(
                    latency_ms, threshold_ms, attempts_tuple, cause="rate_limited"
                ) from None
            if latency_ms <= threshold_ms:
                return True, tuple(attempts)
        return False, tuple(attempts)

    passed, attempts_ms = asyncio.run(_run_attempts())
    if passed:
        return
    progress.refresh_latency_gate_aborted(attempts_ms[-1], threshold_ms, attempts_ms)
    raise ProviderLatencyGateError(attempts_ms[-1], threshold_ms, attempts_ms)
