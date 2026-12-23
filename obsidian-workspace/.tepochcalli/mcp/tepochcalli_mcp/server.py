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
import re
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


_FRESH_REFRESH_TIMEOUT_SECONDS: Final = 3600
"""Bound of the fresh rebuild subprocess (beta.24: 900 → 3600 s).

Obs.6 measured a *partial* pass of 876,869 ms — inside the old bound — so a
full-corpus rebuild after a model swap must be allowed to finish; this is a
safety ceiling, not an expected duration (Obs.7).
"""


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


def _log_json_event(level: int, event: dict[str, object]) -> None:
    """One JSON object per log line (beta.24 richer failure logging).

    Goes through the existing `tepochcalli_mcp` logger (stderr + the rotating
    `.tepochcalli/logs/tepochcalli-rag.log` file configured in `__main__`);
    stdout stays JSON-RPC-exclusive. Callers scrub secrets and cap free text
    BEFORE building the event — this helper never receives raw child output,
    API keys, document content or query text. Logging must never break a
    tool call, so failures here are swallowed.
    """
    with contextlib.suppress(Exception):
        logger.log(level, "%s", json.dumps(event, ensure_ascii=False, separators=(",", ":")))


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


def _scrubbed_tail(text: str, secret: str | None) -> str:
    """Child text for the log only: key replaced (`***`, embedder pattern), ≤500 chars."""
    if secret:
        text = text.replace(secret, "***")
    return text[-500:]


def _scrubbed_line(line: str, secret: str | None) -> str:
    """ONE child line for the log only: key replaced (`***`), ≤300 chars."""
    if secret:
        line = line.replace(secret, "***")
    return line.strip()[:300]


def _first_embed_failed_cause(stderr_text: str, secret: str | None) -> str | None:
    """FIRST child stderr line with the Discarded/embed_failed cause (ADR-034).

    The child logs per-file embed failures as
    `Discarded <path>: embed_failed — <type>: <detail>` (flow `app.py`); the
    500-char stderr tail can truncate that cause away (beta.24 field proof).
    Log-only: the key is replaced (`***`) and the line capped at ~300 chars.
    `None` (field absent) when no such line exists. Never carries file
    content or keys by construction beyond the scrubbed provider detail.
    """
    for line in stderr_text.splitlines():
        if "Discarded" in line and "embed_failed" in line:
            return _scrubbed_line(line, secret)
    return None


def _first_refresh_failure_line(stderr_text: str, secret: str | None) -> str | None:
    """FIRST child `tepochcalli_flow refresh:` failure line, whole (beta.26 D-4).

    Scans the FULL stderr — not the 500-char tail, which truncated the very
    line explaining the failure: scrubbed via `_scrubbed_line`, ≤300 chars.
    `None` when no such line exists.
    """
    for line in stderr_text.splitlines():
        if "tepochcalli_flow refresh:" in line:
            return _scrubbed_line(line, secret)
    return None


def _child_cause_token(first_cause: str | None) -> str | None:
    """Return the closed cause token from the captured child line (beta.26).

    Mirrors the flow fragments minimally; anything unrecognised stays `None`
    (no token is invented — today's classification is preserved).
    """
    if first_cause is None:
        return None
    lowered = first_cause.lower()
    if any(
        fragment in lowered
        for fragment in (
            "outofmemoryerror",
            "out of memory",
            "cudaerrormemoryallocation",
            "e_insufficient_vram",
        )
    ):
        return "out_of_memory"
    if any(
        fragment in lowered
        for fragment in ("cudaerrornodevice", "no cuda device", "device unavailable")
    ):
        return "device_unavailable"
    return None


def _parse_child_vram_refusal(line: str | None) -> tuple[str, int, int] | None:
    """Parse the D-4 VRAM refusal from the captured child line (beta.26 T04).

    Returns `(cause, free_mib, required_mib)` ONLY when the closed token,
    a closed cause (`cause=...`, falling back to `_child_cause_token`) and
    BOTH integers parse; otherwise `None` — the caller keeps today's
    behaviour byte-for-byte (never fabricate numbers).
    """
    if line is None or "E_INSUFFICIENT_VRAM" not in line:
        return None
    cause_match = re.search(r"cause=(out_of_memory|device_unavailable)", line)
    cause = cause_match.group(1) if cause_match else _child_cause_token(line)
    free_match = re.search(r"free_mib=(\d+)", line)
    required_match = re.search(r"required_mib=(\d+)", line)
    if cause is None or free_match is None or required_match is None:
        return None
    return cause, int(free_match.group(1)), int(required_match.group(1))


def _child_phase(stderr_text: str, fallback: str) -> str:
    """LAST `phase=preflight|pass` token in the child stderr (beta.26)."""
    # Fallback when no phase= token exists: failed -> preflight, done -> pass.
    phase = fallback
    for match in re.finditer(r"phase=(preflight|pass)\b", stderr_text):
        phase = match.group(1)
    return phase


def _error_file_summary(raw_files: object) -> tuple[int, list[str]]:
    """`(error_count, reasons)` from the child `files` payload (log-only).

    Reasons are the stable tokens of `status == "error"` entries, in order,
    capped at 10 so a pathological corpus cannot bloat the log line.
    """
    if not isinstance(raw_files, list):
        return 0, []
    reasons: list[str] = []
    count = 0
    for entry in raw_files:
        if isinstance(entry, dict) and entry.get("status") == "error":
            count += 1
            reason = entry.get("reason")
            if isinstance(reason, str) and len(reasons) < 10:
                reasons.append(reason)
    return count, reasons


def _resolved_api_key(vault_root: Path) -> str | None:
    """Best-effort resolved key for log scrubbing (never logged itself)."""
    try:
        return _config_snapshot(vault_root)[0].embedding.resolve_api_key()
    except Exception:  # noqa: BLE001 — scrubbing is best-effort; a config error must not mask the real one
        return None


def _coerce_text(value: object) -> str:
    """`TimeoutExpired` may carry `output`/`stderr` as bytes or str (or None)."""
    if isinstance(value, bytes):
        return value.decode("utf-8", errors="replace")
    return value if isinstance(value, str) else ""


def _clean_file_entries(raw_files: list[object] | tuple[object, ...]) -> list[object]:
    """Wire cleaning of `files[]` entries (F4.2, shared by both refresh paths).

    `reason` only when applicable, `cause` only in `error` entries and the
    limit fields only when non-`None`: no noise in indexed/unchanged.
    """
    limit_keys = ("size_bytes", "limit_bytes", "limit_kind", "limit_chars")
    return [
        {
            key: value
            for key, value in entry.items()
            if not (key == "reason" and value is None)
            and not (key == "cause" and entry.get("status") != "error")
            and not (key in limit_keys and value is None)
        }
        if isinstance(entry, dict)
        else entry
        for entry in raw_files
    ]


def _run_fresh_refresh_subprocess(
    vault_root: Path,
    *,
    index_models: set[str] | None = None,
    expected_model: str | None = None,
) -> dict[str, object]:
    """Rebuild in a FRESH SUBPROCESS: `sys.executable -m tepochcalli_flow refresh --rebuild`.

    The `--rebuild` flag (ADR-034 wipe-then-rebuild) is passed ONLY here —
    this helper's sole caller is the mismatch path in `_refresh_once`.

    The same mechanism as the wizard (`flow_contract::spawn_refresh`): a
    new process re-provides the flow lifespan with the current config
    (new model/device), which a hot MCP process does not do.
    stdout = ONE JSON line of counters (+ additive `locked`, and `files`
    when the child reports binaries/problems — beta.24 passthrough);
    any failure (spawn, timeout, rc≠0, unreadable JSON) is `RuntimeError`
    WITHOUT child text — its stderr may echo provider detail; the caller
    translates it. Sole typed exception (beta.26 T04): a parsed D-4 VRAM
    refusal on rc≠0 raises `EmbedderInsufficientVramError` instead. Every
    failure kind is logged first as a `fresh_refresh_failed` JSON event
    (scrubbed, capped ≤500 chars, log
    only — never on the wire); success logs `fresh_refresh_done` with the
    counts. The cause kind/rc/tail live in the log; the wire keeps the
    historical `from None` behaviour. Beta.26 (log-only): both events also
    carry `pid`/`phase` and the child's whole `tepochcalli_flow refresh:`
    line (scrubbed, ≤300) plus its closed cause token.
    """
    secret = _resolved_api_key(vault_root)
    models = sorted(index_models) if index_models else None

    def _fail(
        kind: str,
        rc: int | None,
        tail_text: str,
        counts: dict[str, object],
        pid: int | None,
    ) -> None:
        first_cause = _first_refresh_failure_line(tail_text, secret)
        event: dict[str, object] = {
            "event": "fresh_refresh_failed",
            "kind": kind,
            "rc": rc,
            "pid": pid,
            "phase": _child_phase(tail_text, "preflight"),
            "first_cause": first_cause,
            "cause": _child_cause_token(first_cause),
            "stderr_tail": _scrubbed_tail(tail_text, secret),
            "index_models": models,
            "expected_model": expected_model,
            "counts": counts,
        }
        cause = _first_embed_failed_cause(tail_text, secret)
        if cause is not None:
            event["embed_failed_cause"] = cause
        _log_json_event(logging.WARNING, event)

    env = {**os.environ, VAULT_ROOT_ENV: str(vault_root)}
    # `Popen` (not `run`) only to expose the child pid for the log event;
    # timeout/kill/exception semantics are preserved exactly below.
    child_pid: int | None = None
    proc: subprocess.Popen[str] | None = None
    stdout_text = ""
    stderr_text = ""
    try:
        proc = subprocess.Popen(
            # ADR-034: `--rebuild` (wipe-then-rebuild) is passed ONLY here,
            # the mismatch fresh-rebuild subprocess; the normal Δ and the
            # wizard refresh never pass it.
            [sys.executable, "-m", "tepochcalli_flow", "refresh", "--rebuild"],
            cwd=str(vault_root),
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        child_pid = proc.pid
        stdout_text, stderr_text = proc.communicate(timeout=_FRESH_REFRESH_TIMEOUT_SECONDS)
    except subprocess.TimeoutExpired as exc:
        tail_text = _coerce_text(exc.stderr) or _coerce_text(exc.output)
        if proc is not None:
            # Kill & reap like `subprocess.run` does on timeout, then collect.
            try:
                proc.kill()
                _collected_out, collected_err = proc.communicate()
            except Exception:  # noqa: BLE001 — best-effort reap; the event stands
                pass
            else:
                if collected_err:
                    tail_text = collected_err
        _fail("timeout", None, tail_text, {}, child_pid)
        raise RuntimeError("fresh refresh timed out") from None
    except OSError as exc:
        _fail("spawn_failed", None, f"{type(exc).__name__}: {exc}", {}, child_pid)
        raise RuntimeError(f"fresh refresh spawn failed: {type(exc).__name__}") from None
    assert proc is not None  # noqa: S101 — the excepts above always raise
    err_text = stderr_text or ""
    if proc.returncode != 0:
        _fail("rc_nonzero", proc.returncode, err_text, {}, child_pid)
        # beta.26 T04: a parsed D-4 VRAM refusal travels typed (handlers map
        # it to `E_INSUFFICIENT_VRAM`); every other failure keeps the
        # historical bare `RuntimeError` → `E_MODEL_MISMATCH` behaviour.
        vram = _parse_child_vram_refusal(_first_refresh_failure_line(err_text, secret))
        if vram is not None:
            raise embedder.EmbedderInsufficientVramError(*vram) from None
        raise RuntimeError(f"fresh refresh subprocess exited {proc.returncode}")
    try:
        payload = json.loads(stdout_text.strip().splitlines()[-1])
        counters = {
            key: int(payload[key]) for key in ("scanned", "indexed", "skipped", "elapsed_ms")
        }
        locked = payload.get("locked", False)
        if not isinstance(locked, bool):
            raise ValueError("locked no es bool")
        raw_files = payload.get("files")
        if raw_files is not None and not isinstance(raw_files, list):
            raise ValueError("files no es una lista")
    except Exception as exc:  # noqa: BLE001 — unreadable stdout = unproven rebuild
        _fail("unparseable", proc.returncode, err_text, {}, child_pid)
        raise RuntimeError(f"fresh refresh output unparseable: {type(exc).__name__}") from None
    result: dict[str, object] = {**counters, "locked": locked}
    if isinstance(raw_files, list) and raw_files:
        result["files"] = raw_files
    # ADR-034 observability (log-only, never wire): the FIRST Discarded/
    # embed_failed cause from the child stderr (the 500-char tail can cut
    # it) plus the child error-file count/reasons when `files` reports any.
    # They ride the internal result so `postcheck_failed` can carry them.
    refresh_first_cause = _first_refresh_failure_line(err_text, secret)
    done_event: dict[str, object] = {
        "event": "fresh_refresh_done",
        "kind": "ok",
        "rc": 0,
        "pid": child_pid,
        "phase": _child_phase(err_text, "pass"),
        "first_cause": refresh_first_cause,
        "cause": _child_cause_token(refresh_first_cause),
        "stderr_tail": _scrubbed_tail(err_text, secret),
        "index_models": models,
        "expected_model": expected_model,
        "counts": {**counters, "locked": locked},
    }
    cause = _first_embed_failed_cause(err_text, secret)
    if cause is not None:
        done_event["embed_failed_cause"] = cause
        result["embed_failed_cause"] = cause
    error_count, error_reasons = _error_file_summary(raw_files)
    if error_count:
        done_event["error_files"] = error_count
        done_event["error_reasons"] = error_reasons
        result["error_files"] = error_count
        result["error_reasons"] = error_reasons
    _log_json_event(logging.INFO, done_event)
    return result


def _update_sidecar_after_rebuild(vault_root: Path, config: Config) -> bool:
    """Sidecar `db/index-meta.json` to the rebuilt model (only if it exists).

    The wizard reads the sidecar to detect drift (`maintenance::run_reindex`):
    after a successful MCP rebuild it would keep naming the old model. It is
    rewritten atomically (tmp + `os.replace`, `600`) with `dims: null` — the
    refresh counters carry no dims and lying with the old ones would be
    worse; the wizard measures them with its gate if it needs them. If the sidecar
    does not exist (degraded vault with no embedder never written by the wizard) it is NOT
    invented: wizard `resume` uses its existence as the I5 mark. A write
    failure is logged and swallowed: the index is already the truth for MCP.
    Returns whether the sidecar was actually rewritten (beta.24 log evidence).
    """
    sidecar = vault_root / DB_RELPATH.parent / "index-meta.json"
    if not sidecar.is_file():
        return False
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
        logger.warning("could not update the index sidecar after the rebuild")
        with contextlib.suppress(OSError):
            tmp.unlink(missing_ok=True)
        return False
    return True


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

    **Rebuild on mismatch (beta.23 + beta.24 postcheck):** if the rows belong
    to ANOTHER model than the configured one, the Δ in this process would
    write with the hot lifespan's embedder (old) — it rebuilds in a fresh
    subprocess (`_run_fresh_refresh_subprocess`), synthesizes the report
    (child `files[]` passes through when present) and RECHECKS the mismatch
    after invalidating the models cache: the child isolates per-file
    failures and can exit 0 with a partial reseal (Obs.6), so only a cleared
    postcheck may update the sidecar/roots — otherwise typed
    `EmbedderMismatchError` with the fresh models. With no mismatch: the
    normal Δ, no subprocess. The `cuda*` device with no CUDA build is judged
    BEFORE touching the index. Beta.26 T04: a VRAM preflight refusal on
    either path travels typed (`EmbedderInsufficientVramError` ⇒
    `E_INSUFFICIENT_VRAM`); unknown child tokens keep the behaviours above.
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
    _guard_device(config)
    mismatch = _index_mismatch()
    if mismatch is not None:
        index_models, expected_model = mismatch
        _log_json_event(
            logging.WARNING,
            {
                "event": "mismatch_detected",
                "index_models": sorted(index_models),
                "expected_model": expected_model,
            },
        )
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
            key: fresh_report[key]
            for key in ("scanned", "indexed", "skipped", "elapsed_ms", "locked")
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

    try:
        report = asdict(refresh_blocking(directories, latency_gate=latency_gate))
    except InsufficientVramError as exc:
        # beta.26 T04: flow's typed VRAM refusal (normal Δ, in-process until
        # T05 moves it to a child) ⇒ the same typed seam as the rebuild path.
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
                "CUDA device unavailable in this torch build; run `uvx tepochcalli config embedder`"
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
    raw_files = report.get("files")
    if isinstance(raw_files, (list, tuple)) and raw_files:
        report["files"] = _clean_file_entries(raw_files)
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
