"""Lock cycle extracted to `refresh_lock.py`: acquire/release + failed write."""

from __future__ import annotations

import os
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app


def test_acquire_and_release_roundtrip_keeps_lock_file(tmp_path: Path) -> None:
    """Acquire → valid fd and lock file with the pid; release → residual file persists (T8)."""
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    content = os.pread(fd, 64, 0)
    flow_app._release_refresh_lock(fd)
    assert content.startswith(str(os.getpid()).encode())
    # the residual lock file persists on purpose; the next pass reuses it
    lock_file = tmp_path / ".tepochcalli" / "db" / "refresh.lock"
    assert lock_file.is_file()
    assert lock_file.read_text(encoding="utf-8") == f"{os.getpid()}\n"


def test_second_acquire_in_the_same_process_is_locked(tmp_path: Path) -> None:
    """Second acquire → `None` (exclusive flock), with no raise."""
    first = flow_app._acquire_refresh_lock(tmp_path)
    assert first is not None
    try:
        assert flow_app._acquire_refresh_lock(tmp_path) is None
    finally:
        flow_app._release_refresh_lock(first)


def test_failed_diag_write_closes_fd_and_propagates(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A failed diagnostic `os.write` must NOT leak the fd holding the lock."""
    closed: list[int] = []
    real_close = os.close

    def _record_close(fd: int) -> None:
        closed.append(fd)
        real_close(fd)

    def _boom(fd: int, data: bytes) -> int:
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(os, "close", _record_close)
    monkeypatch.setattr(os, "write", _boom)

    with pytest.raises(OSError, match="No space left"):
        flow_app._acquire_refresh_lock(tmp_path)

    assert len(closed) == 1, "the lock fd stayed open: retention leak"
    assert (tmp_path / ".tepochcalli" / "db" / "refresh.lock").exists()
