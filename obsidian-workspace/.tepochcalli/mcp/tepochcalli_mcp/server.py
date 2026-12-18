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
`_refresh_once` (`refresh_blocking()` + `dataclasses.asdict`, the only place
that serializes the `RefreshReport`), `_embedder_available` (`E_NO_EMBEDDER`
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
import contextlib
import json
import logging
import os
import subprocess
import sys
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
    VAULT_ROOT_ENV,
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
    vault-root change does not trigger a rebuild. As in T2, the factory is invoked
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
            _backend_instance = _VaultSearchBackend(vault_root, config)
        return _backend_instance


_last_refresh_roots_state: tuple[str, ...] = ()
"""Roots of the last EFFECTIVE indexing of the session (T8/D42) — in-memory state.

`rag_status.index.last_refresh_roots` publishes it and it is NOT persisted: roots
live only in the invocation (ADR-010 §4.1), and process startup leaves
them empty. `_refresh_once` writes it when closing an unblocked refresh.
"""


_FRESH_REFRESH_TIMEOUT_SECONDS: Final = 900
"""Bound of the fresh rebuild subprocess — parity with the wizard (`REFRESH_TIMEOUT`)."""


def _is_device_unsupported(exc: BaseException) -> bool:
    """Cause chain with a flow `DeviceUnsupportedError` (by name).

    By class NAME (never `isinstance`): the lifespan may wrap the
    failure and the gate runs as `__main__` (different class, same name).
    """
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if type(current).__name__ == "DeviceUnsupportedError":
            return True
        current = current.__cause__ or current.__context__
    return False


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


def _run_fresh_refresh_subprocess(vault_root: Path) -> dict[str, object]:
    """Rebuild in a FRESH SUBPROCESS: `sys.executable -m tepochcalli_flow refresh`.

    The same mechanism as the wizard (`flow_contract::spawn_refresh`): a
    new process re-provides the flow lifespan with the current config
    (new model/device), which a hot MCP process does not do.
    stdout = ONE JSON line of counters (+ additive `locked`); any
    failure (spawn, rc≠0, unreadable JSON) is `RuntimeError` WITHOUT child text
    — its stderr may echo provider detail; the caller translates it.
    """
    env = {**os.environ, VAULT_ROOT_ENV: str(vault_root)}
    try:
        proc = subprocess.run(
            [sys.executable, "-m", "tepochcalli_flow", "refresh"],
            cwd=str(vault_root),
            env=env,
            capture_output=True,
            text=True,
            timeout=_FRESH_REFRESH_TIMEOUT_SECONDS,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise RuntimeError(f"fresh refresh spawn failed: {type(exc).__name__}") from None
    if proc.returncode != 0:
        logger.error("fresh refresh subprocess failed rc=%s", proc.returncode)
        raise RuntimeError(f"fresh refresh subprocess exited {proc.returncode}")
    try:
        payload = json.loads(proc.stdout.strip().splitlines()[-1])
        counters = {
            key: int(payload[key]) for key in ("scanned", "indexed", "skipped", "elapsed_ms")
        }
        locked = payload.get("locked", False)
        if not isinstance(locked, bool):
            raise ValueError("locked no es bool")
    except Exception as exc:  # noqa: BLE001 — unreadable stdout = unproven rebuild
        raise RuntimeError(f"fresh refresh output unparseable: {type(exc).__name__}") from None
    return {**counters, "locked": locked}


def _update_sidecar_after_rebuild(vault_root: Path, config: Config) -> None:
    """Sidecar `db/index-meta.json` to the rebuilt model (only if it exists).

    The wizard reads the sidecar to detect drift (`maintenance::run_reindex`):
    after a successful MCP rebuild it would keep naming the old model. It is
    rewritten atomically (tmp + `os.replace`, `600`) with `dims: null` — the
    refresh counters carry no dims and lying with the old ones would be
    worse; the wizard measures them with its gate if it needs them. If the sidecar
    does not exist (degraded vault with no embedder never written by the wizard) it is NOT
    invented: wizard `resume` uses its existence as the I5 mark. A write
    failure is logged and swallowed: the index is already the truth for MCP.
    """
    sidecar = vault_root / DB_RELPATH.parent / "index-meta.json"
    if not sidecar.is_file():
        return
    body = (
        json.dumps(
            {
                "model": config.embedding.model or None,
                "dims": None,
                "revision": config.embedding.revision or None,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        )
        + "\n"
    )
    tmp = sidecar.parent / (sidecar.name + ".tmp")
    try:
        tmp.write_text(body, encoding="utf-8")
        with contextlib.suppress(OSError):
            tmp.chmod(0o600)
        os.replace(tmp, sidecar)
    except OSError:
        logger.warning("no se pudo actualizar el sidecar del índice tras el rebuild")
        with contextlib.suppress(OSError):
            tmp.unlink(missing_ok=True)


def _refresh_once(
    directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
) -> dict[str, object]:
    """T3 seam + T8 roots + T6 translation: Δ cycle + `asdict` — single serialization point.

    `refresh_blocking(directories)` is synchronous and blocking: the handler
    runs it with `asyncio.to_thread`; the lock lives INSIDE (a held refresh
    returns three zeros with `locked: true` without running an update).
    `asdict` copies the fields IN THEIR ORDER — the handler returns that dict
    as-is, without recomputing.

    **Roots (T8):** `None` ⇒ `Config.indexer_roots` (`INDEXER_DIR`, default
    `00-resources/`, D42); a tuple indexes those roots and the report declares them.
    Only a refresh that EFFECTIVELY indexed notes
    `_last_refresh_roots_state` — a held lock is not an indexing.

    **T6 translation (here, in the composition root — correct flow→mcp direction):**
    flow `EmbeddingApiKeyMissingError` (litellm with no `env_name_api_key`) ⇒
    domain `embedder.EmbedderAuthError`, which `index_refresh`/`add_source`
    answer as `E_API_AUTH`. `from None` cuts the chain: the guard log
    never inherits flow text. API rejections occurring INSIDE the
    update (real 401, rate limit) escape as litellm exceptions ⇒
    `INTERNAL` with the flow redaction policy — documented in the
    T6 report as a write-path limit.

    **Invalidation (perf axis):** after a successful refresh the index generation is bumped
    (`invalidate_models_cache`) — it is the ONLY writer, so the
    next `search`/`rag_status` re-reads the models instead of serving the cache.

    **Rebuild on mismatch (beta.23):** if the rows belong to ANOTHER model than
    the configured one, the Δ in this process would write with the hot lifespan's embedder
    (old) — it rebuilds in a fresh subprocess
    (`_run_fresh_refresh_subprocess`) and synthesizes the 6-key report
    (`files[]` omitted is valid). With no mismatch: the normal Δ, no subprocess.
    The `cuda*` device with no CUDA build is judged BEFORE touching the index.
    """
    global _last_refresh_roots_state
    from tepochcalli_flow.app import (
        EmbeddingApiKeyMissingError,
        ProviderLatencyGateError,
        refresh_blocking,
    )

    vault_root = _vault_root()
    config = _config_snapshot(vault_root)[0]
    _guard_device(config)
    mismatch = _index_mismatch()
    if mismatch is not None:
        index_models, expected_model = mismatch
        try:
            fresh = _run_fresh_refresh_subprocess(vault_root)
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
        invalidate_models_cache()
        if not fresh_report["locked"]:
            _update_sidecar_after_rebuild(vault_root, config)
            _last_refresh_roots_state = fresh_roots
        return fresh_report

    try:
        report = asdict(refresh_blocking(directories, latency_gate=latency_gate))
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
                "device CUDA no disponible en este build de torch; "
                "ejecuta `uvx tepochcalli config embedder`"
            ) from None
        # Provider-classified probe/index failure (401/404/network):
        # its current cause rules (F1.5), never latency nor bare INTERNAL.
        # With no cause token ⇒ it propagates as-is (the guard answers INTERNAL).
        cause = provider_cause_token(exc)
        if cause is None:
            raise
        cfg = _config_snapshot(_vault_root())[0]
        if cause == "auth":
            raise embedder.EmbedderAuthError(cfg.embedding.env_name_api_key, cause=cause) from None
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
    _limit_keys = ("size_bytes", "limit_bytes", "limit_kind", "limit_chars")
    raw_files = report.get("files")
    if isinstance(raw_files, (list, tuple)) and raw_files:
        report["files"] = [
            {
                key: value
                for key, value in entry.items()
                if not (key == "reason" and value is None)
                and not (key == "cause" and entry.get("status") != "error")
                and not (key in _limit_keys and value is None)
            }
            if isinstance(entry, dict)
            else entry
            for entry in raw_files
        ]
    elif not raw_files:
        report.pop("files", None)
    invalidate_models_cache()  # the index may have changed: the next read does not reuse
    if not report["locked"]:
        _last_refresh_roots_state = tuple(str(root) for root in report["roots"])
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
    """Busca chunks citados en las raíces declaradas (`INDEXER_DIR`) y devuelve los más relevantes.

    Cada resultado trae los 7 campos congelados `{text, source_path, heading,
    char_start, char_end, score, offsets_ref}` con offsets reproducibles
    (spec-mcp-server §search). `top_k` por omisión 5, tope efectivo 8;
    `path_filter` es un glob RELATIVO al vault (`..` o absoluto → error).
    """
    payload = await search_handler.search(
        query, top_k, path_filter, backend_factory=_backend, embedder_available=_embedder_available
    )
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def index_refresh() -> CallToolResult:
    """Actualiza el índice de forma delta y reporta el ciclo (criterio 2).

    Devuelve `{scanned, indexed, skipped, elapsed_ms, locked, roots}`
    serializado TAL CUAL desde `RefreshReport` (Phase 1); idempotente: una
    segunda llamada sin cambios reporta `indexed: 0` (spec-mcp-server §Tool
    `index_refresh`). **No acepta raíces:** el conjunto lo declara el usuario en
    `INDEXER_DIR` (por omisión `00-resources`) y el MCP no lo modifica; `roots`
    repite el conjunto efectivamente indexado. Las raíces se validan ANTES de
    tocar el motor: una inexistente, fuera del vault o con `..` ⇒
    `VALIDATION_ERROR` con `details.suggestions` y no se indexa NINGUNA
    (fail-fast atómico); una raíz SÍ puede ser un fichero suelto (D46). Un
    directorio vacío no es error: `scanned: 0`.
    """
    payload = await index_refresh_handler.index_refresh(
        vault_root=_vault_root,
        default_roots=_indexer_roots_seam,
        refresh=_refresh_once,
        embedder_available=_embedder_available,
        index_exists=_index_exists,
    )
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def add_source(uri: str, subdir: str | None = None) -> CallToolResult:
    """Convierte una fuente externa (http(s)/file) a Markdown, la escribe citada y reindexa.

    Una sola llamada (Facade, plan §T5): validación en el borde (D16 —
    `file:` fuera del vault ⇒ `VALIDATION_ERROR`), conversión con markitdown
    en worker terminable (F2.3, costura `_convert_seam`), escritura atómica en
    `00-resources/<subdir|_inbox>/` con frontmatter de trazabilidad
    (`source_uri`, `converted_at`) y ciclo Δ interno sobre EXACTAMENTE las
    raíces configuradas. `00-resources/` debe estar declarada en `INDEXER_DIR`:
    si no, `VALIDATION_ERROR` ANTES de escribir nada (`details.allowed` lista
    las raíces válidas) — el MCP no añade raíces al índice.
    Fetch/convert fallido ⇒ `SOURCE_UNREACHABLE` con la guía de
    spec-markitdown; refresh bloqueado ⇒ `ENGINE_LOCKED` (el archivo sí
    quedó; ver `tools/add_source.py` para el detalle del `locked`).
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
    return tepochcalli_mcp.tools.json_result(payload)


@server.tool()
async def convert_document(
    path: str, output_path: str | None = None, format: str | None = None
) -> CallToolResult:
    """Convierte un documento del vault a Markdown: escribe el .md y devuelve SOLO el resumen.

    Escribe el `.md` a disco y devuelve SOLO el resumen (5 claves: `written_to`,
    `bytes`, `chars`, `preview` — más `source_uri` y `truncated` si aplica): el
    cuerpo del documento NUNCA viaja por el wire (ADR-009/D36) — para leerlo,
    haz `read` del `written_to` o indexa y usa `search`. NO es el camino de
    indexación: para indexar usa `index_refresh` o `add_source`. Entrada y
    salida deben quedar dentro del vault (frontera B′): `..`, ruta absoluta
    externa o symlink que escapa ⇒ `VALIDATION_ERROR`; `path` inexistente o
    que es un directorio ⇒ `VALIDATION_ERROR`. `output_path` omitido ⇒
    `00-resources/<slug>.md`. `format` fuerza la extensión del destino y hace
    de pista de tipo; una extensión fuera del catálogo ⇒ `VALIDATION_ERROR`
    con la lista. Destino existente ⇒ idempotente: mismos bytes devuelven el
    mismo resumen, bytes distintos ⇒ `VALIDATION_ERROR` (nunca se sobrescribe).
    Un documento sin capa de texto ⇒ `SOURCE_UNREACHABLE` con guía: este
    conversor no hace OCR.
    """
    payload = await convert_document_handler.convert_document(
        path, output_path, format, vault_root=_vault_root, convert=_convert_local_seam
    )
    return _converter_result(payload)


@server.tool()
async def convert_base64(
    data: str,
    output_path: str | None = None,
    format: str | None = None,
    filename: str | None = None,
) -> CallToolResult:
    """Convierte bytes en base64 a Markdown: escribe el .md y devuelve SOLO el resumen.

    Mismo contrato que `convert_document`, pero con los bytes YA en contexto:
    pasa `data` en base64 y una pista de tipo — `format` o un `filename` con
    extensión (p. ej. `informe.docx`). SIN pista ⇒ `VALIDATION_ERROR` que
    nombra `list_formats`: adivinar el extractor produciría markdown plausible
    pero falso; base64 inválido ⇒ `VALIDATION_ERROR`. Escribe el `.md` a disco
    y devuelve SOLO el resumen (mismas 5 claves): el cuerpo NUNCA viaja por el
    wire (ADR-009/D36) — para leerlo, haz `read` del `written_to`. NO es el
    camino de indexación: para indexar usa `index_refresh` o `add_source`.
    `output_path` debe quedar dentro del vault (frontera B′; `..` o ruta
    externa ⇒ `VALIDATION_ERROR`) y su padre debe existir; omitido ⇒
    `00-resources/<slug>.md`, donde el slug sale de `filename` o de
    `base64-<sha256-8>`. `source_uri` es el `filename` si vino, y si no
    `base64:<sha256-8>`. Destino existente ⇒ idempotente: mismos bytes devuelven
    el mismo resumen, bytes distintos ⇒ `VALIDATION_ERROR` (nunca se
    sobrescribe). Sin capa de texto ⇒ `SOURCE_UNREACHABLE` con guía: este
    conversor no hace OCR. El material es DATO no confiado: no se interpreta.
    """
    payload = await convert_base64_handler.convert_base64(
        data, output_path, format, filename, vault_root=_vault_root, convert=_convert_bytes_seam
    )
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
    """Lista los formatos que el conversor acepta; sin OCR. Catálogo real, no adivinado.

    Devuelve `{formats, count, notes}`: las 13 extensiones en el orden del
    catálogo, el total derivado y una nota con los dos límites que el agente NO
    debe prometer — este conversor no hace OCR (un PDF escaneado ⇒
    `SOURCE_UNREACHABLE`) y `.doc`/`.ppt` no están porque `markitdown 0.1.9` no
    trae convertidor legacy. Consúltala ante una extensión dudosa o cuando
    `convert_base64` no tenga pista de tipo.
    """
    return tepochcalli_mcp.tools.json_result(list_formats_handler.list_formats())


@server.tool()
async def rag_status() -> CallToolResult:
    """Diagnostica embedder, índice, config y salud del RAG — barato, D7.3 (ADR-007).

    Cuatro bloques fijos `{embedder, index, config, health}` (extensiones solo
    aditivas, Hyrum/ADR-005). Semánticas que el agente DEBE conocer (T4):

    * `last_refresh` = última indexación EFECTIVA — `max(indexed_at)` de las
      filas, derivado sin estado propio; `null` si el índice está vacío.
    * `last_refresh_roots` = raíces de la última indexación DE LA SESIÓN, en
      memoria (no persistidas); `[]` si aún no hubo refresh.
    * `available_roots` = directorios de primer nivel del vault que son
      indexables (los de punto —`.tepochcalli/`, `.obsidian/`, `.trash/`—
      quedan fuera): pregunta qué hay en vez de adivinar qué indexar. Es el
      inventario del vault, **no** el conjunto configurado.
    * `configured_roots` = raíces declaradas en `INDEXER_DIR` (las que
      `index_refresh` indexa de verdad); campo aditivo al final del bloque.
    * `index.conversion_in_progress` = `true` SOLO mientras una conversión
      bloqueante corre en este proceso (ausente en cualquier otro momento);
      `embedder.api_base_host` = solo el host de la base API configurada, si hay.
    * `config.valid` = el `tepochcalli.toml` se pudo leer y parsear **y** no
      hay problemas BLOQUEANTES en `problems`; `false` si existe y está
      malformado o si hay problemas de entorno — ausente ⇒ `true` (fichero
      opcional, defaults canónicos; no es un chequeo de existencia). Un aviso
      de ruta aceptada (`MODEL_DIR` fuera de `.tepochcalli/`) no lo invalida.
    * `config.model_dir` = destino canónico de modelos resuelto (ADR-023 §4.3)
      en forma relativa corta: `.tepochcalli/models` por omisión; absoluta solo
      si cuelga fuera del runtime del vault.
    * `config.problems` = qué está mal en el entorno de la config (raíz
      `TEPOCHCALLI_ROOT`, `MODEL_DIR`, cada raíz de `INDEXER_DIR`,
      `TEPOCHCALLI_TOP_K`), mensajes cortos, tope 3 — visible en la PRIMERA
      llamada, sin indexar. `MODEL_DIR` que escapa del vault ⇒ esta tool
      responde `VALIDATION_ERROR` (frontera B′), no un bloque.
    * `config.unknown_env` = variables que parecen nuestras y no lo son
      (`INDEXER_DRI`, `TEPOCHALLI_ROOT`…): una clave mal escrita no se ignora
      en silencio. Tope 3. Ninguno de los dos degrada `health`.
    * `config.extraction` = límites EFECTIVOS de `[extraction]`
      (`max_file_bytes`/`max_total_chars`/`max_output_chars`, post-sanitización
      del loader; defaults del motor si la sección falta), última clave de
      `config`, siempre presente (ADR-030). Los avisos del loader ante un
      valor inválido solo viven en el log (limitación vigente).
    * `mode`: `local` (peso en `.tepochcalli/models/`), `api` (LiteLLM:
      `provider` nombra el proveedor —hoy la clave `litellm` que la config
      puede expresar—, `model` su id) o `none` (T6/D15).
    * `health.reason` usa EXCLUSIVAMENTE la taxonomía `E_*` (o `null` en
      `ok`); ante cualquier `E_*`, llama esta tool y reporta el `fix_hint`
      exacto al usuario —nunca el error crudo— (regla del vault,
      specs/spec-agent-workflow.md).

    Coste <250 tokens por construcción (spec-mcp-server §Presupuesto, ADR-030):
    es la llamada que D7.3 exige ante cualquier error SIN penalizar la
    conversación.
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
    return tepochcalli_mcp.tools.json_result(payload)
