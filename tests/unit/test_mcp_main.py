"""Arranque stdio del MCP (`tepochcalli_mcp.__main__`): supervivencia + log (S1, beta.17).

F2.1: un pipe stdio roto al abandonar el cliente (`anyio.BrokenResourceError`
/ `ClosedResourceError`) no debe matar el proceso con traceback (exit 1);
`main()` retorna limpio. El resto de excepciones sigue propagándose.
F4.1: además de stderr, log persistente rotado en
`.tepochcalli/logs/tepochcalli-rag.log` (5 MB × 3); si no puede abrirse,
arranque degradado solo-stderr, nunca crash.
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
    """Deshace los handlers que `main()` añade al logger raíz (aislamiento)."""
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
    """Raíz del vault = `tmp_path` vía la env del flow, sin `TEPOCHCALLI_ROOT`.

    Baile `setenv` → `delenv` (lección F-T7-2b): ancla el undo aunque la
    traducción del composition root escriba la clave durante el test.
    """
    monkeypatch.setenv("TEPOCHCALLI_ROOT", "sentinel")
    monkeypatch.delenv("TEPOCHCALLI_ROOT")
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))


def _patch_run(monkeypatch: pytest.MonkeyPatch, exc: BaseException | None) -> None:
    """Sustituye `server.run` por un fake que lanza `exc` (o retorna limpio)."""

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
    """F2.1: pipe roto al salir el cliente ⇒ `main()` retorna sin excepción."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, exc)

    mcp_main.main()  # sin traceback ni excepción: salida limpia (exit 0)


def test_main_propagates_other_exceptions(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """F2.1: solo se capturan los errores de pipe; el resto sigue su curso."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    _patch_run(monkeypatch, RuntimeError("boom"))

    with pytest.raises(RuntimeError, match="boom"):
        mcp_main.main()


def test_main_creates_rotating_log_under_runtime(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """F4.1: el arranque crea `<vault>/.tepochcalli/logs/tepochcalli-rag.log` rotado."""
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
    """F4.1: si el log no puede abrirse, `main()` no crashea (solo stderr)."""
    _vault(tmp_path=tmp_path, monkeypatch=monkeypatch)
    logs_dir = tmp_path / ".tepochcalli" / "logs"
    logs_dir.parent.mkdir(parents=True)
    logs_dir.write_text("no es un directorio", encoding="utf-8")
    _patch_run(monkeypatch, None)

    mcp_main.main()  # degradado a solo stderr: sin excepción
