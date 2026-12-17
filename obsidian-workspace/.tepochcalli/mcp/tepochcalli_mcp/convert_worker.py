"""Worker de conversión en SUBPROCESO terminable (F2.3 beta.17) — hijo + runner.

El parse de markitdown ya no corre en un hilo ininterrumpible del server
(S4min): corre en un hijo con el MISMO intérprete/venv, invocable como
`python -m tepochcalli_mcp.convert_worker`. Así, al vencer el bound o al
cancelar el cliente, el padre puede `terminate()`/`kill()` el parse de verdad
antes de retornar — ningún huérfano tras la respuesta.

Protocolo padre→hijo (sin secretos en argv): el spec viaja como UNA línea JSON
por stdin (`{"mode": ..., "out": <fichero temporal>, ...}`); el hijo convierte
con `tepochcalli_mcp.convert` (import perezoso: este módulo solo importa la
stdlib en el tope, para que el runner del padre no pague markitdown) y escribe
el Markdown SOLO al terminar, en `out`. Errores: el hijo deja UNA línea en
stderr (`UNSUPPORTED:<msg>` / `VAULTPATH:<msg>` / `ERROR:<Tipo>`) y sale con
código ≠ 0; el runner la traduce a `ConvertWorkerError(kind, message)` y las
seams del composition root la vuelven al dialecto de dominio.

stdout del hijo va a DEVNULL (el wire es del padre); stderr a un fichero
temporal (un PIPE podría bloquear al hijo si una librería loguea de más).
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import sys
import tempfile
from collections.abc import Mapping
from contextlib import suppress
from pathlib import Path
from typing import Any, Final

logger = logging.getLogger(__name__)

TERMINATE_GRACE_SECONDS: Final = 5.0
"""Gracia entre `terminate()` y `kill()` al matar un worker colgado (F2.3)."""

_ENV_ALLOWLIST: Final = (
    "PATH",
    "PYTHONPATH",
    "TEMP",
    "TMP",
    "TMPDIR",
    "SystemRoot",
    "SYSTEMROOT",
    "TEPOCHCALLI_VAULT_ROOT",
    "TEPOCHCALLI_ROOT",
)
"""Env mínimo del hijo (L3 corrector): solo lo que el spawn legítimo necesita.

`PATH` (utilidades del SO), `PYTHONPATH` (descubrimiento del paquete si el
venv no es editable), `TEMP`/`TMP`/`TMPDIR` (temporales de librerías),
`SystemRoot`/`SYSTEMROOT` (Windows), y la raíz del vault
(`TEPOCHCALLI_VAULT_ROOT`/`TEPOCHCALLI_ROOT`) para que el hijo pueda
revalidar su frontera. Todo lo demás del padre —centinelas, claves, restos—
no viaja al subproceso.
"""


def _worker_env() -> dict[str, str]:
    """Entorno allowlist para el hijo (ver `_ENV_ALLOWLIST`)."""
    return {name: os.environ[name] for name in _ENV_ALLOWLIST if name in os.environ}


class ConvertWorkerError(RuntimeError):
    """El worker salió mal: `kind` = tipo de error del hijo, `message` su detalle.

    Lo traducen las seams de `server.py` al dialecto de dominio
    (`UnsupportedFormatError`, `VaultPathError`) o lo consume la cola como
    causa (`details.cause`) del `SOURCE_UNREACHABLE`. Un límite de extracción
    viaja con `limit_kind`/`limit_chars` (protocolo `LIMIT:<kind>:<chars>`).
    """

    def __init__(
        self,
        kind: str,
        message: str = "",
        *,
        limit_kind: str | None = None,
        limit_chars: int | None = None,
    ) -> None:
        """`kind` estable (nombre de tipo); `message` recortado por el runner."""
        super().__init__(message or kind)
        self.kind = kind
        self.message = message or kind
        self.limit_kind = limit_kind
        self.limit_chars = limit_chars


def _worker_error(stderr_text: str, returncode: int | None) -> ConvertWorkerError:
    """Primera línea de stderr del hijo ⇒ error tipado para el padre."""
    line = next((item.strip() for item in stderr_text.splitlines() if item.strip()), "")
    if line.startswith("UNSUPPORTED:"):
        return ConvertWorkerError("UnsupportedFormatError", line.partition(":")[2][:300])
    if line.startswith("VAULTPATH:"):
        return ConvertWorkerError("VaultPathError", line.partition(":")[2][:300])
    if line.startswith("LIMIT:"):
        _kind, _sep, _chars = line.partition(":")[2].rpartition(":")
        try:
            _limit_chars = int(_chars) if _sep else None
        except ValueError:
            _limit_chars = None
        return ConvertWorkerError(
            "ExtractionLimitError",
            line[:300],
            limit_kind=_kind or None,
            limit_chars=_limit_chars,
        )
    if line.startswith("ERROR:"):
        return ConvertWorkerError(line.partition(":")[2][:100] or "WorkerError")
    kind = f"WorkerExit{returncode}" if returncode is not None else "WorkerExit"
    return ConvertWorkerError(kind, line[:300])


async def _await_shielded(task: asyncio.Task[Any]) -> None:
    """Aguanta `task` hasta que limpia, aunque re-cancelen al caller.

    La limpieza tras cancelar (matar al worker) no puede quedar a medias por
    una segunda cancelación: se deshace la petición (`uncancel`) y se sigue
    esperando al hijo ya condenado.
    """
    current = asyncio.current_task()
    while not task.done():
        try:
            await asyncio.shield(task)
        except asyncio.CancelledError:
            if current is not None and current.cancelling():
                current.uncancel()
        except Exception:  # el resultado del communicate ya no importa: se mata igual
            return


async def _terminate_and_reap(proc: asyncio.subprocess.Process, comm: asyncio.Task[Any]) -> None:
    """`terminate` → gracia → `kill` → reap ACOTADO: jamás cuelga al padre.

    Corrector: `terminate`/`kill` toleran la carrera con la salida natural
    (`ProcessLookupError` suprimido) y la cosecha final tiene su propio bound
    corto tras el kill; si aun así el hijo no termina (estado ininterrumpible
    del SO), se avisa y se abandona el reap — preferible a colgar al server.
    """
    if proc.returncode is None:
        with suppress(ProcessLookupError):
            proc.terminate()
        waiter = asyncio.ensure_future(asyncio.wait({comm}, timeout=TERMINATE_GRACE_SECONDS))
        await _await_shielded(waiter)
        if not comm.done() and proc.returncode is None:
            with suppress(ProcessLookupError):
                proc.kill()
    if not comm.done():
        waiter = asyncio.ensure_future(asyncio.wait({comm}, timeout=1.0))
        await _await_shielded(waiter)
    if not comm.done():
        logger.warning(
            "worker sigue vivo tras kill+gracia; se abandona la cosecha (pid=%s)", proc.pid
        )
        return
    await _await_shielded(comm)


async def run_conversion(spec: Mapping[str, object], *, command: list[str] | None = None) -> str:
    """Corre el worker con `spec` por stdin y devuelve el Markdown producido.

    El bound NO vive aquí: lo impone el caller con `asyncio.wait_for` (la cola
    compartida, F2.3); al cancelarse la espera —por bound o por el cliente—
    este runner termina el hijo (terminate→gracia→kill, cosechado) ANTES de
    propagar, y borra sus temporales. `command` es la costura de test (comando
    falso colgado); por defecto, este mismo módulo con `sys.executable`.
    """
    out_fd, out_name = tempfile.mkstemp(prefix="tepochcalli-convert-", suffix=".md")
    os.close(out_fd)
    err_fd, err_name = tempfile.mkstemp(prefix="tepochcalli-convert-err-", suffix=".log")
    os.close(err_fd)
    payload = json.dumps({**spec, "out": out_name}).encode("utf-8")
    argv = command or [sys.executable, "-m", "tepochcalli_mcp.convert_worker"]
    try:
        with open(err_name, "w+b") as err_handle:
            proc = await asyncio.create_subprocess_exec(
                *argv,
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.DEVNULL,
                stderr=err_handle,
                env=_worker_env(),
            )
            comm = asyncio.ensure_future(proc.communicate(payload))
            try:
                # `asyncio.wait` (no `await comm`): cancelar al caller —bound o
                # cliente— no debe cancelar el `communicate`, o la limpieza no
                # podría cosechar al hijo (quedaría vivo/fantasma tras retornar).
                await asyncio.wait({comm})
            except asyncio.CancelledError:
                await _terminate_and_reap(proc, comm)
                raise
        if not comm.cancelled() and comm.exception() is not None:
            failure = comm.exception()
            raise ConvertWorkerError(type(failure).__name__, str(failure)[:300]) from None
        if proc.returncode == 0:
            return Path(out_name).read_text(encoding="utf-8")
        raise _worker_error(
            Path(err_name).read_text(encoding="utf-8", errors="replace"), proc.returncode
        )
    finally:
        Path(out_name).unlink(missing_ok=True)
        Path(err_name).unlink(missing_ok=True)


def _spec_str(spec: Mapping[str, object], key: str) -> str:
    """Campo string del spec JSON (ausente/inválido ⇒ cadena vacía)."""
    value = spec.get(key)
    return value if isinstance(value, str) else ""


def main() -> int:
    """Hijo: lee el spec JSON de stdin, convierte y escribe SOLO el `out` final.

    Import perezoso de `tepochcalli_mcp.convert`: el runner del padre importa
    este módulo sin pagar markitdown; el hijo sí, al arrancar el parse.
    """
    from tepochcalli_flow.config import resolve_vault_root

    from tepochcalli_mcp import formats, paths
    from tepochcalli_mcp.convert import (
        ExtractionLimitError,
        convert_bytes,
        convert_local,
        convert_source,
    )

    try:
        spec: dict[str, object] = json.loads(sys.stdin.buffer.read().decode("utf-8"))
        mode = _spec_str(spec, "mode")
        out = Path(_spec_str(spec, "out"))
        if mode == "local":
            # L3 corrector: el hijo REVALIDA la raíz aunque el spec la salte —
            # un spec forjado no convierte fuera del vault (defensa en profundidad
            # sobre la frontera B′ que ya aplicó el handler en el padre).
            local_path = Path(_spec_str(spec, "path"))
            spec_root = _spec_str(spec, "vault_root")
            vault_root = Path(spec_root) if spec_root else resolve_vault_root()
            if not local_path.resolve().is_relative_to(vault_root.resolve()):
                raise paths.VaultPathError("ruta fuera de la raíz del vault")
            markdown = convert_local(
                local_path,
                source_uri=_spec_str(spec, "source_uri"),
                extension_hint=_spec_str(spec, "extension_hint") or None,
                vault_root=vault_root,
            )
        elif mode == "bytes":
            _bytes_root = _spec_str(spec, "vault_root")
            markdown = convert_bytes(
                Path(_spec_str(spec, "input")).read_bytes(),
                filename=_spec_str(spec, "filename") or None,
                extension=_spec_str(spec, "extension"),
                source_uri=_spec_str(spec, "source_uri"),
                vault_root=Path(_bytes_root) if _bytes_root else resolve_vault_root(),
            )
        elif mode == "source":
            # L3: misma revalidación SSRF/D16 del borde, reusando el guard.
            uri = _spec_str(spec, "uri")
            spec_root = _spec_str(spec, "vault_root")
            try:
                paths.validate_source_uri(
                    uri, Path(spec_root) if spec_root else resolve_vault_root()
                )
            except ValueError:
                raise paths.VaultPathError(f"uri rechazada: {paths.redact_uri(uri)!r}") from None
            markdown = convert_source(
                uri, vault_root=Path(spec_root) if spec_root else resolve_vault_root()
            )
        else:
            print("ERROR:UsageError", file=sys.stderr, flush=True)
            return 2
    except ExtractionLimitError as exc:
        print(f"LIMIT:{exc.limit_kind}:{exc.limit_chars}", file=sys.stderr, flush=True)
        return 5
    except formats.UnsupportedFormatError as exc:
        print(f"UNSUPPORTED:{exc}", file=sys.stderr, flush=True)
        return 3
    except paths.VaultPathError as exc:
        first_line = str(exc).splitlines()[0] if str(exc) else type(exc).__name__
        print(f"VAULTPATH:{first_line}", file=sys.stderr, flush=True)
        return 4
    except Exception as exc:  # noqa: BLE001 — el padre solo necesita el tipo
        print(f"ERROR:{type(exc).__name__}", file=sys.stderr, flush=True)
        return 1
    out.write_text(markdown, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
