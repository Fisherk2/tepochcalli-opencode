"""Read-model lifecycle guards (beta.26 T06, spec-model-lifecycle §D-7).

Seam under test: `_VaultSearchBackend.release_read_model()` /
`release_if_idle()` — drop the reader (and with it, through the embed
closure, the local op/model), `gc.collect()`, and `torch.cuda.empty_cache()`
ONLY when a `torch` module is already loaded AND CUDA is initialized
(never a hard torch import: CPU-only vaults never pay it). Lazy reload:
the next `cited_chunks` rebuilds. TTL: `[embedding] idle_unload_seconds`
(default 300, 0 disables), checked at tool-call entry points only — no
background thread (D-7 known limit).

All fakes: no GPU, no model load. The reader class is swapped for a
counting fake, `_read_embedder` for a constant, `torch` for a recording
namespace in `sys.modules`, monotonic for a mutable clock.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import os
import subprocess
import sys
import threading
import types
from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from pathlib import Path

import pytest
import tepochcalli_flow
from tepochcalli_flow.config import Config, load_config
from tepochcalli_mcp import backend as backend_module
from tepochcalli_mcp import refresh_state, server
from tepochcalli_mcp.backend import _VaultSearchBackend
from tepochcalli_mcp.embedder import EmbedderMismatchError

CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")
SHA40 = "a" * 40


@pytest.fixture(autouse=True)
def _reset_refresh_state() -> Iterator[None]:
    """Isolate the parent-side refresh-cause state between tests (gap1)."""
    refresh_state.clear_refresh_cause()
    yield
    refresh_state.clear_refresh_cause()


def _write_toml(vault: Path, body: str) -> None:
    path = vault / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")


def _backend(tmp_path: Path, *, idle_unload_seconds: int | None = None) -> _VaultSearchBackend:
    """Real backend over the tmp vault, optionally with an overridden TTL."""
    config = load_config(tmp_path)
    if idle_unload_seconds is not None:
        config = replace(
            config, embedding=replace(config.embedding, idle_unload_seconds=idle_unload_seconds)
        )
    return _VaultSearchBackend(tmp_path, config)


class _FakeCuda:
    """Recording `torch.cuda` stand-in."""

    def __init__(self, initialized: bool, *, raises: bool = False) -> None:
        self._initialized = initialized
        self._raises = raises
        self.empty_cache_calls = 0

    def is_initialized(self) -> bool:
        return self._initialized

    def empty_cache(self) -> None:
        self.empty_cache_calls += 1
        if self._raises:
            raise RuntimeError("fake empty_cache failure")


class _CountingReader:
    """`LanceDBChunkReader` stand-in: counts constructions, never searches."""

    builds = 0

    def __init__(self, db_uri: object, embed: object = None) -> None:
        type(self).builds += 1
        self._embed = embed

    async def search(self, query: str, top_k: int, path_filter: str | None) -> list[object]:
        return []


def _install_counting_reader(monkeypatch: pytest.MonkeyPatch) -> type[_CountingReader]:
    """Swap the lazy reader class + read embedder for fakes (reset counter)."""
    _CountingReader.builds = 0
    monkeypatch.setattr(
        "tepochcalli_flow.adapters.lancedb_reader.LanceDBChunkReader", _CountingReader
    )
    monkeypatch.setattr(backend_module, "_read_embedder", lambda config: lambda text: [0.0])
    return _CountingReader


# --- (a) release seam: drop + gc + empty_cache gating --------------------------


def test_release_drops_reader_and_empties_cache_when_torch_initialized(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Loaded+initialized fake torch ⇒ reader dropped, gc ran, empty_cache called once."""
    backend = _backend(tmp_path)
    backend._reader = object()  # type: ignore[assignment]
    backend._reader_last_used = 1.0
    cuda = _FakeCuda(initialized=True)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))
    gc_calls: list[int] = []
    monkeypatch.setattr(backend_module.gc, "collect", lambda: gc_calls.append(1))

    backend.release_read_model()

    assert backend._reader is None
    assert backend._reader_last_used is None
    assert cuda.empty_cache_calls == 1
    assert gc_calls == [1]


def test_release_skips_empty_cache_when_cuda_not_initialized(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Torch loaded but CUDA NOT initialized ⇒ no empty_cache, no error, reader dropped."""
    backend = _backend(tmp_path)
    backend._reader = object()  # type: ignore[assignment]
    cuda = _FakeCuda(initialized=False)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))

    backend.release_read_model()  # must not raise

    assert backend._reader is None
    assert cuda.empty_cache_calls == 0


def test_release_without_torch_loaded_never_imports_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """No `torch` in sys.modules ⇒ release succeeds WITHOUT importing torch."""
    backend = _backend(tmp_path)
    backend._reader = object()  # type: ignore[assignment]
    monkeypatch.delitem(sys.modules, "torch", raising=False)

    backend.release_read_model()  # must not raise / import

    assert backend._reader is None
    assert "torch" not in sys.modules


def test_release_swallows_empty_cache_failures(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A failing empty_cache is best-effort: the release still succeeds."""
    backend = _backend(tmp_path)
    backend._reader = object()  # type: ignore[assignment]
    cuda = _FakeCuda(initialized=True, raises=True)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))

    backend.release_read_model()  # must not raise

    assert backend._reader is None
    assert cuda.empty_cache_calls == 1


def test_release_is_idempotent(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Idempotent releases still clear the cache (no early return on `_reader is None`)."""
    backend = _backend(tmp_path)
    backend.release_read_model()  # no torch loaded yet: gc only, no empty_cache
    backend._reader = object()  # type: ignore[assignment]
    cuda = _FakeCuda(initialized=True)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))

    backend.release_read_model()
    backend.release_read_model()

    assert backend._reader is None
    assert cuda.empty_cache_calls == 2


# --- (c) lazy reload ------------------------------------------------------------


def test_cited_chunks_rebuilds_after_release(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Build → release → cited_chunks builds AGAIN (counting reader factory)."""
    reader_cls = _install_counting_reader(monkeypatch)
    backend = _backend(tmp_path)

    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 1
    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 1, "warm reader is reused while resident"

    backend.release_read_model()

    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 2, "first query after release rebuilds (cold)"


class _ReleasingReaderLock:
    """Lock whose exit simulates a concurrent `release_read_model()` (D-7 race)."""

    def __init__(self, backend: _VaultSearchBackend) -> None:
        self._backend = backend
        self._inner = backend._reader_lock
        self._released = False
        self._thread: threading.Thread | None = None

    def __enter__(self) -> None:
        self._inner.__enter__()

    def __exit__(self, *exc: object) -> None:
        self._inner.__exit__(*exc)
        if not self._released:
            self._released = True
            self._thread = threading.Thread(target=self._backend.release_read_model)
            self._thread.start()

    def join(self) -> None:
        if self._thread is not None:
            self._thread.join(timeout=5)


def test_cited_chunks_binds_local_reader_inside_lock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Concurrent release right after the cold build still uses the bound local reader."""
    reader_cls = _install_counting_reader(monkeypatch)
    backend = _backend(tmp_path)
    lock = _ReleasingReaderLock(backend)
    backend._reader_lock = lock  # type: ignore[assignment]

    result = asyncio.run(backend.cited_chunks("q", 5, None))
    lock.join()

    assert result == []
    assert reader_cls.builds == 1
    assert backend._reader is None, "the simulated concurrent release dropped the reader"


def test_release_read_model_waits_for_in_flight_search(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Release drains active searches before gc/empty_cache (D-7 single residency)."""
    backend = _backend(tmp_path)
    started = threading.Event()
    finish = threading.Event()

    class _BlockingReader:
        async def search(self, query: str, top_k: int, path_filter: str | None) -> list[object]:
            started.set()
            while not finish.is_set():
                await asyncio.sleep(0.005)
            return []

    backend._reader = _BlockingReader()  # type: ignore[assignment]
    backend._reader_last_used = backend_module.monotonic()
    cuda = _FakeCuda(initialized=True)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))

    search_done = threading.Event()

    def _run_search() -> None:
        asyncio.run(backend.cited_chunks("q", 5, None))
        search_done.set()

    search_thread = threading.Thread(target=_run_search)
    search_thread.start()
    assert started.wait(timeout=5), "search started"

    release_done = threading.Event()

    def _run_release() -> None:
        backend.release_read_model()
        release_done.set()

    release_thread = threading.Thread(target=_run_release)
    release_thread.start()
    assert not release_done.wait(timeout=0.2), "release waits for the in-flight search"
    assert cuda.empty_cache_calls == 0, "empty_cache waits for the drain"

    finish.set()
    assert release_done.wait(timeout=5)
    assert cuda.empty_cache_calls >= 1
    search_thread.join(timeout=5)
    release_thread.join(timeout=5)
    assert search_done.is_set()


def test_release_read_model_gives_up_after_drain_deadline(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A stuck in-flight search does not hold `release_read_model` past its deadline."""
    monkeypatch.setattr(backend_module, "_RELEASE_DRAIN_SECONDS", 0.1)
    backend = _backend(tmp_path)
    started = threading.Event()
    finish = threading.Event()

    class _BlockingReader:
        async def search(self, query: str, top_k: int, path_filter: str | None) -> list[object]:
            started.set()
            while not finish.is_set():
                await asyncio.sleep(0.005)
            return []

    backend._reader = _BlockingReader()  # type: ignore[assignment]
    backend._reader_last_used = backend_module.monotonic()

    search_thread = threading.Thread(target=lambda: asyncio.run(backend.cited_chunks("q", 5, None)))
    search_thread.start()
    assert started.wait(timeout=5), "search started"

    release_done = threading.Event()

    def _run_release() -> None:
        backend.release_read_model()
        release_done.set()

    release_thread = threading.Thread(target=_run_release)
    release_thread.start()
    assert release_done.wait(timeout=2), "release returns bounded despite the unfinished search"
    assert backend._reader is None
    assert search_thread.is_alive(), "the search is still unfinished when release returns"

    finish.set()
    search_thread.join(timeout=5)
    release_thread.join(timeout=5)


def test_cited_chunks_waits_while_write_residency_holds(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """During `write_residency()`, a concurrent search builds/uses no reader (D-7)."""
    reader_cls = _install_counting_reader(monkeypatch)
    backend = _backend(tmp_path)
    results: list[list[object]] = []

    def _run_search() -> None:
        results.append(asyncio.run(backend.cited_chunks("q", 5, None)))

    with backend.write_residency():
        search_thread = threading.Thread(target=_run_search)
        search_thread.start()
        search_thread.join(timeout=0.2)
        assert search_thread.is_alive(), "search waits for the write gate"
        assert reader_cls.builds == 0, "no reader built while the child owns residency"
    search_thread.join(timeout=5)
    assert not search_thread.is_alive()
    assert reader_cls.builds == 1
    assert results == [[]]


def test_overlapping_write_residency_contexts_keep_search_gated(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Two overlapping write residencies keep the gate closed until the outer exits."""
    reader_cls = _install_counting_reader(monkeypatch)
    backend = _backend(tmp_path)
    results: list[list[object]] = []

    def _run_search() -> None:
        results.append(asyncio.run(backend.cited_chunks("q", 5, None)))

    with backend.write_residency():
        with backend.write_residency():
            pass  # the inner context exits: the outer one still owns residency
        search_thread = threading.Thread(target=_run_search)
        search_thread.start()
        search_thread.join(timeout=0.2)
        assert search_thread.is_alive(), "search stays gated while the outer write holds"
        assert reader_cls.builds == 0, "no reader built while the outer child owns residency"
    search_thread.join(timeout=5)
    assert not search_thread.is_alive()
    assert reader_cls.builds == 1
    assert results == [[]]


def test_cited_chunks_does_not_block_the_event_loop_during_write(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The write-gate wait runs off the loop: a sibling coroutine ticks meanwhile."""
    reader_cls = _install_counting_reader(monkeypatch)
    backend = _backend(tmp_path)
    release = threading.Event()
    held = threading.Event()
    ticked = threading.Event()
    ticked_while_held: list[bool] = []

    def _hold_write() -> None:
        with backend.write_residency():
            held.set()
            release.wait(timeout=2)
            ticked_while_held.append(ticked.is_set())

    holder = threading.Thread(target=_hold_write)
    holder.start()
    assert held.wait(timeout=5), "write residency entered"

    async def run() -> list[object]:
        search_task = asyncio.create_task(backend.cited_chunks("q", 5, None))
        await asyncio.sleep(0)  # let the search reach the gate
        await asyncio.sleep(0.05)
        ticked.set()
        assert not search_task.done(), "the search still waits on the write gate"
        assert reader_cls.builds == 0, "no reader built while the child owns residency"
        release.set()
        return await asyncio.wait_for(search_task, timeout=5)

    result = asyncio.run(run())
    holder.join(timeout=5)
    assert ticked_while_held == [True], "the loop kept ticking while the write held residency"
    assert reader_cls.builds == 1
    assert result == []


# --- (d) idle TTL ---------------------------------------------------------------


def test_ttl_expired_releases_at_cited_chunks_entry_and_rebuilds(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Expired ⇒ entry releases, then the lazy path rebuilds; last_used refreshes."""
    reader_cls = _install_counting_reader(monkeypatch)
    now = [1000.0]
    monkeypatch.setattr(backend_module, "monotonic", lambda: now[0])
    backend = _backend(tmp_path, idle_unload_seconds=300)

    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 1
    assert backend._reader_last_used == 1000.0

    now[0] = 1299.0  # not yet expired
    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 1, "within TTL the reader is kept"
    assert backend._reader_last_used == 1299.0, "each use refreshes last_used"

    now[0] = 1299.0 + 300.0  # exactly at TTL ⇒ expired (>= rule)
    asyncio.run(backend.cited_chunks("q", 5, None))
    assert reader_cls.builds == 2, "expired at entry ⇒ released, then rebuilt lazily"


def test_ttl_zero_disables_idle_release(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`idle_unload_seconds = 0` disables the idle release entirely (D-7)."""
    reader_cls = _install_counting_reader(monkeypatch)
    now = [0.0]
    monkeypatch.setattr(backend_module, "monotonic", lambda: now[0])
    backend = _backend(tmp_path, idle_unload_seconds=0)

    asyncio.run(backend.cited_chunks("q", 5, None))
    now[0] = 10_000_000.0
    backend.release_if_idle()

    assert backend._reader is not None, "ttl=0 never releases on idle"
    assert reader_cls.builds == 1


def test_release_if_idle_without_reader_is_noop(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """No reader ⇒ release_if_idle is a no-op success."""
    monkeypatch.setattr(backend_module, "monotonic", lambda: 9999.0)
    backend = _backend(tmp_path, idle_unload_seconds=1)

    backend.release_if_idle()  # must not raise

    assert backend._reader is None


def test_ttl_expired_releases_at_index_meta_entry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`rag_status` entry point: index_meta checks TTL before reading state."""
    now = [10_000.0]
    monkeypatch.setattr(backend_module, "monotonic", lambda: now[0])
    backend = _backend(tmp_path, idle_unload_seconds=300)
    backend._reader = object()  # type: ignore[assignment]
    backend._reader_last_used = 0.0  # long idle

    meta = asyncio.run(backend.index_meta())

    assert meta["rows"] == 0  # empty vault: no DB materialized in tmp_path
    assert backend._reader is None, "expired reader released at index_meta entry"


# --- (e) config loader: [embedding] idle_unload_seconds -------------------------


def _load_with_idle(tmp_path: Path, toml_value: str | None) -> Config:
    body = '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\ndevice = "cuda"\n'
    if toml_value is not None:
        body += f"idle_unload_seconds = {toml_value}\n"
    _write_toml(tmp_path, body)
    return load_config(tmp_path)


def test_loader_idle_absent_defaults_300(tmp_path: Path) -> None:
    """Key absent ⇒ 300 (spec §Config key)."""
    assert _load_with_idle(tmp_path, None).embedding.idle_unload_seconds == 300


@pytest.mark.parametrize(("toml_value", "expected"), [("120", 120), ("0", 0), ("86400", 86400)])
def test_loader_idle_valid_values(tmp_path: Path, toml_value: str, expected: int) -> None:
    """Valid [0, 86400] integers pass through (0 = disabled)."""
    assert _load_with_idle(tmp_path, toml_value).embedding.idle_unload_seconds == expected


@pytest.mark.parametrize("toml_value", ['"300"', "-1", "86401", "true", "1.5"])
def test_loader_idle_invalid_warns_and_defaults_300(
    tmp_path: Path, caplog: pytest.LogCaptureFixture, toml_value: str
) -> None:
    """Invalid (str/negative/out-of-range/bool/float) ⇒ warning + 300, sibling kept.

    The bool case pins the `isinstance(True, int)` trap: `true` must NOT
    be accepted as `1`, and the valid sibling `device` survives.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    config = _load_with_idle(tmp_path, toml_value)

    assert config.embedding.idle_unload_seconds == 300
    assert config.embedding.device == "cuda", "valid sibling survives an invalid idle value"
    messages = [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and "idle_unload_seconds" in record.getMessage()
    ]
    assert messages, "invalid idle value must warn naming the key"


# --- server wiring: release BEFORE the local write child spawns (T05 final) -----


@dataclass
class _FakeReport:
    """Substitute of `RefreshReport` for `asdict` (refresh-contract fields)."""

    scanned: int = 1
    indexed: int = 1
    skipped: int = 0
    elapsed_ms: int = 1
    locked: bool = False
    roots: list[str] = field(default_factory=lambda: ["00-resources"])


def _wire_server(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    toml_body: str,
    refresh_blocking: object,
) -> tuple[_VaultSearchBackend, Config]:
    """Preset the composition root seams `_refresh_once` consumes."""
    _write_toml(tmp_path, toml_body)
    config = load_config(tmp_path)
    backend = _VaultSearchBackend(tmp_path, config)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_backend", lambda: backend)
    monkeypatch.setattr(server, "_config_snapshot", lambda vault_root: (config, True))
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)
    fake_app = types.ModuleType("tepochcalli_flow.app")
    fake_app.VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
    fake_app.resolve_vault_root = lambda: tmp_path  # noqa: E731 - fake seam, mirrors existing harness
    fake_app.EmbeddingApiKeyMissingError = type("EmbeddingApiKeyMissingError", (Exception,), {})
    fake_app.ProviderLatencyGateError = type("ProviderLatencyGateError", (Exception,), {})
    fake_app.refresh_blocking = refresh_blocking
    monkeypatch.setitem(sys.modules, "tepochcalli_flow.app", fake_app)
    return backend, config


LOCAL_TOML = f'[embedding]\nprovider = "local"\nmodel = "m"\nrevision = "{SHA40}"\ndevice = "cpu"\n'
LITELLM_TOML = '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n'


def _explode_refresh(*_args: object, **_kwargs: object) -> None:
    raise AssertionError("the parent must never call refresh_blocking for a local provider")


def test_refresh_once_releases_read_model_before_local_child_spawn(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Local write ⇒ read model released BEFORE the child spawns (D-7/D-5)."""
    order: list[str] = []

    def _child(vault_root: Path, **_kwargs: object) -> dict[str, object]:
        order.append("spawn")
        return {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 1,
            "locked": False,
            "roots": ["00-resources"],
        }

    backend, _config = _wire_server(
        tmp_path, monkeypatch, toml_body=LOCAL_TOML, refresh_blocking=_explode_refresh
    )
    real_release = backend.release_read_model

    def _release() -> None:
        order.append("release")
        real_release()

    monkeypatch.setattr(backend, "release_read_model", _release)
    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", _child)
    backend._reader = object()  # type: ignore[assignment]

    report = server._refresh_once(())

    assert report["locked"] is False
    assert order.index("release") < order.index("spawn"), "release BEFORE spawn (D-7)"
    assert backend._reader is None


def test_refresh_once_keeps_read_model_after_litellm_write(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`provider=litellm` has no GPU weights ⇒ the read model is untouched."""

    def _refresh(directories: object = None, *, latency_gate: bool = True) -> _FakeReport:
        return _FakeReport()

    backend, _config = _wire_server(
        tmp_path, monkeypatch, toml_body=LITELLM_TOML, refresh_blocking=_refresh
    )
    sentinel = object()
    backend._reader = sentinel  # type: ignore[assignment]

    server._refresh_once(())

    assert backend._reader is sentinel


def test_refresh_once_failed_local_write_released_before_spawn(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Failed local write ⇒ already released BEFORE the spawn (never reloaded)."""

    def _child(vault_root: Path, **_kwargs: object) -> dict[str, object]:
        raise RuntimeError("boom")

    backend, _config = _wire_server(
        tmp_path, monkeypatch, toml_body=LOCAL_TOML, refresh_blocking=_explode_refresh
    )
    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", _child)
    backend._reader = object()  # type: ignore[assignment]

    with pytest.raises(RuntimeError, match="boom"):
        server._refresh_once(())

    assert backend._reader is None, "released before spawn; a failed child does not reload it"


def test_refresh_once_entry_releases_expired_reader(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """TTL check at `_refresh_once` entry (even for litellm, which skips post-release)."""

    def _refresh(directories: object = None, *, latency_gate: bool = True) -> _FakeReport:
        return _FakeReport()

    backend, _config = _wire_server(
        tmp_path, monkeypatch, toml_body=LITELLM_TOML, refresh_blocking=_refresh
    )
    backend._reader = object()  # type: ignore[assignment]
    backend._reader_last_used = 0.0
    monkeypatch.setattr(backend_module, "monotonic", lambda: 10_000.0)

    server._refresh_once(())

    assert backend._reader is None


def test_refresh_once_releases_after_successful_rebuild(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Rebuild path: read model released before the rebuild child spawns (D-7)."""
    backend, _config = _wire_server(
        tmp_path,
        monkeypatch,
        toml_body=LOCAL_TOML,
        refresh_blocking=lambda directories=None, *, latency_gate=True: _FakeReport(),
    )
    backend._reader = object()  # type: ignore[assignment]
    calls = iter([({"old-model"}, "m"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(calls))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda vault_root, index_models=None, expected_model=None: {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 1,
            "locked": False,
        },
    )

    report = server._refresh_once(())

    assert report["locked"] is False
    assert backend._reader is None


# --- beta.26 T07 (W5): same-dimension retention at the postcheck seam --------
# Real-row retention (LanceDB contents) is proven by the TD-98-corrected
# real-engine guards in `test_mcp_swap_rebuild_beta23.py`
# (`test_swap_rebuild_purges_rows_of_embed_failing_file`,
# `test_swap_rebuild_all_fail_is_typed_and_honestly_empty` — both fakes are
# 8d now, so retention would be visible if the wipe silently failed). This
# section pins the SERVER-side half of ADR-034 on the T06 seam harness:
# which outcomes may move the sidecar/roots, and which must not.

_OLD_MODEL = "fake/modelo-a"
_NEW_MODEL = "fake/modelo-b"


def _wire_rebuild(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    fresh: dict[str, object],
    backend_models: set[str],
) -> Path:
    """Preset `_refresh_once` for the mismatch path; returns the sidecar path.

    The mismatch sequence is the two-call beta.24 postcheck protocol:
    first call sees the OLD index, second (postcheck) sees the resealed
    state described by `backend_models` via the fake backend.
    """
    sidecar = tmp_path / ".tepochcalli" / "db" / "index-meta.json"
    sidecar.parent.mkdir(parents=True, exist_ok=True)
    sidecar.write_text('{"model":"fake/modelo-a","dims":8,"revision":null}\n', encoding="utf-8")
    (tmp_path / ".tepochcalli" / "db" / "tepochcalli.lance").mkdir(exist_ok=True)
    _wire_server(
        tmp_path,
        monkeypatch,
        toml_body=(
            '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b"\n'
            'env_name_api_key = "FAKE_KEY_ENV"\n'
        ),
        refresh_blocking=_explode_refresh,
    )
    seq = iter([({_OLD_MODEL}, _NEW_MODEL), None])

    def _mismatch() -> tuple[set[str], str] | None:
        return next(seq)

    async def _index_models() -> set[str]:
        return set(backend_models)

    monkeypatch.setattr(server, "_index_mismatch", _mismatch)
    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", lambda _root, **_kw: fresh)
    monkeypatch.setattr(
        server,
        "_backend",
        lambda: types.SimpleNamespace(
            index_models=_index_models,
            release_read_model=lambda: None,
            release_if_idle=lambda: None,
            write_residency=lambda: contextlib.nullcontext(),
        ),
    )
    monkeypatch.setattr(server, "_last_refresh_roots_state", ("preset-root",))
    return sidecar


def _json_events(caplog: pytest.LogCaptureFixture) -> list[dict[str, object]]:
    events: list[dict[str, object]] = []
    for record in caplog.records:
        message = record.getMessage()
        if message.startswith("{"):
            events.append(json.loads(message))
    return events


def test_rebuild_partial_failure_returns_report_and_reseals_to_new_model(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """ADR-034 partial success: report + `files[]` problems, sidecar/roots move.

    Seam-level control: pre-rebuild index models are the OLD model only
    (`models_before`); post-partial they are the NEW model only
    (`models_after`). The real-row control (no A-rows in LanceDB) lives in
    the corrected swap suite cited above.
    """
    fresh = {
        "scanned": 3,
        "indexed": 2,
        "skipped": 1,
        "elapsed_ms": 9,
        "locked": False,
        "files": [
            {
                "path": "00-resources/bravo.md",
                "status": "error",
                "ms": 3,
                "reason": "embed_failed",
                "cause": "unclassified",
            }
        ],
    }
    sidecar = _wire_rebuild(tmp_path, monkeypatch, fresh=fresh, backend_models={_NEW_MODEL})

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        report = server._refresh_once(())

    assert report["indexed"] == 2
    files = report["files"]  # type: ignore[index]
    bravo = [f for f in files if f["path"].endswith("bravo.md")]  # type: ignore[attr-defined]
    assert bravo and bravo[0]["status"] == "error" and bravo[0]["reason"] == "embed_failed"
    assert json.loads(sidecar.read_text(encoding="utf-8"))["model"] == _NEW_MODEL
    assert server._last_refresh_roots_seam() == ("00-resources",)
    passed = [e for e in _json_events(caplog) if e.get("event") == "postcheck_passed"]
    assert passed, caplog.text
    assert passed[0]["models_before"] == [_OLD_MODEL], "control: rows were the old model"
    assert passed[0]["models_after"] == [_NEW_MODEL], "control: rows are only the new model"
    assert passed[0]["sidecar_updated"] is True


def test_rebuild_all_fail_is_typed_honestly_empty_and_moves_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """ADR-034 all-fail: typed mismatch, no sidecar/roots move (zero-indexed).

    The postcheck sees an EMPTY index (no mismatch), so the anti-vacío
    branch is the only guard: `scanned > 0` with `indexed == 0` must raise
    naming the PRE-wipe models instead of resealing an empty index.
    """
    fresh = {
        "scanned": 3,
        "indexed": 0,
        "skipped": 3,
        "elapsed_ms": 9,
        "locked": False,
        "files": [
            {"path": "00-resources/alpha.md", "status": "error", "ms": 1, "reason": "embed_failed"}
        ],
    }
    sidecar = _wire_rebuild(tmp_path, monkeypatch, fresh=fresh, backend_models=set())
    before = sidecar.read_bytes()

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(EmbedderMismatchError) as excinfo,
    ):
        server._refresh_once(())

    assert excinfo.value.index_models == {_OLD_MODEL}
    assert excinfo.value.expected_model == _NEW_MODEL
    assert _OLD_MODEL in str(excinfo.value) and _NEW_MODEL in str(excinfo.value)
    assert sidecar.read_bytes() == before, "no reseal of an honestly empty index"
    assert server._last_refresh_roots_seam() == ("preset-root",), "roots stay unpublished"
    failed = [e for e in _json_events(caplog) if e.get("event") == "postcheck_failed"]
    assert failed and failed[0]["zero_indexed"] is True
    assert failed[0]["sidecar_updated"] is False
    assert failed[0]["models_after"] == []


def test_rebuild_postcheck_failed_records_classified_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """gap1: a failed postcheck records the classified `embed_failed` cause."""
    fresh = {
        "scanned": 2,
        "indexed": 1,
        "skipped": 0,
        "elapsed_ms": 9,
        "locked": False,
        "embed_failed_cause": (
            "Discarded 00-resources/alpha.md: embed_failed — cause=out_of_memory — "
            "RuntimeError: CUDA out of memory"
        ),
    }
    _wire_rebuild(tmp_path, monkeypatch, fresh=fresh, backend_models={_OLD_MODEL})
    still = ({"fake/modelo-a"}, _NEW_MODEL)
    seq = iter([({_OLD_MODEL}, _NEW_MODEL), still])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))

    with pytest.raises(EmbedderMismatchError):
        server._refresh_once(())

    assert refresh_state.last_refresh_cause() == "out_of_memory"


def test_rebuild_zero_indexed_records_classified_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """gap1: the anti-vacío zero-indexed guard records the classified cause too."""
    fresh = {
        "scanned": 3,
        "indexed": 0,
        "skipped": 3,
        "elapsed_ms": 9,
        "locked": False,
        "embed_failed_cause": (
            "Discarded 00-resources/alpha.md: embed_failed — cause=out_of_memory — "
            "RuntimeError: CUDA error: CUBLAS_STATUS_ALLOC_FAILED"
        ),
    }
    _wire_rebuild(tmp_path, monkeypatch, fresh=fresh, backend_models=set())

    with pytest.raises(EmbedderMismatchError):
        server._refresh_once(())

    assert refresh_state.last_refresh_cause() == "out_of_memory"


def test_rebuild_zero_over_empty_scan_is_a_pass_not_anti_vacio(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Anti-vacío boundary: `scanned == 0` + `indexed == 0` passes (empty vault).

    Distinguishes the all-fail branch above: zero indexed because there was
    NOTHING to index is an honest pass and reseals; zero indexed over a
    non-empty scan is the typed failure.
    """
    fresh = {"scanned": 0, "indexed": 0, "skipped": 0, "elapsed_ms": 1, "locked": False}
    sidecar = _wire_rebuild(tmp_path, monkeypatch, fresh=fresh, backend_models=set())

    report = server._refresh_once(())

    assert report["scanned"] == 0 and report["indexed"] == 0
    assert json.loads(sidecar.read_text(encoding="utf-8"))["model"] == _NEW_MODEL
    assert server._last_refresh_roots_seam() == ("00-resources",)


# --- beta.26 T07 (W5): hot-session TOML swap without a cache reset ----------


def test_hot_session_toml_swap_repicked_without_manual_cache_reset(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """TOML rewrite mid-session ⇒ `_config_snapshot` stamp + `_backend()` rebuild.

    No `invalidate_models_cache()` and no manual cache reset: the
    `(mtime_ns, size)` stamp alone must surface the new model, and the
    backend identity must change (R2: rebuilt with the new config).
    """
    monkeypatch.setenv("TEPOCHCALLI_ROOT", str(tmp_path))
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.delenv("INDEXER_DIR", raising=False)
    monkeypatch.delenv("MODEL_DIR", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_config_cache", None)
    root = server._vault_root()

    _write_toml(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-a"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )
    first = server._backend()
    assert first.config.embedding.model == _OLD_MODEL
    assert server._backend() is first, "warm cache: same instance, no rebuild"

    # The owner rewrites the TOML from another shell (`config embedder`);
    # this long-lived process is never touched.
    _write_toml(
        tmp_path,
        '[embedding]\nprovider = "litellm"\nmodel = "fake/modelo-b-plus"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
    )

    assert server._config_snapshot(root)[0].embedding.model == "fake/modelo-b-plus"
    second = server._backend()
    assert second is not first, "config changed ⇒ backend rebuilt (R2)"
    assert second.config.embedding.model == "fake/modelo-b-plus"


# --- beta.26 T07 (W5): ADR-034 wipe guards (`flow/app._wipe_rebuild_artifacts`)
# Failure mode per guard is stated in each docstring. Tmp vaults only: the
# wipe is NEVER pointed at the real vault/db from a test.


def _wipe_vault(tmp_path: Path) -> tuple[Path, dict[str, Path]]:
    """Tmp vault with both wipe targets plus the two preserved entries."""
    vault = tmp_path / "vault"
    db = vault / ".tepochcalli" / "db"
    dataset = db / "tepochcalli.lance"
    engine = db / "cocoindex"
    dataset.mkdir(parents=True)
    engine.mkdir(parents=True)
    (dataset / "rows.txt").write_text("dataset rows\n", encoding="utf-8")
    (engine / "state.txt").write_text("engine state\n", encoding="utf-8")
    lock = db / "refresh.lock"
    lock.write_text("lock\n", encoding="utf-8")
    sidecar = db / "index-meta.json"
    sidecar.write_text('{"model":"fake/modelo-a","dims":8,"revision":null}\n', encoding="utf-8")
    keep = vault / "keep.md"
    keep.write_text("# keep\n", encoding="utf-8")
    return vault, {
        "db": db,
        "dataset": dataset,
        "engine": engine,
        "lock": lock,
        "sidecar": sidecar,
        "keep": keep,
    }


def _assert_wipe_vault_intact(parts: dict[str, Path]) -> None:
    assert (parts["dataset"] / "rows.txt").read_text(encoding="utf-8") == "dataset rows\n"
    assert (parts["engine"] / "state.txt").read_text(encoding="utf-8") == "engine state\n"
    assert parts["lock"].read_text(encoding="utf-8") == "lock\n"
    assert parts["sidecar"].is_file()
    assert parts["keep"].is_file()


def test_wipe_refuses_empty_engine_env_and_deletes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Empty `$COCOINDEX_DB` ⇒ refused; sentinel artifacts intact.

    Failure mode if the guard regresses: the empty env silently falls back
    to the default engine dir and the wipe proceeds unasked.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.setenv("COCOINDEX_DB", "")

    with pytest.raises(ValueError, match="COCOINDEX_DB is set but empty"):
        _wipe_rebuild_artifacts(vault)

    _assert_wipe_vault_intact(parts)


def test_wipe_refuses_vault_root_target_and_deletes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Engine target == vault root ⇒ refused, BOTH artifacts intact.

    Failure mode: `rmtree(vault)` destroys the user's notes; or the dataset
    is deleted first and only then refused (validate-all-before-any-delete).
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.setenv("COCOINDEX_DB", str(vault))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    _assert_wipe_vault_intact(parts)


def test_wipe_refuses_ancestor_of_vault_and_deletes_nothing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Engine target = ancestor of the vault ⇒ refused, nothing deleted.

    Failure mode: `rmtree(ancestor)` takes the vault (and the tmp tree)
    with it.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.setenv("COCOINDEX_DB", str(tmp_path))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    _assert_wipe_vault_intact(parts)


def test_wipe_refuses_target_equal_to_lock_and_preserves_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Engine target == lock path ⇒ refused; the flock file survives.

    Failure mode: unlinking `refresh.lock` splits the flock between the
    holder and a new opener (double-write).
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.setenv("COCOINDEX_DB", str(parts["lock"]))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    _assert_wipe_vault_intact(parts)


def test_wipe_refuses_target_equal_to_sidecar_and_preserves_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Engine target == `index-meta.json` ⇒ refused; the sidecar survives.

    Failure mode: deleting the sidecar loses the wizard's I5 mark and lets
    a reseal be faked.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.setenv("COCOINDEX_DB", str(parts["sidecar"]))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    _assert_wipe_vault_intact(parts)


def test_wipe_symlink_engine_target_loses_only_the_link(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Symlink engine target ⇒ only the LINK goes; the referent tree survives.

    Failure mode: following the symlink with `rmtree` deletes the referent
    tree outside the vault.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    outside = tmp_path / "outside"
    outside.mkdir()
    (outside / "sentinel.txt").write_text("outside survives\n", encoding="utf-8")
    link = parts["db"] / "engine-link"
    link.symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv("COCOINDEX_DB", str(link))

    _wipe_rebuild_artifacts(vault)  # must not raise

    assert not link.is_symlink() and not link.exists(), "the link itself is removed"
    assert (outside / "sentinel.txt").read_text(encoding="utf-8") == "outside survives\n"
    assert not parts["dataset"].exists(), "the dataset target still wipes normally"
    assert parts["lock"].is_file() and parts["sidecar"].is_file()


def test_wipe_symlink_to_vault_root_loses_only_the_link(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Symlink pointing AT the vault root ⇒ link only; the vault survives.

    Failure mode: resolving the symlink and wiping the referent deletes
    the whole vault.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    link = parts["db"] / "engine-link"
    link.symlink_to(vault, target_is_directory=True)
    monkeypatch.setenv("COCOINDEX_DB", str(link))

    _wipe_rebuild_artifacts(vault)  # must not raise

    assert not link.exists()
    assert parts["keep"].is_file() and parts["lock"].is_file() and parts["sidecar"].is_file()


def test_wipe_db_target_preserves_lock_sidecar_and_nested_symlink_referent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Target = `db/` dir itself: lock+sidecar survive, the rest goes.

    Failure mode: a plain `rmtree(db)` unlinks the lock (split flock),
    deletes the sidecar, and follows a nested symlink out of the vault.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    outside = tmp_path / "outside"
    outside.mkdir()
    (outside / "sentinel.txt").write_text("outside survives\n", encoding="utf-8")
    (parts["dataset"] / "nested-link").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv("COCOINDEX_DB", str(parts["db"]))

    _wipe_rebuild_artifacts(vault)  # must not raise

    assert not parts["dataset"].exists() and not parts["engine"].exists()
    assert parts["lock"].read_text(encoding="utf-8") == "lock\n", "lock entry survives"
    assert parts["sidecar"].is_file(), "sidecar entry survives"
    assert (outside / "sentinel.txt").read_text(encoding="utf-8") == "outside survives\n"


def test_wipe_refuses_engine_target_outside_runtime_and_preserves_sibling(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """COCOINDEX_DB at a sibling dir ⇒ refused; sibling and artifacts intact."""
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    shared = tmp_path / "shared"
    shared.mkdir()
    (shared / "sentinel.txt").write_text("shared survives\n", encoding="utf-8")
    monkeypatch.setenv("COCOINDEX_DB", str(shared))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    assert (shared / "sentinel.txt").read_text(encoding="utf-8") == "shared survives\n"
    _assert_wipe_vault_intact(parts)


def test_wipe_refuses_engine_target_in_vault_outside_runtime(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """COCOINDEX_DB inside the vault but outside `.tepochcalli/` ⇒ refused."""
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    resources = vault / "00-resources"
    resources.mkdir(parents=True, exist_ok=True)
    (resources / "keep.md").write_text("# keep\n", encoding="utf-8")
    monkeypatch.setenv("COCOINDEX_DB", str(resources))

    with pytest.raises(ValueError, match="unsafe path"):
        _wipe_rebuild_artifacts(vault)

    assert (resources / "keep.md").read_text(encoding="utf-8") == "# keep\n"
    _assert_wipe_vault_intact(parts)


def test_wipe_accepts_engine_target_inside_runtime_and_wipes_it(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """COCOINDEX_DB under `.tepochcalli/db/` ⇒ accepted and wiped."""
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    alt = parts["db"] / "alt-engine"
    alt.mkdir()
    (alt / "state.txt").write_text("alt state\n", encoding="utf-8")
    monkeypatch.setenv("COCOINDEX_DB", str(alt))

    _wipe_rebuild_artifacts(vault)

    assert not alt.exists()
    assert not parts["dataset"].exists()
    assert parts["lock"].is_file() and parts["sidecar"].is_file()


def test_wipe_happy_path_then_idempotent_retry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Default targets wipe once; a second wipe (retry) is a no-op success.

    Failure mode: `rmtree` on the now-missing targets raises
    `FileNotFoundError` and turns a retry into a hard failure; or the
    preserved lock/sidecar are taken along.
    """
    from tepochcalli_flow.app import _wipe_rebuild_artifacts

    vault, parts = _wipe_vault(tmp_path)
    monkeypatch.delenv("COCOINDEX_DB", raising=False)

    _wipe_rebuild_artifacts(vault)
    assert not parts["dataset"].exists() and not parts["engine"].exists()
    assert parts["lock"].is_file() and parts["sidecar"].is_file() and parts["keep"].is_file()

    _wipe_rebuild_artifacts(vault)  # retry over absent targets: no-op success
    assert parts["lock"].is_file() and parts["sidecar"].is_file()


# --- beta.26 T08 (W5 structural): the parent never loads a local write embedder
# The invariant that would have caught beta.25 ("no long-lived parent with a
# model" was the blind spot): the MCP parent must never build/retain the
# local WRITE embedder. T05's suite pins the normal-local entry in
# `test_refresh_child_beta26.py` (exploding fake + release-before-spawn and
# the rebuild release order); this section names the invariant ONCE for
# BOTH local entries on the real-backend T06 seam, with a reachability
# control (the same fake IS called by the litellm/none in-process path), so
# deleting the behaviour — or routing either entry back through
# `refresh_blocking` in the parent — fails here by name.

NONE_TOML = '[embedding]\nprovider = "none"\n'


def test_parent_never_reaches_local_write_embedder_on_normal_or_rebuild_entries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Local provider, BOTH entries: parent `refresh_blocking` never called.

    Regression caught: a refactor routing the normal Δ or the mismatch
    rebuild back through the in-process write path would build/retain the
    local write model in the long-lived parent (the beta.25 field failure:
    the spawn child then starves on the VRAM preflight); spawning before
    `release_read_model` would leave TWO models resident (D-7 violated).
    Release order is recorded on the REAL backend (its own seam drops
    `_reader`), not a recording fake backend.
    """
    parent_calls: list[tuple[object, ...]] = []

    def _explode(*args: object, **_kwargs: object) -> None:
        parent_calls.append(args)
        raise AssertionError("the parent must never call refresh_blocking for a local provider")

    backend, _config = _wire_server(
        tmp_path, monkeypatch, toml_body=LOCAL_TOML, refresh_blocking=_explode
    )
    order: list[str] = []
    real_release = backend.release_read_model

    def _release() -> None:
        order.append("release")
        real_release()

    monkeypatch.setattr(backend, "release_read_model", _release)

    # (a) normal delta, provider=local: the T05 child seam, recorded.
    def _normal_child(vault_root: Path, **_kwargs: object) -> dict[str, object]:
        order.append("spawn")
        return {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 1,
            "locked": False,
            "roots": ["00-resources"],
        }

    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", _normal_child)
    backend._reader = object()  # type: ignore[assignment]
    backend._reader_last_used = backend_module.monotonic()

    report = server._refresh_once(())

    assert report["locked"] is False
    assert parent_calls == [], "normal-local entry reached the in-process write embedder"
    assert order == ["release", "spawn"], "release BEFORE spawn (D-7, normal entry)"
    assert backend._reader is None, "real backend holds no reader after the release"

    # (b) mismatch/rebuild, provider=local: the S2 field case.
    order.clear()
    backend._reader = object()  # type: ignore[assignment]
    backend._reader_last_used = backend_module.monotonic()
    seq = iter([({"old-model"}, "m"), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))

    def _fresh_child(
        vault_root: Path, index_models: object = None, expected_model: object = None
    ) -> dict[str, object]:
        order.append("spawn")
        return {"scanned": 1, "indexed": 1, "skipped": 0, "elapsed_ms": 1, "locked": False}

    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", _fresh_child)

    report = server._refresh_once(())

    assert report["locked"] is False
    assert parent_calls == [], "rebuild entry reached the in-process write embedder"
    assert order == ["release", "spawn"], "release BEFORE spawn (D-7, rebuild entry)"
    assert backend._reader is None, "real backend holds no reader after the release"


@pytest.mark.parametrize("toml_body", [LITELLM_TOML, NONE_TOML])
def test_in_process_write_paths_do_reach_refresh_blocking_control(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, toml_body: str
) -> None:
    """Control (non-vacuity): litellm/none DO reach the same fake in-process.

    The invariant above patches `tepochcalli_flow.app.refresh_blocking` at
    the lookup site `_refresh_once` imports from; if that patch site were
    wrong, the invariant would pass vacuously. Here the identical site
    must record exactly one call (and no child may spawn).
    """
    calls: list[tuple[object, bool]] = []

    def _refresh(directories: object = None, *, latency_gate: bool = True) -> _FakeReport:
        calls.append((directories, latency_gate))
        return _FakeReport()

    _wire_server(tmp_path, monkeypatch, toml_body=toml_body, refresh_blocking=_refresh)

    def _no_spawn(*_args: object, **_kwargs: object) -> None:
        raise AssertionError("litellm/none writes must not spawn a refresh child")

    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", _no_spawn)
    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", _no_spawn)

    report = server._refresh_once(())

    assert calls == [((), True)], "control: the fake IS reachable at this patch site"
    assert report["indexed"] == 1


def test_importing_mcp_server_does_not_drag_the_write_engine() -> None:
    """Fresh interpreter: `import tepochcalli_mcp.server` loads no write engine.

    Regression caught: a top-level import of the write engine (or of
    `cocoindex`/`sentence_transformers`) anywhere in the server's import
    tree, which would make merely starting the long-lived parent pay —
    and retain — the write embedder. Measured pin (beta.26 T08 scratch
    probe): the three modules below are absent; `huggingface_hub` IS
    present (embedder → model_store, allowed) and torch/numpy/litellm/
    markitdown/lancedb were also absent but are NOT pinned — they are
    not the write path, and pinning them would fail on innocent
    transitive imports unrelated to this invariant.
    """
    flow_dir = Path(tepochcalli_flow.__file__).resolve().parents[1]
    mcp_dir = Path(server.__file__).resolve().parents[1]
    pythonpath = os.pathsep.join(
        part for part in (str(flow_dir), str(mcp_dir), os.environ.get("PYTHONPATH", "")) if part
    )
    env = {**os.environ, "PYTHONPATH": pythonpath}
    code = (
        "import json, sys, tepochcalli_mcp.server\n"
        "watch = ['tepochcalli_mcp.server', 'tepochcalli_flow.app', "
        "'cocoindex', 'sentence_transformers']\n"
        "print(json.dumps({name: name in sys.modules for name in watch}))\n"
    )

    proc = subprocess.run(
        [sys.executable, "-c", code],
        capture_output=True,
        text=True,
        env=env,
        timeout=120,
        check=False,
    )

    assert proc.returncode == 0, proc.stderr
    loaded = json.loads(proc.stdout.strip())
    assert loaded["tepochcalli_mcp.server"] is True, "sanity: the import really happened"
    for module in ("tepochcalli_flow.app", "cocoindex", "sentence_transformers"):
        assert loaded[module] is False, f"importing the MCP server dragged in {module}"
