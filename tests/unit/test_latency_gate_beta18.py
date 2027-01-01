"""beta.18/19/20 latency gate in the flow — spec-mcp-server §beta.20 Amendment.

Frozen order: lock → single-shot probe (only `litellm`, 1 `test` call
per attempt) → walk. The tests' seam is `latency_gate._single_shot_embed`
(monkeypatched): each attempt is a direct call bounded by
`asyncio.wait_for(threshold)`; `"hang"` sleeps longer than the window and the
`wait_for` cuts it (18276 ms class), with no real test sleeps.

The real update is replaced by a fake recording the walk moment:
embedding `contenido real` on entry proves the probe was first.
"""

from __future__ import annotations

import asyncio
import os
import sys
import threading
from pathlib import Path
from types import SimpleNamespace

import litellm  # noqa: F401  # TD-97: pre-warm during single-threaded collection
import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import latency_gate
from tepochcalli_flow.config import LATENCY_GATE_THRESHOLD_MS
from tepochcalli_flow.models import RefreshReport

_OVERHEAD_MS = 25
"""Declared cancellation overhead per attempt: event-loop + `wait_for` teardown.

Measured on this machine with `wait_for(10 ms)` over a fake sleeping 5 s:
`attempts_ms == [10, 10, 10]` (exact cut at the threshold, +0 ms observed); the
25 ms margin covers CI jitter without masking the field anomaly (18276 ms).
"""


class _AuthError(Exception):
    """Provider 401 (status_code drives the classification, F1.5)."""

    status_code = 401


class _RateLimitedError(Exception):
    """Provider 429 (status_code drives the classification, F1.5)."""

    status_code = 429


class _FakeProbe:
    """Async seam recording texts and scripting each attempt (`_single_shot_embed`).

    Each call consumes the next script: ``"ok"`` returns at once; ``"hang"``
    sleeps 5 s (the gate's `wait_for` cuts it at the threshold); an exception is
    raised as-is. Script exhausted, ``"ok"`` (or `fail` if passed).
    """

    def __init__(
        self,
        fail: Exception | None = None,
        script: list[str | Exception] | None = None,
    ) -> None:
        self.calls: list[str] = []
        self.timeouts: list[float] = []
        self._fail = fail
        self._script = list(script or [])

    async def single_shot(self, config: object, timeout_seconds: float) -> None:
        """Fake of `latency_gate._single_shot_embed`."""
        self.calls.append("test")
        self.timeouts.append(timeout_seconds)
        if self._script:
            action = self._script.pop(0)
        elif self._fail is not None:
            raise self._fail
        else:
            action = "ok"
        if isinstance(action, Exception):
            raise action
        if action == "hang":
            await asyncio.sleep(5)
        return None


def _vault(tmp_path: Path, provider: str, monkeypatch: pytest.MonkeyPatch) -> Path:
    (tmp_path / "00-resources").mkdir()
    (tmp_path / "00-resources" / "nota.md").write_text("# nota\n", encoding="utf-8")
    (tmp_path / ".tepochcalli").mkdir(exist_ok=True)
    revision = '\nrevision = "' + "a" * 40 + '"' if provider == "local" else ""
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "{provider}"\nmodel = "fake-model"{revision}\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake")
    return tmp_path


def _install(monkeypatch: pytest.MonkeyPatch, fake: _FakeProbe) -> dict[str, object]:
    """Fakes the probe seam and the update; returns the pass record."""
    seen: dict[str, object] = {"walks": []}

    async def _embed_real() -> None:
        fake.calls.append("contenido real")

    def _update() -> tuple[object, object]:
        seen["walks"].append(list(fake.calls))  # snapshot on walk entry
        asyncio.run(_embed_real())
        return flow_app._ScanTally(scanned=1), SimpleNamespace(by_component={})

    monkeypatch.setattr(latency_gate, "_single_shot_embed", fake.single_shot)
    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)
    return seen


def test_latency_gate_threshold_constant_is_10000() -> None:
    """The spec's named constant is worth exactly 10_000 ms."""
    assert LATENCY_GATE_THRESHOLD_MS == 10_000


def test_latency_gate_litellm_fast_probe_is_first_and_continues(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(a) fast probe ⇒ continues; 1 extra call and the FIRST is `test`."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    seen = _install(monkeypatch, fake)

    report = flow_app.refresh_blocking(("00-resources",))

    assert isinstance(report, RefreshReport) and not report.locked
    assert seen["walks"] == [["test"]], "the walk enters after exactly the probe"
    assert fake.calls == ["test", "contenido real"]
    assert fake.timeouts == [11.0], "provider timeout = threshold/1000 + 1.0 (headroom)"


def test_latency_gate_litellm_slow_probe_aborts_before_walk(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(b) 3 slow attempts ⇒ typed exception, zero walk/writes."""
    _vault(tmp_path, "litellm", monkeypatch)
    meta = tmp_path / ".tepochcalli" / "index-meta.json"
    meta.parent.mkdir(parents=True, exist_ok=True)
    meta.write_text('{"last_refresh": "intacto"}\n', encoding="utf-8")
    fake = _FakeProbe(script=["hang", "hang", "hang"])
    seen = _install(monkeypatch, fake)

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert caught.value.threshold_ms == 10
    assert caught.value.cause == "latency_gate"
    assert len(caught.value.attempts_ms) == 3
    assert all(ms <= 10 + _OVERHEAD_MS for ms in caught.value.attempts_ms)
    assert sum(caught.value.attempts_ms) <= 3 * (10 + _OVERHEAD_MS)
    assert caught.value.latency_ms == caught.value.attempts_ms[-1]
    assert seen["walks"] == [], "the gate aborts BEFORE the walk: nothing is processed"
    assert fake.calls == ["test", "test", "test"]
    assert meta.read_text(encoding="utf-8") == '{"last_refresh": "intacto"}\n'
    # the lock stayed released after the abort
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    flow_app._release_refresh_lock(fd)


def test_gate_slow_then_fast_probe_continues_with_two_calls(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    """1st attempt slow (wait_for cuts) + 2nd fast ⇒ continues."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe(script=["hang", "ok"])
    seen = _install(monkeypatch, fake)
    caplog.set_level("INFO")

    report = flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert isinstance(report, RefreshReport) and not report.locked
    assert seen["walks"] == [["test", "test"]], "2 real probes before the walk"
    assert fake.calls == ["test", "test", "contenido real"]
    assert "probe attempt 1:" in caplog.text and "probe attempt 2:" in caplog.text


def test_gate_rate_limit_aborts_without_provider_text(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    """429 ⇒ abort with `rate_limited` cause; the marker travels neither to the error nor.

    to the log.
    """
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe(script=[_RateLimitedError("429 PROVIDER-BODY-MARKER")])
    seen = _install(monkeypatch, fake)
    caplog.set_level("INFO")

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert caught.value.cause == "rate_limited"
    assert len(caught.value.attempts_ms) == 1
    assert caught.value.latency_ms == caught.value.attempts_ms[-1]
    assert seen["walks"] == []
    assert fake.calls == ["test"]
    assert "PROVIDER-BODY-MARKER" not in str(caught.value)
    assert "PROVIDER-BODY-MARKER" not in repr(caught.value)
    assert "PROVIDER-BODY-MARKER" not in str(
        (caught.value.latency_ms, caught.value.threshold_ms, caught.value.attempts_ms)
    )
    assert "probe attempt 1:" in caplog.text
    assert "aborted before indexing" in caplog.text
    assert "PROVIDER-BODY-MARKER" not in caplog.text


def test_local_provider_makes_no_probe_call(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(c) local ⇒ zero `test` inputs: the first call is real content."""
    _vault(tmp_path, "local", monkeypatch)
    fake = _FakeProbe()
    seen = _install(monkeypatch, fake)

    flow_app.refresh_blocking(("00-resources",))

    assert fake.calls == ["contenido real"]
    assert fake.timeouts == []
    assert seen["walks"] == [[]]


def test_latency_gate_false_skips_probe_for_litellm(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(d) `latency_gate=False` (`add_source` route) ⇒ zero probe even with an API."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    _install(monkeypatch, fake)

    flow_app.refresh_blocking(("00-resources",), latency_gate=False)

    assert fake.calls == ["contenido real"]
    assert fake.timeouts == []


def test_latency_gate_probe_auth_failure_propagates_unwrapped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(e) 401 probe ⇒ the provider exception as-is, never the latency one."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe(fail=_AuthError("401 rechazado"))
    seen = _install(monkeypatch, fake)

    with pytest.raises(_AuthError):
        flow_app.refresh_blocking(("00-resources",))

    assert seen["walks"] == []
    assert fake.calls == ["test"], "the failure aborts at the 1st attempt"


def test_locked_refresh_makes_zero_embedder_calls(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(f) busy lock ⇒ `locked` report WITHOUT calling the embedder (precedence 1)."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    seen = _install(monkeypatch, fake)
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    try:
        report = flow_app.refresh_blocking(("00-resources",))
    finally:
        flow_app._release_refresh_lock(fd)

    assert report.locked is True
    assert (report.scanned, report.indexed, report.skipped) == (0, 0, 0)
    assert fake.calls == []
    assert fake.timeouts == []
    assert seen["walks"] == []


def test_litellm_import_is_serialized_without_refresh_thread(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """TD-97: pin the import lock constraint with repeated litellm gate probe runs.

    The background cost-map refresh thread spawned by litellm's import races on
    _ModuleLock('litellm.rust_bridge.host.model_cost'); the local-only flag in
    tests/conftest.py and this module's collection-time pre-import keep it off.
    """
    assert os.getenv("LITELLM_LOCAL_MODEL_COST_MAP") == "true"
    assert "litellm" in sys.modules
    assert not any(t.name == "litellm-model-cost-map-refresh" for t in threading.enumerate())

    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    _install(monkeypatch, fake)
    for _ in range(3):
        assert isinstance(flow_app.refresh_blocking(("00-resources",)), RefreshReport)
