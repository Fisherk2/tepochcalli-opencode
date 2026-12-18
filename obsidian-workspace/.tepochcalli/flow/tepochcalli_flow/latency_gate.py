"""Single-shot latency gate of `index_refresh` (spec-mcp-server §beta.20 amendment).

Only provider `litellm`, after the lock and before the walk. Each attempt is ONE
direct call to `litellm.aembedding` (form 3b, without the `LiteLLMEmbedder` op
of cocoindex: SP3 falsified `num_retries=0`/`max_retries=0` on the op, whose
internal retries swallow the 429 up to the deadline) bounded with
hard `asyncio.wait_for(threshold)` (SP2: cancellation reaches the transport).

* Provider 429 (cause `rate_limited`) ⇒ abort on that attempt with
  `E_PROVIDER_LATENCY` and `details.cause = "rate_limited"`.
* Other classifiable errors (401/404/400/timeout/network) propagate raw:
  the MCP layer keeps its current classification, never latency.
* Only slowness (expiry of `wait_for`, with no provider error) consumes
  the 3 attempts; 3 slow ones ⇒ `E_PROVIDER_LATENCY` with `details.cause =
  "latency_gate"`. Promised bound: sum ≤ 30 s + declared cancellation
  overhead (event-loop + `wait_for` teardown).

Only numbers travel in the exceptions (`latency_ms`/`threshold_ms`/
`attempts_ms`): never provider text or the key.
"""

from __future__ import annotations

import asyncio
import time
from typing import Final

from . import config as flow_config
from . import progress


class EmbeddingApiKeyMissingError(ValueError):
    """`provider = "litellm"` with no key in EITHER of the two sources (T6).

    Detected BEFORE any API call (local check, zero network:
    `EmbeddingConfig.resolve_api_key()`). The message names ONLY the name of the
    variable and the toml field — never a key value (plan §9 critical risk:
    “the litellm traceback leaks the key”; docs/SECURITY.md) — and the
    name also travels in the `env_name_api_key` attribute, which the MCP composition root
    (`server._refresh_once`) translates to `E_API_AUTH` without parsing messages.
    """

    def __init__(self, env_name_api_key: str) -> None:
        """`env_name_api_key` is ONLY the variable name (never a value)."""
        super().__init__(
            f"falta la clave del embedder: ni la variable de entorno {env_name_api_key!r} "
            "ni `api_key` en [embedding] de tepochcalli.toml la definen — "
            "define la clave para provider='litellm'"
        )
        self.env_name_api_key = env_name_api_key


class ProviderLatencyGateError(RuntimeError):
    """The gate aborted before the walk (D-GATE2 beta.19, dual cause beta.20).

    Numbers only (`latency_ms`/`threshold_ms`/`attempts_ms`): never provider
    text or the key. `cause` ∈ `{latency_gate, rate_limited}`. The MCP translates it
    to `E_PROVIDER_LATENCY` with that same `details.cause`.
    """

    def __init__(
        self,
        latency_ms: int,
        threshold_ms: int,
        attempts_ms: tuple[int, ...] = (),
        cause: str = "latency_gate",
    ) -> None:
        """Numbers measured only: never provider text or the key."""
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
"""Slowness attempts (3 slow ⇒ abort); a 429 aborts on the attempt where it emerges."""

_PROVIDER_TIMEOUT_HEADROOM_SECONDS: Final = 1.0
"""Margin of the provider internal timeout over the hard attempt bound.

`wait_for(threshold)` must ALWAYS be the one that decides a slow attempt; if the
provider timeout coincided with the bound, a double-timeout race
could surface an `APITimeoutError` earlier and classify `timeout` instead of
slowness. With 1 s of margin, a provider timeout that still emerges before the
`wait_for` is a classifiable failure that propagates raw (spec beta.20).
"""


async def _single_shot_embed(config: flow_config.Config, timeout_seconds: float) -> None:
    """ONE direct call to `litellm.aembedding` — no cocoindex retries.

    Monkeypatchable seam in tests. Same pattern as `__main__.cmd_embed_probe`
    (key resolution and model normalization shared with the write
    path); `max_retries=0` also disables the OpenAI SDK retries.
    `litellm` is imported lazily here (tests inject `sys.modules["litellm"]`);
    the probe pre-warms it once outside attempt 1's stopwatch.
    """
    api_key = config.embedding.resolve_api_key()
    if api_key is None:
        raise EmbeddingApiKeyMissingError(config.embedding.env_name_api_key)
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


async def _attempt(
    config: flow_config.Config, provider_timeout_seconds: float
) -> BaseException | None:
    """Run a direct call and returns the provider exception, or `None`.

    Captures `Exception` so that `asyncio.wait_for`'s `TimeoutError` is
    only its own (bound expiry) and not a classifiable provider timeout;
    `CancelledError` (BaseException) keeps propagating.
    """
    try:
        await _single_shot_embed(config, provider_timeout_seconds)
    except Exception as exc:  # noqa: BLE001 — re-raised or classified in the probe
        return exc
    return None


def _latency_gate_probe(threshold_ms: int) -> None:
    """Gate beta.20: single-shot per attempt with hard `wait_for(threshold)`.

    `local`/`none` ⇒ zero extra calls, current behavior bit by bit.
    A 429 (cause `rate_limited`) aborts on that attempt; other classifiable
    errors propagate raw with their current classification. Only
    slowness (expiry of `wait_for`) consumes the 3 attempts.

    `wait_for` carries the bare bound (`threshold_ms` bounded to ≥1 ms) and the
    provider timeout additionally carries `_PROVIDER_TIMEOUT_HEADROOM_SECONDS`:
    `wait_for` always decides the slow attempt and a provider timeout that
    emerges earlier is a classifiable failure (`timeout`) that propagates raw. The
    import of `litellm` is pre-warmed ONCE here, outside the stopwatch of the
    first attempt; it stays lazy for `local`/`none`.
    """
    config = flow_config.load_config(flow_config.resolve_vault_root())
    if config.embedding.provider != "litellm":
        return
    # Pre-warms the import of litellm outside attempt 1's timers (the
    # load cost is not added to the probe). `_single_shot_embed` keeps its
    # lazy import for tests that inject `sys.modules["litellm"]`.
    import litellm  # noqa: F401

    # The pin requires a positive timeout; an injected threshold <=0 (test seam)
    # is bounded to 1 ms: every real attempt exceeds it.
    timeout_seconds = max(threshold_ms, 1) / 1000.0
    provider_timeout_seconds = timeout_seconds + _PROVIDER_TIMEOUT_HEADROOM_SECONDS

    async def _run_attempts() -> tuple[bool, tuple[int, ...]]:
        attempts: list[int] = []
        for attempt in range(1, _LATENCY_GATE_MAX_ATTEMPTS + 1):
            started = time.perf_counter()
            try:
                failure = await asyncio.wait_for(
                    _attempt(config, provider_timeout_seconds), timeout=timeout_seconds
                )
            except TimeoutError:
                # Hard bound expiry = slow attempt, never a classified
                # failure: its elapsed is noted and we move to the next one.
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
