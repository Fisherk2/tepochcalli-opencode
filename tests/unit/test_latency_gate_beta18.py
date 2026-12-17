"""Gate de latencia beta.18/19/20 en el flow — spec-mcp-server §Enmienda beta.20.

Orden congelado: lock → probe single-shot (solo `litellm`, 1 llamada `test`
por intento) → walk. El seam de tests es `latency_gate._single_shot_embed`
(monkeypateado): cada intento es una llamada directa acotada por
`asyncio.wait_for(threshold)`; `"hang"` duerme más que la ventana y el
`wait_for` lo corta (clase 18276 ms), sin sleeps reales del test.

El update real se sustituye por un fake que registra el momento del walk:
embeber `contenido real` al entrar prueba que el probe fue lo primero.
"""

from __future__ import annotations

import asyncio
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import latency_gate
from tepochcalli_flow.config import LATENCY_GATE_THRESHOLD_MS
from tepochcalli_flow.models import RefreshReport

_OVERHEAD_MS = 25
"""Overhead declarado de cancelación por intento: event-loop + teardown de `wait_for`.

Medido en esta máquina con `wait_for(10 ms)` sobre un fake que duerme 5 s:
`attempts_ms == [10, 10, 10]` (corte exacto en el umbral, +0 ms observado); el
margen de 25 ms cubre la jitter de CI sin tapar la anomalía de campo (18276 ms).
"""


class _AuthError(Exception):
    """401 del proveedor (status_code manda la clasificación, F1.5)."""

    status_code = 401


class _RateLimitedError(Exception):
    """429 del proveedor (status_code manda la clasificación, F1.5)."""

    status_code = 429


class _FakeProbe:
    """Seam async que registra textos y guiona cada intento (`_single_shot_embed`).

    Cada llamada consume el siguiente guión: ``"ok"`` devuelve ya; ``"hang"``
    duerme 5 s (el `wait_for` del gate lo corta en el umbral); una excepción se
    lanza tal cual. Agotado el guión, ``"ok"`` (o `fail` si se pasó).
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
        """Fake de `latency_gate._single_shot_embed`."""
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
    """Fakea el seam del probe y el update; devuelve el registro de la pasada."""
    seen: dict[str, object] = {"walks": []}

    async def _embed_real() -> None:
        fake.calls.append("contenido real")

    def _update() -> tuple[object, object]:
        seen["walks"].append(list(fake.calls))  # snapshot al entrar al walk
        asyncio.run(_embed_real())
        return flow_app._ScanTally(scanned=1), SimpleNamespace(by_component={})

    monkeypatch.setattr(latency_gate, "_single_shot_embed", fake.single_shot)
    monkeypatch.setattr(flow_app, "_update_blocking_with_stats", _update)
    return seen


def test_latency_gate_threshold_constant_is_10000() -> None:
    """La constante nombrada de la spec vale exactamente 10_000 ms."""
    assert LATENCY_GATE_THRESHOLD_MS == 10_000


def test_latency_gate_litellm_fast_probe_is_first_and_continues(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(a) probe rápido ⇒ continúa; 1 llamada extra y la PRIMERA es `test`."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    seen = _install(monkeypatch, fake)

    report = flow_app.refresh_blocking(("00-resources",))

    assert isinstance(report, RefreshReport) and not report.locked
    assert seen["walks"] == [["test"]], "el walk entra tras exactamente el probe"
    assert fake.calls == ["test", "contenido real"]
    assert fake.timeouts == [11.0], "timeout del proveedor = umbral/1000 + 1.0 (headroom)"


def test_latency_gate_litellm_slow_probe_aborts_before_walk(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(b) 3 intentos lentos ⇒ excepción tipada, cero walk/escrituras."""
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
    assert seen["walks"] == [], "el gate aborta ANTES del walk: nada se procesa"
    assert fake.calls == ["test", "test", "test"]
    assert meta.read_text(encoding="utf-8") == '{"last_refresh": "intacto"}\n'
    # el lock quedó liberado tras el aborto
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    flow_app._release_refresh_lock(fd)


def test_gate_slow_then_fast_probe_continues_with_two_calls(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    """1er intento lento (wait_for corta) + 2º rápido ⇒ continúa."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe(script=["hang", "ok"])
    seen = _install(monkeypatch, fake)
    caplog.set_level("INFO")

    report = flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=10)

    assert isinstance(report, RefreshReport) and not report.locked
    assert seen["walks"] == [["test", "test"]], "2 probes reales antes del walk"
    assert fake.calls == ["test", "test", "contenido real"]
    assert "probe intento 1:" in caplog.text and "probe intento 2:" in caplog.text


def test_gate_rate_limit_aborts_without_provider_text(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    """429 ⇒ aborto con cause `rate_limited`; el marcador no viaja ni al error ni al log."""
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
    assert "probe intento 1:" in caplog.text
    assert "aborted before indexing" in caplog.text
    assert "PROVIDER-BODY-MARKER" not in caplog.text


def test_local_provider_makes_no_probe_call(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(c) local ⇒ cero inputs `test`: la primera llamada es contenido real."""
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
    """(d) `latency_gate=False` (ruta `add_source`) ⇒ cero probe aun con API."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe()
    _install(monkeypatch, fake)

    flow_app.refresh_blocking(("00-resources",), latency_gate=False)

    assert fake.calls == ["contenido real"]
    assert fake.timeouts == []


def test_latency_gate_probe_auth_failure_propagates_unwrapped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(e) probe 401 ⇒ la excepción del proveedor tal cual, jamás la de latencia."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeProbe(fail=_AuthError("401 rechazado"))
    seen = _install(monkeypatch, fake)

    with pytest.raises(_AuthError):
        flow_app.refresh_blocking(("00-resources",))

    assert seen["walks"] == []
    assert fake.calls == ["test"], "el fallo aborta en el 1er intento"


def test_locked_refresh_makes_zero_embedder_calls(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(f) lock ocupado ⇒ reporte `locked` SIN llamar al embedder (precedencia 1)."""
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
