"""MCP stdio startup (`tepochcalli_mcp.__main__`): survival + log (S1, beta.17).

F2.1: a broken stdio pipe when the client leaves (`anyio.BrokenResourceError`
/ `ClosedResourceError`) must not kill the process with a traceback (exit 1);
`main()` returns cleanly. All other exceptions keep propagating.
F4.1: besides stderr, a persistent log rotated at
`.tepochcalli/logs/tepochcalli-rag.log` (5 MB × 3); if it cannot be opened,
degraded stderr-only startup, never a crash.
"""

from __future__ import annotations

import logging
from collections.abc import Iterator
from logging.handlers import RotatingFileHandler
from pathlib import Path

import pytest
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
