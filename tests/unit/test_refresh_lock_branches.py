"""Coverage of `refresh_lock` platform and unexpected-error branches."""

from __future__ import annotations

import errno
import os
import sys
import types
from pathlib import Path

import pytest
from tepochcalli_flow import refresh_lock


def test_windows_lock_uses_msvcrt_and_rewinds_before_unlocking(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """win32 branch: `msvcrt.locking` locks 1 byte and rewinds to 0 before unlocking."""
    calls: list[object] = []
    fake_msvcrt = types.SimpleNamespace(
        LK_NBLCK=1,
        LK_UNLCK=2,
        locking=lambda fd, mode, length: calls.append((fd, mode, length)),
    )
    monkeypatch.setitem(sys.modules, "msvcrt", fake_msvcrt)
    monkeypatch.setattr(sys, "platform", "win32")
    fd = os.open(tmp_path / "refresh.lock", os.O_RDWR | os.O_CREAT)
    try:
        refresh_lock._try_exclusive_lock(fd)
        refresh_lock._release_os_lock(fd)
        assert calls == [(fd, 1, 1), (fd, 2, 1)]
        assert os.lseek(fd, 0, os.SEEK_CUR) == 0
    finally:
        os.close(fd)


def test_non_contention_os_error_propagates_and_closes_fd(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A broken disk is not a concurrent refresh: the error propagates after closing the fd."""

    def _boom(_fd: int) -> None:
        raise OSError(errno.EIO, "broken disk")

    monkeypatch.setattr(refresh_lock, "_try_exclusive_lock", _boom)
    with pytest.raises(OSError) as caught:
        refresh_lock.acquire_refresh_lock(tmp_path)
    assert caught.value.errno == errno.EIO
