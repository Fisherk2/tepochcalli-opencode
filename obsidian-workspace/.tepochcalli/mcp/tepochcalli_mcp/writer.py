"""Atomic and idempotent write of the converter (D31/D66) — shared with `add_source`.

A single implementation (T7 AC (f)): the temporary lives in the SAME destination
directory — a temporary in `/tmp` would cross devices and the rename would stop
being atomic — and closes with `os.replace`.

Idempotence (D66): if the destination exists with the SAME bytes nothing is written and
the same path is returned (retrying the same conversion does not fail); with
different bytes `paths.VaultPathError` is raised — which the edge maps to
`VALIDATION_ERROR` — with a proposed alternative name. User material is **never**
overwritten.
"""

from __future__ import annotations

import os
import tempfile
from pathlib import Path

from tepochcalli_mcp import paths


def write_atomic(target: Path, content: str) -> Path:
    """Write `content` to `target`, or returns the destination if it already has those bytes.

    `target` must already come validated against the vault (B′ boundary, `paths`): here
    only whether there is anything to write is decided.
    """
    data = content.encode("utf-8")
    if target.exists():
        if target.is_dir():
            raise paths.VaultPathError(
                f"the destination is a directory: {target.name}",
                {
                    "requested": target.name,
                    "exists": True,
                    "expected": "file",
                    "found": "directory",
                },
            )
        if target.read_bytes() == data:
            return target
        alternative = _alternative(target)
        raise paths.VaultPathError(
            f"the destination exists with different content: choose another output_path "
            f"(e.g. {alternative!r}); nothing is overwritten",
            {"requested": target.name, "exists": True, "suggested": alternative},
        )
    _write_temporary(target, data)
    return target


def _alternative(target: Path) -> str:
    """First free name in the same directory, reusing `paths.available_name` (D37).

    W-11: the `taken` seam checks the collision with the FINAL SUFFIX
    (`target.suffix`), not with the internal `.md` of `available_name` — a
    proposed alternative that already exists is useless to the agent.
    """
    candidate = paths.available_name(
        target.stem,
        lambda name: (target.parent / Path(name).with_suffix(target.suffix)).exists(),
    )
    return Path(candidate).with_suffix(target.suffix).name


def _write_temporary(target: Path, data: bytes) -> None:
    """Temporary next to the destination + `os.replace`; any failure cleans up and re-raises.

    `shortcut: the `exists()` check and the rename are not a transaction — two
    simultaneous writers could step on each other (TD CR-7); the real multi-user case
    would require `O_EXCL` on the destination, not an `overwrite` parameter.
    """
    fd, tmp_name = tempfile.mkstemp(dir=target.parent, prefix=f".{target.name}.", suffix=".tmp")
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
        os.replace(tmp_path, target)
    except (
        BaseException
    ):  # clean the temporary and re-raise (Ctrl-C included; the guard does not touch it)
        tmp_path.unlink(missing_ok=True)
        raise
