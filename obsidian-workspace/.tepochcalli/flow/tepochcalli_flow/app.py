"""CocoIndex flow entrypoint: N vault roots → cited chunks with embedding in LanceDB.

Serves specs/spec-rag-engine.md §Proposed Solution (v1 skeleton corrected in D11)
and tasks/todo.md → T6 AC:

* **Lifespan** injecting the LanceDB connection
  (`.tepochcalli/db/tepochcalli.lance`, §Target) and the `SentenceTransformerEmbedder`
  with `model`/`device` from `tepochcalli.toml` (E1, default `"cpu"`); BEFORE
  building the embedder it calls `config.apply_model_cache_env()` (T3/E1).
* **F2 trio of the automatic purge** (3/3 conditions, none optional):
  managed target (`lancedb.mount_table_target`), `coco.mount_each` fan-out
  (one component per file ⇒ stable path) and `IdGenerator.next_id(chunk.text)` ids.
* **ANN + FTS indexes** declared on the table: `declare_vector_index(column="embedding")`
  and `declare_fts_index(column="text")` (§Target LanceDB + indexes).
* **No `cocoindex setup`** (it does not exist in the v1 CLI): the entrypoint is
  `app.update_blocking()` in-process or the CLI `cocoindex update <this file>`.
* **Δ with single-process lock and metrics (T8):** `refresh_blocking()` is the
  entrypoint Phase 2 will invoke on `index_refresh` —it acquires
  `.tepochcalli/db/refresh.lock` (OS lock; see constant), runs the
  update on cocoindex's background loop and returns the typed `RefreshReport`
  of `models` (`{scanned, indexed, skipped, elapsed_ms, locked}`).
  Per-file failures (non-UTF-8, TOCTOU classify→read) stay ISOLATED and
  COUNTED: the lifespan exception handler locates them in the log and the
  `scanned == indexed + skipped` count absorbs them into `skipped`
  (https://cocoindex.io/docs/advanced_topics/exception_handlers/).

No reimplementation: the walk and F5 skips come from `source.build_path_matcher`
+ `source.classify_file`, partitioning and derived citation from
`parsers.chunk_document` and the canonical path shape from `citation` (T4/T5).

**Provider scope (spec-embeddings §Embeddings + D15/T6):** Strategy in the
lifespan via `_build_embedder` — `local` ⇒ pinned
`SentenceTransformerEmbedder`; `litellm` ⇒ `LiteLLMEmbedder(model, api_key=…)` with the key
read from `env_name_api_key` (no key ⇒ typed error BEFORE any call, with a
message naming only the variable); `none` (D15) ⇒ `EmbedderNotConfiguredError` — the MCP
answers `E_NO_EMBEDDER` BEFORE arriving here with its `is_available` seams.
“Nothing built halfway” remains the rule: each provider is either wired
complete or raises its typed error.

**Vault root:** `TEPOCHCALLI_VAULT_ROOT` if defined (tests and alternative
vaults); otherwise the one derived from this file
(`<vault>/.tepochcalli/flow/tepochcalli_flow/app.py` ⇒ the vault). Engine
state is fixed at `<vault>/.tepochcalli/db/cocoindex/` — derived artifact,
gitignored and next to LanceDB so a single `rm -r .tepochcalli/db/`
rebuilds everything (D14; spec-rag-engine §Rollback)— unless `COCOINDEX_DB`
is defined, which rules (documented precedence at
https://cocoindex.io/docs/programming_guide/app/#lifespan-optional).
"""

from __future__ import annotations

import asyncio
import logging
import os
import shutil
import time
from collections.abc import AsyncIterator, Sequence
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Final, cast

import cocoindex as coco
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
from .app_chunks import _sha256_file as _sha256_file  # noqa: F401  # re-export for tests (I6: lives in app_chunks)
from .app_chunks import _verify_content_hash as _verify_content_hash  # noqa: F401  # re-export for tests
from .citation import SOURCE_OFFSETS_DOC_KINDS
from .config import VAULT_ROOT_ENV as VAULT_ROOT_ENV  # noqa: F401  # explicit re-export (mypy): tests and wiring consume the names via app (S2: the definition lives in config, no engine)
from .config import resolve_vault_root as resolve_vault_root
from .latency_gate import EmbeddingApiKeyMissingError as EmbeddingApiKeyMissingError  # noqa: F401  # re-export: server/tests import it via app
from .latency_gate import ProviderLatencyGateError as ProviderLatencyGateError  # noqa: F401  # re-export: server/tests import it via app
from .latency_gate import _latency_gate_probe
from .layout import DB_RELPATH, ENGINE_STATE_RELPATH, LOCK_RELPATH, TABLE_NAME  # noqa: F401  # re-export: flow tests and wiring consume the names via app
from .model_store import ensure_local_model
from .models import EMBEDDER, LANCE_DB, ROOT_KEY, ChunkRow, FileDetail, RefreshReport
from .parsers import ExtractionError
from .refresh_lock import acquire_refresh_lock as _acquire_refresh_lock
from .refresh_lock import release_refresh_lock as _release_refresh_lock
from .roots import DEFAULT_ROOTS
from .vram import check_free_vram

logger = logging.getLogger(__name__)

FILE_PROCESSOR: Final = "index_file"
"""Name of the per-file component: `indexed` comes from ITS stats (data plane).

Never `stats.total`: the `build_flow` traversal reports `reprocess=1` by design
(E2) and would contaminate idempotence (T8 finding; spec-rag-engine §Incremental
semantics).
"""

_active_roots: tuple[str, ...] = DEFAULT_ROOTS
"""Roots of the current pass (T2, ADR-010 §4.1).

Roots are an ARGUMENT of `refresh_blocking`, but the `cocoindex==1.0.25` `coco.App`
fixes its main-function arguments when built.
The refresh lock serializes passes and `build_flow` re-runs on each
update (E2), so the value is set before the update and restored afterwards:
no state surviving the call.
"""


class EmbedderNotConfiguredError(NotImplementedError):
    """`provider = "none"` (D15/T6): no embedder to build — VALID config state.

    The MCP must never arrive here with a healthy config: its seams
    (`embedder.is_available` in `search`/`index_refresh`) answer
    `E_NO_EMBEDDER` BEFORE invoking the flow (D7.3 precedence). This error
    is the defense for DIRECT calls to the flow (verify/CLI/tests): nothing is
    built halfway.
    """


def _build_embedder(config: flow_config.Config, *, timeout_seconds: float | None = None) -> object:
    """Build the embedder per provider (T6 Strategy, plan §6): the ONLY construction gate.

    * `local` ⇒ materializes the snapshot `<models>/<slug>@<sha>/` (idempotent;
      downloads with `revision` ONLY if missing) and builds
      `SentenceTransformerEmbedder(<path>, device)` — the op accepts “name or
      path” (installed signature `ops/sentence_transformers.py:59-65`). Both
      paths (write and read) use the SAME path ⇒ same binary (D59).
      T11b: `precision="fp16"` + `cuda*` builds the custom FP16 op
      (`embedder_op.py`, dtype at load) instead; the `fp32` default and
      any non-CUDA device keep the pinned op above unchanged.
    * `litellm` ⇒ `LiteLLMEmbedder(model, api_key=…)` with the key from
      `EmbeddingConfig.resolve_api_key()` (env var `env_name_api_key` if present;
      otherwise the literal `api_key` of the gitignored toml the wizard writes —
      same precedence as the MCP reader, a single implementation). Installed
      source `cocoindex==1.0.25/ops/litellm.py`: kwargs pass “to every
      ``litellm.aembedding`` call (e.g., ``api_key``…)” and the constructor is
      INERT — no key ⇒ local typed error, never a call with a lame leg;
      the dim is discovered with a real embed inside
      `__coco_vector_schema__`, during the update.
    * `none` (D15) ⇒ `EmbedderNotConfiguredError`: nothing halfway.

    `LiteLLMEmbedder` is imported lazily: `litellm` is heavy and only paid by
    whoever configures the API provider.
    """
    provider = config.embedding.provider
    if provider == "litellm":
        from cocoindex.ops.litellm import LiteLLMEmbedder

        api_key = config.embedding.resolve_api_key()
        if api_key is None:
            raise EmbeddingApiKeyMissingError(config.embedding.env_name_api_key)
        _remember_write_api_key(api_key)
        # SINGLE write/read construction (F1.2): OpenAI/Azure prefix and endpoint
        # kwargs come from `litellm_model_and_kwargs`, never from here.
        effective_model, op_kwargs = flow_config.litellm_model_and_kwargs(
            config.embedding.model, config.embedding.api_base, config.embedding.api_version
        )
        # The installed signature types `**kwargs` as an unannotated passthrough to
        # `litellm.aembedding` (api_base/api_version): bounded edge, not global.
        # `timeout_seconds` bounds the write-path op's internal retries
        # (D-ATTEMPTS addendum, 120 s); the gate no longer uses the op (direct
        # single-shot in `latency_gate.py`). Real `timeout` parameter of the pin
        # (`timedelta | float | None`).
        call_kwargs: dict[str, object] = {**op_kwargs, "api_key": api_key}
        if timeout_seconds is not None:
            call_kwargs["timeout"] = timeout_seconds
        return LiteLLMEmbedder(effective_model, **call_kwargs)  # type: ignore[arg-type]
    if provider == "none":
        raise EmbedderNotConfiguredError(
            "provider='none' (D15): no embedder configured — the MCP reports it "
            "as E_NO_EMBEDDER BEFORE reaching here"
        )
    # Typed device BEFORE materializing anything (beta.23): a `cuda*` with no
    # usable CUDA build failed as an opaque downstream `AssertionError`
    # (field log) — the same gate precheck names it here, with no
    # prior writes. Lazy import: `__main__` only imports `config`
    # at module level, with no cycle to this one.
    from .__main__ import _precheck_cuda_device

    _precheck_cuda_device(config.embedding.device)
    # The DOWNLOAD here never honors the TOML (`trust_remote_code`): without
    # per-run consent, a repo requiring remote code fails and the
    # user must go through the wizard (`config embedder`), which does ask —
    # ADR-020 §4.4. LOADING an already-materialized snapshot does honor it: that
    # code is on disk because someone consented when downloading it.
    model_path = ensure_local_model(config)
    # T11b precision seam (single branch): `fp16` applies ONLY on CUDA
    # (measured evidence is CUDA-only); every other case — the `fp32`
    # default included — keeps the pinned CocoIndex op byte-identical.
    if config.embedding.precision == "fp16" and config.embedding.device.startswith("cuda"):
        from .embedder_op import Fp16SentenceTransformerEmbedder

        return Fp16SentenceTransformerEmbedder(
            str(model_path),
            device=config.embedding.device,
            trust_remote_code=config.embedding.trust_remote_code,
        )
    return SentenceTransformerEmbedder(
        str(model_path),
        device=config.embedding.device,
        trust_remote_code=config.embedding.trust_remote_code,
    )


def _extraction_error_from(exc: BaseException) -> ExtractionError | None:
    """Search the `ExtractionError` in the cause chain (limit feedback).

    Like `_embed_phase_error_from`: the component can emerge wrapped by
    the engine; `limit_kind`/`limit_chars` are read from the typed error, never
    from free text.
    """
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if isinstance(current, ExtractionError):
            return current
        current = current.__cause__ or current.__context__
    return None


def _embed_phase_error_from(exc: BaseException) -> _EmbedPhaseError | None:
    """Search the `_EmbedPhaseError` in the cause chain (D-FILE2 beta.19).

    The memoized component can emerge wrapped by the engine: the phase is
    detected in the chain (`__cause__`/`__context__`), not only in the surface
    type — evidence from the beta.19 engine test.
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
"""API key resolved by `_build_embedder` (M1): for log scrubbing only.

Set ONCE per write-embedder construction; with no `litellm` provider
it stays `None` and scrubbing is a no-op. The value is never logged.
"""


def _remember_write_api_key(api_key: str) -> None:
    """Fix the resolved key for write-path log scrubbing (M1)."""
    global _WRITE_API_KEY
    _WRITE_API_KEY = api_key


def _scrub_secret(text: str) -> str:
    """Replace the resolved key with `***` (no-op with no configured key)."""
    if not _WRITE_API_KEY:
        return text
    return text.replace(_WRITE_API_KEY, "***")


def _scrub_exception_chain(exc: BaseException) -> None:
    """Scrubs the `args` (what `str()` and the traceback print) of the chain.

    M1: the traceback with `exc_info` keeps lines and types, but no message
    in the chain can carry the key the provider might echo.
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
    """Global exception handler: ONE file's failure does not abort the delta (F5/T8).

    Registered in the lifespan; replaces the engine default log with the
    same severity (ERROR) and adds `stable_path` to locate the file —
    it is what makes the non-UTF-8 and classify→read TOCTOU visible that only
    appeared in a log (CP-B finding #5).

    ALWAYS returns `None`: if an exception escaped from here, it would propagate
    through `handle.ready()` and break the per-file isolation the engine
    applies to background-`mount_each` components
    (https://cocoindex.io/docs/advanced_topics/exception_handlers/).
    """
    _scrub_exception_chain(exc)  # M1: neither the message nor the traceback carries the key
    logger.error("component build failed: %s (%s)", exc, ctx.stable_path, exc_info=exc)
    # F4.2: the failure also stays as an `error` outcome of the pass (the mount
    # key is the vault-relative path); `reason` = ONLY the type (no free
    # engine text, which could bring absolute paths or content).
    # The engine `stable_path` cites the component: `/@index_file/"<path>"` —
    # the detail citation is the quoted vault-relative path.
    raw_path = str(ctx.stable_path)
    quoted = raw_path.split('"')
    outcome_path = quoted[1] if raw_path.startswith("/@") and len(quoted) > 2 else raw_path
    with _pass_lock:
        started = _pass_starts.pop(outcome_path, None)
        # The thin layer may already have recorded the error with the core type (F5.3):
        # its outcome rules; this is the fallback for failures with no pre-registration.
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
    """Provide the LanceDB connection and embedder to the Environment (§Proposed Solution; E1/T6).

    Mandatory order: resolve config → `apply_model_cache_env()` →
    build the embedder PER PROVIDER with `_build_embedder` (T6 Strategy:
    `local` | `litellm`; `none` ⇒ D15 typed error). The model cache is
    fixed BEFORE instantiating any embedder (T3/E1 — irrelevant for
    litellm and harmless, but the rule is not relaxed). The global
    exception handler (T8) ensures a per-file failure stays isolated and located in
    the log without ever aborting the delta (F5).
    """
    vault_root = resolve_vault_root()
    config = flow_config.load_config(vault_root)
    config.apply_model_cache_env()
    if "COCOINDEX_DB" not in os.environ:
        builder.settings.db_path = vault_root / ENGINE_STATE_RELPATH
    builder.provide(LANCE_DB, await lancedb.connect_async(str(vault_root / DB_RELPATH)))
    builder.provide(ROOT_KEY, vault_root)
    # D-ATTEMPTS addendum (N1): the litellm write op is born bounded at 120 s
    # (= max. 8 pin-layer attempts); the local branch ignores the parameter.
    builder.provide(
        EMBEDDER, _build_embedder(config, timeout_seconds=flow_config.EMBED_TIMEOUT_SECONDS)
    )
    builder.set_exception_handler(_observe_component_failure)
    yield


@dataclass(frozen=True)
class _ScanTally:
    """Classification-pass tally: what `build_flow` returns to `refresh_blocking`.

    Crosses the engine boundary as the main function's result (msgspec
    dataclass serde, same path as `DocumentChunk`); `refresh_blocking`
    combines it with `UpdateStats` to assemble the `RefreshReport`.
    """

    scanned: int
    """Visited path entries: delivered candidates + discards + silent ones."""

    candidates: tuple[tuple[str, bool], ...] = ()
    """Indexable ones as `(citation, is_binary)`: the F4.2 merge only lists binaries."""

    skips: tuple[FileDetail, ...] = ()
    """Classification discards already as a `skipped` detail with their `SkipReason`."""


@coco.fn
async def build_flow() -> _ScanTally:
    """Mounts managed target, multi-root walk, per-file fan-out and indexes (T2/T6).

    The F2 trio is complete here: `mount_table_target` (managed),
    `coco.mount_each` (per-file component path) and —at sealing—
    `IdGenerator.next_id(chunk.text)`.

    Pass roots live in `_active_roots` (argument of
    `refresh_blocking`); each file mounts with a vault-relative key
    (`file.file_path.as_posix()`), so two roots with the same file name
    do not collide in `mount_each`.

    Returns the pass `_ScanTally` (T8): `refresh_blocking` reads it from the
    main function's result to assemble `RefreshReport.scanned`. The
    traversal ALWAYS re-runs (reprocess=1 by design, E2), so the
    tally reflects the current pass even if nothing changed.
    """
    vault_root = resolve_vault_root()
    config = flow_config.load_config(vault_root)
    table = await lancedb.mount_table_target(
        LANCE_DB,
        TABLE_NAME,
        table_schema=await lancedb.TableSchema.from_class(ChunkRow, primary_key=["id"]),
    )
    items, scanned, candidates, skips = await _indexable_items(
        vault_root, _active_roots, extraction=config.extraction
    )

    # F5.3: the expensive core mounts ONCE per unique content as its own
    # component (`use_mount` with subpath = hash): its stable identity across
    # passes is what hits after renaming — a memo called from another
    # component does not cross (probe: CocoIndex memo is per parent component).
    # Content that fails does not abort the pass: its cause travels to the thin layer,
    # which records it as an `error` outcome of each affected file.
    def _core_key(work: _FileWork) -> str:
        # I2 corrector: the SUFFIX is part of the core identity —
        # same `.pdf`→`.md` bytes do NOT share payload (different doc_kind).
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
        except Exception as exc:  # noqa: BLE001 — per-content boundary (see above)
            # Phase classification (D-FILE2 beta.19): embed ⇒ `embed_failed`
            # + closed cause token; the rest of the core keeps
            # `extraction_failed` as until now. The type and detail
            # live only in this log (no provider text on the wire).
            core_ms = int((time.monotonic() - started) * 1000)
            embed_exc = _embed_phase_error_from(exc)
            if embed_exc is not None:
                # D-ATTEMPTS: the breaker's prefixed token rules over the table.
                cause = embed_exc.cause_token or flow_config.provider_cause_token(
                    embed_exc.__cause__ or embed_exc
                )
                breaker = _pass_breaker()
                if breaker is not None:
                    breaker.observe_failure(cause)
                # Beta.26 (W1): name the INNER cause (type + token + scrubbed
                # detail), never only the `_EmbedPhaseError` wrapper.
                inner = embed_exc.__cause__ or embed_exc.__context__ or embed_exc
                logger.warning(
                    "Discarded %s: embed_failed — %s: %s cause=%s",
                    work.relative_path,
                    embed_exc.cause_type or type(embed_exc).__name__,
                    _scrub_secret(str(inner))[:300],
                    cause or "unclassified",
                )
                return key, _CoreFailure(reason="embed_failed", cause=cause, core_ms=core_ms)
            logger.warning(
                "Discarded %s: extraction_failed — %s: %s",
                work.relative_path,
                type(exc).__name__,
                _scrub_secret(str(exc))[:300],
            )
            extract_exc = _extraction_error_from(exc)
            return key, _CoreFailure(
                reason="extraction_failed",
                cause=None,
                core_ms=core_ms,
                limit_kind=extract_exc.limit_kind if extract_exc is not None else None,
                limit_chars=extract_exc.limit_chars if extract_exc is not None else None,
            )
        # D-ATTEMPTS: observed success (memo hit included: the body did not run,
        # but `_load_core` does see the result) resets the consecutive count; the
        # latch, if any, rules (never disarmed from here).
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
            failure_limit_kind: str | None = result.limit_kind
            failure_limit_chars: int | None = result.limit_chars
        else:
            payloads = result.payloads
            failure_reason = None
            failure_cause = None
            core_ms = result.core_ms
            payload_digest = result.digest
            failure_limit_kind = None
            failure_limit_chars = None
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
                    limit_kind=failure_limit_kind,
                    limit_chars=failure_limit_chars,
                ),
            )
            for work in works_by_key[key]
        ]
        await coco.mount_each(index_file, seal_items, table, config)
        # I4: `result` stops being held here (except the already-mounted args).

    await _seal_consuming_cores(list(exemplars.values()), _load_core, _seal_batch)
    table.declare_vector_index(column="embedding")
    table.declare_fts_index(column="text")
    # Component outcomes are harvested in `refresh_blocking` after closing
    # the update: `mount_each` can return before the engine finishes the
    # mounted components, and a snapshot here would lose them.
    return _ScanTally(scanned=scanned, candidates=candidates, skips=skips)


async def _indexable_items(
    vault_root: Path,
    roots: Sequence[str | Path] | None,
    *,
    extraction: flow_config.ExtractionConfig | None = None,
) -> tuple[list[tuple[str, _FileWork]], int, tuple[tuple[str, bool], ...], tuple[FileDetail, ...]]:
    """Multi-root walk + F5 classification; ONLY indexable ones + visited total (T2).

    `source.scan_items` validates and deduplicates roots (D44/D46/D47) and decides which
    file enters: symlinks escaping the vault (trust boundary),
    unreadable, oversized and off-whitelist paths never mount a component
    — they are logged as discards without aborting the delta (§Sources).

    Each item carries `(relative path, content sha256)` (F5.3): the `mount_each`
    key is the vault-relative path —stable even if the vault moves
    (D62) and the CWD never enters— and the hash feeds both memo keys
    (thin layer by path+hash; core by hash alone). The hash is computed here,
    in threads, because the memoized thin layer needs it as an ARGUMENT.

    Returns `(items, scanned, candidates, skips)`: besides the delivered
    candidates (indexable ones and discards with reason), `scanned` counts the
    entries the connector silently swallows and `source.unvisited_skips`
    recovers — broken symlink and unreadable directory—, so that the
    `RefreshReport` identity `scanned == indexed + skipped` does not lie (CP-B
    finding #5; spec-mcp-server §`index_refresh`).
    """
    effective = flow_config.ExtractionConfig() if extraction is None else extraction
    walked, scanned = await source.scan_items(
        vault_root,
        roots,
        max_file_bytes=effective.max_file_bytes,
        extraction=effective,
    )
    entries = [entry for entry in walked if isinstance(entry, source.SourceEntry)]

    async def _hash_bounded(entry: source.SourceEntry) -> str:
        # I4 corrector: hashing is also bounded (semaphore), not an unbounded
        # thread per vault file.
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
                        size_bytes=entry.size_bytes,
                    ),
                )
            )
            # F4.2: binary = extracted via markitdown (outside the text kinds).
            candidates.append((relative.as_posix(), entry.doc_kind not in SOURCE_OFFSETS_DOC_KINDS))
        else:
            logger.warning("Discarded %s: %s — %s", entry.source_path, entry.reason, entry.detail)
            # Limit feedback (only where it applies): `oversized` carries
            # effective size/limit_bytes; a probe with a PDF quota, limit_*.
            _oversized = entry.reason is source.SkipReason.OVERSIZED
            skips.append(
                FileDetail(
                    path=entry.source_path,
                    status="skipped",
                    ms=0,
                    reason=str(entry.reason),
                    size_bytes=entry.size_bytes
                    if (_oversized or entry.limit_kind is not None)
                    else None,
                    limit_bytes=effective.max_file_bytes if _oversized else None,
                    limit_kind=entry.limit_kind,
                    limit_chars=entry.limit_chars,
                )
            )
    return items, scanned, tuple(candidates), tuple(skips)


def _relevant_file_details(
    candidates: tuple[tuple[str, bool], ...],
    skips: tuple[FileDetail, ...],
    outcomes: tuple[FileDetail, ...],
) -> tuple[FileDetail, ...]:
    """F4.2 merge (pure): only binaries and problems, sorted by citation.

    * Classification discards: always (they are the problem).
    * Candidate WITH outcome: enters if binary or did not index (error); normal
      indexed text stays out.
    * Candidate WITHOUT outcome: was skipped by the memo — enters only if
      binary (`skipped`/`unchanged`); unchanged text stays out.
    * `error` outcome with no candidate (file dropped from the walk): enters anyway.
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
"""v1 entrypoint: `app.update_blocking()` or `cocoindex update <file>` (no `setup`)."""


def _update_blocking_with_stats() -> tuple[_ScanTally, coco.UpdateStats]:
    """Run the blocking update and returns (pass tally, final stats).

    `app.update_blocking()` does not expose stats and `app.update()` demands `await` on
    cocoindex's environment SAME loop. Consumption is scheduled on the
    SHARED background loop (`default_env_loop`, the same the synchronous
    routes like `update_blocking` use — pyproject internal pin `cocoindex==1.0.25`)
    because the environment lives there and successive passes in the
    same process thus work: one `asyncio.run` per pass closes its loop
    and the second fails with “Event loop is closed” (T8 probe).

    `handle.stats()` after `handle.result()` returns the FINAL snapshot, with
    `by_component["index_file"]` on the data plane
    (https://cocoindex.io/docs/advanced_topics/progress_monitoring/).
    """
    handle = app.update()

    async def _consume() -> tuple[_ScanTally, coco.UpdateStats]:
        await coco.default_env()  # ensure the env on THIS loop before awaiting the handle
        result = await handle.result()
        stats = handle.stats()
        if stats is None:  # unreachable: post-result stats() always snapshots
            raise RuntimeError("the update finished with no engine stats")
        return result, stats

    return asyncio.run_coroutine_threadsafe(_consume(), default_env_loop()).result()


def _roots_for(directories: Sequence[str] | None) -> tuple[str, ...]:
    """Pass roots: `None` ⇒ `Config.indexer_roots` (ADR-010 §4.1, D32).

    The default comes from `INDEXER_DIR` (`opencode.json` → process environment),
    `("00-resources",)` by default. It is re-read on each pass: changing the
    variable does not require restarting the process.
    """
    if directories is None:
        return flow_config.load_config(resolve_vault_root()).indexer_roots
    return tuple(directories)


def _rebuild_preflight(vault_root: Path) -> None:
    """ADR-034 preflight: build the configured embedder and embed the control phrase.

    Runs in the fresh `refresh --rebuild` child AFTER the latency gate and
    BEFORE anything is deleted: any failure propagates (child rc != 0 ⇒ the
    server answers typed `E_MODEL_MISMATCH`) and leaves the old index intact.
    The phrase is the same contract-frozen literal as the embed-check gate
    (`__main__.CONTROL_PHRASE`, imported lazily to keep the CLI cold path).
    """
    from .__main__ import CONTROL_PHRASE

    config = flow_config.load_config(vault_root)
    # Beta.26 T03 VRAM preflight: BEFORE `_build_embedder` loads anything —
    # therefore before `_wipe_rebuild_artifacts` (ADR-034: a refusal here
    # leaves rows, sidecar and lock untouched). CPU/litellm: no-op inside.
    check_free_vram(config)
    config.apply_model_cache_env()
    embedder = cast(
        SentenceTransformerEmbedder,
        _build_embedder(config, timeout_seconds=flow_config.EMBED_TIMEOUT_SECONDS),
    )
    asyncio.run(embedder.embed(CONTROL_PHRASE))


def _wipe_tree_preserving(target: Path, preserve: tuple[Path, ...]) -> None:
    """Remove the `target` tree, never unlinking a preserved path inside it.

    Sibling-only wipe (ADR-034): if the lock file or the sidecar lived inside
    a wipe target, the preserved entry (and its ancestor dirs) survive and
    everything else goes. Unlinking the flock file would split the lock
    between the holder and a new opener, so the lock is never touched here.
    """
    if target.is_symlink():
        target.unlink()
        return
    if not target.is_dir():
        target.unlink(missing_ok=True)
        return
    inside = [path for path in preserve if path == target or path.is_relative_to(target)]
    if not inside:
        shutil.rmtree(target)
        return

    def _clean(directory: Path) -> None:
        for entry in directory.iterdir():
            if entry in inside:
                continue
            if (
                entry.is_dir()
                and not entry.is_symlink()
                and any(path.is_relative_to(entry) for path in inside)
            ):
                _clean(entry)
            elif entry.is_dir() and not entry.is_symlink():
                shutil.rmtree(entry)
            else:
                entry.unlink()

    _clean(target)


def _wipe_rebuild_artifacts(vault_root: Path) -> None:
    """ADR-034 wipe: the two derived artifacts ONLY, under hard guards.

    Deletes the LanceDB dataset dir (`DB_RELPATH`) and the CocoIndex
    engine-state dir (`ENGINE_STATE_RELPATH`, honoring the `$COCOINDEX_DB`
    precedence coded in the lifespan). NEVER the process-lock file
    (`LOCK_RELPATH`: unlinking it splits the flock held by this process) and
    NEVER the `index-meta.json` sidecar (the server rewrites it only after a
    passing postcheck). Refuses (raises, child rc != 0, neither artifact
    deleted) on an empty target, the vault root (or an ancestor of it), or
    a target equal to the lock/sidecar path: ALL targets are validated
    before ANY deletion. Idempotent across retries: a missing target is a
    no-op and `OSError` propagates.
    """
    vault = vault_root.resolve()
    lock_path = (vault / LOCK_RELPATH).resolve()
    sidecar_path = (vault / DB_RELPATH.parent / "index-meta.json").resolve()
    preserve = (lock_path, sidecar_path)
    engine_env = os.environ.get("COCOINDEX_DB")
    if engine_env is not None and not engine_env.strip():
        raise ValueError("refusing ADR-034 wipe: COCOINDEX_DB is set but empty")
    engine_raw = Path(engine_env) if engine_env else vault / ENGINE_STATE_RELPATH
    targets = [vault / DB_RELPATH, engine_raw]
    seen: set[Path] = set()
    validated: list[Path] = []
    for raw in targets:
        if not str(raw).strip():
            raise ValueError("refusing ADR-034 wipe of an empty target path")
        candidate = raw if raw.is_absolute() else vault / raw
        # A symlink target loses only the link, never its referent's tree.
        target = candidate if candidate.is_symlink() else candidate.resolve()
        if target in seen:
            continue
        seen.add(target)
        if target in preserve or vault == target or vault.is_relative_to(target):
            raise ValueError(f"refusing ADR-034 wipe of unsafe path: {target}")
        validated.append(target)
    # Validate ALL targets before deleting ANY: a refusal must leave both
    # artifacts untouched, not delete the dataset and then refuse the engine.
    for target in validated:
        _wipe_tree_preserving(target, preserve)


def refresh_blocking(
    directories: Sequence[str] | None = None,
    *,
    latency_gate: bool = True,
    latency_gate_threshold_ms: int = flow_config.LATENCY_GATE_THRESHOLD_MS,
    rebuild: bool = False,
) -> RefreshReport:
    """Run one Δ flow cycle with a single-process lock and returns its report (T2/T8).

    Entrypoint of criterion 2 (spec-rag-engine §Incremental semantics) and of the
    Phase 2 `index_refresh` tool, which invokes and serializes this return
    AS-IS (spec-mcp-server §Tool `index_refresh`).

    * **Roots (ADR-010 §4.1):** `directories=None` indexes `Config.indexer_roots`
      (`INDEXER_DIR`, `00-resources/` by default); a
      sequence indexes those roots **recursively** and the report declares them
      in `roots`. They live only in the call (D32): they are not written to
      `tepochcalli.toml` nor survive the process. Edge validation
      (existence, type, `suggestions`) is T7's; here `source.normalize_roots`
      fails loudly before walking (D65).
    * **Lock:** if ANOTHER process holds `.tepochcalli/db/refresh.lock` NO
      update starts at all and the report is zero with `locked=True` — not one
      write (double-write that ADR-002 §6 accepts as a risk, closed here).
      A residual crash lock file holds nothing: see `LOCK_RELPATH`.
    * **Honest count:** `indexed` comes from the data plane (`index_file`
      `num_adds + num_reprocesses`, never the total) and `skipped = scanned -
      indexed`; the identity `scanned == indexed + skipped` holds by construction
      and absorbs into `skipped` per-file failures (non-UTF-8, TOCTOU) and connector
      silences (broken symlink, unreadable directory) — see
      `models.RefreshReport`.
    * **Per-file failure:** isolated (engine + lifespan exception handler);
      only a broken root —absent or unlistable— propagates an exception: that IS a
      broken installation and must be loud (F5).
    * `elapsed_ms` measures lock acquisition + update with `time.monotonic()`.
    * **Latency gate (beta.20 single-shot):** with the lock already acquired and
      BEFORE walking any file, if `latency_gate` and the provider is
      `litellm` a direct `litellm.aembedding` call is made per attempt
      (without the cocoindex op), bounded with hard `wait_for(threshold)`. A provider
      429 aborts on that attempt with `ProviderLatencyGateError`
      (`cause="rate_limited"`); other classifiable errors propagate
      raw with their current classification; only slowness consumes up to 3
      attempts, and 3 slow ones ⇒ `ProviderLatencyGateError`
      (`cause="latency_gate"`) with `attempts_ms` and no writes.
      `add_source` passes `latency_gate=False` (its file is always indexed).
    * **Rebuild (ADR-034):** `rebuild=True` is valid ONLY from the fresh CLI
      child (`refresh --rebuild`, passed solely by the MCP model-mismatch
      subprocess) BEFORE the CocoIndex environment starts; the hot MCP
      process never passes it. After the lock and the latency gate it runs
      the embedder preflight, wipes the two derived artifacts (LanceDB
      dataset + engine state; never the lock file or the sidecar) and does
      NOT arm the embed pass-breaker, so every file gets a genuine attempt.
    """
    roots = _roots_for(directories)
    start = time.monotonic()
    progress.refresh_started(roots, phase="preflight")
    lock_fd = _acquire_refresh_lock(resolve_vault_root())
    if lock_fd is None:
        progress.refresh_locked(phase="preflight")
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
    _clear_pass_outcomes()  # F4.2: the registry belongs to THIS pass (lock already acquired)
    previous_breaker: _EmbedBreaker | None = None
    breaker_armed = False
    try:
        if not rebuild:
            # Beta.26 T03 (normal Δ): VRAM preflight at the entry, BEFORE the
            # embedder is provided/loaded by the update below. The rebuild
            # path runs the same check inside `_rebuild_preflight`.
            check_free_vram(flow_config.load_config(resolve_vault_root()))
        if latency_gate:
            _latency_gate_probe(latency_gate_threshold_ms)
        if rebuild:
            # ADR-034 wipe-then-rebuild (fresh child only, lock held, gate
            # passed, environment not started yet): preflight FIRST — nothing
            # is deleted until the configured embedder embeds the control
            # phrase — then wipe exactly the two derived artifacts. The
            # lock file and the sidecar are never removed (see the wipe).
            _rebuild_preflight(resolve_vault_root())
            _wipe_rebuild_artifacts(resolve_vault_root())
        # D-ATTEMPTS: fresh breaker per pass, armed after the gate (with no network at
        # start the gate aborts before and the breaker is not even armed). The `locked`
        # path already returned without creating state. Always restored
        # (finally), including gate abort and cancellation. ADR-034: NOT
        # armed in rebuild mode — every file gets a genuine embed attempt so
        # `files[]` is truthful instead of breaker-aborted placeholders.
        if not rebuild:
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
    progress.refresh_finished(report, phase="pass")
    return report
