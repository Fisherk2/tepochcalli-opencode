"""Conversion worker in a terminable SUBPROCESS (F2.3 beta.17) — child + runner.

The markitdown parse no longer runs in an uninterruptible server thread
(S4min): it runs in a child with the SAME interpreter/venv, invocable as
`python -m tepochcalli_mcp.convert_worker`. Thus, on bound expiry or on
client cancellation, the parent can really `terminate()`/`kill()` the parse
before returning — no orphan after the response.

Parent→child protocol (no secrets in argv): the spec travels as ONE JSON line
on stdin (`{"mode": ..., "out": <temporary file>, ...}`); the child converts
with `tepochcalli_mcp.convert` (lazy import: this module only imports
the stdlib at the top, so the parent runner does not pay markitdown) and writes
the Markdown ONLY at the end, into `out`. Errors: the child leaves ONE line on
stderr (`UNSUPPORTED:<msg>` / `VAULTPATH:<msg>` / `ERROR:<Type>`) and exits with
code ≠ 0; the runner translates it to `ConvertWorkerError(kind, message)` and the
composition-root seams turn it back into the domain dialect.

Child stdout goes to DEVNULL (the wire belongs to the parent); stderr to a temporary
file (a PIPE could block the child if a library logs too much).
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
"""Grace between `terminate()` and `kill()` when killing a hung worker (F2.3)."""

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
"""Minimum child env (L3 corrector): only what the legitimate spawn needs.

`PATH` (OS utilities), `PYTHONPATH` (package discovery if the
venv is not editable), `TEMP`/`TMP`/`TMPDIR` (library temporaries),
`SystemRoot`/`SYSTEMROOT` (Windows), and the vault root
(`TEPOCHCALLI_VAULT_ROOT`/`TEPOCHCALLI_ROOT`) so the child can
revalidate its boundary. Everything else from the parent —sentinels, keys, leftovers—
does not travel into the subprocess.
"""


def env_allowlist() -> frozenset[str]:
    """Child environment allowlist (public view of `_ENV_ALLOWLIST`)."""
    return frozenset(_ENV_ALLOWLIST)


def _worker_env() -> dict[str, str]:
    """Allowlist environment for the child (see `env_allowlist`)."""
    return {name: os.environ[name] for name in env_allowlist() if name in os.environ}


class ConvertWorkerError(RuntimeError):
    """The worker failed: `kind` = child error type, `message` its detail.

    Translated by the `server.py` seams into the domain dialect
    (`UnsupportedFormatError`, `VaultPathError`) or consumed by the tail as
    cause (`details.cause`) of `SOURCE_UNREACHABLE`. An extraction limit
    travels with `limit_kind`/`limit_chars` (`LIMIT:<kind>:<chars>` protocol).
    """

    def __init__(
        self,
        kind: str,
        message: str = "",
        *,
        limit_kind: str | None = None,
        limit_chars: int | None = None,
    ) -> None:
        """Stable `kind` (type name); `message` trimmed by the runner."""
        super().__init__(message or kind)
        self.kind = kind
        self.message = message or kind
        self.limit_kind = limit_kind
        self.limit_chars = limit_chars


_PROTOCOL_PREFIX_BY_EXIT: Final = {
    1: "ERROR:",
    2: "ERROR:",
    3: "UNSUPPORTED:",
    4: "VAULTPATH:",
    5: "LIMIT:",
}
"""Child exit code ⇒ its protocol line prefix (convert_worker.main)."""

_PROTOCOL_PREFIXES: Final = ("UNSUPPORTED:", "VAULTPATH:", "LIMIT:", "ERROR:")


def _worker_error(stderr_text: str, returncode: int | None) -> ConvertWorkerError:
    """Child's protocol line in stderr ⇒ typed error for the parent.

    Library noise can precede it (field: onnxruntime's PCI warning on GitHub
    runners, emitted while importing markitdown), so scan for the line whose
    prefix matches the child's exit code before falling back to the first line.
    """
    lines = [item.strip() for item in stderr_text.splitlines() if item.strip()]
    prefix = _PROTOCOL_PREFIX_BY_EXIT.get(returncode) if returncode is not None else None
    line = next((item for item in lines if prefix and item.startswith(prefix)), "")
    if not line:
        line = next((item for item in lines if item.startswith(_PROTOCOL_PREFIXES)), "")
    if not line and lines:
        line = lines[0]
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
    """Hold `task` until it cleans up, even if the caller is re-cancelled.

    Cleanup after cancellation (killing the worker) cannot be left half-done by
    a second cancellation: the request is undone (`uncancel`) and we keep
    waiting for the already-doomed child.
    """
    current = asyncio.current_task()
    while not task.done():
        try:
            await asyncio.shield(task)
        except asyncio.CancelledError:
            if current is not None and current.cancelling():
                current.uncancel()
        except Exception:  # the communicate result no longer matters: it is killed anyway
            return


async def _terminate_and_reap(proc: asyncio.subprocess.Process, comm: asyncio.Task[Any]) -> None:
    """`terminate` → grace → `kill` → BOUNDED reap: never hangs the parent.

    Corrector: `terminate`/`kill` tolerate the race with natural exit
    (`ProcessLookupError` suppressed) and the final harvest has its own
    short bound after the kill; if even then the child does not finish (uninterruptible OS
    state), a warning is issued and the reap is abandoned — preferable to hanging the server.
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
        logger.warning("worker still alive after kill+grace; harvest abandoned (pid=%s)", proc.pid)
        return
    await _await_shielded(comm)


async def run_conversion(spec: Mapping[str, object], *, command: list[str] | None = None) -> str:
    """Run the worker with `spec` on stdin and returns the produced Markdown.

    The bound does NOT live here: the caller imposes it with `asyncio.wait_for` (the shared
    tail, F2.3); on wait cancellation —by bound or by the client—
    this runner terminates the child (terminate→grace→kill, reaped) BEFORE
    propagating, and deletes its temporaries. `command` is the test seam (fake hung
    command); by default, this same module with `sys.executable`.
    """
    out_fd, out_name = tempfile.mkstemp(prefix="tepochcalli-convert-", suffix=".md")
    os.close(out_fd)
    err_fd, err_name = tempfile.mkstemp(prefix="tepochcalli-convert-err-", suffix=".log")
    os.close(err_fd)
    payload = json.dumps({**spec, "out": out_name}).encode("utf-8")
    argv = command or [sys.executable, "-P", "-m", "tepochcalli_mcp.convert_worker"]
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
                # `asyncio.wait` (not `await comm`): cancelling the caller —bound or
                # client— must not cancel the `communicate`, or cleanup would not
                # be able to reap the child (it would stay alive/ghost after returning).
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
    """Return the string field of the JSON spec (absent/invalid ⇒ empty string)."""
    value = spec.get(key)
    return value if isinstance(value, str) else ""


def main() -> int:
    """Child: reads the JSON spec from stdin, converts and writes ONLY the final `out`.

    Lazy import of `tepochcalli_mcp.convert`: the parent runner imports
    this module without paying markitdown; the child does, at parse start.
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
            # L3 corrector: the child REVALIDATES the root even if the spec skips it —
            # a forged spec does not convert outside the vault (defense in depth
            # over the B′ boundary the handler already applied in the parent).
            local_path = Path(_spec_str(spec, "path"))
            spec_root = _spec_str(spec, "vault_root")
            vault_root = Path(spec_root) if spec_root else resolve_vault_root()
            if not local_path.resolve().is_relative_to(vault_root.resolve()):
                raise paths.VaultPathError("path outside the vault root")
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
            # L3: same SSRF/D16 revalidation of the edge, reusing the guard.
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
    except Exception as exc:  # noqa: BLE001 — the parent only needs the type
        print(f"ERROR:{type(exc).__name__}", file=sys.stderr, flush=True)
        return 1
    out.write_text(markdown, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
