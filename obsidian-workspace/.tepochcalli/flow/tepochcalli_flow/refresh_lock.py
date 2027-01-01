"""Refresh lock of a SINGLE writer: exclusive OS fd lock (T8, ADR-003).

Extracted from `app.py` (P7): app is engine wiring; the lock is its own
mechanism with no engine. The stale semantics live in the docstring of `layout.LOCK_RELPATH`
(decision T8): the lock is the OS EXCLUSIVE lock on the fd — a crash cannot
hold it and the residual lock file is reused; it is never deleted (the
`unlink`/`create` pair introduces races between contenders).
"""

from __future__ import annotations

import errno
import logging
import os
import sys
from pathlib import Path

from .layout import LOCK_RELPATH

logger = logging.getLogger(__name__)

_NOFOLLOW: int = getattr(os, "O_NOFOLLOW", 0)
"""Anti-symlink of the lock file itself (POSIX): a linked `refresh.lock` is
hostile material (trust boundary); on win32 the flag does not exist (0)."""


def _try_exclusive_lock(fd: int) -> None:
    """Non-blocking exclusive lock on `fd`; blocking `OSError` = already held."""
    if sys.platform == "win32":
        import msvcrt

        msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
    else:
        import fcntl

        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)


def _release_os_lock(fd: int) -> None:
    """Releases the OS lock; the Windows branch requires returning to position 0."""
    if sys.platform == "win32":
        import msvcrt

        os.lseek(fd, 0, os.SEEK_SET)
        msvcrt.locking(fd, msvcrt.LK_UNLCK, 1)
    else:
        import fcntl

        fcntl.flock(fd, fcntl.LOCK_UN)


def acquire_refresh_lock(vault_root: Path) -> int | None:
    """Return the held refresh lock fd, or `None` if ANOTHER process already holds it.

    Stale semantics: the lock is the OS lock, not the file — a crash
    cannot leave it held and the residual lock file is REUSED without reading its
    content. The pid is written only as a diagnostic, after holding. A
    blocking error other than “already held” propagates: a broken disk is not a
    concurrent refresh.
    """
    path = vault_root / LOCK_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    fd = os.open(path, os.O_RDWR | os.O_CREAT | _NOFOLLOW, 0o644)
    try:
        _try_exclusive_lock(fd)
    except OSError as exc:
        os.close(fd)
        if exc.errno in (errno.EACCES, errno.EAGAIN, errno.EWOULDBLOCK):
            return None
        raise
    try:
        os.lseek(fd, 0, os.SEEK_SET)
        os.ftruncate(fd, 0)
        os.write(fd, f"{os.getpid()}\n".encode())
    except OSError:
        # Without this release, a failed write (full disk) LEAKS the fd and the
        # lock stays held by this logically dead process (T8/r2).
        os.close(fd)
        raise
    return fd


def release_refresh_lock(fd: int) -> None:
    """Releases the lock and closes the fd; the lock file persists on purpose."""
    try:
        _release_os_lock(fd)
    finally:
        os.close(fd)
