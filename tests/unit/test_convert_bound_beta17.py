"""F2.3 beta.17 (S4): bounded synchronous conversion — terminable worker, no orphan.

When the bound expires (1 h in production, seconds here injected via the seam) the
worker dies BEFORE returning: `SOURCE_UNREACHABLE` + `details.cause`, a log
line with the reason, zero `.md`. On client cancellation: terminated worker,
`cancelled` log and `CancelledError` propagated. Small normal conversion
keeps working (here via the real worker).
"""

from __future__ import annotations

import asyncio
import logging
import os
import sys
import time
from pathlib import Path

import pytest
from tepochcalli_mcp.tools import _convert_tail as tail
from tepochcalli_mcp.tools import convert_document as convert_document_handler

HANG_CODE = (
    "import os, pathlib, time; "
    "pathlib.Path({pidfile!r}).write_text(str(os.getpid())); time.sleep(60)"
)


def _pid_alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except (ProcessLookupError, OSError):
        return False
    return True


def _hang_command(pidfile: Path) -> list[str]:
    return [sys.executable, "-c", HANG_CODE.format(pidfile=str(pidfile))]


async def _wait_pidfile(pidfile: Path) -> int:
    for _ in range(100):
        if pidfile.exists() and pidfile.read_text(encoding="utf-8").strip():
            return int(pidfile.read_text(encoding="utf-8"))
        await asyncio.sleep(0.05)
    raise AssertionError("el worker falso nunca escribió su pid")


def test_convert_bound_beta17_runner_uses_safe_path_flag_by_default(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Default spawn argv passes `-P` before `-m` (a vault `tepochcalli_mcp/` cannot shadow)."""
    from tepochcalli_mcp import convert_worker

    seen: list[str] = []

    async def _capture(*argv: object, **_kwargs: object) -> object:
        seen.extend(str(item) for item in argv)
        raise RuntimeError("captured")

    monkeypatch.setattr(convert_worker.asyncio, "create_subprocess_exec", _capture)
    with pytest.raises(RuntimeError, match="captured"):
        asyncio.run(convert_worker.run_conversion({"mode": "fake"}))

    assert seen[0] == sys.executable
    assert seen.index("-P") < seen.index("-m"), "the safe-path flag precedes -m"
    assert seen[-1] == "tepochcalli_mcp.convert_worker"


def test_convert_bound_beta17_runner_kills_hung_worker_on_timeout(tmp_path: Path) -> None:
    """Runner: a short `wait_for` over the hung command leaves it dead (no orphan)."""
    from tepochcalli_mcp import convert_worker

    pidfile = tmp_path / "worker.pid"

    async def run() -> None:
        with pytest.raises(TimeoutError):
            await asyncio.wait_for(
                convert_worker.run_conversion({"mode": "fake"}, command=_hang_command(pidfile)),
                timeout=0.5,
            )

    started = time.monotonic()
    asyncio.run(run())
    assert time.monotonic() - started < 20, "returns within bound+grace, not after the sleep"

    pid = int(pidfile.read_text(encoding="utf-8"))
    assert not _pid_alive(pid), "the hung worker must be dead before returning"


def test_convert_bound_beta17_runner_kills_hung_worker_on_cancel(tmp_path: Path) -> None:
    """Runner: cancelling the wait ends the worker and propagates `CancelledError`."""
    from tepochcalli_mcp import convert_worker

    pidfile = tmp_path / "worker.pid"

    async def run() -> None:
        task = asyncio.create_task(
            convert_worker.run_conversion({"mode": "fake"}, command=_hang_command(pidfile))
        )
        pid = await _wait_pidfile(pidfile)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        assert not _pid_alive(pid), "after cancelling, the worker is no longer alive"

    asyncio.run(run())


def test_convert_bound_beta17_tail_timeout_is_typed_logged_and_writes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Tail: short bound ⇒ `SOURCE_UNREACHABLE`+cause, log line, zero `.md`, fast."""
    monkeypatch.setattr(tail, "CONVERT_BOUND_SECONDS", 0.2)
    caplog.set_level(logging.ERROR)

    async def hanging(*_args: object, **_kwargs: object) -> str:
        await asyncio.sleep(60)
        return "# nunca"

    target = tmp_path / "salida.md"

    async def run() -> dict[str, object]:
        return await tail.write_converted(
            run_convert=hanging,
            target=target,
            source_uri="documentos/lento.docx",
            vault_root=tmp_path,
            tool="convert_document",
            logger=logging.getLogger("test-tail"),
        )

    started = time.monotonic()
    payload = asyncio.run(run())

    assert time.monotonic() - started < 10, "the bound (+ grace) bounds the wait"
    error = payload["error"]
    assert error["code"] == "SOURCE_UNREACHABLE"  # type: ignore[index]
    assert error["details"] == {"cause": "timeout_execution"}  # type: ignore[index]
    assert "1 h" in error["message"]  # type: ignore[index]
    assert "nothing is left" in error["message"]  # type: ignore[index]
    assert not target.exists(), "no .md when parsing did not finish within the bound"
    assert "timeout_execution" in caplog.text, "mandatory line with the reason"
    assert "documentos/lento.docx" in caplog.text, "the line names the origin"
    assert "0.2" in caplog.text, "and the applied bound"


def test_convert_bound_beta17_tail_cancellation_logs_and_propagates(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Tail: cancelling the client ⇒ `cancelled` log and `CancelledError` (no payload to a.

    dead one).
    """
    caplog.set_level(logging.ERROR)
    seen: list[str] = []

    async def hanging(*_args: object, **_kwargs: object) -> str:
        try:
            await asyncio.sleep(60)
        finally:
            seen.append("cancelled")
        return "# nunca"  # pragma: no cover

    target = tmp_path / "salida.md"

    async def run() -> None:
        task = asyncio.create_task(
            tail.write_converted(
                run_convert=hanging,
                target=target,
                source_uri="documentos/lento.docx",
                vault_root=tmp_path,
                tool="convert_document",
                logger=logging.getLogger("test-tail"),
            )
        )
        await asyncio.sleep(0.2)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task

    asyncio.run(run())

    assert seen == ["cancelled"], "the cancellation reached the seam (worker terminated)"
    assert "cancelled" in caplog.text
    assert not target.exists()


def test_convert_bound_beta17_real_worker_converts_a_small_document(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Normal path via the real worker: small `.txt` ⇒ written `.md` + 5-key summary."""
    from tepochcalli_mcp import server as mcp_server

    vault = tmp_path
    # L3: the seam derives the root from the process env (in production, the same
    # `_vault_root` the handler uses); this test fixes it to its temporary vault.
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(vault))
    (vault / "00-resources").mkdir()
    (vault / "staging").mkdir()
    (vault / "staging" / "notas.txt").write_text("Hola worker\n", encoding="utf-8")

    payload = asyncio.run(
        convert_document_handler.convert_document(
            "staging/notas.txt",
            vault_root=lambda: vault,
            convert=mcp_server._convert_local_seam,
        )
    )

    assert list(payload) == ["written_to", "source_uri", "bytes", "chars", "preview"]
    written = (vault / "00-resources" / "notas.md").read_text(encoding="utf-8")
    assert "Hola worker" in written
    assert not written.startswith("---"), "D36: convert_document with no frontmatter"
