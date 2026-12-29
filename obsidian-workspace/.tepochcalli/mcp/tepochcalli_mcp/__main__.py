"""Stdio startup of the `tepochcalli-rag` server (`python -m tepochcalli_mcp`, D17).

The harness's real invocation is `python -m tepochcalli_mcp`: the
execution bit is lost on NTFS/fuseblk (Phase 1 lesson (f)), so the
`tepochcalli-mcp` console script exists but is not the canonical form.
"""

from __future__ import annotations

import contextlib
import logging
import os
import stat
import sys
import time
from logging.handlers import RotatingFileHandler
from pathlib import Path
from typing import Final

from anyio import BrokenResourceError, ClosedResourceError
from tepochcalli_flow.config import VAULT_ROOT_ENV, resolve_vault_root

from tepochcalli_mcp import __version__
from tepochcalli_mcp.refresh_child import _log_json_event
from tepochcalli_mcp.server import CONTRACT_ROOT_ENV, server

logger = logging.getLogger(__name__)

LOG_RELPATH: Final = Path(".tepochcalli/logs/tepochcalli-rag.log")
"""Persistent MCP log (spec-vault-structure §beta.17 amendment): 5 MB × 3."""


def _log_path() -> Path:
    """Log path under the runtime, with the vault root the server already uses.

    Same `TEPOCHCALLI_ROOT` → `TEPOCHCALLI_VAULT_ROOT` translation as
    `server._vault_root`, but via `tepochcalli_flow.config` (lightweight): importing
    `app` here would pay `cocoindex` before the first stdio frame.
    """
    if (contract_root := os.environ.get(CONTRACT_ROOT_ENV)) is not None:
        os.environ.setdefault(VAULT_ROOT_ENV, contract_root)
    return resolve_vault_root() / LOG_RELPATH


def _configure_logging() -> None:
    """Configure the log to stderr as until today + rotated file; stdout untouched.

    If the directory/file cannot be opened, a warning goes to stderr and we continue with stderr
    only: startup never crashes because of the log (F4.1). Also covers
    `ValueError` (hostile netlocs/paths on open): degraded, never a crash.

    L1 (corrector): the directory is created 0700 (and tightened if it existed more
    open, best-effort: on Windows the chmod is cosmetic) and the file is
    pre-created 0600 before the rotating handler — the log may contain traces
    of work; nobody else on the machine should read it by default.
    """
    # basicConfig writes to stderr; stated explicitly because stdout is the
    # protocol channel and must never receive logs (plan §3).
    logging.basicConfig(stream=sys.stderr, level=logging.INFO)
    log_path = _log_path()
    root = logging.getLogger()
    try:
        if any(
            isinstance(handler, RotatingFileHandler)
            and Path(handler.baseFilename).resolve() == log_path.resolve()
            for handler in root.handlers
        ):
            return
        log_path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        try:
            if stat.S_IMODE(log_path.parent.stat().st_mode) != 0o700:
                log_path.parent.chmod(0o700)
        except OSError:
            pass  # Windows/fuseblk: best-effort, never breaks startup (L1)
        fd = os.open(log_path, os.O_CREAT | os.O_APPEND | os.O_WRONLY, 0o600)
        os.close(fd)
        try:
            if stat.S_IMODE(log_path.stat().st_mode) & 0o077:
                log_path.chmod(0o600)
        except OSError:
            pass
        handler = RotatingFileHandler(
            log_path, maxBytes=5 * 1024 * 1024, backupCount=3, encoding="utf-8"
        )
    except (OSError, ValueError) as exc:
        logger.warning("persistent log unavailable (%s); stderr only", type(exc).__name__)
        return
    root.addHandler(handler)


def _log_startup() -> None:
    """One structured startup line (S4b): pid, version, monotonic start.

    Emitted once per process after logging is configured, so a future
    first-open `Request timed out` can be correlated with the spawn. Same
    event shape and channel as `mcp_tool_error`/`refresh_refused` (one JSON
    object via `refresh_child._log_json_event`, which never raises); the
    `suppress` keeps even a broken emit from breaking startup. Stdout is
    JSON-RPC: the line goes only to the logging channel (stderr + file).
    """
    with contextlib.suppress(Exception):
        _log_json_event(
            logging.INFO,
            {
                "event": "mcp_startup",
                "pid": os.getpid(),
                "version": __version__,
                "monotonic": time.monotonic(),
            },
        )


def main() -> None:
    """Serve the MCP server over stdio; stdout stays reserved for JSON-RPC."""
    _configure_logging()
    _log_startup()
    try:
        server.run()  # transport="stdio" by default (mcp 2.3.0)
    except (BrokenResourceError, ClosedResourceError):
        # The client abandoned the stdio pipe (F2.1): clean exit, no traceback.
        # KeyboardInterrupt/SystemExit and the rest of errors follow their course.
        logger.info("stdio closed by the client; clean exit")


if __name__ == "__main__":
    main()
