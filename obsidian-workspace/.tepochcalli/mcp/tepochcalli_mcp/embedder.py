"""Embedder facts and injectable READ strategy — `E_*` dialect (T6/D59).

This module **does not import `cocoindex`, `litellm` nor `sentence_transformers`**
(provider factories are injected from the `backend.py` adapter, as
doubles/op objects: `cocoindex.ops.sentence_transformers.SentenceTransformerEmbedder`
in `local` and a direct single-shot `litellm.aembedding` op in `api` — form
3b, spec-mcp-server §beta.20 amendment). The write path keeps the cocoindex
op (`LiteLLMEmbedder`); the API read is the conscious exception to
D59. The `tepochcalli_mcp` package does not import the engine in domain nor handlers.

**A single model reference:** both paths resolve
`config.embedding_model_path` = `<vault>/.tepochcalli/models/<slug>@<sha>/`.
The write path materializes it (`tepochcalli_flow.model_store.ensure_local_model`);
the read path **requires** it with `require_local_model` and NEVER downloads: if missing,
`EmbedderModelError` → `E_MODEL_INVALID` with the reconfiguration guide.

**Domain exceptions** (the ones handlers translate to the `E_*` dialect):

* `EmbedderAuthError` → `E_API_AUTH`: ABSENT key (local check, no network)
  or rejected (401/403). Transports ONLY the `env_name_api_key` name.
* `EmbedderOfflineError` → `E_OFFLINE_NO_CACHE`: local load failing WITH
  offline mode (`HF_HUB_OFFLINE`/`TRANSFORMERS_OFFLINE`).
* `EmbedderModelError` → `E_MODEL_INVALID`: absent snapshot, failing local load
  without offline (corrupt/non-embedding model) or provider
  404/BadRequest (additive `details.cause`, F1.5).
* `EmbedderMismatchError` → `E_MODEL_MISMATCH`: the rebuild after a swap
  failed and both the index model and the configured one are named.
* `EmbedderInsufficientVramError` → `E_INSUFFICIENT_VRAM` (beta.26): the
  VRAM preflight refused the local model; carries `cause`/`free_mib`/
  `required_mib` numbers only.
* `EmbedderUnavailableError` → `E_NO_EMBEDDER`: cut requested with config
  `none` (defense behind the `embedder_available` seam).
* `EmbedderApiError` → `INTERNAL` with `details.cause`: rate limit/timeout/network
  — with the key SCRUBBED (`str.replace(value, "***")`) and raised `from None`.

**Key security:** env > file precedence lives in
`EmbeddingConfig.resolve_api_key` (shared with the flow); here it is only
consumed to pass it to the op and for the scrub. It is never concatenated into messages.
"""

from __future__ import annotations

import asyncio
import logging
import os
import threading
from collections.abc import Callable, Coroutine, Iterable
from pathlib import Path
from typing import Any, Final, Literal, NoReturn, Protocol, cast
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
"""D7.3/ADR-007 vocabulary of `rag_status.embedder.mode` (spec §rag_status)."""

_OFFLINE_ENV_VARS = ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE")
"""Offline-mode flags of the HF/transformers chain (spec §`--offline`, D7/ADR-007)."""


# --- domain exceptions: handlers translate them to the E_* dialect -------------------


class EmbedderAuthError(RuntimeError):
    """Missing or rejected key (401/403) — transports ONLY the env var name.

    Inherits from `RuntimeError` —NEVER from `ValueError`—: in handlers the
    validation `ValueError` is caught first and `VALIDATION_ERROR`
    would be answered instead of the `E_API_AUTH` dialect (lesson of T6's first
    GREEN: `except` order matters as much as the classes).
    """

    def __init__(self, env_name_api_key: str, cause: str | None = None) -> None:
        """`env_name_api_key` is the variable name (never a key value).

        `cause` is the short provider-cause token (F1.5, e.g. `"auth"`
        on a real 401/403); `None` in the local no-key check. It travels to the
        additive `details.cause` of the payload, never the provider message.
        """
        super().__init__(env_name_api_key)
        self.env_name_api_key = env_name_api_key
        self.cause = cause


class EmbedderOfflineError(RuntimeError):
    """Local load failed WITH offline mode and no cache — `E_OFFLINE_NO_CACHE`."""


class EmbedderModelError(RuntimeError):
    """Absent snapshot, failed local load or provider 404/BadRequest — `E_MODEL_INVALID`.

    `cause` (F1.5): short provider-cause token (`"not_found"` /
    `"bad_request"`) when the failure comes from the API; `None` on the local path.
    """

    def __init__(self, message: str, cause: str | None = None) -> None:
        """`message` scrubbed by the caller; `cause` stable token only or `None`."""
        super().__init__(message)
        self.cause = cause


class EmbedderLatencyError(RuntimeError):
    """Gate aborted (D-GATE2 beta.19, dual cause beta.20) — `E_PROVIDER_LATENCY`.

    Numbers only (`latency_ms`/`threshold_ms`/`attempts_ms`), never provider
    text. `cause` ∈ `{latency_gate, rate_limited}` travels to `details.cause`.
    `RuntimeError` (never `ValueError`): same lesson as `EmbedderAuthError`.
    """

    def __init__(
        self,
        latency_ms: int,
        threshold_ms: int,
        attempts_ms: tuple[int, ...] = (),
        cause: str = "latency_gate",
    ) -> None:
        """Measured numbers only: never provider text nor the key."""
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
    """Failed rebuild on mismatch (beta.23) — `E_MODEL_MISMATCH`.

    The index belongs to ANOTHER model and the fresh rebuild subprocess could not
    complete (absent snapshot, incompatible device, dims): the
    seam carries BOTH names (`index_models`/`expected_model`) and the handler
    builds `errors.model_mismatch(...)` — never bare `INTERNAL` for
    a swap the user can close with `uvx tepochcalli config
    embedder`. `RuntimeError` (never `ValueError`): same lesson as
    `EmbedderAuthError`.
    """

    def __init__(self, index_models: set[str], expected_model: str) -> None:
        """Model names only: never subprocess text nor the key."""
        super().__init__(f"index models {sorted(index_models)} != configured {expected_model!r}")
        self.index_models = set(index_models)
        self.expected_model = expected_model


class EmbedderInsufficientVramError(RuntimeError):
    """VRAM preflight refused the local model (beta.26) — `E_INSUFFICIENT_VRAM`.

    Carries ONLY the closed `cause` and the MiB numbers — never child/provider
    text. `RuntimeError` (never `ValueError`): same lesson as `EmbedderAuthError`.
    """

    def __init__(self, cause: str, free_mib: int, required_mib: int) -> None:
        """Carry only the closed cause and the measured numbers: never text nor the key."""
        super().__init__(
            f"E_INSUFFICIENT_VRAM cause={cause} free_mib={free_mib} required_mib={required_mib}"
        )
        self.cause = cause
        self.free_mib = free_mib
        self.required_mib = required_mib

    @classmethod
    def device_unavailable(cls) -> EmbedderInsufficientVramError:
        """Unusable `cuda*` device: the flow preflight's `device_unavailable` shape.

        `free_mib=0` mirrors `vram.py`; `required_mib=0` (that guard estimates no weights).
        """
        return cls("device_unavailable", 0, 0)


class EmbedderUnavailableError(RuntimeError):
    """Cut requested with config `none` — `E_NO_EMBEDDER` (defense behind the R1 seam)."""


class EmbedderApiError(RuntimeError):
    """Provider failure (429/timeout/network or other) — `INTERNAL` with cause (F1.5).

    The message arrives already scrubbed from `api_cut` and is raised `from None`;
    `cause` is the stable token (`"rate_limited"`/`"timeout"`/`"network"`) or `None`.
    """

    def __init__(self, message: str, cause: str | None = None) -> None:
        """`message` scrubbed by the caller; `cause` stable token only or `None`."""
        super().__init__(message)
        self.cause = cause


class AsyncEmbedder(Protocol):
    """Minimal surface of the read op this module consumes (D59 / 3b)."""

    async def embed(self, text: str) -> object:
        """Vector of the text (the op returns an `NDArray` or list; here it is only iterated)."""
        ...


type LocalOpFactory = Callable[[Path, str], AsyncEmbedder]
"""`(stable_path, device) -> op` — the adapter injects `SentenceTransformerEmbedder`."""

type ApiOpFactory = Callable[[str, str, dict[str, str]], AsyncEmbedder]
"""`(effective_model, api_key, kwargs) -> op` — the adapter injects the direct 3b op.

The effective model and kwargs come from `litellm_model_and_kwargs` (flow):
this factory only builds the op, it never normalizes endpoints (F1.2).
"""


def _offline_mode() -> bool:
    """Offline mode declared by the environment? (the two HF-chain flags)."""
    return any(os.environ.get(name) for name in _OFFLINE_ENV_VARS)


def mode(config: Config) -> EmbedderMode:
    """Rich D7.3 fact: the embedder `mode` for `config` — `is_available` derives from here.

    Mapping (spec §rag_status): `provider = "litellm"` ⇒ `"api"`;
    `"local"` ⇒ `"local"`; `"none"` ⇒ `"none"`.
    """
    provider = config.embedding.provider
    if provider == "litellm":
        return "api"
    if provider == "none":
        return "none"
    return "local"


def api_base_host(config: Config) -> str | None:
    """Only the host of the configured `api_base` (F4.3): no scheme/port/path/query.

    `None` with no base or no parseable host — `rag_status` omits the field;
    it is never a new error (hard validation lives in the loader, S3).
    """
    raw = config.embedding.api_base
    if not raw:
        return None
    return urlparse(raw).hostname or None


def is_available(config: Config) -> bool:
    """Indicate whether `config` has a usable embedder — `E_NO_EMBEDDER` seam.

    Derived from `mode(config)`: `none` ⇒ False; `local`/`api` ⇒ True. Since
    D15 the loader accepts `none`, so this seam decides over REAL
    configs — `search` and `index_refresh` answer `E_NO_EMBEDDER` before
    touching the index (D7.3 precedence).
    """
    return mode(config) != "none"


def require_local_model(config: Config) -> Path:
    """Stable path required by the read path; invalid ⇒ `E_MODEL_INVALID` (zero network).

    It neither materializes nor imports torch: it validates the snapshot `<models>/<slug>@<sha>/`
    (manifest + weights, and the revision if the snapshot declares it) — the same one
    the write path writes. The message says what is missing and includes the
    `uvx tepochcalli config embedder` guide the agent reports.
    """
    path = config.embedding_model_path
    defect = snapshot_defect(path, config.embedding.revision)
    if defect is not None:
        raise EmbedderModelError(
            f"invalid local snapshot at {path}: {defect}; run `uvx tepochcalli config embedder`"
        )
    return path


def build_read_cut(
    config: Config,
    *,
    local_op_factory: LocalOpFactory,
    api_op_factory: ApiOpFactory,
) -> Callable[[str], list[float]]:
    """Text→vector cut of the read path with ops injected from the root (D59).

    `local`: requires the snapshot and builds the op with the **stable path**.
    `api`: resolves the key BEFORE calling the factory (with no key the
    provider is untouched); keeps the house `E_API_AUTH`/scrub mapping.
    `none`: defensive typed error (the `is_available` seam already answered before).
    """
    provider_mode = mode(config)
    if provider_mode == "none":
        raise EmbedderUnavailableError("provider='none' (D15): no embedding cut to build")
    if provider_mode == "api":
        env_name_api_key = config.embedding.env_name_api_key
        api_key = config.embedding.resolve_api_key()
        if api_key is None:
            raise EmbedderAuthError(env_name_api_key)
        # SINGLE write/read construction (F1.2): same helper as `app.py`.
        effective_model, op_kwargs = litellm_model_and_kwargs(
            config.embedding.model, config.embedding.api_base, config.embedding.api_version
        )
        op = api_op_factory(effective_model, api_key, op_kwargs)
        return api_cut(op, api_key=api_key, env_name_api_key=env_name_api_key)
    path = require_local_model(config)
    return local_cut(local_op_factory(path, config.embedding.device))


# --- serialized runner of the read path (F2.2 + bound I3): one loop, one flight, timeout ---

EMBED_TIMEOUT: Final = EMBED_TIMEOUT_SECONDS
"""Bound per embed call in the caller (I3): 120 s shared with the probe.

Injectable in tests (`monkeypatch.setattr(embedder, "EMBED_TIMEOUT", …)`): it is
read as a module global on each call. On expiry, the typed caller
receives `TimeoutError` (the cuts translate it as today) BUT the in-flight
coroutine keeps holding the loop lock until it finishes — nothing overlaps.
"""

_embed_loop: asyncio.AbstractEventLoop | None = None
"""Persistent loop of the dedicated thread; `None` until the first embed (lazy)."""

_embed_loop_lock = threading.Lock()
"""Creation of the dedicated loop, once only (double check with `_embed_loop`)."""

_embed_async_lock: asyncio.Lock | None = None
"""Inference lock INSIDE the loop (created by its thread before `run_forever`).

Its ownership lives in the loop: a call expiring by timeout stops
waiting, but its coroutine keeps the lock until it finishes — the next
embed queues in the loop without ever overlapping (max 1 in flight).
"""


def _loop_main(loop: asyncio.AbstractEventLoop) -> None:
    """Loop thread: creates the inference lock already inside the loop and always serves."""
    global _embed_async_lock
    _embed_async_lock = asyncio.Lock()
    loop.run_forever()


def _dedicated_loop() -> asyncio.AbstractEventLoop:
    """Loop of the daemon thread `tepochcalli-read-embed`, created once under lock.

    If creation fails, the exception propagates: never swallowed (without a loop there is no
    possible read embed, and the caller must see the real failure).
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
    """Run the embed under the loop lock: one flight at a time, load included (F2.2)."""
    lock = _embed_async_lock
    assert lock is not None  # created in the loop thread before run_forever
    async with lock:
        return await make_coro()


def _run_serialized[ResultT](make_coro: Callable[[], Coroutine[Any, Any, ResultT]]) -> ResultT:
    """Send the embed to the dedicated loop (shield) and waits with bound `EMBED_TIMEOUT`.

    I3: the timeout only releases the CALLER (typed `TimeoutError`, which the cuts
    already translate: api ⇒ cause `timeout`; local ⇒ its retry/classification);
    the in-flight coroutine keeps the loop lock until it finishes and the
    next call queues behind it without overlapping.
    """

    async def _supervised() -> ResultT:
        return await asyncio.shield(_run_embedded(make_coro))

    future = asyncio.run_coroutine_threadsafe(_supervised(), _dedicated_loop())
    return future.result(timeout=EMBED_TIMEOUT)


def local_cut(op: AsyncEmbedder) -> Callable[[str], list[float]]:
    """Run the local op and classifies its failures (offline vs invalid) — D7 flag."""

    def cut(text: str) -> list[float]:
        try:
            # Serialized runner on the dedicated loop (F2.2): this callable is
            # sync by port contract and the reader invokes it via a thread.
            return _to_floats(_run_serialized(lambda: op.embed(text)))
        except Exception as exc:  # noqa: BLE001 — boundary: EVERYTHING is classified
            # A FIRST-load failure may be transient (cold-build race,
            # beta.14): it is retried ONCE and the detail
            # is never silently discarded — it stays in the server log.
            detail = f"{type(exc).__name__}: {exc}"
            logger.warning("local embed failed (first attempt, retrying once): %s", detail)
            try:
                return _to_floats(_run_serialized(lambda: op.embed(text)))
            except Exception as exc2:  # noqa: BLE001 — boundary: EVERYTHING is classified
                detail = f"{type(exc2).__name__}: {exc2}"
                logger.warning("local embed failed after retry: %s", detail)
                if _offline_mode():
                    raise EmbedderOfflineError(detail) from None
                if _provider_cause(exc2) == "device_unavailable":
                    raise EmbedderInsufficientVramError.device_unavailable() from None
                raise EmbedderModelError(detail) from None

    return cut


def raise_for_provider_cause(cause: str | None, *, env_name_api_key: str, detail: str) -> NoReturn:
    """Raise the domain exception for a classified provider cause (single mapping)."""
    if cause == "auth":
        raise EmbedderAuthError(env_name_api_key, cause="auth") from None
    cls = EmbedderModelError if cause in ("not_found", "bad_request") else EmbedderApiError
    raise cls(detail, cause=cause) from None


def api_cut(
    op: AsyncEmbedder,
    *,
    api_key: str,
    env_name_api_key: str,
) -> Callable[[str], list[float]]:
    """Run the API op and classifies provider failures (F1.5, no new codes).

    401/403 ⇒ `EmbedderAuthError`; 404/BadRequest ⇒ `EmbedderModelError`;
    429/timeout/network ⇒ `EmbedderApiError` (`details.cause`), scrubbed and `from None`.
    """

    def cut(text: str) -> list[float]:
        try:
            return _to_floats(_run_serialized(lambda: op.embed(text)))
        except EmbedderAuthError:
            raise
        except Exception as exc:  # noqa: BLE001 — boundary: EVERYTHING is translated before raising
            if _is_auth_error(exc):
                raise EmbedderAuthError(env_name_api_key, cause="auth") from None
            raise_for_provider_cause(
                _provider_cause(exc),
                env_name_api_key=env_name_api_key,
                detail=_scrub(str(exc), api_key),
            )

    return cut


def _to_floats(vector: object) -> list[float]:
    """Normalize the op's `NDArray` to `list[float]` (port contract)."""
    return [float(value) for value in cast(Iterable[float], vector)]


def _is_auth_error(exc: BaseException) -> bool:
    """401/403 by status or by class name (cocoindex source pattern)."""
    if getattr(exc, "status_code", None) in (401, 403):
        return True
    return type(exc).__name__ in {"AuthenticationError", "PermissionDeniedError"}


def _provider_cause(exc: BaseException) -> str | None:
    """Return the provider cause token (F1.5) via the flow's SINGLE table (corrector).

    `flow.config.provider_cause_token` is the only status→token table; here
    it is only delegated to (the `network`/`None` fallback is decided by each side: the probe
    falls to `network`, the cuts to `INTERNAL` with no cause).
    """
    return provider_cause_token(exc)


def _scrub(message: str, secret: str) -> str:
    """Remove the key value from any third-party text (plan §9)."""
    return message.replace(secret, "***")
