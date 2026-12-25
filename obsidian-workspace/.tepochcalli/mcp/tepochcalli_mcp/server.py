"""MCP server `tepochcalli-rag`: `MCPServer`, composition root and registry of the 7 tools (T1-T11).

Fail-fast anchoring spike (tasks/plan.md §3) against `mcp==2.3.0`, verified
in the INSTALLED source (`venv/lib/python3.12/site-packages/mcp/`), not from
memory:

* `FastMCP` → `MCPServer`: `mcp.server.fastmcp` no longer has an API; it exists only
  as a shim raising `ModuleNotFoundError` with a migration message
  (`mcp/server/fastmcp.py`). The real form is
  `from mcp.server.mcpserver import MCPServer`.
* Transport is configured in `run()`: `MCPServer(...)` accepts no port nor
  transport in the constructor; `server.run()` runs **stdio** by default
  (`def run(self, transport: Literal["stdio", "sse", "streamable-http"] = "stdio", ...)`).
* `ToolError` does NOT serve our contract: it puts free text in `content`
  and now lives in `mcp.server.mcpserver.exceptions` (no longer in `mcp.types`).
  The frozen contract demands `content[0].text` = canonical JSON
  `{error:{code,message,…}}` (spec-mcp-server §Error handling), never
  free text ⇒ handlers do NOT raise `ToolError`: they build an explicit
  `CallToolResult` (`mcp.types.CallToolResult`; on the wire the
  field is `isError`). The SDK confirms it in its source:
  `func_metadata.convert_result` returns intact any `CallToolResult`
  returned by the handler —also an `async` handler—, and annotating the handler
  `-> CallToolResult` nullifies the structured `outputSchema` (unstructured output)
  — what our canonical JSON needs.
* **stdout is exclusive to JSON-RPC.** SDK v2 already protects itself: the
  stdio transport CLAIMS fd 1 during service and diverts any
  spurious output (library prints) to stderr
  (`mcp/server/stdio.py`, issue #1933); even so, the house rule is
  kept: all own logging goes to stderr via `logging`, never `print`.
* The `CallToolResult`/`TextContent` types are imported from `mcp.types`
  (reexported by the sibling distribution `mcp_types==2.3.0`).

**Composition root (T1 pattern, closed in T2/T3):** this is the ONLY module
of the package that knows the SDK and the vault config; the engine (`lancedb`,
`cocoindex`) is touched only by it and by `backend.py` — since W2 the vault reader
(`_VaultSearchBackend`) lives in `tepochcalli_mcp.backend`, the SECOND adapter
of the MCP layer (infrastructure, like `adapters/` in Phase 1; the architecture test
pins it with its own case). The `search` wiring (T2/G1):
`_vault_root` → `load_config` → `backend._VaultSearchBackend` (reader
`LanceDBChunkReader` + embedder of
`embedder.py`, lazy so that `tools/list` and stdio startup do not load
torch nor the model) → injected into the `tools/search.py` handler as a FACTORY
(`backend_factory`), so that startup stays UNDER `@errors.internal_guard`
— if the backend were built here, before calling, a failure would escape to the SDK with
free text (G1). The `index_refresh` wiring (T3): three lazy seams —
`_refresh_once` (`refresh_blocking()` + `dataclasses.asdict` for in-process
`litellm`/`none`; for `provider="local"` it returns the child JSON report,
D-5), `_embedder_available` (`E_NO_EMBEDDER`
seam of `embedder.is_available`) and `_index_exists` — which the handler invokes under the
SAME guard (`rag_status`, T4, consumes `_meta_seam`/`_vault_config`/
`_config_valid` of this same module). The `add_source` wiring (T5): three
seams — `_vault_root`, `_convert_seam` (markitdown in a TERMINABLE worker via
`tepochcalli_mcp.convert_worker`, F2.3; the child imports the library
lazily so as not to pay its cost on `tools/list`) and `_refresh_once`
from T3). **Deviation from plan §5
regarding `convert.py`:** the diagram draws `TOOLS → CONV`, but the architecture
gate (and the textual rule of the same §5) prevent `tools.*` from
importing `markitdown`; the seam is injected HERE from the composition root —
the detail and its rationale live in the docstring of `tools/add_source.py`.
"""

from __future__ import annotations

import asyncio
import logging
import os
import subprocess  # noqa: F401 — patch seam: tests monkeypatch `server.subprocess.Popen`
import tempfile
import threading
import tomllib
from collections.abc import Awaitable
from dataclasses import asdict
from pathlib import Path
from typing import Final

from mcp.server.mcpserver import MCPServer
from mcp.types import CallToolResult
from tepochcalli_flow.config import (
    CONFIG_RELPATH,
    INDEXER_DIR_ENV,
    MODEL_DIR_ENV,
    Config,
    load_config,
    provider_cause_token,
)
from tepochcalli_flow.layout import DB_RELPATH

import tepochcalli_mcp.tools
from tepochcalli_mcp import (
    __version__,
    budget,
    convert_worker,
    diagnostics,
    embedder,
    formats,
    paths,
    refresh_child,
    summary,
)
from tepochcalli_mcp.backend import _VaultSearchBackend, invalidate_models_cache
from tepochcalli_mcp.tools import add_source as add_source_handler
from tepochcalli_mcp.tools import convert_base64 as convert_base64_handler
from tepochcalli_mcp.tools import convert_document as convert_document_handler
from tepochcalli_mcp.tools import index_refresh as index_refresh_handler
from tepochcalli_mcp.tools import list_formats as list_formats_handler
from tepochcalli_mcp.tools import rag_status as rag_status_handler
from tepochcalli_mcp.tools import search as search_handler
from tepochcalli_mcp.tools._convert_tail import conversion_in_progress

# Child-spawn seams live in `refresh_child` (beta.26 T05 extraction); these
# aliases keep the historical `server.*` names reachable for the existing
# call/patch sites (tests patch `server._run_fresh_refresh_subprocess` and
# read `server._FRESH_REFRESH_TIMEOUT_SECONDS`). T13 review: the by-then
# unused helper aliases were dropped (no callers, no patch sites).
_FRESH_REFRESH_TIMEOUT_SECONDS = refresh_child._FRESH_REFRESH_TIMEOUT_SECONDS
_clean_file_entries = refresh_child._clean_file_entries
_run_fresh_refresh_subprocess = refresh_child._run_fresh_refresh_subprocess
_run_normal_refresh_subprocess = refresh_child._run_normal_refresh_subprocess
_is_device_unsupported = refresh_child._is_device_unsupported
_update_sidecar_after_rebuild = refresh_child._update_sidecar_after_rebuild
_log_json_event = refresh_child._log_json_event

logger = logging.getLogger("tepochcalli_mcp")

server = MCPServer(name="tepochcalli-rag", version=__version__)

CONTRACT_ROOT_ENV: Final = "TEPOCHCALLI_ROOT"
"""Name of the vault root in the MCP contract (`opencode.json` → `environment`).

Spec-mcp-server §Config loading. The flow does NOT know it: its name is
`TEPOCHCALLI_VAULT_ROOT` (Phase 1) and translation happens in `_vault_root`,
the composition root — a single name for the vault in the whole system.
"""


_state_lock = threading.RLock()
"""SINGLE process-state lock (`_config_cache` + `_backend_instance`).

`_backend()` calls `_config_snapshot()` in its body (nested), so it is
`RLock` and shared: no possible order inversion. The MCP dispatcher runs
each request on its own task and `search` enters via `asyncio.to_thread`: without this
lock, two parallel first searches built two backends (and two
ops/models) in a race — the transient `E_MODEL_INVALID` of beta.14.
"""

_backend_instance: _VaultSearchBackend | None = None

_config_cache: tuple[tuple[object, ...], Config, bool] | None = None
"""Memoized config + toml validity by `(vault, INDEXER_DIR, MODEL_DIR, mtime, size)`.

`rag_status` invokes four seams that BEFORE parsed the TOML separately
(spec §rag_status); memoization leaves it at ONE cold read and zero
while the file and the TWO envs `load_config` consults (`INDEXER_DIR`,
`MODEL_DIR`) do not change — including them in the key preserves the semantics
“changing the environment does not demand restarting the server” of `_indexer_roots_seam` and
`_embedder_available`.
"""


def _vault_root() -> Path:
    """Vault root with the SAME rule as the flow (`resolve_vault_root`).

    **T9 translation (here, in the composition root):** the MCP contract names
    the root `TEPOCHCALLI_ROOT` (spec-mcp-server §Config loading; it is injected by
    `obsidian-workspace/opencode.json`) and the flow resolves with
    `TEPOCHCALLI_VAULT_ROOT` — a single name for the vault, translated in the
    ONLY module that knows both sides (ADR-005). The env stays translated in
    the process, so that `refresh_blocking()` (which calls
    `resolve_vault_root()` directly) sees the same vault without knowing the contract's name.
    name. `setdefault`: if the flow name is already there (tests,
    `verify.py`), it is not overwritten.

    Phase 2 review (axis 7, 2026-10-27): the return goes `.resolve()` — the env
    (e.g. `TEPOCHCALLI_ROOT: "."` of `opencode.json`) is RELATIVE to the harness cwd,
    and the stdio process cwd does NOT have to be the vault;
    resolved, every path/walk/written_to depends only on the filesystem, not on the
    launch directory.

    Lazy import of `tepochcalli_flow.app` — it drags `cocoindex` and must not
    slow stdio startup nor `tools/list`.
    """
    from tepochcalli_flow.app import VAULT_ROOT_ENV, resolve_vault_root

    if (contract_root := os.environ.get(CONTRACT_ROOT_ENV)) is not None:
        os.environ.setdefault(VAULT_ROOT_ENV, contract_root)
    return resolve_vault_root().resolve()


def _config_stamp(vault_root: Path) -> tuple[object, ...]:
    """Cache key of the config: vault, envs modulating it and toml stamp."""
    stamp: tuple[object, ...] = (
        str(vault_root),
        os.environ.get(INDEXER_DIR_ENV, ""),
        os.environ.get(MODEL_DIR_ENV, ""),
    )
    try:
        stat = (vault_root / CONFIG_RELPATH).stat()
    except OSError:
        return (*stamp, -1, -1)  # absent/unreadable: defaults are stable
    return (*stamp, stat.st_mtime_ns, stat.st_size)


def _toml_parses(vault_root: Path) -> bool:
    """`tepochcalli.toml` exists and parses as TOML (absent ⇒ `True`, optional)."""
    try:
        tomllib.loads((vault_root / CONFIG_RELPATH).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return True
    except (tomllib.TOMLDecodeError, UnicodeDecodeError, OSError):
        return False
    return True


def _config_snapshot(vault_root: Path) -> tuple[Config, bool]:
    """Memoized `(Config, toml_parses)` — `ModelDirError` (B′) is NOT cached (it rises)."""
    global _config_cache
    stamp = _config_stamp(vault_root)
    cached = _config_cache  # fast path: atomic read under the GIL, no lock
    if cached is not None and cached[0] == stamp:
        return cached[1], cached[2]
    with _state_lock:
        cached = _config_cache  # re-check: another thread may have populated it already
        if cached is not None and cached[0] == stamp:
            return cached[1], cached[2]
        config = load_config(vault_root)  # may raise ModelDirError: not cached
        valid = _toml_parses(vault_root)
        _config_cache = (stamp, config, valid)
        return config, valid


def _backend() -> _VaultSearchBackend:
    """Vault backend — cache WITH invalidation on config change (risk R2, CP-B).

    **R2 decision (documented here, in `tests/unit/test_mcp_server_backend.py`
    and in the T6 report):** config is re-read on EACH invocation —memoized by
    `_config_snapshot`, so a cheap read, not a full `load_config`— and if
    the config CHANGED — model swap in the same session (ADR-008: `tepochcalli
    config embedder` + reindex without restarting the server)— the backend is
    REBUILT with the NEW config. Thus `search` and `rag_status` always name
    the SAME live config in a session, and the reader with the swap's model
    is built on the first posterior search. `Config.__eq__`
    compares the parsed sections, not `models_dir` (dataclass signature): a
    vault-root change does not trigger a rebuild. On a config-change rebuild
    the OLD instance's `release_read_model()` runs BEFORE it is discarded (first
    build and unchanged config release nothing): an orphaned reader would keep
    its CUDA blocks reserved in the allocator pool and the write child's VRAM
    preflight would rightly refuse the swap. As in T2, the factory is invoked
    INSIDE the handler under `@errors.internal_guard` (G1).
    """
    global _backend_instance
    vault_root = _vault_root()
    config = _config_snapshot(vault_root)[0]
    instance = _backend_instance  # lock-free fast path (atomic read)
    if instance is not None and instance.config == config:
        return instance
    with _state_lock:
        # Re-check under the lock: another thread may have already built with this
        # config; `_config_snapshot` is outside so as not to nest on the fly
        # (the shared `RLock` would make it safe anyway).
        if _backend_instance is None or _backend_instance.config != config:
            old = _backend_instance
            if old is not None:
                # Release BEFORE discarding: an orphaned reader keeps its CUDA
                # blocks reserved in the allocator pool (swap refused at the
                # write child's VRAM preflight). `_state_lock` -> `_reader_lock`
                # is safe: no path takes `_state_lock` while holding
                # `_reader_lock`, so there is no inversion. The callable guard
                # only skips partial test doubles installed as the instance.
                release = getattr(old, "release_read_model", None)
                if callable(release):
                    release()
            _backend_instance = _VaultSearchBackend(vault_root, config)
        return _backend_instance


_last_refresh_roots_state: tuple[str, ...] = ()
"""Roots of the last EFFECTIVE indexing of the session (T8/D42) — in-memory state.

`rag_status.index.last_refresh_roots` publishes it and it is NOT persisted: roots
live only in the invocation (ADR-010 §4.1), and process startup leaves
them empty. `_refresh_once` writes it when closing an unblocked refresh.
"""


def _guard_device(config: Config) -> None:
    """`cuda*` device with no CUDA build ⇒ typed `EmbedderModelError`, no writes.

    Runs at the seam BEFORE touching the index: the lifespan of a hot MCP
    process is not re-provided after a device swap, so trusting it only to
    `_build_embedder` would leave the case silent in this process. The
    precheck is the same as the gate's (`flow/__main__._precheck_cuda_device`).
    """
    if config.embedding.provider != "local" or not config.embedding.device.startswith("cuda"):
        return
    from tepochcalli_flow.__main__ import DeviceUnsupportedError, _precheck_cuda_device

    try:
        _precheck_cuda_device(config.embedding.device)
    except DeviceUnsupportedError as exc:
        raise embedder.EmbedderModelError(str(exc)) from None


def _index_mismatch() -> tuple[set[str], str] | None:
    """`(index_models, expected)` if there are rows of ANOTHER model; else `None`.

    Same pattern as `search` (`index_models != {expected_model}`), via the
    generation-cached backend: one state read per refresh, not per
    search. With no configured model (`none`/empty) there is no crossing to
    judge — the handler's `E_NO_EMBEDDER` cut already answered before.
    """
    config = _config_snapshot(_vault_root())[0]
    if config.embedding.provider == "none":
        return None
    backend = _backend()
    if not backend.expected_model:
        return None
    models = asyncio.run(backend.index_models())
    if models and models != {backend.expected_model}:
        return models, backend.expected_model
    return None


def _log_mcp_tool_error(tool_name: str, payload: dict[str, object]) -> None:
    """`mcp_tool_error` event for an error payload — except `INTERNAL`.

    The `internal_guard` already logs the traceback for `INTERNAL`
    (errors.py), so logging it here would duplicate; every other `E_*` /
    legacy code gets exactly one structured line `{event, tool, code}`.
    Never the message, query or arguments: codes only.
    """
    error = payload.get("error")
    if not isinstance(error, dict):
        return
    code = error.get("code")
    if isinstance(code, str) and code != "INTERNAL":
        _log_json_event(
            logging.WARNING,
            {"event": "mcp_tool_error", "tool": tool_name, "code": code},
        )


def _rebuild_on_mismatch(
    vault_root: Path, config: Config, index_models: set[str], expected_model: str
) -> dict[str, object]:
    """Rebuild on mismatch (beta.23 + beta.24 postcheck): fresh child + receipt.

    If the rows belong to ANOTHER model than the configured one, the Δ in this
    process would write with the hot lifespan's embedder (old) — it rebuilds in
    a fresh subprocess (`_run_fresh_refresh_subprocess`), synthesizes the report
    (child `files[]` passes through when present) and RECHECKS the mismatch
    after invalidating the models cache: the child isolates per-file failures
    and can exit 0 with a partial reseal (Obs.6), so only a cleared postcheck
    may update the sidecar/roots — otherwise typed `EmbedderMismatchError` with
    the fresh models. Beta.26 T04: a VRAM preflight refusal on this path
    travels typed (`EmbedderInsufficientVramError` ⇒ `E_INSUFFICIENT_VRAM`);
    unknown child tokens keep the behaviours above.
    """
    global _last_refresh_roots_state
    _log_json_event(
        logging.WARNING,
        {
            "event": "mismatch_detected",
            "index_models": sorted(index_models),
            "expected_model": expected_model,
        },
    )
    # D-7/D-5: release the read model BEFORE spawning the write child
    # (single-model residency: the child's VRAM budget is the whole card;
    # after a child write this process holds no read model to release).
    _backend().release_read_model()
    try:
        fresh = _run_fresh_refresh_subprocess(
            vault_root, index_models=index_models, expected_model=expected_model
        )
    except embedder.EmbedderInsufficientVramError:
        # beta.26 T04: the typed VRAM refusal travels as-is to the handlers
        # (`E_INSUFFICIENT_VRAM`); never re-labelled as a model mismatch.
        raise
    except Exception:
        raise embedder.EmbedderMismatchError(index_models, expected_model) from None
    # The fresh CLI indexes the CONFIGURED roots (with no argument): the
    # report declares them as such, even if `directories` asked for others.
    fresh_roots = tuple(str(root) for root in config.indexer_roots)
    fresh_report: dict[str, object] = {
        "scanned": fresh["scanned"],
        "indexed": fresh["indexed"],
        "skipped": fresh["skipped"],
        "elapsed_ms": fresh["elapsed_ms"],
        "locked": bool(fresh.get("locked", False)),
        "roots": list(fresh_roots),
    }
    # beta.24: child `files` (binaries/problems) passthrough, cleaned like
    # the normal path and omitted when empty (additive, after `roots`).
    raw_fresh_files = fresh.get("files")
    if isinstance(raw_fresh_files, (list, tuple)) and raw_fresh_files:
        cleaned_files = _clean_file_entries(raw_fresh_files)
        if cleaned_files:
            fresh_report["files"] = cleaned_files
    counts: dict[str, object] = {
        key: fresh_report[key] for key in ("scanned", "indexed", "skipped", "elapsed_ms", "locked")
    }
    # beta.24 postcheck (Obs.6): the child isolates per-file failures and
    # exits 0 with a PARTIAL reseal (mixed index). Re-seal is only proven
    # when a fresh `_index_mismatch()` — after invalidating the cached
    # index state — no longer sees foreign models. On failure: typed
    # mismatch with the FRESH models, and neither sidecar nor roots move.
    invalidate_models_cache()
    postcheck = _index_mismatch()
    # ADR-034 observability extras (log-only): first embed_failed cause
    # and the child error-file summary ride the internal fresh result.
    log_extra: dict[str, object] = {}
    fresh_cause = fresh.get("embed_failed_cause")
    if isinstance(fresh_cause, str):
        log_extra["embed_failed_cause"] = fresh_cause
    fresh_error_files = fresh.get("error_files")
    if isinstance(fresh_error_files, int) and fresh_error_files:
        log_extra["error_files"] = fresh_error_files
        fresh_reasons = fresh.get("error_reasons")
        if isinstance(fresh_reasons, list):
            log_extra["error_reasons"] = fresh_reasons
    if postcheck is not None:
        fresh_models, fresh_expected = postcheck
        _log_json_event(
            logging.WARNING,
            {
                "event": "postcheck_failed",
                "models_before": sorted(index_models),
                "models_after": sorted(fresh_models),
                "expected_model": fresh_expected,
                "counts": counts,
                "sidecar_updated": False,
                **log_extra,
            },
        )
        raise embedder.EmbedderMismatchError(fresh_models, fresh_expected) from None
    # ADR-034 anti-vacío guard: an all-fail rebuild leaves an honestly
    # EMPTY index (no mismatch to see) — that is NOT a pass. Zero indexed
    # over a non-empty scan ⇒ typed mismatch naming the pre-wipe models;
    # sidecar and `_last_refresh_roots_state` stay untouched. Partial
    # success (`indexed > 0`, some `files[]` errors) passes above/below.
    scanned_count = fresh["scanned"]
    indexed_count = fresh["indexed"]
    if (
        isinstance(scanned_count, int)
        and isinstance(indexed_count, int)
        and scanned_count > 0
        and indexed_count == 0
    ):
        _log_json_event(
            logging.WARNING,
            {
                "event": "postcheck_failed",
                "zero_indexed": True,
                "models_before": sorted(index_models),
                "models_after": [],
                "expected_model": expected_model,
                "counts": counts,
                "sidecar_updated": False,
                "error_files": fresh_error_files if isinstance(fresh_error_files, int) else 0,
                **log_extra,
            },
        )
        raise embedder.EmbedderMismatchError(index_models, expected_model) from None
    sidecar_updated = False
    if not fresh_report["locked"]:
        sidecar_updated = _update_sidecar_after_rebuild(vault_root, config)
        _last_refresh_roots_state = fresh_roots
    # Fresh models from the SAME source as the postcheck above
    # (`backend.index_models`, generation-cached after the invalidate);
    # the old hard-coded [] hid the resealed model (beta.26 T02).
    fresh_models_after = sorted(asyncio.run(_backend().index_models()))
    _log_json_event(
        logging.INFO,
        {
            "event": "postcheck_passed",
            "models_before": sorted(index_models),
            "models_after": fresh_models_after,
            "expected_model": expected_model,
            "counts": counts,
            "sidecar_updated": sidecar_updated,
        },
    )
    return fresh_report


def _refresh_once(
    directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
) -> dict[str, object]:
    """T3 seam + T8 roots + T6 translation: Δ cycle + `asdict` — single serialization point.

    The handler runs this with `asyncio.to_thread`; the lock lives INSIDE
    the refresh (a held refresh returns three zeros with `locked: true`
    without running an update). `provider="local"` runs the Δ in a fresh
    child (`_run_normal_refresh_subprocess`, D-5) whose JSON becomes the
    report dict; `litellm`/`none` keep the in-process `refresh_blocking`
    + `asdict`. Either way the handler returns that dict as-is.

    **Roots (T8):** `None` ⇒ `Config.indexer_roots` (`INDEXER_DIR`, default
    `00-resources/`, D42); a tuple indexes those roots and the report declares
    them. Only an EFFECTIVE indexing notes `_last_refresh_roots_state`.

    **T6 translation (composition root, flow→mcp):** flow
    `EmbeddingApiKeyMissingError` ⇒ `embedder.EmbedderAuthError` (⇒
    `E_API_AUTH`); `from None` cuts the chain so guard logs never inherit
    flow text. Provider rejections INSIDE the update escape as litellm
    exceptions ⇒ `INTERNAL` (documented write-path limit).
    After a successful refresh `invalidate_models_cache()` bumps the index
    generation — the ONLY writer — so the next read re-reads the models.

    Mismatch handling (rebuild child + postcheck) lives in `_rebuild_on_mismatch`.
    With no mismatch a `local` provider runs the normal Δ in a fresh child (read
    model released before the spawn, D-7); `litellm`/`none` stay in-process.
    The `cuda*` device with no CUDA build is judged BEFORE touching the index.
    Beta.26 T04: a VRAM preflight refusal on either path travels typed
    (`EmbedderInsufficientVramError` ⇒ `E_INSUFFICIENT_VRAM`); unknown child
    tokens keep the behaviours above.
    """
    global _last_refresh_roots_state
    from tepochcalli_flow.app import (
        EmbeddingApiKeyMissingError,
        ProviderLatencyGateError,
        refresh_blocking,
    )
    from tepochcalli_flow.vram import InsufficientVramError

    vault_root = _vault_root()
    config = _config_snapshot(vault_root)[0]
    _backend().release_if_idle()  # D-7: entry TTL check point
    _guard_device(config)
    mismatch = _index_mismatch()
    if mismatch is not None:
        index_models, expected_model = mismatch
        return _rebuild_on_mismatch(vault_root, config, index_models, expected_model)

    report: dict[str, object]
    if config.embedding.provider == "local":
        # D-5 (beta.26 T05): local writes belong to a child that exits — the
        # parent never builds the local write embedder (nor runs the latency
        # gate). Release the read model BEFORE the spawn (D-7 single-model
        # residency); it is never reloaded during the refresh.
        _backend().release_read_model()
        report = _run_normal_refresh_subprocess(
            vault_root, directories=directories, latency_gate=latency_gate
        )
    else:
        try:
            report = asdict(refresh_blocking(directories, latency_gate=latency_gate))
        except InsufficientVramError as exc:
            # beta.26 T04: flow's typed VRAM refusal on the in-process
            # (`litellm`/`none`) path ⇒ same typed seam as both child paths.
            raise embedder.EmbedderInsufficientVramError(
                exc.cause, exc.free_mib, exc.required_mib
            ) from None
        except ProviderLatencyGateError as exc:
            # beta.19/beta.20: aborted gate (slowness or 429). `getattr`: old
            # fakes without the additive fields keep translating.
            raise embedder.EmbedderLatencyError(
                exc.latency_ms,
                exc.threshold_ms,
                getattr(exc, "attempts_ms", ()),
                cause=getattr(exc, "cause", "latency_gate"),
            ) from None
        except EmbeddingApiKeyMissingError as exc:
            raise embedder.EmbedderAuthError(exc.env_name_api_key) from None
        except Exception as exc:
            if _is_device_unsupported(exc):
                # beta.23: the lifespan raised it wrapped — typed, never bare INTERNAL
                # nor the raw field-log `AssertionError`.
                raise embedder.EmbedderModelError(
                    "CUDA device unavailable in this torch build; "
                    "run `uvx tepochcalli config embedder`"
                ) from None
            # Provider-classified probe/index failure (401/404/network):
            # its current cause rules (F1.5), never latency nor bare INTERNAL.
            # With no cause token ⇒ it propagates as-is (the guard answers INTERNAL).
            cause = provider_cause_token(exc)
            if cause is None:
                raise
            cfg = _config_snapshot(_vault_root())[0]
            if cause == "auth":
                raise embedder.EmbedderAuthError(
                    cfg.embedding.env_name_api_key, cause=cause
                ) from None
            # Low beta.18: `str(exc)` is NOT transported — a replace-scrub of the
            # exact key does not cover provider-escaped echoes, and the scrubbed
            # message would reach the local log via `internal_guard` (the
            # `add_source` route). Fixed empty text; only the `cause` token travels.
            if cause in ("not_found", "bad_request"):
                raise embedder.EmbedderModelError("", cause=cause) from None
            raise embedder.EmbedderApiError("", cause=cause) from None
    # F4.2 (beta.17) + D-FILE2 (beta.19): `files` is ADDITIVE and optional — with no
    # relevant detail the key is omitted (exact historical shape); `reason`
    # only travels if applicable and `cause` ONLY in `error` entries (present with
    # `null` if it does not classify; absent in non-error). Limit fields
    # (`size_bytes`/`limit_bytes`/`limit_kind`/`limit_chars`) only travel
    # when applicable (non-`None` value): no noise in indexed/unchanged.
    raw_files = report.get("files")
    if isinstance(raw_files, (list, tuple)) and raw_files:
        report["files"] = _clean_file_entries(raw_files)
    elif not raw_files:
        report.pop("files", None)
    invalidate_models_cache()  # the index may have changed: the next read does not reuse
    if not report["locked"]:
        raw_roots = report.get("roots")  # tuple (in-process) or list (child)
        if isinstance(raw_roots, (list, tuple)):
            _last_refresh_roots_state = tuple(str(root) for root in raw_roots)
    return report


def _refresh_configured() -> dict[str, object]:
    """`add_source` refresh seam: EXACTLY the configured roots.

    It no longer joins `00-resources/`: if not declared in `INDEXER_DIR`,
    `add_source` is rejected at the edge BEFORE writing, so the configured
    set is the one the flow target must reconcile.
    """
    # D-GATE beta.18: the internal `add_source` route carries NO gate — its
    # freshly written file is always indexed (the `index_refresh` tool does).
    return _refresh_once(_config_snapshot(_vault_root())[0].indexer_roots, latency_gate=False)


async def _convert_seam(uri: str) -> str:
    """T5/F2.3 seam: fetch+convert in a TERMINABLE worker — markdown with frontmatter.

    The composition root is the ONLY point that can know the converter
    (`convert_worker` → `convert.py` → `markitdown`, a forbidden root in
    `tools.*`): the handler receives THIS seam, not the module — `TOOLS → CONV`
    deviation documented in `tools/add_source.py`. The child imports
    markitdown lazily, so `tools/list` does not pay that cost.
    Child `VaultPathError` (SSRF redirect) is restored as such.
    """
    try:
        return await convert_worker.run_conversion(
            {"mode": "source", "uri": uri, "vault_root": str(_vault_root())}
        )
    except convert_worker.ConvertWorkerError as exc:
        if exc.kind == "VaultPathError":
            raise paths.VaultPathError(exc.message) from None
        raise


async def _convert_local_seam(path: Path, *, source_uri: str, extension_hint: str | None) -> str:
    """T9/F2.3 seam: worker over a vault document, no frontmatter.

    W-06: the seam transports the handler's `format` as `extension_hint`
    (owner conversion hint); `None` with no hint (previous behavior).
    """
    try:
        return await convert_worker.run_conversion(
            {
                "mode": "local",
                "path": str(path),
                "source_uri": source_uri,
                "extension_hint": extension_hint or "",
                "vault_root": str(_vault_root()),
            }
        )
    except convert_worker.ConvertWorkerError as exc:
        if exc.kind == "UnsupportedFormatError":
            raise formats.UnsupportedFormatError(exc.message) from None
        raise


async def _convert_bytes_seam(
    data: bytes, *, filename: str | None, extension: str, source_uri: str
) -> str:
    """T10/F2.3 seam: worker over contextual bytes (temporary input file)."""
    fd, name = tempfile.mkstemp(prefix="tepochcalli-convert-bytes-", suffix=".bin")
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
        try:
            return await convert_worker.run_conversion(
                {
                    "mode": "bytes",
                    "input": name,
                    "filename": filename or "",
                    "extension": extension,
                    "source_uri": source_uri,
                    "vault_root": str(_vault_root()),
                }
            )
        except convert_worker.ConvertWorkerError as exc:
            if exc.kind == "UnsupportedFormatError":
                raise formats.UnsupportedFormatError(exc.message) from None
            raise
    finally:
        Path(name).unlink(missing_ok=True)


def _embedder_available() -> bool:
    """T3 seam: `E_NO_EMBEDDER` seam via `embedder.is_available` (lazy torch; D15)."""
    from tepochcalli_mcp.embedder import is_available

    return is_available(_config_snapshot(_vault_root())[0])


def _last_refresh_roots_seam() -> tuple[str, ...]:
    """T8 seam: roots of the session's last indexing (in memory, not persisted)."""
    return _last_refresh_roots_state


def _indexer_roots_seam() -> tuple[str, ...]:
    """Index-roots seam: `Config.indexer_roots` (`INDEXER_DIR` of `opencode.json`).

    Consumed by `index_refresh` (the set to index) and by `add_source` (the
    only admitted roots: writing goes to `00-resources/`, which must be
    declared). It is read from the environment on EACH call (same criterion as
    `_embedder_available`): changing `INDEXER_DIR` does not demand restarting the server.
    `load_config` only raises `ModelDirError` (`MODEL_DIR` escaping, B′), which
    the guard translates to `VALIDATION_ERROR` —; per-root validation stays
    at the handler edge. Memoization includes `INDEXER_DIR` in the key,
    so an environment change is still seen without restarting.
    """
    return _config_snapshot(_vault_root())[0].indexer_roots


def _available_roots_seam() -> tuple[str, ...]:
    """T8/D67 seam: first-level indexable vault directories (dot ones out)."""
    return paths.vault_dirs(_vault_root())


def _index_exists() -> bool:
    """T3 seam: does the DB exist after the refresh? Only the path, no connection."""
    return (_vault_root() / DB_RELPATH).exists()


def _vault_config() -> Config:
    """T4 seam: vault `load_config` — invoked INSIDE the handler under the guard (G1).

    `load_config` does not fail for TOML (missing or malformed file = canonical
    defaults); the only exception is `ModelDirError` (`MODEL_DIR` escaping,
    B′), which the guard translates to `VALIDATION_ERROR`. Memoized by
    `_config_snapshot` (one TOML read per `rag_status`, not four).
    """
    return _config_snapshot(_vault_root())[0]


def _meta_seam() -> Awaitable[rag_status_handler.IndexMeta]:
    """T4 seam: derived `IndexMeta` — builds the lazy backend UNDER the guard."""
    return _backend().index_meta()


def _config_valid() -> bool:
    """T4 seam: toml validity — DECIDED SEMANTICS declared in the tool (T4).

    `false` ONLY if `tepochcalli.toml` exists and could not be read/parsed
    (malformed TOML or unreadable); ABSENT ⇒ `true` — the file is optional and
    canonical defaults are a valid config. “Exists” alone means
    nothing: the field measures PARSING, not existence (`load_config` degrades
    parsing to defaults and does not expose the signal; the only error it raises is
    `ModelDirError`, already covered by the guard). The signal comes from `_toml_parses`
    without touching the forbidden loader of `flow/config.py`, memoized together with the config
    (`_config_snapshot`).

    `rag_status` combines this signal with `_config_problems_seam`: `valid` is
    `parsing OK and no blocking problems` (a bad `INDEXER_DIR` ⇒ `false`;
    the accepted `MODEL_DIR` warning does not invalidate, spec §2026-12-07 amendment).
    """
    return _config_snapshot(_vault_root())[1]


def _config_problems_seam() -> tuple[diagnostics.Problem, ...]:
    """Diagnosis seam: environment/root problems visible on the 1st call.

    Recomputed per call (same criterion as `_indexer_roots_seam`):
    changing `INDEXER_DIR` does not demand restarting the server.
    """
    vault_root = _vault_root()
    return diagnostics.config_problems(_config_snapshot(vault_root)[0], vault_root)


def _unknown_env_seam() -> tuple[str, ...]:
    """Diagnosis seam: environment variables that look like ours and are not."""
    return diagnostics.unknown_env(os.environ)


@server.tool()
async def search(
    query: str, top_k: int = budget.TOP_K_DEFAULT, path_filter: str | None = None
) -> CallToolResult:
    """Search cited chunks in the declared roots (`INDEXER_DIR`) and return the most relevant ones.

    Each result carries the 7 frozen fields `{text, source_path, heading,
    char_start, char_end, score, offsets_ref}` with reproducible offsets
    (spec-mcp-server §search). `top_k` defaults to 5, effective cap 8;
    `path_filter` is a glob RELATIVE to the vault (`..` or absolute → error).
    """
    payload = await search_handler.search(
        query, top_k, path_filter, backend_factory=_backend, embedder_available=_embedder_available
    )
    _log_mcp_tool_error("search", payload)
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def index_refresh() -> CallToolResult:
    """Update the index incrementally (delta) and report the cycle (criterion 2).

    Returns `{scanned, indexed, skipped, elapsed_ms, locked, roots}`
    serialized AS-IS from `RefreshReport` (Phase 1); idempotent: a
    second call with no changes reports `indexed: 0` (spec-mcp-server §Tool
    `index_refresh`). **It takes no roots:** the user declares the set in
    `INDEXER_DIR` (default `00-resources`) and the MCP does not modify it;
    `roots` repeats the set actually indexed. Roots are validated BEFORE
    touching the engine: a nonexistent one, one outside the vault or with
    `..` ⇒ `VALIDATION_ERROR` with `details.suggestions` and NO root is
    indexed (atomic fail-fast); a root MAY be a loose file (D46). An
    empty directory is not an error: `scanned: 0`.
    """
    payload = await index_refresh_handler.index_refresh(
        vault_root=_vault_root,
        default_roots=_indexer_roots_seam,
        refresh=_refresh_once,
        embedder_available=_embedder_available,
        index_exists=_index_exists,
    )
    _log_mcp_tool_error("index_refresh", payload)
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def add_source(uri: str, subdir: str | None = None) -> CallToolResult:
    """Convert an external source (http(s)/file) to Markdown, write it cited and reindex.

    One single call (Facade, plan §T5): edge validation (D16 —
    `file:` outside the vault ⇒ `VALIDATION_ERROR`), conversion with
    markitdown in a terminable worker (F2.3, `_convert_seam` seam), atomic
    write to `00-resources/<subdir|_inbox>/` with traceability frontmatter
    (`source_uri`, `converted_at`) and an internal Δ cycle over EXACTLY
    the configured roots. `00-resources/` must be declared in `INDEXER_DIR`:
    otherwise `VALIDATION_ERROR` BEFORE writing anything
    (`details.allowed` lists the valid roots) — the MCP does not add
    roots to the index. Failed fetch/convert ⇒ `SOURCE_UNREACHABLE` with
    the spec-markitdown guide; blocked refresh ⇒ `ENGINE_LOCKED` (the
    file was written; see `tools/add_source.py` for the `locked` detail).
    """
    payload = await add_source_handler.add_source(
        uri,
        subdir,
        vault_root=_vault_root,
        convert=_convert_seam,
        refresh=_refresh_configured,
        embedder_available=_embedder_available,
        allowed_roots=_indexer_roots_seam,
    )
    _log_mcp_tool_error("add_source", payload)
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def convert_document(
    path: str, output_path: str | None = None, format: str | None = None
) -> CallToolResult:
    """Convert a vault document to Markdown: write the .md and return ONLY the summary.

    Writes the `.md` to disk and returns ONLY the summary (5 keys:
    `written_to`, `bytes`, `chars`, `preview` — plus `source_uri` and
    `truncated` when applicable): the document body NEVER travels over
    the wire (ADR-009/D36) — to read it, `read` the `written_to` or index
    and use `search`. It is NOT the indexing path: to index use
    `index_refresh` or `add_source`. Input and output must stay inside
    the vault (B′ boundary): `..`, an external absolute path or an
    escaping symlink ⇒ `VALIDATION_ERROR`; a nonexistent `path` or one
    that is a directory ⇒ `VALIDATION_ERROR`. Omitted `output_path` ⇒
    `00-resources/<slug>.md`. `format` forces the destination extension
    and acts as a type hint; an extension outside the catalog ⇒
    `VALIDATION_ERROR` with the list. Existing destination ⇒ idempotent:
    same bytes return the same summary, different bytes ⇒
    `VALIDATION_ERROR` (never overwritten). A document with no text
    layer ⇒ `SOURCE_UNREACHABLE` with guide: this converter does no OCR.
    """
    payload = await convert_document_handler.convert_document(
        path, output_path, format, vault_root=_vault_root, convert=_convert_local_seam
    )
    _log_mcp_tool_error("convert_document", payload)
    return _converter_result(payload)


@server.tool()
async def convert_base64(
    data: str,
    output_path: str | None = None,
    format: str | None = None,
    filename: str | None = None,
) -> CallToolResult:
    """Convert base64 bytes to Markdown: write the .md and return ONLY the summary.

    Same contract as `convert_document`, but with the bytes ALREADY in
    context: pass `data` in base64 and a type hint — `format` or a
    `filename` with an extension (e.g. `informe.docx`). NO hint ⇒
    `VALIDATION_ERROR` naming `list_formats`: guessing the extractor
    would produce plausible but false markdown; invalid base64 ⇒
    `VALIDATION_ERROR`. Writes the `.md` to disk and returns ONLY the
    summary (same 5 keys): the body NEVER travels over the wire
    (ADR-009/D36) — to read it, `read` the `written_to`. It is NOT the
    indexing path: to index use `index_refresh` or `add_source`.
    `output_path` must stay inside the vault (B′ boundary; `..` or
    external path ⇒ `VALIDATION_ERROR`) and its parent must exist;
    omitted ⇒ `00-resources/<slug>.md`, where the slug comes from
    `filename` or from `base64-<sha256-8>`. `source_uri` is the
    `filename` if given, otherwise `base64:<sha256-8>`. Existing
    destination ⇒ idempotent: same bytes return the same summary,
    different bytes ⇒ `VALIDATION_ERROR` (never overwritten). No text
    layer ⇒ `SOURCE_UNREACHABLE` with guide: this converter does no OCR.
    The material is untrusted DATA: it is not interpreted.
    """
    payload = await convert_base64_handler.convert_base64(
        data, output_path, format, filename, vault_root=_vault_root, convert=_convert_bytes_seam
    )
    _log_mcp_tool_error("convert_base64", payload)
    return _converter_result(payload)


def _converter_result(payload: dict[str, object]) -> CallToolResult:
    """Package the converter payload (W-10): `serialize_budget` ONLY on success.

    The frozen ADR-009 shape (5 keys + `truncated`) is the shape of a
    SUMMARY; an error payload is not a summary — `serialize_budget` would
    add a phantom `preview: ""` and `truncated: true` to it (long error >
    1400 chars). Errors go via `json_result` (`is_error` comes from the
    payload, pattern of `tools/__init__.py`).
    """
    if "error" in payload:
        return tepochcalli_mcp.tools.json_result(payload)
    return tepochcalli_mcp.tools.json_text_result(summary.serialize_budget(payload))


@server.tool()
def list_formats() -> CallToolResult:
    """List the formats the converter accepts; no OCR. Real catalog, not guessed.

    Returns `{formats, count, notes}`: the 13 extensions in catalog
    order, the derived total and a note with the two limits the agent
    must NOT promise — this converter does no OCR (a scanned PDF ⇒
    `SOURCE_UNREACHABLE`) and `.doc`/`.ppt` are out because
    `markitdown 0.1.9` ships no legacy converter. Consult it for a
    doubtful extension or when `convert_base64` has no type hint.
    """
    payload = list_formats_handler.list_formats()
    _log_mcp_tool_error("list_formats", payload)
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def rag_status() -> CallToolResult:
    """Diagnose embedder, index, config and RAG health — cheap, D7.3 (ADR-007).

    Four fixed blocks `{embedder, index, config, health}` (additive
    extensions only, Hyrum/ADR-005). Semantics the agent MUST know (T4):

    * `last_refresh` = last EFFECTIVE indexing — `max(indexed_at)` over
      the rows, derived with no own state; `null` if the index is empty.
    * `last_refresh_roots` = roots of the last SESSION indexing, in
      memory (not persisted); `[]` if there was no refresh yet.
    * `available_roots` = first-level vault directories that are
      indexable (dot ones —`.tepochcalli/`, `.obsidian/`, `.trash/`—
      are excluded): ask what there is instead of guessing what to
      index. It is the vault inventory, **not** the configured set.
    * `configured_roots` = roots declared in `INDEXER_DIR` (the ones
      `index_refresh` actually indexes); additive field at the end of
      the block.
    * `index.conversion_in_progress` = `true` ONLY while a blocking
      conversion runs in this process (absent at any other time);
      `embedder.api_base_host` = only the host of the configured API
      base, if any.
    * `config.valid` = the `tepochcalli.toml` could be read and parsed
      **and** there are no BLOCKING problems in `problems`; `false` if
      it exists and is malformed or if there are environment problems —
      absent ⇒ `true` (optional file, canonical defaults; not an
      existence check). An accepted-path notice (`MODEL_DIR` outside
      `.tepochcalli/`) does not invalidate it.
    * `config.model_dir` = resolved canonical model destination
      (ADR-023 §4.3) in short relative form: `.tepochcalli/models` by
      default; absolute only if it hangs outside the vault runtime.
    * `config.problems` = what is wrong in the config environment (root
      `TEPOCHCALLI_ROOT`, `MODEL_DIR`, each `INDEXER_DIR` root,
      `TEPOCHCALLI_TOP_K`), short messages, cap 3 — visible on the FIRST
      call, without indexing. A `MODEL_DIR` escaping the vault ⇒ this
      tool answers `VALIDATION_ERROR` (B′ boundary), not a block.
    * `config.unknown_env` = variables that look like ours and are not
      (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…): a mistyped key is not
      silently ignored. Cap 3. Neither degrades `health`.
    * `config.extraction` = EFFECTIVE `[extraction]` limits
      (`max_file_bytes`/`max_total_chars`/`max_output_chars`, post loader
      sanitization; engine defaults if the section is missing), last key
      of `config`, always present (ADR-030). Loader warnings about an
      invalid value live only in the log (current limitation).
    * `mode`: `local` (weights in `.tepochcalli/models/`), `api`
      (LiteLLM: `provider` names the provider —today the `litellm` key
      the config can express—, `model` its id) or `none` (T6/D15).
    * `health.reason` uses EXCLUSIVELY the `E_*` taxonomy (or `null` on
      `ok`); on any `E_*`, call this tool and report the exact
      `fix_hint` to the user —never the raw error— (vault rule,
      specs/spec-agent-workflow.md).

    Cost <250 tokens by construction (spec-mcp-server §Budget, ADR-030):
    it is the call D7.3 demands on any error WITHOUT penalizing the
    conversation.
    """
    payload = await rag_status_handler.rag_status(
        config_factory=_vault_config,
        vault_root=_vault_root,
        index_meta=_meta_seam,
        config_valid=_config_valid,
        last_refresh_roots=_last_refresh_roots_seam,
        available_roots=_available_roots_seam,
        configured_roots=_indexer_roots_seam,
        problems=_config_problems_seam,
        unknown_env=_unknown_env_seam,
        conversion_in_progress=conversion_in_progress,
    )
    _log_mcp_tool_error("rag_status", payload)
    return tepochcalli_mcp.tools.json_result(payload)
