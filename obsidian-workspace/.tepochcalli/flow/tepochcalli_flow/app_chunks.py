"""Content core + per-file sealing of the flow (F5.3, extracted in I6).

Mechanical extraction from `app.py` (beta.17 corrector): this module does NOT import
`app` — the dependency runs in one direction (`app` → `app_chunks`), like the
rest of the package. Here live the pass-outcome registry, the streaming content
hash, the content-memoized core (extract+chunk+
embed, no path), the thin per-file sealing layer (memoized by
path+hash+digest) and the incremental core consumption with bounded concurrency.
"""

from __future__ import annotations

import asyncio
import hashlib
import os
import threading
import time
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Final

import cocoindex as coco
import numpy as np
from cocoindex.connectors import lancedb
from cocoindex.resources.id import IdGenerator

from . import config as flow_config
from . import progress, source
from .citation import normalize_source_path
from .embed_batch import DEFAULT_MAX_INFLIGHT, embed_texts, embed_window_size, is_local_cuda
from .models import EMBEDDER, ROOT_KEY, ChunkRow, FileDetail
from .parsers import ExtractionError, chunk_document, extract_text

_pass_lock = threading.Lock()
"""Lock of the pass-outcome registry (components in engine threads)."""

_pass_outcomes: dict[str, FileDetail] = {}
"""Result per file of the current pass (F4.2): success in `index_file`,
error via `_observe_component_failure`. Cleared on each `refresh_blocking`
(under the refresh lock, which serializes passes) and `build_flow` harvests it
at the tally when the `mount_each` finishes. A binary WITHOUT outcome was skipped by
the memo: the merge reads it as `skipped`/`unchanged`."""

_pass_starts: dict[str, float] = {}
"""Entry `monotonic` into `index_file` per path, to measure `ms` also on error."""


def _record_pass_start(path: str) -> None:
    """Note a file's entry to process (for its `ms`, also if it fails)."""
    with _pass_lock:
        _pass_starts[path] = time.monotonic()


def _record_pass_outcome(detail: FileDetail) -> None:
    """Publish the final result of a file in the current pass."""
    with _pass_lock:
        _pass_outcomes[detail.path] = detail
        _pass_starts.pop(detail.path, None)


def _clear_pass_outcomes() -> None:
    """Empty the registry when opening a pass (called by `refresh_blocking` under lock)."""
    with _pass_lock:
        _pass_outcomes.clear()
        _pass_starts.clear()


def _pass_outcomes_snapshot() -> tuple[FileDetail, ...]:
    """Snapshot of the outcomes when the pass `mount_each` closes."""
    with _pass_lock:
        return tuple(_pass_outcomes.values())


def _sha256_file(file_path: Path) -> str:
    """Streaming sha256 of the file (1 MiB chunks, without loading it whole).

    F5.3: it is the cheap half of the memoized core key — reading the
    file once per pass costs orders of magnitude less than extracting and embedding it.
    """
    digest = hashlib.sha256()
    with file_path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _verify_content_hash(file_path: Path, expected: str) -> None:
    """I1 corrector: re-hashes what was read and demands equality with the walk hash.

    If the file changed between the walk hash and the core read, the
    extracted payload does not correspond to the memoized key: the
    component fails with `ExtractionError` (memoizing nothing) instead of poisoning
    the memo with the wrong content. With no expected hash (`""`, file
    gone in the walk) there is nothing to contrast against.
    """
    if expected and _sha256_file(file_path) != expected:
        raise ExtractionError(
            f"content changed during the read (hash ≠ expected): {file_path.name}"
        )


def _sha256_file_or_empty(file_path: Path) -> str:
    """Like `_sha256_file`, but a file gone in the walk yields `""`.

    The walk→read TOCTOU failure is isolated by the `index_file` component (its `stat`
    fails per file, as today), not the whole pass in the walk.
    """
    try:
        return _sha256_file(file_path)
    except OSError:
        return ""


@dataclass(frozen=True)
class _FileWork:
    """Work per file for the thin component: current citation + content hash."""

    relative_path: str
    """Vault-relative POSIX path (the component key and the re-sealing, D62/F5.3)."""

    content_hash: str
    """Hex sha256 of the content in the walk (F5.3); `""` if it vanished when hashing."""

    absolute_path: str = ""
    """Absolute path to read/stat (outside every key: it neither memoizes nor cites)."""

    size_bytes: int | None = None
    """Walk size (`SourceEntry.size_bytes`); feedback in `extraction_failed`."""


@dataclass(frozen=True)
class _ChunkPayload:
    """Chunk already extracted and embedded, WITHOUT path: the memoized core output (F5.3).

    No `source_path` here — a hit after renaming re-seals the current path
    in `_seal_chunk`; if the payload carried it, the citation would be the old one.
    """

    text: str
    heading: str | None
    char_start: int
    char_end: int
    doc_kind: str
    model: str
    vector: list[float]
    vector_dtype: str


class _EmbedPhaseError(RuntimeError):
    """Failure of the embed segment of the core (D-FILE2 beta.19): its own phase.

    Wraps ONLY the embed/vector-conversion exceptions of
    `_extract_and_embed`, preserving the cause in `__cause__`: a provider rate-limit
    is never disguised as an extraction error. Internal: it never
    crosses to the wire (its classification comes out as `embed_failed` + closed token).

    `cause_token` (D-ATTEMPTS addendum): the breaker's preset token when cutting
    without calling the provider, else derived from the wrapped chain.

    Beta.26 (W1): `cause_type` names the immediate wrapped cause and
    `cause_token` also derives from the wrapped chain when no token was
    preset, so the thin layer logs the inner failure (e.g. a CUDA OOM)
    instead of only this wrapper. Message and breaker semantics unchanged.
    """

    def __init__(
        self,
        message: str,
        *,
        cause_token: str | None = None,
    ) -> None:
        """`cause_token` rules if preset (breaker)."""
        super().__init__(message)
        self._preset_cause_token = cause_token

    def _wrapped(self) -> BaseException | None:
        """Return the wrapped chain head (`__cause__`, else `__context__`), or `None`."""
        return self.__cause__ or self.__context__

    @property
    def cause_token(self) -> str | None:
        """Preset token, else the closed token derived from the wrapped chain."""
        if self._preset_cause_token is not None:
            return self._preset_cause_token
        wrapped = self._wrapped()
        if wrapped is None:
            return None
        return flow_config.provider_cause_token(wrapped)

    @property
    def cause_type(self) -> str:
        """Class name of the immediate wrapped cause; `""` when there is none."""
        wrapped = self._wrapped()
        return type(wrapped).__name__ if wrapped is not None else ""


_BREAKER_MAX_CONSECUTIVE_FAILURES: Final = 3
"""Consecutive embed failures that trip the pass breaker (D-ATTEMPTS N3)."""


class _EmbedBreaker:
    """W=3 breaker per pass (D-ATTEMPTS addendum): cuts pending, not in-flight.

    In-memory state, created by `refresh_blocking` on each pass: counter
    of consecutive embed failures, `tripped` latch and last observed cause.
    `observe_success` resets the consecutive count but NEVER unlatches: a
    core in flight succeeding after the trip stays indexed without re-arming.
    No own lock: counting happens in `_load_core` and checking in the
    core body, both over the environment loop (a single thread).
    """

    def __init__(self) -> None:
        self._consecutive_failures = 0
        self.tripped = False
        self._last_cause: str | None = None

    def observe_failure(self, cause: str | None) -> None:
        """Record an `embed_failed`: increments, stores the cause and trips at 3."""
        self._consecutive_failures += 1
        self._last_cause = cause
        if self._consecutive_failures >= _BREAKER_MAX_CONSECUTIVE_FAILURES:
            self.tripped = True

    def observe_success(self) -> None:
        """Record a successful core (memo hit included): resets consecutive."""
        self._consecutive_failures = 0

    def check(self) -> None:
        """If tripped, aborts the core with the last cause as prefixed token."""
        if self.tripped:
            raise _EmbedPhaseError("embed breaker tripped", cause_token=self._last_cause)


_active_breaker: _EmbedBreaker | None = None
"""Breaker of the current pass (module holder, like `_pass_outcomes`).

Transport by module and not by `ContextVar`: verified by an engine test
in the D-ATTEMPTS addendum —the Rust core's component tasks do not inherit
the context of the thread calling `refresh_blocking` (they ran with `None` and
the 8 documents reached the embedder)—. The refresh lock serializes passes,
so a single active holder is safe; `refresh_blocking` sets it
after the gate and restores it in `finally`, whatever happens.
"""


def _pass_breaker() -> _EmbedBreaker | None:
    """Breaker of the current pass; `None` outside a refresh (no-op check)."""
    return _active_breaker


def _set_pass_breaker(breaker: _EmbedBreaker) -> _EmbedBreaker | None:
    """Set the pass breaker and returns the previous one (to restore it)."""
    global _active_breaker
    previous = _active_breaker
    _active_breaker = breaker
    return previous


def _reset_pass_breaker(previous: _EmbedBreaker | None) -> None:
    """Restores the previous breaker (called by `refresh_blocking` in `finally`)."""
    global _active_breaker
    _active_breaker = previous


@coco.fn(memo=True, memo_key={"file_path": None})
async def _extract_and_embed(
    content_hash: str, file_path: Path, config: flow_config.Config
) -> _CoreResult:
    """EXPENSIVE core memoized by CONTENT (F5.3): extract + chunk + embed.

    The key is `(content_hash, config)` — `file_path` stays EXCLUDED via
    `memo_key` (pinned 1.0.25 API: `None` excludes the parameter from the fingerprint):
    same bytes under another name = hit, without re-parsing nor re-embedding. Returns a
    payload WITHOUT path; sealing with the current path belongs to `_seal_chunk`.
    Embeddings in provider windows (64 API/CPU, 8 local-CUDA with OOM
    down-shift, beta.27 S2a; one batch in flight per document). Across files
    `max_inflight` (`max_inflight_for`: 1 local-CUDA, else 4) is a SCAN-level
    semaphore around extraction+embedding, so local-CUDA serializes extraction too.

    D-ATTEMPTS addendum (N3): first useful statement = check of the pass breaker
    BEFORE extracting —a tripped pending core aborts without
    extraction with the last cause—. Memo hits do not run this body
    ⇒ immune by construction (they seal the same, with no check).
    """
    breaker = _pass_breaker()
    if breaker is not None:
        breaker.check()
    try:
        display = file_path.relative_to(coco.use_context(ROOT_KEY)).as_posix()
    except ValueError:
        display = file_path.name
    progress.extraction_started(display)
    extraction_start = time.monotonic()
    # `extract_text` is decorated with @coco.fn (D58): `as_async` runs it in a
    # thread without blocking the environment loop (D60). It is the ONLY
    # decoder: strict UTF-8 md/txt; binaries via markitdown (D50).
    text = await extract_text.as_async(file_path, extraction=config.extraction)
    progress.extraction_finished(display, int((time.monotonic() - extraction_start) * 1000))
    _verify_content_hash(file_path, content_hash)  # I1: TOCTOU hash↔read
    # The synthetic path only supplies the suffix (`doc_kind`): the real citation is
    # put by sealing; the chunker does not need the true name.
    chunks = chunk_document(text, f"contenido{file_path.suffix}", config=config)
    payloads: list[_ChunkPayload] = []
    digest = hashlib.sha256()
    # Embed segment (D-FILE2 beta.19): every failure from here —embedder or vector—
    # comes out as `_EmbedPhaseError` with its cause; extraction stays intact.
    try:
        embedder = coco.use_context(EMBEDDER)
        vectors = await embed_texts(
            [chunk.text for chunk in chunks],
            embedder.embed,
            window=embed_window_size(config.embedding.provider, config.embedding.device),
            downshift=is_local_cuda(config.embedding.provider, config.embedding.device),
        )
        for chunk, vector in zip(chunks, vectors, strict=True):
            # Incremental digest of the miss (D58): travels memoized and the thin layer
            # uses it as key — a different payload (new logic) ⇒ new digest.
            digest.update(chunk.text.encode("utf-8"))
            digest.update(str(chunk.char_start).encode())
            digest.update(str(chunk.char_end).encode())
            digest.update((chunk.heading or "").encode("utf-8"))
            digest.update(np.asarray(vector).tobytes())
            payloads.append(
                _ChunkPayload(
                    text=chunk.text,
                    heading=chunk.heading,
                    char_start=chunk.char_start,
                    char_end=chunk.char_end,
                    doc_kind=str(chunk.doc_kind),
                    model=chunk.model,
                    vector=[float(value) for value in vector.tolist()],
                    vector_dtype=str(vector.dtype),
                )
            )
    except Exception as exc:  # noqa: BLE001 — phase boundary: EVERYTHING in the segment is wrapped
        raise _EmbedPhaseError("embed phase failed") from exc
    return _CoreResult(payloads=tuple(payloads), digest=digest.hexdigest())


@coco.fn
async def _seal_chunk(
    payload: _ChunkPayload,
    source_path: str,
    id_gen: IdGenerator,
    table: lancedb.TableTarget[ChunkRow],
) -> None:
    """Declare the LanceDB row re-sealing the CURRENT path (F5.3, F1/F2).

    The id comes from `IdGenerator.next_id(text)` —condition 3/3 of the F2 purge,
    just as before the split— and the vector comes from the core (no re-embedding).
    """
    table.declare_row(
        row=ChunkRow(
            id=await id_gen.next_id(payload.text),
            source_path=source_path,
            doc_kind=payload.doc_kind,
            heading=payload.heading,
            char_start=payload.char_start,
            char_end=payload.char_end,
            text=payload.text,
            embedding=np.asarray(payload.vector, dtype=np.dtype(payload.vector_dtype)),
            model=payload.model,
            indexed_at=datetime.now(UTC).isoformat(),
        )
    )


@dataclass(frozen=True)
class _CoreResult:
    """Core output: pathless payload + digest identifying it (F5.3/D58).

    The digest is computed ONCE on the miss (over texts and vectors) and travels
    in the memoized value: the thin-layer key includes it, so a logic
    change of the parser —which invalidates the core and produces a different payload—
    also invalidates sealing, without hashing vectors on every pass.
    """

    payloads: tuple[_ChunkPayload, ...]
    """Chunks extracted and embedded, with no path (sealing puts the current one)."""

    digest: str
    """sha256 of (texts, offsets, vectors) of the payload on this miss."""

    core_ms: int = 0
    """Core wall time measured in `_load_core` (D-FILE2 beta.19): travels to
    sealing so that `FileDetail.ms` is core + sealing. The orchestration layer
    sets it with `dataclasses.replace`; the memoized core leaves it at 0."""


@dataclass(frozen=True)
class _CoreFailure:
    """Core failure already classified by phase (D-FILE2 beta.19).

    Travels from `_load_core` to sealing instead of the raw exception: the engine
    memoizes results, not exceptions, and the closed cause token must
    survive the component regardless of how the engine wraps it.
    """

    reason: str
    """Stable token: `embed_failed` | `extraction_failed`."""

    cause: str | None
    """Closed `provider_cause_token` of the cause; `None` if it does not classify."""

    core_ms: int
    """Core time until the failure, monotonic ms (adds to sealing)."""

    limit_kind: str | None = None
    """PDF quota that bound (`ExtractionError.limit_kind`); extraction limit only."""

    limit_chars: int | None = None
    """Effective value of the quota that bound; only together with `limit_kind`."""


@dataclass(frozen=True)
class _SealWork:
    """Thin-layer input: file + core payload (or its failure)."""

    file: _FileWork
    """Current path + hash (the identity of the sealing component)."""

    payloads: tuple[_ChunkPayload, ...] | None
    """Chunks of the content core; `None` if the core failed for this hash."""

    failure_reason: str | None
    """Type of the core exception (`ExtractionError`…); `None` on success."""

    payload_digest: str = ""
    """Payload digest (from the memoized core); empty if the core failed."""

    cause: str | None = None
    """Closed provider-cause token (D-FILE2); only if the core failed."""

    core_ms: int = 0
    """Core wall time (D-FILE2): `FileDetail.ms` = core_ms + sealing."""

    limit_kind: str | None = None
    """PDF quota that bound; travels from `_CoreFailure` to the sealing `FileDetail`."""

    limit_chars: int | None = None
    """Effective value of the quota that bound; only together with `limit_kind`."""


def _seal_memo_key(work: _SealWork) -> tuple[str, str, str | None, str]:
    """Thin-layer key: path + hash + failure + payload digest.

    The digest (already computed on the core miss) is what propagates
    D58 invalidation: same path and same content with new logic ⇒
    new payload ⇒ new digest ⇒ the thin layer re-seals, without hashing
    vectors on every pass.
    """
    return (
        work.file.relative_path,
        work.file.content_hash,
        work.failure_reason,
        work.payload_digest,
    )


@coco.fn(memo=True, memo_key={"work": _seal_memo_key})
async def index_file(
    work: _SealWork,
    table: lancedb.TableTarget[ChunkRow],
    config: flow_config.Config,
) -> None:
    """Thin per-file layer (F5.3): re-seals the core rows with the CURRENT path.

    Memoized by `(path, hash, config)`: with no changes it does not even enter; renamed with
    the same bytes it enters as a new component and declares the rows of the
    ALREADY computed payload (the core hit by content: no re-parsing nor
    re-embedding) under the new path. If the core failed for this content,
    it records the `error` outcome with its type and fails THIS component (isolated,
    counted in `skipped`, with no empty row — stats semantics unchanged).
    """
    file_path = (
        Path(work.file.absolute_path)
        if work.file.absolute_path
        else coco.use_context(ROOT_KEY) / work.file.relative_path
    )
    # classify→read TOCTOU re-check (as until today): growing after the walk
    # fails THIS component instead of indexing over the effective cap.
    # With no config (historical tests with `config=None`) the engine constant rules.
    _byte_limit = (
        config.extraction.max_file_bytes if config is not None else source.DEFAULT_MAX_FILE_BYTES
    )
    if (size := os.stat(file_path).st_size) > _byte_limit:
        raise ValueError(
            f"{file_path}: grew to {size} bytes after classify "
            f"(> {_byte_limit}); changed during the pass"
        )
    _record_pass_start(work.file.relative_path)
    started = time.monotonic()
    if work.failure_reason is not None or work.payloads is None:
        reason = work.failure_reason or "ExtractionError"
        # Limit feedback: only `extraction_failed` carries size/limit_*;
        # `limit_bytes` stays `None` (it is not a size discard).
        _is_limit = reason == "extraction_failed" and work.limit_kind is not None
        _record_pass_outcome(
            FileDetail(
                path=work.file.relative_path,
                status="error",
                ms=work.core_ms + int((time.monotonic() - started) * 1000),
                reason=reason,
                cause=work.cause,
                size_bytes=work.file.size_bytes if _is_limit else None,
                limit_kind=work.limit_kind if _is_limit else None,
                limit_chars=work.limit_chars if _is_limit else None,
            )
        )
        raise RuntimeError(reason)
    id_gen = IdGenerator()
    await coco.map(
        _seal_chunk,
        work.payloads,
        normalize_source_path(work.file.relative_path),
        id_gen,
        table,
    )
    # F4.2: success outcome (the merge decides whether the file is relevant).
    _record_pass_outcome(
        FileDetail(
            path=work.file.relative_path,
            status="indexed",
            ms=work.core_ms + int((time.monotonic() - started) * 1000),
        )
    )


async def _seal_consuming_cores[WorkT, ResultT](
    works: Sequence[WorkT],
    load_one: Callable[[WorkT], Awaitable[tuple[str, ResultT]]],
    seal_batch: Callable[[str, ResultT], Awaitable[None]],
    *,
    max_inflight: int = DEFAULT_MAX_INFLIGHT,
) -> None:
    """Consumes cores in COMPLETION order, sealing each batch as it arrives (I4).

    Load concurrency is bounded by `max_inflight`, a SCAN-level semaphore wrapping
    `load_one` (extraction + embedding, so local-CUDA serializes extraction too);
    each result is released after its sealing: no payload waits for the others to finish
    before starting to declare rows. Honest remaining limit: the sealed payload is
    held by the component args until the engine runs it — the
    `mount_each` structure imposes materializing components, so the
    real RAM bound is `max_inflight` cores + engine in-flight components.
    """
    semaphore = asyncio.Semaphore(max_inflight)

    async def _bounded(work: WorkT) -> tuple[str, ResultT]:
        async with semaphore:
            return await load_one(work)

    tasks = [asyncio.ensure_future(_bounded(work)) for work in works]
    try:
        for completed in asyncio.as_completed(tasks):
            key, result = await completed
            await seal_batch(key, result)
    finally:
        for task in tasks:
            if not task.done():
                task.cancel()
