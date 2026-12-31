"""Beta.27 (Phase 6.15 S1): mismatch-before-device gate order + `rag_status` cause.

Normative: specs/spec-mcp-server.md §Amendment 2026-12-29 and
specs/spec-model-lifecycle.md §Note 2026-12-29 (contract landed in 7e344f8).

* `_refresh_once` evaluates `_index_mismatch()` BEFORE `_guard_device()`:
  mismatch + unusable `cuda*` ⇒ ADR-034 rebuild path, never `E_MODEL_INVALID`.
* No-mismatch device failure ⇒ `E_INSUFFICIENT_VRAM` with
  `details.cause="device_unavailable"` and the CPU `fix_hint`; refused cause
  logged as a structured event.
* The last-refresh cause (closed vocabulary `device_unavailable` |
  `out_of_memory`, cleared on success) surfaces in `rag_status` as additive
  `health.cause` with precedence `E_NO_EMBEDDER` > `E_MODEL_MISMATCH` >
  recorded cause > `ok`; an empty-but-never-failed index stays `ok`; the
  payload stays <250 tokens (ADR-030).

Harness: the beta.26 lifecycle seam fakes (`_FakeBackend`, fake
`tepochcalli_flow.app` module, fake torch-without-CUDA from beta.23) — every
seam documented at its use; no real model/GPU load.
"""

from __future__ import annotations

import asyncio
import contextlib
import importlib
import json
import logging
import sys
import threading
import types
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

import pytest
from tepochcalli_flow.config import Config, load_config
from tepochcalli_mcp import budget, embedder, errors, server
from tepochcalli_mcp.diagnostics import Problem
from tepochcalli_mcp.tools import index_refresh as index_refresh_handler
from tepochcalli_mcp.tools import rag_status as status_handler

SHA40 = "a" * 40
SAMPLE_MODEL = "modelo-actual"


def _state() -> types.ModuleType:
    """Return the parent-side last-refresh-cause module (created by S1a)."""
    return importlib.import_module("tepochcalli_mcp.refresh_state")


@pytest.fixture(autouse=True)
def _reset_refresh_state() -> Iterator[None]:
    """Isolate the module-level cause state between tests (when it exists)."""
    try:
        state = _state()
    except ModuleNotFoundError:
        yield
        return
    state.clear_refresh_cause()
    yield
    state.clear_refresh_cause()


# --- server harness (beta.26 lifecycle seams) -----------------------------------


class _FakeBackend:
    """`_backend()` double: release/write-residency/models fakes, no reader."""

    def __init__(self, config: Config) -> None:
        self.config = config
        self.expected_model = config.embedding.model

    def release_read_model(self) -> None:
        pass

    def write_residency(self) -> contextlib.AbstractContextManager[None]:
        self.release_read_model()
        return contextlib.nullcontext()

    def release_if_idle(self) -> None:
        pass

    async def index_models(self) -> set[str]:
        return {self.config.embedding.model} if self.config.embedding.model else set()


@dataclass
class _FakeReport:
    """Substitute of `RefreshReport` for `asdict` (in-process path)."""

    scanned: int = 1
    indexed: int = 1
    skipped: int = 0
    elapsed_ms: int = 1
    locked: bool = False
    roots: list[str] = field(default_factory=lambda: ["00-resources"])


def _explode(*_args: object, **_kwargs: object) -> None:
    raise AssertionError("refresh_blocking must not run on this path")


def _wire_server(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    toml_body: str,
    *,
    refresh_blocking: object = _explode,
) -> tuple[Path, _FakeBackend]:
    """Preset the composition-root seams `_refresh_once` consumes (beta.26 pattern)."""
    (tmp_path / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(toml_body, encoding="utf-8")
    (tmp_path / "00-resources").mkdir(parents=True, exist_ok=True)
    config = load_config(tmp_path)
    backend = _FakeBackend(config)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    monkeypatch.setattr(server, "_backend", lambda: backend)
    monkeypatch.setattr(server, "_config_snapshot", lambda vault_root: (config, True))
    fake_app = types.ModuleType("tepochcalli_flow.app")
    fake_app.VAULT_ROOT_ENV = "TEPOCHCALLI_VAULT_ROOT"
    fake_app.resolve_vault_root = lambda: tmp_path  # noqa: E731 - fake seam, mirrors beta.26
    fake_app.EmbeddingApiKeyMissingError = type("EmbeddingApiKeyMissingError", (Exception,), {})
    fake_app.ProviderLatencyGateError = type("ProviderLatencyGateError", (Exception,), {})
    fake_app.refresh_blocking = refresh_blocking
    monkeypatch.setitem(sys.modules, "tepochcalli_flow.app", fake_app)
    return tmp_path, backend


def _call_refresh(vault: Path) -> dict[str, object]:
    """Wire-level `index_refresh` over the real `_refresh_once` seam."""
    return asyncio.run(
        index_refresh_handler.index_refresh(
            vault_root=lambda: vault,
            default_roots=lambda: ("00-resources",),
            refresh=server._refresh_once,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )


def _json_events(caplog: pytest.LogCaptureFixture) -> list[dict[str, object]]:
    events: list[dict[str, object]] = []
    for record in caplog.records:
        message = record.getMessage()
        if message.startswith("{"):
            events.append(json.loads(message))
    return events


def _fake_torch_without_cuda(monkeypatch: pytest.MonkeyPatch) -> None:
    """CPU-only torch double (beta.23 pattern): the real device guard must refuse."""
    fake = types.SimpleNamespace(
        cuda=types.SimpleNamespace(
            is_available=lambda: False,
            get_arch_list=lambda: [],
            get_device_capability=lambda _i: (6, 1),
            current_device=lambda: 0,
        ),
        version=types.SimpleNamespace(hip=None),
    )
    monkeypatch.setitem(sys.modules, "torch", fake)


_LOCAL_CUDA_TOML = (
    f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
    f'revision = "{SHA40}"\ndevice = "cuda"\n'
)


# --- S1a: gate order + typed refusal --------------------------------------------


def test_mismatch_takes_rebuild_path_even_if_device_guard_would_fail(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Mismatch + failing device guard ⇒ rebuild child runs; guard never consulted."""
    vault, _backend = _wire_server(tmp_path, monkeypatch, _LOCAL_CUDA_TOML)
    seq = iter([({"modelo-viejo"}, SAMPLE_MODEL), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    guard_calls: list[object] = []

    def _failing_guard(_config: Config) -> None:
        guard_calls.append(_config)
        raise embedder.EmbedderInsufficientVramError("device_unavailable", 0, 0)

    monkeypatch.setattr(server, "_guard_device", _failing_guard)
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 5,
            "locked": False,
        },
    )

    payload = _call_refresh(vault)

    assert "error" not in payload, payload
    assert payload["indexed"] == 1
    assert payload["roots"] == ["00-resources"]
    assert guard_calls == [], "mismatch is judged BEFORE the device guard (2026-12-29)"
    assert "E_MODEL_INVALID" not in json.dumps(payload, ensure_ascii=False)


def test_no_mismatch_device_failure_is_insufficient_vram_with_cpu_hint(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """No mismatch + `cuda*` with no CUDA build ⇒ typed VRAM refusal, logged, recorded."""
    vault, _backend = _wire_server(tmp_path, monkeypatch, _LOCAL_CUDA_TOML)
    _fake_torch_without_cuda(monkeypatch)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)
    spawned: list[object] = []
    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", lambda *a, **k: spawned.append(a))
    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", lambda *a, **k: spawned.append(a))

    with caplog.at_level(logging.INFO, logger="tepochcalli_mcp"):
        payload = _call_refresh(vault)

    error = payload["error"]  # type: ignore[index]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["code"] != "E_MODEL_INVALID"
    assert error["details"]["cause"] == "device_unavailable"  # type: ignore[index]
    assert error["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM
    assert 'device = "cpu"' in error["fix_hint"]
    assert spawned == [], "a refused device never spawns a refresh child"
    refused = [e for e in _json_events(caplog) if e.get("event") == "refresh_refused"]
    assert refused and refused[0].get("cause") == "device_unavailable", caplog.text
    assert refused[0].get("code") == "E_INSUFFICIENT_VRAM"
    assert _state().last_refresh_cause() == "device_unavailable"


def test_normal_child_vram_refusal_records_out_of_memory_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Child VRAM refusal ⇒ cause recorded parent-side (feeds `rag_status`)."""
    vault, _backend = _wire_server(
        tmp_path,
        monkeypatch,
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SHA40}"\ndevice = "cpu"\n',
    )
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)

    def _refuse(*_args: object, **_kwargs: object) -> dict[str, object]:
        raise embedder.EmbedderInsufficientVramError("out_of_memory", 74, 1765)

    monkeypatch.setattr(server, "_run_normal_refresh_subprocess", _refuse)

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(embedder.EmbedderInsufficientVramError),
    ):
        server._refresh_once(("00-resources",))

    assert _state().last_refresh_cause() == "out_of_memory"
    refused = [e for e in _json_events(caplog) if e.get("event") == "refresh_refused"]
    assert refused and refused[0].get("cause") == "out_of_memory", caplog.text


def test_successful_refresh_clears_recorded_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A successful refresh clears the recorded cause (state is last-refresh only)."""
    _state().record_refresh_cause("device_unavailable")
    vault, _backend = _wire_server(
        tmp_path,
        monkeypatch,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n',
        refresh_blocking=lambda *a, **k: _FakeReport(),
    )
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)

    report = server._refresh_once(("00-resources",), latency_gate=False)

    assert report["locked"] is False
    assert _state().last_refresh_cause() is None


def test_locked_refresh_clears_stale_recorded_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """B3: a locked (no-op) refresh attempt never inherits a stale cause."""
    _state().record_refresh_cause("device_unavailable")
    vault, _backend = _wire_server(
        tmp_path,
        monkeypatch,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n',
        refresh_blocking=lambda *a, **k: _FakeReport(scanned=0, indexed=0, skipped=0, locked=True),
    )
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)

    report = server._refresh_once(("00-resources",), latency_gate=False)

    assert report["locked"] is True
    assert _state().last_refresh_cause() is None


def test_unclassifiable_failure_clears_stale_recorded_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """B3: an unclassifiable failure records nothing and clears the stale cause."""

    def _boom(*_args: object, **_kwargs: object) -> None:
        raise RuntimeError("boom")

    _state().record_refresh_cause("out_of_memory")
    vault, _backend = _wire_server(
        tmp_path,
        monkeypatch,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n',
        refresh_blocking=_boom,
    )
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)

    with pytest.raises(RuntimeError, match="boom"):
        server._refresh_once(("00-resources",), latency_gate=False)

    assert _state().last_refresh_cause() is None


def test_mismatch_rebuild_vram_refusal_records_cause_once(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """gap2: a VRAM refusal on the mismatch rebuild records its cause and re-raises."""
    vault, _backend = _wire_server(tmp_path, monkeypatch, _LOCAL_CUDA_TOML)
    monkeypatch.setattr(server, "_index_mismatch", lambda: ({"modelo-viejo"}, SAMPLE_MODEL))

    def _refuse(*_args: object, **_kwargs: object) -> dict[str, object]:
        raise embedder.EmbedderInsufficientVramError("out_of_memory", 10, 20)

    monkeypatch.setattr(server, "_run_fresh_refresh_subprocess", _refuse)

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(embedder.EmbedderInsufficientVramError) as caught,
    ):
        server._refresh_once(("00-resources",))

    assert caught.value.cause == "out_of_memory"
    assert _state().last_refresh_cause() == "out_of_memory"
    refused = [e for e in _json_events(caplog) if e.get("event") == "refresh_refused"]
    assert len(refused) == 1 and refused[0].get("cause") == "out_of_memory", caplog.text


def test_mismatch_rebuild_success_clears_stale_recorded_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """gap2/B3: a successful mismatch rebuild clears a stale recorded cause."""
    _state().record_refresh_cause("device_unavailable")
    vault, _backend = _wire_server(tmp_path, monkeypatch, _LOCAL_CUDA_TOML)
    seq = iter([({"modelo-viejo"}, SAMPLE_MODEL), None])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 1,
            "indexed": 1,
            "skipped": 0,
            "elapsed_ms": 1,
            "locked": False,
        },
    )

    report = server._refresh_once(("00-resources",))

    assert report["locked"] is False
    assert _state().last_refresh_cause() is None


def test_in_process_device_unsupported_records_cause_and_raises_vram(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """gap4: wrapped `DeviceUnsupportedError` in-process ⇒ typed VRAM + recorded cause."""

    class DeviceUnsupportedError(Exception):
        """Fake flow device error (matched by class name)."""

    def _boom(*_args: object, **_kwargs: object) -> None:
        try:
            raise DeviceUnsupportedError("no kernels")
        except DeviceUnsupportedError as exc:
            raise RuntimeError("wrapped") from exc

    vault, _backend = _wire_server(
        tmp_path,
        monkeypatch,
        '[embedding]\nprovider = "litellm"\nmodel = "openai/x"\n',
        refresh_blocking=_boom,
    )
    monkeypatch.setattr(server, "_guard_device", lambda cfg: None)
    monkeypatch.setattr(server, "_index_mismatch", lambda: None)

    with (
        caplog.at_level(logging.INFO, logger="tepochcalli_mcp"),
        pytest.raises(embedder.EmbedderInsufficientVramError) as caught,
    ):
        server._refresh_once(("00-resources",), latency_gate=False)

    assert caught.value.cause == "device_unavailable"
    assert (caught.value.free_mib, caught.value.required_mib) == (0, 0)
    assert _state().last_refresh_cause() == "device_unavailable"
    refused = [e for e in _json_events(caplog) if e.get("event") == "refresh_refused"]
    assert len(refused) == 1 and refused[0].get("cause") == "device_unavailable", caplog.text


def test_refresh_state_rejects_unknown_cause_and_round_trips() -> None:
    """gap5: closed vocabulary at the write boundary; clear/last round-trip."""
    state = _state()
    with pytest.raises(ValueError, match="unknown refresh cause"):
        state.record_refresh_cause("bogus")
    assert state.last_refresh_cause() is None

    state.record_refresh_cause("out_of_memory")
    assert state.last_refresh_cause() == "out_of_memory"

    state.clear_refresh_cause()
    assert state.last_refresh_cause() is None


def test_refresh_state_concurrent_writes_and_reads_never_expose_invalid_cause() -> None:
    """Gap 4: barrier-coordinated threads see only `None` or a closed cause, no deadlock."""
    state = _state()
    allowed: set[str | None] = {None, "device_unavailable", "out_of_memory"}
    writers = 12
    steps = 40
    barrier = threading.Barrier(writers)
    observed: list[str | None] = []
    observed_lock = threading.Lock()

    def worker(index: int) -> None:
        barrier.wait()  # deterministic simultaneous start, no timing sleeps
        for step in range(steps):
            choice = (index + step) % 3
            if choice == 0:
                state.record_refresh_cause("device_unavailable")
            elif choice == 1:
                state.record_refresh_cause("out_of_memory")
            else:
                state.clear_refresh_cause()
            value = state.last_refresh_cause()
            with observed_lock:
                observed.append(value)

    with ThreadPoolExecutor(max_workers=writers) as pool:
        futures = [pool.submit(worker, index) for index in range(writers)]
        for future in futures:
            future.result(timeout=15)

    assert len(observed) == writers * steps
    assert set(observed) <= allowed, "concurrency must never expose a partial/invalid token"


# --- S1b: rag_status health.cause -------------------------------------------------


def _status_config(provider: str = "local", model: str = SAMPLE_MODEL) -> Config:
    from tepochcalli_flow.config import EmbeddingConfig, ExtractionConfig

    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(provider=provider, model=model),
        extraction=ExtractionConfig(),
    )


def _call_status(
    *,
    meta: status_handler.IndexMeta | None = None,
    provider: str = "local",
    model: str = SAMPLE_MODEL,
    recorded_cause: str | None = None,
    problems: tuple[Problem, ...] = (),
    unknown_env: tuple[str, ...] = (),
) -> dict[str, object]:
    """Invoke the handler with double seams + the last-refresh-cause seam."""
    resolved_meta: status_handler.IndexMeta = meta or {
        "rows": 5,
        "models": {model},
        "last_refresh": "2026-10-21T14:32:10+00:00",
        "db_size_bytes": 4096,
    }

    async def _meta_seam() -> status_handler.IndexMeta:
        return resolved_meta

    return asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: _status_config(provider, model),
            vault_root=lambda: Path("/vault"),
            index_meta=_meta_seam,
            config_valid=lambda: True,
            last_refresh_roots=lambda: (),
            available_roots=lambda: ("00-resources",),
            configured_roots=lambda: ("00-resources",),
            problems=lambda: problems,
            unknown_env=lambda: unknown_env,
            last_refresh_cause=lambda: recorded_cause,
        )
    )


def test_rag_status_recorded_device_cause_degrades_with_cause() -> None:
    """Recorded `device_unavailable` ⇒ degraded + `E_INSUFFICIENT_VRAM` + `health.cause`."""
    payload = _call_status(recorded_cause="device_unavailable")

    health = payload["health"]
    assert list(health) == ["state", "reason", "fix_hint", "cause"]  # type: ignore[arg-type]
    assert health["state"] == "degraded"  # type: ignore[index]
    assert health["reason"] == "E_INSUFFICIENT_VRAM"  # type: ignore[index]
    assert health["cause"] == "device_unavailable"  # type: ignore[index]
    assert health["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM_SHORT  # type: ignore[index]
    assert "device=cpu" in health["fix_hint"]  # type: ignore[index]


def test_rag_status_recorded_oom_cause_degrades_with_cause() -> None:
    """Recorded `out_of_memory` ⇒ same degraded shape with its own closed cause."""
    payload = _call_status(recorded_cause="out_of_memory")

    health = payload["health"]
    assert health["state"] == "degraded"  # type: ignore[index]
    assert health["reason"] == "E_INSUFFICIENT_VRAM"  # type: ignore[index]
    assert health["cause"] == "out_of_memory"  # type: ignore[index]


def test_rag_status_no_embedder_precedes_recorded_cause() -> None:
    """Precedence: `E_NO_EMBEDDER` wins; `health.cause` absent (it does not degrade)."""
    payload = _call_status(provider="none", recorded_cause="device_unavailable")

    health = payload["health"]
    assert health["reason"] == "E_NO_EMBEDDER"  # type: ignore[index]
    assert "cause" not in health  # type: ignore[operator]


def test_rag_status_mismatch_precedes_recorded_cause() -> None:
    """Precedence: `E_MODEL_MISMATCH` wins over the recorded cause; no `cause` key."""
    payload = _call_status(
        meta={"rows": 3, "models": {"modelo-viejo"}, "last_refresh": None, "db_size_bytes": 0},
        recorded_cause="device_unavailable",
    )

    health = payload["health"]
    assert health["reason"] == "E_MODEL_MISMATCH"  # type: ignore[index]
    assert payload["index"]["model_matches_config"] is False  # type: ignore[index]
    assert "cause" not in health  # type: ignore[operator]


def test_rag_status_unknown_recorded_cause_stays_ok_without_cause() -> None:
    """gap6: an unknown recorded token degrades nothing and adds no `cause` key."""
    payload = _call_status(recorded_cause="bogus")

    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}


def test_rag_status_empty_healthy_index_stays_ok_without_cause() -> None:
    """Literal preservation: empty index, never failed ⇒ `ok`, matches true, no cause."""
    payload = _call_status(
        meta={"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0},
        recorded_cause=None,
    )

    assert payload["index"]["model_matches_config"] is True  # type: ignore[index]
    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}


def test_rag_status_empty_index_with_recorded_cause_degrades() -> None:
    """Empty index + recorded refusal ⇒ degraded (row count alone never degrades)."""
    payload = _call_status(
        meta={"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0},
        recorded_cause="device_unavailable",
    )

    health = payload["health"]
    assert payload["index"]["model_matches_config"] is True  # type: ignore[index]
    assert health["state"] == "degraded"  # type: ignore[index]
    assert health["cause"] == "device_unavailable"  # type: ignore[index]


def test_rag_status_with_cause_stays_under_token_ceiling() -> None:
    """ADR-030 budget: the canonical degraded-by-cause shapes stay <250 tokens.

    (The pre-existing diagnostic-max shape is pinned by
    `test_mcp_rag_status_handler`; combining max problems with the verbatim
    VRAM `fix_hint` is not a canonical state — see the S1 report.)
    """
    for cause in ("device_unavailable", "out_of_memory"):
        payload = _call_status(recorded_cause=cause)
        cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
        assert cost < budget.RAG_STATUS_TOKEN_CEILING, (cause, cost)


def test_rag_status_diagnostic_max_with_cause_stays_under_token_ceiling() -> None:
    """ADR-030 worst case (S1 rework): diagnostic-max shape + recorded cause <250.

    Same construction as `test_payload_stays_under_250_tokens_in_every_state`'s
    diagnostic state (3 problems + 3 unknown_env), plus a recorded cause —
    the combination the verbatim VRAM hint pushed to 281 tokens.
    """
    for cause in ("device_unavailable", "out_of_memory"):
        payload = _call_status(
            recorded_cause=cause,
            problems=(
                Problem("INDEXER_DIR: 'documentos' no existe (¿'documentos'?)"),
                Problem("INDEXER_DIR: fuera del vault: '/etc'"),
                Problem("TEPOCHCALLI_TOP_K: 'cinco' fuera de [1,20]"),
            ),
            unknown_env=("INDEXER_DRI", "TEPOCHCALLI_ROOT", "TEPOCHCALLI_TOPX"),
        )

        health = payload["health"]
        assert health["state"] == "degraded"  # type: ignore[index]
        assert health["cause"] == cause  # type: ignore[index]
        cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
        assert cost < budget.RAG_STATUS_TOKEN_CEILING, (cause, cost)


def test_composition_root_status_reports_recorded_device_refusal_cause(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Gap 1: real device refusal → `_note_refused_refresh` → real `rag_status` cause.

    No `last_refresh_cause=` injection: the real `server.rag_status()` tool wires
    `server._last_refresh_cause_seam()` into `rag_status_handler.rag_status`.
    """
    # Arrange: real composition-root config with local+cuda, fake CPU-only torch,
    # no index (so mismatch is `None` and the device guard is the gate reached).
    (tmp_path / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(_LOCAL_CUDA_TOML, encoding="utf-8")
    (tmp_path / "00-resources").mkdir(parents=True, exist_ok=True)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    _fake_torch_without_cuda(monkeypatch)

    # Act: the refused refresh records the cause parent-side; status reads it via the seam.
    refresh = _call_refresh(tmp_path)
    status_result = asyncio.run(server.rag_status())
    status = json.loads(status_result.content[0].text)

    # Assert
    assert refresh["error"]["code"] == "E_INSUFFICIENT_VRAM"  # type: ignore[index]
    assert _state().last_refresh_cause() == "device_unavailable"
    assert not status_result.is_error
    assert list(status) == ["embedder", "index", "config", "health"]
    health = status["health"]
    assert list(health) == ["state", "reason", "fix_hint", "cause"]
    assert health["state"] == "degraded"
    assert health["reason"] == "E_INSUFFICIENT_VRAM"
    assert health["cause"] == "device_unavailable"
    assert health["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM_SHORT
    assert "device=cpu" in health["fix_hint"]
    assert (
        budget.estimate_tokens(json.dumps(status, ensure_ascii=False))
        < budget.RAG_STATUS_TOKEN_CEILING
    )


def test_mismatch_rebuild_recorded_cause_carries_config_stamp(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """P1-2: a cause recorded on the rebuild path is stamped provider|model|device."""
    vault, _backend = _wire_server(tmp_path, monkeypatch, _LOCAL_CUDA_TOML)
    seq = iter([({"modelo-viejo"}, SAMPLE_MODEL), ({"modelo-viejo"}, SAMPLE_MODEL)])
    monkeypatch.setattr(server, "_index_mismatch", lambda: next(seq))
    monkeypatch.setattr(
        server,
        "_run_fresh_refresh_subprocess",
        lambda _root, **_kw: {
            "scanned": 1,
            "indexed": 0,
            "skipped": 0,
            "elapsed_ms": 5,
            "locked": False,
            "embed_failed_cause": (
                "Discarded 00-resources/a.pdf: embed_failed — cause=out_of_memory"
            ),
        },
    )

    with pytest.raises(embedder.EmbedderMismatchError):
        server._refresh_once(("00-resources",))

    stamp = f"local|{SAMPLE_MODEL}|cuda"
    assert _state().last_refresh_cause(stamp=stamp) == "out_of_memory"
    assert _state().last_refresh_cause(stamp="other|model|device") is None


def test_recorded_cause_is_ignored_after_device_config_changes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """EV-03: a cause recorded for device=cuda does not degrade a device=cpu status."""
    (tmp_path / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    toml_path = tmp_path / ".tepochcalli" / "tepochcalli.toml"
    toml_path.write_text(_LOCAL_CUDA_TOML, encoding="utf-8")
    (tmp_path / "00-resources").mkdir(parents=True, exist_ok=True)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.setattr(server, "_backend_instance", None)
    _fake_torch_without_cuda(monkeypatch)

    refresh = _call_refresh(tmp_path)
    assert refresh["error"]["code"] == "E_INSUFFICIENT_VRAM"  # type: ignore[index]
    assert _state().last_refresh_cause() == "device_unavailable"

    toml_path.write_text(
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SHA40}"\ndevice = "cpu"\n',
        encoding="utf-8",
    )
    status_result = asyncio.run(server.rag_status())
    status = json.loads(status_result.content[0].text)

    assert status["health"]["state"] == "ok"
    assert "cause" not in status["health"]
