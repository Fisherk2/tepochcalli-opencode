"""R2 (CP-B risk) + the index's read-only edge (Phase 2 review, 2026-10-27).

The problem: `_backend_instance` cached `Config` + reader PER PROCESS
while `rag_status` reloaded the toml per call (T4) — after a model
swap (ADR-008: `tepochcalli config embedder` + reindex in the SAME session),
`search` would name the OLD config as “current” and compare the new index
against the old model.

**Decision (documented here, in `_backend()` and in the T6 report):**
cheap RELOAD per invocation (`load_config` = toml reading, µs — the
expensive cost is the embedder, which stays lazy) + backend REBUILD
when the config changed (`Config.__eq__` compares sections, not `models_dir`).
So `search` and `rag_status` ALWAYS name the same config in a session, and
the new swap's reader/embedder is built on the first subsequent search
(lazy reader: no model loading in the rebuild itself).
"""

from __future__ import annotations

import asyncio
import sys
import threading
import time
import types
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

import pytest
from tepochcalli_flow.config import load_config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_mcp import backend as backend_module
from tepochcalli_mcp import server

NEW_MODEL = "openai/text-embedding-3-small"


def _wire_vault(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Temporary vault as server root + process-cache reset."""
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))


def test_backend_is_cached_while_the_config_is_unchanged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no changes, the factory caches: a single construction per session (T2 criterion)."""
    _wire_vault(tmp_path, monkeypatch)

    first = server._backend()

    assert server._backend() is first
    assert first.expected_model is not NEW_MODEL


def test_backend_construction_under_thread_race_builds_exactly_once(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Beta.15: `_backend()` enters via `asyncio.to_thread` from every request.

    Eight threads exiting at once with slowed construction (widened check-then-set
    window) must build ONE backend and receive the same
    object — without the lock, they built several (and several ops/models).
    """
    _wire_vault(tmp_path, monkeypatch)
    builds: list[int] = []
    barrier = threading.Barrier(8)
    real_backend = server._VaultSearchBackend

    class _SlowBackend(real_backend):  # type: ignore[valid-type, misc]
        def __init__(self, *args: object, **kwargs: object) -> None:
            builds.append(1)
            time.sleep(0.05)  # deliberately widens the check-then-set window
            super().__init__(*args, **kwargs)  # type: ignore[arg-type]

    monkeypatch.setattr(server, "_VaultSearchBackend", _SlowBackend)

    def _race() -> object:
        barrier.wait(timeout=10)
        return server._backend()

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(lambda _i: _race(), range(8)))

    assert len(builds) == 1, f"constructions under race: {len(builds)} (expected: 1)"
    assert all(result is results[0] for result in results)


def test_backend_rebuilds_after_a_config_swap_in_the_same_session(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Swap (ADR-008) in the same session ⇒ NEW backend with the NEW config (R2)."""
    _wire_vault(tmp_path, monkeypatch)
    first = server._backend()
    config_dir = tmp_path / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "litellm"\nmodel = "{NEW_MODEL}"\n',
        encoding="utf-8",
    )

    swapped = server._backend()

    assert swapped is not first, "R2: the old cache must NOT survive a config swap"
    assert swapped.expected_model == NEW_MODEL, "the config named by search is the NEW one"
    assert server._backend() is swapped, "after the rebuild it caches again (no rebuild loop)"


def _write_swap_toml(tmp_path: Path) -> None:
    """Config swap (ADR-008) as in the R2 test above: litellm + NEW_MODEL."""
    config_dir = tmp_path / ".tepochcalli"
    config_dir.mkdir(parents=True, exist_ok=True)
    (config_dir / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "litellm"\nmodel = "{NEW_MODEL}"\n',
        encoding="utf-8",
    )


def test_backend_rebuild_releases_old_resident_reader_before_discarding(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Config-change rebuild releases the OLD read model BEFORE discarding it.

    Proven defect (beta.26 bench, 2026-12-25): the rebuild orphaned the old
    instance without releasing its resident reader, so its CUDA blocks stayed
    reserved in the process allocator pool and the write child's VRAM
    preflight rightly refused the swap (`E_INSUFFICIENT_VRAM`).
    """
    _wire_vault(tmp_path, monkeypatch)
    first = server._backend()
    releases: list[str] = []
    real_release = first.release_read_model

    def _release() -> None:
        releases.append("release")
        assert server._backend_instance is first, "release BEFORE the old instance is discarded"
        real_release()

    monkeypatch.setattr(first, "release_read_model", _release)
    first._reader = object()  # type: ignore[assignment]  # resident reader marker
    _write_swap_toml(tmp_path)

    swapped = server._backend()

    assert releases == ["release"], "the old resident reader must be released exactly once"
    assert first._reader is None, "real release ran: no reader stays resident on the orphan"
    assert swapped is not first
    assert swapped.expected_model == NEW_MODEL


def test_backend_first_build_and_unchanged_config_release_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """None → first build releases nothing; unchanged config returns the same instance."""
    _wire_vault(tmp_path, monkeypatch)
    releases: list[object] = []
    real_backend = server._VaultSearchBackend

    class _CountingBackend(real_backend):  # type: ignore[valid-type, misc]
        def release_read_model(self) -> None:
            releases.append(self)
            super().release_read_model()

    monkeypatch.setattr(server, "_VaultSearchBackend", _CountingBackend)

    first = server._backend()

    assert releases == [], "first-and-only build (None): nothing to release"
    first._reader = object()  # type: ignore[assignment]
    assert server._backend() is first, "unchanged config: same instance, no rebuild"
    assert releases == [], "unchanged config: no release"
    assert first._reader is not None


def test_backend_rebuild_releases_exactly_once_on_repeated_calls(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Second `_backend()` with the new config returns the cache: no double release."""
    _wire_vault(tmp_path, monkeypatch)
    first = server._backend()
    releases: list[str] = []
    real_release = first.release_read_model

    def _release() -> None:
        releases.append("release")
        real_release()

    monkeypatch.setattr(first, "release_read_model", _release)
    first._reader = object()  # type: ignore[assignment]
    _write_swap_toml(tmp_path)

    swapped = server._backend()
    assert server._backend() is swapped

    assert releases == ["release"]


def test_backend_rebuild_skips_release_on_partial_double_without_the_method(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Partial test doubles without `release_read_model` are discarded without raising."""
    _wire_vault(tmp_path, monkeypatch)
    double = types.SimpleNamespace(config=load_config(tmp_path))
    monkeypatch.setattr(server, "_backend_instance", double)
    _write_swap_toml(tmp_path)

    swapped = server._backend()

    assert swapped is not double  # type: ignore[comparison-overlap]
    assert swapped.expected_model == NEW_MODEL


def test_unreadable_table_escalates_instead_of_faking_empty(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Let a lancedb `ValueError` over an EXISTING but unreadable table ESCALATE (2026-10-27.

    review).

    NEW semantics (broken ≠ empty): only absence (DB or table) returned before the honest empty of
    `INDEX_EMPTY`; a table with an incompatible schema is a BROKEN index — faking `rows == 0` hid
    the failure — and the `ValueError` rises so `internal_guard` turns it `INTERNAL`.
    """
    import lancedb
    from tepochcalli_flow.config import load_config
    from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

    (tmp_path / DB_RELPATH).mkdir(parents=True)  # the DB exists: the failure is READ-side

    class _UnreadableDb:
        """Entry that LISTS the table but fails opening it (incompatible schema)."""

        async def list_tables(self) -> object:
            return types.SimpleNamespace(tables=[TABLE_NAME])

        async def open_table(self, name: str) -> object:
            raise ValueError(f"tabla {name} ilegible (esquema incompatible)")

        def close(self) -> None:
            """Sync `close()` unannotated in lancedb 0.40.0 — the backend does not expect it."""

    async def _connect(_uri: str) -> _UnreadableDb:
        return _UnreadableDb()

    monkeypatch.setattr(lancedb, "connect_async", _connect)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    with pytest.raises(ValueError, match="ilegible"):
        asyncio.run(backend.index_models())
    with pytest.raises(ValueError, match="ilegible"):
        asyncio.run(backend.index_meta())


def test_table_absent_after_db_exists_yields_the_honest_empty(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Present DB but WITHOUT a `chunks` table ⇒ empty set()/meta (`INDEX_EMPTY`, not `INTERNAL`).

    The 2026-10-27 review differentiation: absence is detected WITH
    `list_tables()` (lancedb 0.40) BEFORE opening, without faking the empty by exception
    code — and without connecting when `db/` does not even exist.
    """
    import lancedb
    from tepochcalli_flow.config import load_config

    class _EmptyDb:
        async def list_tables(self) -> object:
            return types.SimpleNamespace(tables=[])

        async def open_table(self, name: str) -> object:
            raise AssertionError(f"no se debe abrir {name}: la tabla no existe")

        def close(self) -> None:
            """Sync `close()` unannotated in lancedb 0.40.0 — the backend does not expect it."""

    async def _connect(_uri: str) -> _EmptyDb:
        return _EmptyDb()

    monkeypatch.setattr(lancedb, "connect_async", _connect)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == set()
    meta = asyncio.run(backend.index_meta())
    assert (meta["rows"], meta["models"], meta["last_refresh"]) == (0, set(), None)


# --- perf axis: the models cache (without projecting the whole index per search) ---------


class _FakeQuery:
    """Minimal `AsyncQuery`: records the projection and returns the current rows."""

    def __init__(self, table: _FakeTable) -> None:
        self._table = table
        self._columns: tuple[str, ...] = ()

    def select(self, columns: list[str]) -> _FakeQuery:
        self._columns = tuple(columns)
        return self

    async def to_list(self) -> list[dict[str, object]]:
        self._table.select_calls.append(self._columns)
        if not self._columns:
            return [dict(row) for row in self._table.rows]
        # real lancedb fails if a missing column is projected: the fake emulates it
        for row in self._table.rows:
            missing = [column for column in self._columns if column not in row]
            if missing:
                raise ValueError(f"No field named {missing[0]}")
        return [{column: row[column] for column in self._columns} for row in self._table.rows]


class _FakeTable:
    """`chunks` table with mutable rows: spies on `count_rows` and projections."""

    def __init__(self, rows: list[dict[str, object]]) -> None:
        self.rows = rows
        self.count_calls = 0
        self.select_calls: list[tuple[str, ...]] = []

    async def count_rows(self) -> int:
        self.count_calls += 1
        return len(self.rows)

    def query(self) -> _FakeQuery:
        return _FakeQuery(self)


class _FakeDb:
    """Minimal connection listing and opening the fake table."""

    def __init__(self, table: _FakeTable) -> None:
        self._table = table

    async def list_tables(self) -> object:
        return types.SimpleNamespace(tables=[TABLE_NAME])

    async def open_table(self, name: str) -> _FakeTable:
        assert name == TABLE_NAME
        return self._table

    def close(self) -> None:
        """Sync `close()` unannotated in lancedb 0.40.0 — the backend does not expect it."""


def _install_fake_table(monkeypatch: pytest.MonkeyPatch, table: _FakeTable, vault: Path) -> None:
    """Vault with a present DB + `lancedb.connect_async` pointing at the fake table."""
    import lancedb

    (vault / DB_RELPATH).mkdir(parents=True)

    async def _connect(_uri: str) -> _FakeDb:
        return _FakeDb(table)

    monkeypatch.setattr(lancedb, "connect_async", _connect)


def test_models_on_empty_index_uses_count_rows_and_never_projects(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Empty index: `count_rows()` (O(1)) decides the empty WITHOUT projecting rows."""
    table = _FakeTable([])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == set()
    assert table.count_calls == 1, "the empty is decided with count_rows"
    assert table.select_calls == [], "with no rows NO projection is materialized"


def test_models_cache_serves_stale_until_the_generation_is_bumped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Generation cache: without invalidation it serves the old state; on bump, the new one."""
    table = _FakeTable([{"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == {"modelo-A"}
    table.rows = [{"model": "modelo-B", "indexed_at": "2026-02-02T00:00:00+00:00"}]
    assert asyncio.run(backend.index_models()) == {"modelo-A"}, "no invalidation, NO re-read"

    backend_module.invalidate_models_cache()  # what an effective refresh does

    assert asyncio.run(backend.index_models()) == {"modelo-B"}, "invalidate ⇒ new model"


def test_index_meta_derives_last_refresh_with_its_own_projection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`index_meta` reads `max(indexed_at)` with its OWN projection (outside `search`)."""
    table = _FakeTable(
        [
            {"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"},
            {"model": "modelo-A", "indexed_at": "2026-03-03T00:00:00+00:00"},
        ]
    )
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    meta = asyncio.run(backend.index_meta())

    assert (meta["rows"], meta["models"]) == (2, {"modelo-A"})
    assert meta["last_refresh"] == "2026-03-03T00:00:00+00:00"
    assert ("indexed_at",) in table.select_calls


def test_model_only_table_serves_search_and_index_models(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Legacy/partial table without `indexed_at`: `search` keeps serving; `rag_status` escalates.

    Pre-wave contract: `index_models` (`search`'s gate) projects ONLY `model`, so
    a table without `indexed_at` does not break searches; `index_meta` reads that column
    apart and its `ValueError` rises to `INTERNAL` (broken ≠ empty, unmasked).
    """
    table = _FakeTable([{"model": "modelo-A"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))

    assert asyncio.run(backend.index_models()) == {"modelo-A"}
    assert table.select_calls == [("model",)], "the search path does not project indexed_at"
    with pytest.raises(ValueError, match="indexed_at"):
        asyncio.run(backend.index_meta())


@dataclass
class _FakeReport:
    """Substitute of `RefreshReport` for `asdict` (refresh-contract fields)."""

    scanned: int = 0
    indexed: int = 0
    skipped: int = 0
    elapsed_ms: int = 1
    locked: bool = False
    roots: list[str] = field(default_factory=list)


def test_refresh_invalidates_the_models_cache_without_restarting(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`index_refresh` (model A) → `search` sees B after the refresh, WITHOUT restarting the.

    process.

    Pins the complete chain: `_refresh_once` (the ONLY writer) invalidates the `backend` generation
    and the next models read sees the NEW index.
    """
    table = _FakeTable([{"model": "modelo-A", "indexed_at": "2026-01-01T00:00:00+00:00"}])
    _install_fake_table(monkeypatch, table, tmp_path)
    backend = server._VaultSearchBackend(tmp_path, load_config(tmp_path))
    assert asyncio.run(backend.index_models()) == {"modelo-A"}

    def _refresh_blocking(
        directories: tuple[str, ...] | None = None, *, latency_gate: bool = True
    ) -> _FakeReport:
        table.rows = [{"model": "modelo-B", "indexed_at": "2026-02-02T00:00:00+00:00"}]
        return _FakeReport(roots=list(directories or ()))

    fake_app = types.ModuleType("tepochcalli_flow.app")
    # Beta.23: `_refresh_once` resolves the vault via the composition
    # root seam BEFORE the Δ (device/mismatch-detection guard) — the fake
    # must expose the same `app` surface the root imports.
    fake_app.VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
    fake_app.resolve_vault_root = lambda: tmp_path
    fake_app.EmbeddingApiKeyMissingError = type("EmbeddingApiKeyMissingError", (Exception,), {})
    # D-GATE beta.18: the composition root also imports the latency exception.
    fake_app.ProviderLatencyGateError = type("ProviderLatencyGateError", (Exception,), {})
    fake_app.refresh_blocking = _refresh_blocking
    monkeypatch.setitem(sys.modules, "tepochcalli_flow.app", fake_app)

    report = server._refresh_once(())

    assert report["locked"] is False
    assert asyncio.run(backend.index_models()) == {"modelo-B"}, (
        "the refresh invalidates the cache: search sees the new model with no restart"
    )
