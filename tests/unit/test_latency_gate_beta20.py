"""beta.20 single-shot gate — spec-mcp-server §beta.20 Amendment (FZ-1).

* Immediate 429 at the gate ⇒ 1 attempt, `cause="rate_limited"`, 0 files and
intact `last_refresh`/index; in MCP `E_PROVIDER_LATENCY` with
`details.cause="rate_limited"`, `attempts=1`, no provider text.
* In-flight HTTP > window (18276 ms class): `wait_for(threshold)` cuts at
~threshold; `attempts_ms` per attempt ≤ threshold + declared overhead and the sum
≤ 3×(threshold+overhead); the real seconds are not waited.
* 401/404/400/network take the direct path (propagate raw) and the server
translates them as today (401 ⇒ `E_API_AUTH`, 404/400 ⇒ `E_MODEL_INVALID`,
network ⇒ `INTERNAL` with cause).
* 429 after a slow attempt ⇒ aborts with `rate_limited` and the attempts made.
"""

from __future__ import annotations

import asyncio
import sys
import time
import types
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import latency_gate
from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_flow.models import RefreshReport
from tepochcalli_mcp import embedder, server
from tepochcalli_mcp.tools import index_refresh as refresh_handler

FAKE_KEY = "sk-beta20-clave-falsa-no-debe-salir"
API_BASE = "https://opencode.ai/inference/go/openai/v1"
KEY_ENV = "FAKE_BETA20_KEY_ENV"

_OVERHEAD_MS = 25
"""Declared cancellation overhead per attempt (event-loop + `wait_for` teardown).

Measured on this machine with `wait_for(10 ms)` over a fake sleeping 5 s:
`attempts_ms == [10, 10, 10]` (exact cut at the threshold, +0 ms observed). The
25 ms margin covers CI jitter without masking the field anomaly (18276 ms).
"""


class _ParamError(Exception):
    """Provider error with `status_code` (F1.5 classification rules)."""

    def __init__(self, status_code: int, message: str = "provider error") -> None:
        super().__init__(message)
        self.status_code = status_code


class RateLimitError(Exception):
    """429 by class name (litellm `RateLimitError`, with no status_code)."""


class _AuthError(Exception):
    status_code = 401


class _NotFoundError(Exception):
    status_code = 404


class _BadRequestError(Exception):
    status_code = 400


def _vault(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    (tmp_path / "00-resources").mkdir()
    (tmp_path / "00-resources" / "nota.md").write_text("# nota\n", encoding="utf-8")
    (tmp_path / ".tepochcalli").mkdir(exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("INDEXER_DIR", "00-resources")
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-real")
    return tmp_path


def _install_probe(
    monkeypatch: pytest.MonkeyPatch, actions: list[str | BaseException]
) -> dict[str, object]:
    """Fakes `_single_shot_embed` and blocks the update (must abort before)."""
    seen: dict[str, object] = {"probes": 0, "walks": 0, "timeouts": []}
    script = list(actions)

    async def _single_shot(config: object, timeout_seconds: float) -> None:
        seen["probes"] = int(seen["probes"]) + 1  # type: ignore[arg-type]
        timeouts = seen["timeouts"]
        assert isinstance(timeouts, list)
        timeouts.append(timeout_seconds)
        action = script.pop(0) if script else "hang"
        if isinstance(action, BaseException):
            raise action
        if action == "hang":
            await asyncio.sleep(5)
        return None

    def _update() -> tuple[object, object]:
        seen["walks"] = int(seen["walks"]) + 1  # type: ignore[arg-type]
        raise AssertionError("el walk no debe correr tras aborto del gate")

    monkeypatch.setattr(latency_gate, "_single_shot_embed", _single_shot)
    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)
    return seen


class _FakeTransport:
    """Fake of `litellm.aembedding` in `sys.modules`: records kwargs and scripts."""

    def __init__(self, error: BaseException | None = None) -> None:
        self.calls: list[dict[str, object]] = []
        self._error = error

    async def __call__(self, **kwargs: object) -> object:
        self.calls.append(kwargs)
        if self._error is not None:
            raise self._error
        return SimpleNamespace(data=[SimpleNamespace(embedding=[0.25, 0.5])])


def _install_fake_litellm(monkeypatch: pytest.MonkeyPatch, transport: _FakeTransport) -> None:
    """Fake `litellm` module in `sys.modules` (the lazy import sees it)."""
    fake_module = types.ModuleType("litellm")
    fake_module.aembedding = transport  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "litellm", fake_module)


def _direct_config(*, api_base: str | None = None, api_version: str | None = None) -> Config:
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm",
            model="id-pelado",
            api_key=FAKE_KEY,
            env_name_api_key=KEY_ENV,
            api_base=api_base,
            api_version=api_version,
        ),
    )


@pytest.mark.parametrize(
    "error_factory",
    [
        lambda: _ParamError(429, "429 PROVIDER-BODY-MARKER sk-secret-real"),
        lambda: RateLimitError("429 PROVIDER-BODY-MARKER sk-secret-real"),
    ],
    ids=["status_code_429", "RateLimitError"],
)
def test_rate_limit_aborts_single_shot_without_touching_index(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    error_factory: Callable[[], BaseException],
) -> None:
    """Immediate 429 ⇒ 1 attempt, `cause="rate_limited"`, 0 files, intact meta."""
    _vault(tmp_path, monkeypatch)
    meta = tmp_path / ".tepochcalli" / "index-meta.json"
    meta.write_text('{"last_refresh": "intacto"}\n', encoding="utf-8")
    seen = _install_probe(monkeypatch, [error_factory()])

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10_000)

    assert caught.value.cause == "rate_limited"
    assert caught.value.threshold_ms == 10_000
    assert len(caught.value.attempts_ms) == 1
    assert caught.value.latency_ms == caught.value.attempts_ms[0]
    assert seen["probes"] == 1
    assert seen["walks"] == 0
    assert meta.read_text(encoding="utf-8") == '{"last_refresh": "intacto"}\n'
    assert (tmp_path / "00-resources" / "nota.md").read_text(encoding="utf-8") == "# nota\n"
    assert "PROVIDER-BODY-MARKER" not in str(caught.value)
    assert "sk-secret-real" not in repr(caught.value)
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    flow_app._release_refresh_lock(fd)


def test_rate_limit_then_mcp_emits_provider_latency_rate_limited(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Real flow→server→handler chain: 429 at the gate ⇒ `E_PROVIDER_LATENCY` rate_limited."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(
        monkeypatch, [_ParamError(429, "429 PROVIDER-BODY-MARKER sk-secret-real")]
    )

    payload = asyncio.run(
        refresh_handler.index_refresh(
            vault_root=lambda: tmp_path,
            default_roots=lambda: ("00-resources",),
            refresh=server._refresh_once,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )

    assert seen["probes"] == 1 and seen["walks"] == 0
    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_PROVIDER_LATENCY"  # type: ignore[index]
    details = error["details"]  # type: ignore[index]
    assert details["cause"] == "rate_limited"
    assert details["attempts"] == 1
    assert len(details["attempts_ms"]) == 1
    assert details["latency_ms"] == details["attempts_ms"][0]
    assert details["threshold_ms"] == 10_000
    assert "PROVIDER-BODY-MARKER" not in str(payload)
    assert "sk-secret-real" not in str(payload)


def test_in_flight_http_beyond_window_is_cut_by_wait_for(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fake sleeping 5 s per attempt: `wait_for(10 ms)` cuts; it does not wait the seconds."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(monkeypatch, ["hang", "hang", "hang"])
    started = time.perf_counter()

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    wall_ms = int((time.perf_counter() - started) * 1000)
    assert caught.value.cause == "latency_gate"
    assert seen["probes"] == 3 and seen["walks"] == 0
    assert len(caught.value.attempts_ms) == 3
    assert all(ms <= 10 + _OVERHEAD_MS for ms in caught.value.attempts_ms)
    assert sum(caught.value.attempts_ms) <= 3 * (10 + _OVERHEAD_MS)
    assert wall_ms < 1000, "wait_for cuts at ~threshold: it does not wait each fake's 5 s"


def test_rate_limit_after_slow_attempt_aborts_with_attempts_so_far(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Slow attempt 1 + attempt 2 with 429 ⇒ `rate_limited` with 2 attempts."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(monkeypatch, ["hang", _ParamError(429)])

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert caught.value.cause == "rate_limited"
    assert len(caught.value.attempts_ms) == 2
    assert caught.value.attempts_ms[0] <= 10 + _OVERHEAD_MS
    assert caught.value.latency_ms == caught.value.attempts_ms[-1]
    assert seen["probes"] == 2 and seen["walks"] == 0


@pytest.mark.parametrize(
    ("error", "expected_type", "expected_cause"),
    [
        (_AuthError("401 rejected"), embedder.EmbedderAuthError, "auth"),
        (_NotFoundError("404 PROVIDER-BODY-MARKER"), embedder.EmbedderModelError, "not_found"),
        (_BadRequestError("400 PROVIDER-BODY-MARKER"), embedder.EmbedderModelError, "bad_request"),
        (ConnectionError("conexion rechazada"), embedder.EmbedderApiError, "network"),
    ],
    ids=["401_auth", "404_not_found", "400_bad_request", "red"],
)
def test_other_errors_propagate_direct_and_server_keeps_classification(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    error: BaseException,
    expected_type: type[BaseException],
    expected_cause: str,
) -> None:
    """401/404/400/network do not become latency: they propagate raw and the server.

    translates them.
    """
    _vault(tmp_path, monkeypatch)
    _install_probe(monkeypatch, [error, error])

    with pytest.raises(type(error)):
        flow_app.refresh_blocking(("00-resources",))

    with pytest.raises(expected_type) as caught:
        server._refresh_once(("00-resources",))

    assert getattr(caught.value, "cause", None) == expected_cause
    assert "PROVIDER-BODY-MARKER" not in str(caught.value)


def test_gate_missing_api_key_raises_typed_error_without_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With no key ⇒ local `EmbeddingApiKeyMissingError` (zero network), never latency."""
    _vault(tmp_path, monkeypatch)
    monkeypatch.delenv("FAKE_KEY_ENV", raising=False)

    def _update() -> tuple[object, object]:
        raise AssertionError("sin clave no hay walk")

    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)

    with pytest.raises(flow_app.EmbeddingApiKeyMissingError) as caught:
        flow_app.refresh_blocking(("00-resources",))

    assert caught.value.env_name_api_key == "FAKE_KEY_ENV"

    with pytest.raises(embedder.EmbedderAuthError) as translated:
        server._refresh_once(("00-resources",))

    assert translated.value.cause is None
    assert translated.value.env_name_api_key == "FAKE_KEY_ENV"


def test_gate_seam_default_success_keeps_report_shape(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The fake async seam with `"ok"` leaves the report intact (shape regression)."""
    _vault(tmp_path, monkeypatch)

    async def _fast(config: object, timeout_seconds: float) -> None:
        return None

    def _update() -> tuple[object, object]:
        return flow_app._ScanTally(scanned=1), SimpleNamespace(by_component={})

    monkeypatch.setattr(latency_gate, "_single_shot_embed", _fast)
    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)

    report = flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10_000)

    assert isinstance(report, RefreshReport)
    assert not report.locked and report.scanned == 1


@pytest.mark.parametrize(
    ("api_base", "api_version", "expected_model", "expected_extra"),
    [
        (API_BASE, None, "openai/id-pelado", {"api_base": API_BASE}),
        (None, "2024-10-21", "azure/id-pelado", {"api_version": "2024-10-21"}),
    ],
    ids=["api_base", "api_version_azure"],
)
def test_single_shot_embed_calls_aembedding_with_exact_kwargs(
    monkeypatch: pytest.MonkeyPatch,
    api_base: str | None,
    api_version: str | None,
    expected_model: str,
    expected_extra: dict[str, str],
) -> None:
    """G1: real `_single_shot_embed` calls `litellm.aembedding` 1 time with F1.2 kwargs."""
    transport = _FakeTransport()
    _install_fake_litellm(monkeypatch, transport)
    config = _direct_config(api_base=api_base, api_version=api_version)

    asyncio.run(latency_gate._single_shot_embed(config, 10.0))

    assert len(transport.calls) == 1
    assert transport.calls[0] == {
        "model": expected_model,
        "input": "test",
        "api_key": FAKE_KEY,
        "timeout": 10.0,
        "max_retries": 0,
        **expected_extra,
    }


def test_gate_real_429_with_fake_transport_emerges_without_retries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """G1: 429 via the fake transport + real `_single_shot_embed` ⇒ 1 call, with no walk."""
    _vault(tmp_path, monkeypatch)
    transport = _FakeTransport(error=RateLimitError("429 PROVIDER-BODY-MARKER sk-secret-real"))
    _install_fake_litellm(monkeypatch, transport)

    def _update() -> tuple[object, object]:
        raise AssertionError("el walk no debe correr tras 429 del gate")

    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",))

    assert caught.value.cause == "rate_limited"
    assert len(caught.value.attempts_ms) == 1
    assert len(transport.calls) == 1, "the 429 emerges with no retries: single-shot"
    call = transport.calls[0]
    assert call["model"] == "fake-model"
    assert call["input"] == "test"
    assert call["api_key"] == "sk-secret-real"
    assert call["timeout"] == pytest.approx(11.0), "10 s threshold + 1 s headroom"
    assert call["max_retries"] == 0
    assert "PROVIDER-BODY-MARKER" not in str(caught.value)
    assert "sk-secret-real" not in repr(caught.value)


def test_provider_timeout_error_propagates_raw_not_latency(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """G2(a): provider `TimeoutError` ⇒ raw classifiable failure, 1 probe, 0 walk."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(monkeypatch, [TimeoutError("proveedor timeout")])

    with pytest.raises(TimeoutError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert not isinstance(caught.value, flow_app.ProviderLatencyGateError)
    assert seen["probes"] == 1
    assert seen["walks"] == 0


def test_cancelled_error_propagates_not_swallowed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """G2(b): the probe's `asyncio.CancelledError` propagates, never swallowed."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(monkeypatch, [asyncio.CancelledError()])

    with pytest.raises(asyncio.CancelledError):
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert seen["probes"] == 1
    assert seen["walks"] == 0


def test_zero_threshold_clamps_bound_to_one_ms_with_headroom(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """G2(c): `threshold_ms=0` ⇒ 1 ms bound and internal 1 ms + headroom timeout (1.001 s)."""
    _vault(tmp_path, monkeypatch)
    seen = _install_probe(monkeypatch, ["hang", "hang", "hang"])
    started = time.perf_counter()

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=0)

    wall_ms = int((time.perf_counter() - started) * 1000)
    assert caught.value.cause == "latency_gate"
    assert caught.value.threshold_ms == 0
    assert seen["probes"] == 3 and seen["walks"] == 0
    assert seen["timeouts"] == pytest.approx([1.001, 1.001, 1.001])
    assert all(ms <= 1 + _OVERHEAD_MS for ms in caught.value.attempts_ms)
    assert wall_ms < 1000, "the bound clamped to 1 ms cuts each attempt"
