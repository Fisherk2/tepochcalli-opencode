"""MCP stdio startup (`tepochcalli_mcp.__main__`): survival + log (S1, beta.17).

F2.1: a broken stdio pipe when the client leaves (`anyio.BrokenResourceError`
/ `ClosedResourceError`) must not kill the process with a traceback (exit 1);
`main()` returns cleanly. All other exceptions keep propagating.
F4.1: besides stderr, a persistent log rotated at
`.tepochcalli/logs/tepochcalli-rag.log` (5 MB × 3); if it cannot be opened,
degraded stderr-only startup, never a crash.
"""

from __future__ import annotations

import json
import logging
import os
import stat
from collections.abc import Iterator
from logging.handlers import RotatingFileHandler
from pathlib import Path

import pytest
import tepochcalli_mcp
import tepochcalli_mcp.__main__ as mcp_main
from anyio import BrokenResourceError, ClosedResourceError


@pytest.fixture(autouse=True)
def _restore_root_handlers() -> Iterator[None]:
    """Undoes the handlers `main()` adds to the root logger (isolation)."""
    root = logging.getLogger()
    before = list(root.handlers)
    yield
    for handler in list(root.handlers):
        if handler not in before:
            root.removeHandler(handler)
            if isinstance(handler, RotatingFileHandler):
                handler.close()
    root.handlers[:] = before


def _vault(*, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Vault root = `tmp_path` via the flow env, with no `TEPOCHCALLI_ROOT`.

    `setenv` → `delenv` dance (F-T7-2b lesson): anchors the undo even if the
    composition root's translation writes the key during the test.
    """
    monkeypatch.setenv("TEPOCHCALLI_ROOT", "sentinel")
    monkeypatch.delenv("TEPOCHCALLI_ROOT")
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))


def _patch_run(monkeypatch: pytest.MonkeyPatch, exc: BaseException | None) -> None:
    """Replace `server.run` with a fake raising `exc` (or returning cleanly)."""

    def _run() -> None:
        if exc is not None:
            raise exc

    monkeypatch.setattr(mcp_main.server, "run", _run)


@pytest.mark.parametrize(
    "exc",
    [BrokenResourceError(), ClosedResourceError()],
    ids=["BrokenResourceError", "ClosedResourceError"],
)
def test_main_returns_cleanly_when_stdio_pipe_is_gone(
    exc: BaseException, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """F2.1: broken pipe on client exit ⇒ `main()` returns with no exception."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, exc)

    mcp_main.main()  # no traceback nor exception: clean exit (exit 0)


def test_main_propagates_other_exceptions(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """F2.1: only pipe errors are caught; the rest runs its course."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, RuntimeError("boom"))

    with pytest.raises(RuntimeError, match="boom"):
        mcp_main.main()


def test_main_creates_rotating_log_under_runtime(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """F4.1: startup creates a rotated `<vault>/.tepochcalli/logs/tepochcalli-rag.log`."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, None)

    mcp_main.main()

    log_path = tmp_path / ".tepochcalli" / "logs" / "tepochcalli-rag.log"
    assert log_path.is_file()
    handlers = [
        handler
        for handler in logging.getLogger().handlers
        if isinstance(handler, RotatingFileHandler)
        and Path(handler.baseFilename).resolve() == log_path.resolve()
    ]
    assert len(handlers) == 1
    assert handlers[0].maxBytes == 5 * 1024 * 1024
    assert handlers[0].backupCount == 3
    assert handlers[0].encoding == "utf-8"
    if os.name == "posix":
        assert stat.S_IMODE(log_path.parent.stat().st_mode) == 0o700
        assert stat.S_IMODE(log_path.stat().st_mode) == 0o600


def test_main_starts_without_file_log_when_path_is_unwritable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """F4.1: if the log cannot be opened, `main()` does not crash (stderr only)."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    logs_dir = tmp_path / ".tepochcalli" / "logs"
    logs_dir.parent.mkdir(parents=True)
    logs_dir.write_text("no es un directorio", encoding="utf-8")
    _patch_run(monkeypatch, None)

    mcp_main.main()  # degraded to stderr-only: no exception


# --- S4b: one structured startup line (pid, version, monotonic) ----------------


def test_mcp_startup_line_is_one_structured_log_record(
    caplog: pytest.LogCaptureFixture, capsys: pytest.CaptureFixture[str]
) -> None:
    """S4b: `_log_startup()` emits exactly one JSON line on the logging channel.

    The line carries pid + the package `__version__` (single source:
    `tepochcalli_flow.version.payload_version`) + a monotonic reading, in the
    house event shape (`mcp_tool_error`/`refresh_refused`). Stdout stays
    clean: it is the JSON-RPC channel.
    """
    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        mcp_main._log_startup()

    records = [r for r in caplog.records if "mcp_startup" in r.getMessage()]
    assert len(records) == 1, "exactly one startup line per emit"
    event = json.loads(records[0].getMessage())
    assert event["event"] == "mcp_startup"
    assert event["pid"] == os.getpid()
    assert event["version"] == tepochcalli_mcp.__version__
    assert isinstance(event["monotonic"], float)
    assert event["monotonic"] > 0
    assert capsys.readouterr().out == "", "the startup line must never reach stdout"


def test_main_emits_mcp_startup_exactly_once(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """S4b: `main()` emits the startup line once, after logging is configured."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, None)

    with caplog.at_level(logging.INFO):
        mcp_main.main()

    records = [r for r in caplog.records if "mcp_startup" in r.getMessage()]
    assert len(records) == 1, "one startup line per process, not per tool call"


def test_mcp_startup_failure_never_breaks_startup(monkeypatch: pytest.MonkeyPatch) -> None:
    """S4b: a failing log emit is swallowed — startup never crashes because of it."""

    def _boom(*_args: object, **_kwargs: object) -> None:
        raise RuntimeError("log down")

    monkeypatch.setattr(mcp_main, "log_json_event", _boom)

    mcp_main._log_startup()  # best-effort: no exception escapes
