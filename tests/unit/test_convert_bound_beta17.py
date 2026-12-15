"""F2.3 beta.17 (S4): conversión síncrona acotada — worker terminable, sin huérfano.

Al vencer el bound (1 h en producto, segundos aquí inyectados por el seam) el
worker muere ANTES de retornar: `SOURCE_UNREACHABLE` + `details.cause`, línea
de log con el motivo, cero `.md`. Al cancelar el cliente: worker terminado,
log `cancelled` y `CancelledError` propagada. La conversión normal pequeña
sigue funcionando (aquí vía el worker real).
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


def test_convert_bound_beta17_runner_kills_hung_worker_on_timeout(tmp_path: Path) -> None:
    """Runner: un `wait_for` corto sobre el comando colgado lo deja muerto (sin huérfano)."""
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
    assert time.monotonic() - started < 20, "retorna en bound+gracia, no tras el sleep"

    pid = int(pidfile.read_text(encoding="utf-8"))
    assert not _pid_alive(pid), "el worker colgado debe estar muerto antes de retornar"


def test_convert_bound_beta17_runner_kills_hung_worker_on_cancel(tmp_path: Path) -> None:
    """Runner: cancelar la espera termina el worker y propaga `CancelledError`."""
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
        assert not _pid_alive(pid), "tras cancelar, el worker no sigue vivo"

    asyncio.run(run())


def test_convert_bound_beta17_tail_timeout_is_typed_logged_and_writes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Cola: bound corto ⇒ `SOURCE_UNREACHABLE`+causa, línea de log, cero `.md`, rápido."""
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

    assert time.monotonic() - started < 10, "el bound (+gracia) acota la espera"
    error = payload["error"]
    assert error["code"] == "SOURCE_UNREACHABLE"  # type: ignore[index]
    assert error["details"] == {"cause": "timeout_execution"}  # type: ignore[index]
    assert "1 h" in error["message"]  # type: ignore[index]
    assert "no queda nada corriendo" in error["message"]  # type: ignore[index]
    assert not target.exists(), "sin .md cuando el parse no terminó en el bound"
    assert "timeout_execution" in caplog.text, "línea obligatoria con el motivo"
    assert "documentos/lento.docx" in caplog.text, "la línea nombra el origen"
    assert "0.2" in caplog.text, "y el bound aplicado"


def test_convert_bound_beta17_tail_cancellation_logs_and_propagates(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Cola: cancelar al cliente ⇒ log `cancelled` y `CancelledError` (sin payload a un muerto)."""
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

    assert seen == ["cancelled"], "la cancelación llegó al seam (worker terminado)"
    assert "cancelled" in caplog.text
    assert not target.exists()


def test_convert_bound_beta17_real_worker_converts_a_small_document(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Camino normal vía worker real: `.txt` pequeño ⇒ `.md` escrito + resumen de 5 claves."""
    from tepochcalli_mcp import server as mcp_server

    vault = tmp_path
    # L3: la seam deriva la raíz de la env del proceso (en producción, la misma
    # `_vault_root` que usa el handler); este test la fija a su vault temporal.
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
    assert not written.startswith("---"), "D36: convert_document sin frontmatter"
