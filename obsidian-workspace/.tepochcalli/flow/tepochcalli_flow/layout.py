"""Layout of the `.tepochcalli/` runtime — SINGLE path of truth for app/reader/verify (D11).

Shared layout constants: before they lived duplicated in `app`, the adapter
and `verify` with cross-module docstrings (“without importing app”, “same relative”).
One engine-free module --std design in spec-vault-structure.md-- from which
the write-path, read-path, verifier and tests point.
"""

from __future__ import annotations

from pathlib import Path
from typing import Final

DB_RELPATH: Final = Path(".tepochcalli/db/tepochcalli.lance")
"""Embedded LanceDB base under the vault (ADR-002; spec-rag-engine §Target)."""

TABLE_NAME: Final = "chunks"
"""Single table of the index (spec-rag-engine §Target LanceDB + indexes)."""

ENGINE_STATE_RELPATH: Final = Path(".tepochcalli/db/cocoindex")
"""Derived engine state (D14): under `db/`, gitignored, next to LanceDB.

Co-located with `DB_RELPATH` so that a single `rm -r .tepochcalli/db/` —the
promise of spec-rag-engine §Rollback— rebuilds LanceDB and the engine state
at the same time; never in `flow/`, which is versioned source code
(spec-vault-structure §gitignore).
"""

LOCK_RELPATH: Final = Path(".tepochcalli/db/refresh.lock")
"""Refresh lock file under `.tepochcalli/db/` — deliberate decision T8 (T2, D14).

* **Location:** `db/` is the gitignored artifact the refresh PROTECTS
  (LanceDB + engine state): lock next to what it mutates, without dirtying
  `git status` and cleaned by the same `rm -r .tepochcalli/db/` of the rollback.
* **The lock is NOT the file: it is the OS exclusive lock on it.** The
  kernel releases it even if the process dies with SIGKILL, so A CRASH CANNOT
  LEAVE A HELD LOCK. A residual lock file (e.g. with the pid of a
  dead process) is harmless: it holds no lock and the next
  pass reuses it — it is never deleted, because the `unlink`/`create` pair
  introduces races between contenders.
* Second concurrent invocation ⇒ the lock fails ⇒ `RefreshReport(...,
  locked=True)` WITHOUT starting an update: it closes the double-write that ADR-002 §6
  accepts as a risk.
* POSIX branch (`fcntl.flock`) + Windows branch (`msvcrt.locking`, ADR-003); the
  win32 has no coverage in phase 1 CI (only the real flock is tested).
"""
