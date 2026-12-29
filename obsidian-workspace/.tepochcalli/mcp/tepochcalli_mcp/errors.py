"""Error taxonomy of the `tepochcalli-rag` server — canonical payloads (plan §5).

Pure server domain (hexagonal: the dependency points inward): no
`mcp` nor infrastructure — each constructor returns the DICT the handler
serializes into `content[0].text` (spec-mcp-server §Error handling: “never
free text”). Two frozen dialects:

* **Legacy** `{error:{code,message,details}}` — `VALIDATION_ERROR`,
  `INDEX_EMPTY`, `INTERNAL`, and since T5 `ENGINE_LOCKED` and
  `SOURCE_UNREACHABLE` with this same shape.
* **`E_*`** `{error:{code,message,fix_hint}}` (D7.3/ADR-007) —
  `E_MODEL_MISMATCH` additionally carries `details.legacy_code = "INDEX_STALE_MODEL"`,
  the inherited alias that travels in the payload (spec-mcp-server §Structured
  error codes); since T6 the dialect is **5/5**: `E_NO_EMBEDDER` (T3),
  `E_MODEL_MISMATCH` (T2) and `E_API_AUTH` + `E_MODEL_INVALID` +
  `E_OFFLINE_NO_CACHE` (T6, with `FIX_*` single-homed like the first two);
  beta.26 adds `E_INSUFFICIENT_VRAM` (spec-model-lifecycle §Error code).

Key order is part of the contract (Hyrum, ADR-005): constructors fix it
and contract tests pin it. The traceback of an unexpected failure
lives in the server LOG (stderr), never in the payload to the client —
`internal_guard` guarantees it (G1).
"""

from __future__ import annotations

import asyncio
import functools
import logging
from collections.abc import Awaitable, Callable
from typing import Final

from tepochcalli_flow.config import VRAM_CAUSES, ModelDirError

from tepochcalli_mcp.paths import redact_uri

logger = logging.getLogger(__name__)

INDEX_STALE_MODEL_ALIAS: Final = "INDEX_STALE_MODEL"
"""Legacy alias of `E_MODEL_MISMATCH`, travels in `details.legacy_code` (spec §Codes)."""

FIX_NO_EMBEDDER: Final = "Run `uvx tepochcalli config embedder` and then `index_refresh()`"
"""Exact solution of spec §rag_status for `E_NO_EMBEDDER` — single source of truth.

Used by the `errors.no_embedder()` payload AND by `health.fix_hint` of the
`rag_status` tool (T4): `fix_hint` texts are written ONCE (D7.3 obliges
the agent to report this text, not a raw error).
"""

FIX_MODEL_MISMATCH: Final = (
    "Run `index_refresh()` to rebuild with the configured model. "
    "If it fails, check `.tepochcalli/logs/tepochcalli-rag.log`, fix "
    "materialization/device via `uvx tepochcalli config embedder`, then retry."
)
"""Solution of `E_MODEL_MISMATCH` (beta.23): the primary remedy is the MCP tool.

The current contract (2026-12-07 amendment) declares the index stale until
`index_refresh`; no `fix_hint` can order a bare CLI impossible after
installing via `uvx`.

Same duality as `FIX_NO_EMBEDDER`: error payload AND `health.fix_hint` of
`rag_status` (T4) — a single text for both surfaces.
"""

FIX_API_AUTH: Final = (
    "Run `uvx tepochcalli config embedder` and re-enter the key; the key is never logged"
)
"""LITERAL text of spec-mcp-server §Codes for `E_API_AUTH` (T6) — single source."""

FIX_MODEL_INVALID: Final = (
    "Check `[embedding].model` and materialize the snapshot with "
    "`uvx tepochcalli config embedder`; if the index was built with another model, "
    "run `index_refresh()` to rebuild it."
)
"""Guide of `E_MODEL_INVALID` (T6).

Spec §Codes gives the MEANING (“not an embedding model / corrupted models/”)
but no literal `fix_hint` text for this code: this guide composes it
actionable and direct; T8 fixes it in the contract tests.
"""

FIX_OFFLINE_NO_CACHE: Final = (
    "No network: I cannot download the model — drop offline mode or preload "
    "`.tepochcalli/models/` with `uvx tepochcalli config embedder`."
)
"""Guide of `E_OFFLINE_NO_CACHE` (T6) — derived from spec-embeddings §Edge-case matrix.

“`--offline` with no cached `models/` ⇒ remove `--offline` or `uvx tepochcalli
config embedder`” — the matrix gives the action; this text makes it reportable.
"""


FIX_PROVIDER_LATENCY: Final = (
    "Retry later or change provider/model in Change Embedder (`uvx tepochcalli config embedder`)."
)
"""Guide of `E_PROVIDER_LATENCY` (D-GATE beta.18, spec §beta.18 amendment) — single source."""

FIX_INSUFFICIENT_VRAM: Final = (
    "Free GPU memory (close other GPU applications), choose a smaller embedding "
    'model, or set device = "cpu" in .tepochcalli/tepochcalli.toml.'
)
"""VERBATIM `fix_hint` of `E_INSUFFICIENT_VRAM` (spec-model-lifecycle §Error code)."""

FIX_INSUFFICIENT_VRAM_SHORT: Final = "device=cpu"
"""Short `health.fix_hint` of the recorded-cause branch in `rag_status` (S1 rework).

The verbatim hint above, on the diagnostic-max payload (3 problems + 3
unknown env) plus `health.cause`, measured 281 tokens — over the ADR-030
<250 ceiling. This short form keeps the worst case under budget while still
naming the remedy in compact TOML shorthand (CPU device for
`device_unavailable`; CPU fallback for `out_of_memory`): 'Set device =
"cpu".' measured 252 and the spaced bare assignment 251, so only the
compact form fits. The `index_refresh` wire (`E_INSUFFICIENT_VRAM`) keeps the
verbatim hint above; only the `rag_status` health branch uses this one.
"""


def validation_error(message: str, details: object = None) -> dict[str, object]:
    """Legacy `VALIDATION_ERROR` — invalid arguments at the MCP edge (plan §5)."""
    return {"error": {"code": "VALIDATION_ERROR", "message": message, "details": details}}


def extraction_limit(limit_kind: str, limit_chars: int) -> dict[str, object]:
    """Return the honest `VALIDATION_ERROR` for an exceeded extraction limit, with kind/value.

    The document exists and is of the requested type, but exceeds an
    `[extraction]` quota — it is not “corrupt” nor “unreachable”: the action is to split
    the document or raise the quota in `tepochcalli.toml`. No new code (D39).
    """
    unit = "bytes" if limit_kind == "pdf_input_bytes" else "chars"
    return validation_error(
        f"The document exceeds the extraction processing limit "
        f"({limit_kind}: {limit_chars} {unit}); split it or adjust "
        f"`[extraction]` in tepochcalli.toml and retry.",
        {"limit_kind": limit_kind, "limit_chars": limit_chars},
    )


def extraction_limit_from(exc: BaseException) -> dict[str, object] | None:
    """Limit payload if `exc` carries it typed (`limit_kind`/`limit_chars`), else `None`.

    Shared by the converter tail and `add_source`: the type may be that
    of in-process `convert` or the child's reconstructed `ConvertWorkerError` —
    in both cases the attributes are the same and closed.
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
    """Legacy `INDEX_EMPTY` — nonexistent `chunks` table; the guide is `index_refresh()`."""
    return {
        "error": {
            "code": "INDEX_EMPTY",
            "message": "The index does not exist; run index_refresh().",
            "details": None,
        }
    }


def model_mismatch(index_models: set[str], expected: str) -> dict[str, object]:
    """`E_MODEL_MISMATCH` (D7.3) with the legacy alias in `details.legacy_code`.

    `index_models` is the set of `model` of the rows: it is NAMED, without crossing
    dims (spec-mcp-server §E_MODEL_MISMATCH: `search` refuses to cross dims).
    """
    listed = ", ".join(sorted(index_models))
    return {
        "error": {
            "code": "E_MODEL_MISMATCH",
            "message": (
                f"The index was built with [{listed}] and the current config uses "
                f"{expected!r}; dimensions from different models are not crossed."
            ),
            "fix_hint": FIX_MODEL_MISMATCH,
            "details": {"legacy_code": INDEX_STALE_MODEL_ALIAS},
        }
    }


def internal(cause: str | None = None) -> dict[str, object]:
    """Return the legacy `INTERNAL` payload: unexpected failure; the detail lives in the log.

    `cause` (F1.5): short token of the provider cause (`rate_limited` /
    `timeout` / `network`) when the failure comes classified from the API — it travels
    as additive `details.cause`; with no cause, the historical shape (`details: None`).
    """
    return {
        "error": {
            "code": "INTERNAL",
            "message": "Internal server error; check the process local log (stderr).",
            "details": {"cause": cause} if cause else None,
        }
    }


GUIDE_MANUAL_SAVE: Final = (
    "Save it manually in a root declared in `INDEXER_DIR` (e.g. 00-resources/) "
    "and run `index_refresh`."
)
"""Guide of `SOURCE_UNREACHABLE` step 3 for the fallback (ADR-010: only what is indexed is
declared in `INDEXER_DIR` — saving outside ⇒ silently indexing 0)."""

GUIDE_OCR: Final = (
    "No OCR: the document has no text layer; save it as `.md` by hand or "
    "run it through OCR and retry the conversion."
)
"""Guide of `SOURCE_UNREACHABLE` when the cause is a scan (T7, OM-11/D39).

The converter passes it via `guide=` without changing the payload shape: the user is told
and offered the manual path, never an empty conversion.
"""

GUIDE_RETRY_SECONDS: Final = "Retry in seconds or run `index_refresh` afterwards."
"""Guide of spec-mcp-server §Error handling for `ENGINE_LOCKED` (“retry in seconds”)."""

GUIDE_CONVERT_TIMEOUT: Final = (
    "The conversion was cancelled after exhausting the 1 h bound and nothing is left "
    "running; split the document into parts or retry it with a smaller source."
)
"""Guide of `SOURCE_UNREACHABLE` for the conversion bound (F2.3 beta.17).

The worker was already terminated before answering: there is no orphan parse after
the response; the visible cost is having occupied the server until the bound."""


def source_unreachable(
    uri: str, cause: str | None = None, *, guide: str | None = None
) -> dict[str, object]:
    """Legacy `SOURCE_UNREACHABLE` (T5): fetch/convert failed; the guide is the literal of the spec.

    `cause` is ONLY the name of the exception type (never the traceback nor
    arbitrary text): actionable for the agent and safe for the client —
    the full traceback lives in the server stderr log.

    `guide` replaces the default guide with the one matching the cause
    (e.g. `GUIDE_OCR`): the payload shape does not change (T7 AC (g)).

    Phase 2 review (axis 4): the URI enters REDACTED (`paths.redact_uri`) — the
    payload is the failure observability surface and never echoes
    credentials (userinfo/secret query).
    """
    return {
        "error": {
            "code": "SOURCE_UNREACHABLE",
            "message": (
                f"Could not convert {redact_uri(uri)} to Markdown. {guide or GUIDE_MANUAL_SAVE}"
            ),
            "details": {"cause": cause} if cause else None,
        }
    }


def engine_locked(details: object = None) -> dict[str, object]:
    """Legacy `ENGINE_LOCKED` (T5): the refresh stayed blocked by another process in `add_source`.

    The `add_source` shape has no `locked` field (the `indexed` sub-object
    freezes 4 fields, plan §5), so the lock is reported AS AN ERROR with
    `details` — e.g. `{"written_to": …}`: the file was written; what
    failed was the Δ cycle, retryable.
    """
    return {
        "error": {
            "code": "ENGINE_LOCKED",
            "message": f"The refresh was blocked by another process. {GUIDE_RETRY_SECONDS}",
            "details": details,
        }
    }


def no_embedder() -> dict[str, object]:
    """Return `E_NO_EMBEDDER` (D7.3): no local model nor configured API (mode `none`).

    Second `E_*` of the series, with the exact solution of
    spec-mcp-server §rag_status in the `fix_hint` (the vault rule obliges the
    agent to report it, not the raw error). No `details`: only
    `E_MODEL_MISMATCH` carries the legacy alias.
    """
    return {
        "error": {
            "code": "E_NO_EMBEDDER",
            "message": "No embedder configured (mode `none`): I cannot embed or index.",
            "fix_hint": FIX_NO_EMBEDDER,
        }
    }


def api_auth(env_name_api_key: str, cause: str | None = None) -> dict[str, object]:
    """`E_API_AUTH` (T6): key missing or rejected when embedding — it names the ENV VAR.

    `env_name_api_key` is ONLY the variable name (config stores the name,
    never the value — spec-embeddings §Security): a key value is
    structurally impossible in this payload (plan §9 critical risk).
    Covers local absence (no-network check) and API 401/403; in that
    latter case `cause="auth"` travels as additive `details.cause` (F1.5).
    """
    payload: dict[str, object] = {
        "code": "E_API_AUTH",
        "message": (
            f"The API key declared in `{env_name_api_key}` is missing or was rejected "
            "when embedding the query."
        ),
        "fix_hint": FIX_API_AUTH,
    }
    if cause:
        payload["details"] = {"cause": cause}
    return {"error": payload}


def model_invalid(cause: str | None = None) -> dict[str, object]:
    """`E_MODEL_INVALID` (T6): the model is not materializable — two causes, one guide.

    Failed download or not-an-embedding-model (the typed cause with the
    detail lives in the log via the guard; the client gets the guide, not the
    traceback). If the failure comes from the provider (404/BadRequest, F1.5),
    `details.cause` names the cause; on the local path there is no `details`.
    """
    payload: dict[str, object] = {
        "code": "E_MODEL_INVALID",
        "message": (
            "The embedding model is not materializable (failed download or not an embedding model)."
        ),
        "fix_hint": FIX_MODEL_INVALID,
    }
    if cause:
        payload["details"] = {"cause": cause}
    return {"error": payload}


def offline_no_cache() -> dict[str, object]:
    """`E_OFFLINE_NO_CACHE` (T6): offline mode with no cached model nor API config.

    Spec-mcp-server §Codes + spec-embeddings §Edge-case matrix: the
    offline installation with no cached `models/` fails clean with this guide.
    """
    return {
        "error": {
            "code": "E_OFFLINE_NO_CACHE",
            "message": (
                "Offline mode with no model in `.tepochcalli/models/` "
                "(and no API config available)."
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
    """`E_PROVIDER_LATENCY` (beta.19/beta.20): slowness or 429 at the gate.

    `cause` ∈ `{latency_gate, rate_limited}` (beta.20) per 3 slow attempts
    or a provider 429. It aborts WITHOUT indexing anything; `details` carries only the
    stable cause, the measured ms and the attempts (additive `attempts_ms`/
    `attempts`; `latency_ms` is the last attempt) — never provider text
    nor the key.
    """
    if cause == "rate_limited":
        message = (
            f"The provider rate-limited (429) at {latency_ms} ms: aborting without "
            "indexing anything."
        )
    else:
        message = (
            f"The provider probe call took {latency_ms} ms "
            f"(threshold {threshold_ms} ms): aborting without indexing anything."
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


def insufficient_vram(cause: str, free_mib: int, required_mib: int) -> dict[str, object]:
    """`E_INSUFFICIENT_VRAM` (beta.26): the VRAM preflight refused the local model load.

    `cause` ∈ `{out_of_memory, device_unavailable}` (closed set,
    spec-model-lifecycle §Error code); anything else is a programmer error
    (`ValueError`) — the parsers/seams never produce an unknown cause, and
    numbers are never fabricated. Key order is contractual (Hyrum).
    """
    if cause not in VRAM_CAUSES:
        raise ValueError(f"unknown E_INSUFFICIENT_VRAM cause: {cause!r}")
    return {
        "error": {
            "code": "E_INSUFFICIENT_VRAM",
            "message": "Insufficient GPU memory to load the configured embedding model.",
            "fix_hint": FIX_INSUFFICIENT_VRAM,
            "details": {
                "cause": cause,
                "free_mib": free_mib,
                "required_mib": required_mib,
            },
        }
    }


def internal_guard[**P](
    handler: Callable[P, Awaitable[dict[str, object]]],
) -> Callable[P, Awaitable[dict[str, object]]]:
    """Shared G1 guard: wraps a COMPLETE handler → failure ⇒ canonical `INTERNAL`.

    The SINGLE pattern of the server tools (applied in `search` — state phase
    AND seam startup— and `index_refresh` since T3; T4 and T5 use it instead
    of reimplementing it): captures `Exception` —never `BaseException`, so
    that Ctrl-C keeps escaping—, sends the traceback to the LOG via
    `logger.exception` (stderr; stdout is JSON-RPC only) and returns
    `errors.internal()`: the client receives parseable JSON with `is_error = true`,
    never free text nor stack traces (spec-mcp-server §Error handling).

    Single exception translated BEFORE the generic `except Exception`:
    `ModelDirError` (`MODEL_DIR` escaping the vault, B′ boundary/ADR-023
    §4.3) ⇒ canonical `VALIDATION_ERROR`, not `INTERNAL` — it is the
    shared boundary, so the FOUR tools answer the code the spec demands without
    duplicating `try/except` in each handler. Other `ValueError`s are NOT touched:
    they remain `INTERNAL` (an internal `ValueError` is not user
    validation).
    """

    @functools.wraps(handler)
    async def guarded(*args: P.args, **kwargs: P.kwargs) -> dict[str, object]:
        try:
            return await handler(*args, **kwargs)
        except asyncio.CancelledError:
            # A client that abandons receives no payload: cancellation follows
            # its course (F2.3). `CancelledError` IS `Exception` since 3.8: without
            # this branch, the generic below would cover it with an `INTERNAL`.
            raise
        except ModelDirError as exc:
            return validation_error(str(exc))
        except Exception:
            logger.exception("internal_guard: unexpected failure in %s", handler.__qualname__)
            return internal()

    return guarded
