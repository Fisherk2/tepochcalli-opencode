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
import logging
import sys
import types
from dataclasses import dataclass, field, replace
from pathlib import Path

import pytest
from tepochcalli_flow.config import Config, load_config
from tepochcalli_mcp import backend as backend_module
from tepochcalli_mcp import server
from tepochcalli_mcp.backend import _VaultSearchBackend

CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")
SHA40 = "a" * 40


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
    """(b) Second release is a no-op success: no reader, no extra empty_cache."""
    backend = _backend(tmp_path)
    backend.release_read_model()  # no reader at all: no-op success
    backend._reader = object()  # type: ignore[assignment]
    cuda = _FakeCuda(initialized=True)
    monkeypatch.setitem(sys.modules, "torch", types.SimpleNamespace(cuda=cuda))

    backend.release_read_model()
    backend.release_read_model()

    assert backend._reader is None
    assert cuda.empty_cache_calls == 1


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
