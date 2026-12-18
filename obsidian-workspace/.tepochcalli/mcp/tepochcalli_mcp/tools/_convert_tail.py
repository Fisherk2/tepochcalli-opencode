"""Shared tail of the converter handlers (T9/T10, ADR-009).

`convert_document` and `convert_base64` ended byte-for-byte the same: typed
conversion failures (`VALIDATION_ERROR` with the catalog, `SOURCE_UNREACHABLE`
for anything else), empty markdown ⇒ `GUIDE_OCR` without writing partials,
`writer.write_atomic` ⇒ `VaultPathError` ⇒ `VALIDATION_ERROR`, and the 5-key
summary of `summary.py`. It lives HERE once — the ADR-009 precedence is
edited in a single place; the ONLY real difference between the two handlers is the
conversion seam, which arrives as a callable.

`tools/` NEVER imports `convert.py` (markitdown) — the seam is injected by the
composition root; this module is pure server domain just like its neighbors.
"""

from __future__ import annotations

import asyncio
import logging
import threading
from collections.abc import Awaitable, Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Final, Protocol

from tepochcalli_flow.citation import RESOURCES_DIR

from tepochcalli_mcp import errors, formats, paths, summary, writer

CONVERT_BOUND_SECONDS: Final = 3590.0
"""Internal bound of the conversion (F2.3): `timeout.execution` (3600 s) minus
10 s of margin to terminate the worker and answer before the host cut.

On expiry, `wait_for` cancels the seam; the seam runs in a subprocess
(`convert_worker`) and its cleanup kills it (terminate→grace→kill) BEFORE the
timeout returns here as `TimeoutError`: nothing stays alive after returning.
It reverts the 120 s abandonment of S4min (uninterruptible orphan thread)."""

_conversion_lock = threading.Lock()
"""Lock of the in-flight conversions counter (handler/test threads)."""

_conversions_active = 0
"""Conversions in flight NOW (the three tools go through `conversion_tracker`)."""


def conversion_in_progress() -> bool:
    """Is there a conversion running in this process? (F4.3: read-only)."""
    with _conversion_lock:
        return _conversions_active > 0


@contextmanager
def conversion_tracker() -> Iterator[None]:
    """Mark a conversion running during the parse `await` (F4.3).

    Used by the tail (`write_converted`) and by `add_source` (its own await outside
    the tail): `rag_status` reads it via `conversion_in_progress` and only
    publishes `index.conversion_in_progress=true` while it lasts.
    """
    global _conversions_active
    with _conversion_lock:
        _conversions_active += 1
    try:
        yield
    finally:
        with _conversion_lock:
            _conversions_active -= 1


class LocalConvert(Protocol):
    """Composition-root seam for `convert_document` (T9): `convert_local`.

    A Protocol (`SearchBackend` pattern of `tools/search.py`) pins the REAL
    signature `_convert_local_seam` builds in `server.py`: mypy strict
    rejects wiring that stops matching. It is ASYNC (F2.3): the implementation
    runs the parse in a terminable subprocess and really cancels at the bound.
    """

    def __call__(
        self, path: Path, *, source_uri: str, extension_hint: str | None
    ) -> Awaitable[str]:
        """Markdown of the vault document, with the hint as `extension_hint`."""
        ...


class BytesConvert(Protocol):
    """Composition-root seam for `convert_base64` (T10): `convert_bytes`.

    REAL signature of `_convert_bytes_seam` (server.py) — identical pattern to
    `LocalConvert`, async by F2.3.
    """

    def __call__(
        self, data: bytes, *, filename: str | None, extension: str, source_uri: str
    ) -> Awaitable[str]:
        """Markdown of the in-context bytes (`BytesIO` + `StreamInfo`)."""
        ...


def destination_path(output_path: str | None, slug: str, suffix: str) -> str:
    """Return the requested destination or `00-resources/<slug><suffix>`; no auto-rename (D37/D66).

    The collision alternative is only **proposed** in the
    `writer.write_atomic` error: renaming would break idempotence. The slug and
    the suffix are computed by each handler — the source identity differs
    per tool (`path` requested vs `filename`/`base64-<digest>`).
    """
    candidate = (
        Path(output_path) if output_path is not None else Path(RESOURCES_DIR) / (slug + suffix)
    )
    try:
        suffixed = candidate.with_suffix(suffix)
    except ValueError as exc:
        # `.` / `/` have no name ⇒ `ValueError`: a malformed destination is a
        # mistyped input (VALIDATION_ERROR, D64), not INTERNAL.
        raise paths.VaultPathError(
            f"malformed output_path: {output_path!r} does not accept the {suffix!r} suffix",
            {"requested": output_path, "suffix": suffix},
        ) from exc
    return str(suffixed)


async def write_converted(
    *,
    run_convert: Callable[[], Awaitable[str]],
    target: Path,
    source_uri: str,
    vault_root: Path,
    tool: str,
    logger: logging.Logger,
) -> dict[str, object]:
    """From the converted `content` to the written summary — the common tail of ADR-009.

    `run_convert` returns the markdown (the body does not cross the wire, D36);
    `source_uri` is the identity of the input (it names failures and `written_to` via
    `build_summary`); `tool` is only the stderr log prefix.
    """
    with conversion_tracker():
        try:
            content = await asyncio.wait_for(run_convert(), timeout=CONVERT_BOUND_SECONDS)
        except formats.UnsupportedFormatError as exc:
            return errors.validation_error(str(exc), {"formats": list(formats.SUPPORTED_FORMATS)})
        except TimeoutError:
            # F2.3: the bound expired and `wait_for` already waited for the seam to kill
            # the worker (subprocess) before returning as a timeout: nothing running.
            logger.error(
                "%s: conversion finished cause=timeout_execution origin=%s bound_s=%s",
                tool,
                paths.redact_uri(source_uri)[:300],
                CONVERT_BOUND_SECONDS,
            )
            return errors.source_unreachable(
                source_uri, "timeout_execution", guide=errors.GUIDE_CONVERT_TIMEOUT
            )
        except asyncio.CancelledError:
            # The client abandoned mid-way: the worker was already terminated in the
            # seam's cleanup; the reason is logged and it propagates (nothing to
            # answer to a dead client).
            logger.error(
                "%s: conversion cancelled cause=cancelled origin=%s bound_s=%s",
                tool,
                paths.redact_uri(source_uri)[:300],
                CONVERT_BOUND_SECONDS,
            )
            raise
        except Exception as exc:  # corrupt, encrypted: not a mistyped input (D39)
            # W-05: the URI leaked as it came in; in the log it goes REDACTED (review axis 4)
            # and TRUNCATED (log-forge: a kilometre-long URI does not inflate stderr).
            redacted = paths.redact_uri(source_uri)[:300]
            logger.exception("%s: conversion failed for %s", tool, redacted)
            # Extraction limit: honest with kind/value, never “unreachable”.
            limit_payload = errors.extraction_limit_from(exc)
            if limit_payload is not None:
                return limit_payload
            kind = getattr(exc, "kind", None)
            cause = kind if isinstance(kind, str) and kind else type(exc).__name__
            return errors.source_unreachable(source_uri, cause)
    if not content.strip():
        return errors.source_unreachable(source_uri, "EmptyMarkdown", guide=errors.GUIDE_OCR)
    try:
        written = writer.write_atomic(target, content)
    except paths.VaultPathError as exc:
        return errors.validation_error(str(exc), exc.details)
    return summary.build_summary(written, source_uri=source_uri, vault_root=vault_root)
