"""Arranque stdio del server `tepochcalli-rag` (`python -m tepochcalli_mcp`, D17).

La invocación real del harness es `python -m tepochcalli_mcp`: el bit de
ejecución se pierde en NTFS/fuseblk (lección (f) de Phase 1), así que el
console script `tepochcalli-mcp` existe pero no es la forma canónica.
"""

from __future__ import annotations

import logging
import os
import stat
import sys
from logging.handlers import RotatingFileHandler
from pathlib import Path
from typing import Final

from anyio import BrokenResourceError, ClosedResourceError
from tepochcalli_flow.config import VAULT_ROOT_ENV, resolve_vault_root

from tepochcalli_mcp.server import CONTRACT_ROOT_ENV, server

logger = logging.getLogger(__name__)

LOG_RELPATH: Final = Path(".tepochcalli/logs/tepochcalli-rag.log")
"""Log persistente del MCP (spec-vault-structure §Enmienda beta.17): 5 MB × 3."""


def _log_path() -> Path:
    """Ruta del log bajo el runtime, con la raíz del vault que ya usa el server.

    Misma traducción `TEPOCHCALLI_ROOT` → `TEPOCHCALLI_VAULT_ROOT` que
    `server._vault_root`, pero vía `tepochcalli_flow.config` (ligero): importar
    `app` aquí pagaría `cocoindex` antes del primer frame stdio.
    """
    if (contract_root := os.environ.get(CONTRACT_ROOT_ENV)) is not None:
        os.environ.setdefault(VAULT_ROOT_ENV, contract_root)
    return resolve_vault_root() / LOG_RELPATH


def _configure_logging() -> None:
    """Configura el log a stderr como hasta hoy + fichero rotado; stdout intacto.

    Si el directorio/fichero no puede abrirse, aviso a stderr y se sigue solo
    con stderr: el arranque nunca crashea por el log (F4.1). Cubre también
    `ValueError` (netlocs/rutas hostiles al abrir): degradado, jamás crash.

    L1 (corrector): el directorio se crea 0700 (y se aprieta si existía más
    abierto, best-effort: en Windows el chmod es cosmético) y el fichero se
    pre-crea 0600 antes del handler rotativo — el log puede contener trazas
    de trabajo; nadie más en la máquina debe leerlo por defecto.
    """
    # basicConfig escribe a stderr; se declara explícito porque stdout es el
    # canal del protocolo y nunca debe recibir logs (plan §3).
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
            pass  # Windows/fuseblk: best-effort, nunca rompe el arranque (L1)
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
        logger.warning("log persistente no disponible (%s); solo stderr", type(exc).__name__)
        return
    root.addHandler(handler)


def main() -> None:
    """Sirve el server MCP por stdio; stdout queda reservado al JSON-RPC."""
    _configure_logging()
    try:
        server.run()  # transport="stdio" por omisión (mcp 2.3.0)
    except (BrokenResourceError, ClosedResourceError):
        # El cliente abandonó el pipe stdio (F2.1): salida limpia, sin traceback.
        # KeyboardInterrupt/SystemExit y el resto de errores siguen su curso.
        logger.info("stdio cerrado por el cliente; salida limpia")


if __name__ == "__main__":
    main()
