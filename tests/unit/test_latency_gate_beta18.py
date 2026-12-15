"""Gate de latencia beta.18 (D-GATE) en el flow — spec-mcp-server §Enmienda beta.18.

Orden congelado: lock → probe (solo `litellm`, 1 llamada `test`) → walk. El seam
de tests es el parámetro `latency_gate_threshold_ms` de `refresh_blocking`:
el caso «lento» usa umbral `-1` (el fake tarda ≥0 ms siempre) — cero sleeps.

El update real se sustituye por un fake que registra el momento del walk:
embeber `contenido real` al entrar prueba que el probe fue lo primero.
"""

from __future__ import annotations

import asyncio
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.config import LATENCY_GATE_THRESHOLD_MS
from tepochcalli_flow.models import RefreshReport


class _AuthError(Exception):
    """401 del proveedor (status_code manda la clasificación, F1.5)."""

    status_code = 401


class _FakeEmbedder:
    """Op async que registra textos; puede fallar como el proveedor real."""

    def __init__(self, fail: Exception | None = None) -> None:
        self.calls: list[str] = []
        self._fail = fail

    async def embed(self, text: str) -> list[float]:
        self.calls.append(text)
        if self._fail is not None and text == "test":
            raise self._fail
        return [0.0, 0.0]


def _vault(tmp_path: Path, provider: str, monkeypatch: pytest.MonkeyPatch) -> Path:
    (tmp_path / "00-resources").mkdir()
    (tmp_path / "00-resources" / "nota.md").write_text("# nota\n", encoding="utf-8")
    (tmp_path / ".tepochcalli").mkdir(exist_ok=True)
    revision = '\nrevision = "' + "a" * 40 + '"' if provider == "local" else ""
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "{provider}"\nmodel = "fake-model"{revision}\n'
        'api_key_env = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-fake")
    return tmp_path


def _install(monkeypatch: pytest.MonkeyPatch, fake: _FakeEmbedder) -> dict[str, object]:
    """Fakea construcción de embedder y update; devuelve el registro de la pasada."""
    seen: dict[str, object] = {"builds": 0, "walks": []}

    def _build(_config: object) -> _FakeEmbedder:
        seen["builds"] = int(seen["builds"]) + 1  # type: ignore[arg-type]
        return fake

    async def _embed_real() -> None:
        await fake.embed("contenido real")

    def _update() -> tuple[object, object]:
        seen["walks"].append(list(fake.calls))  # snapshot al entrar al walk
        asyncio.run(_embed_real())
        return flow_app._ScanTally(scanned=1), SimpleNamespace(by_component={})

    monkeypatch.setattr(flow_app, "_build_embedder", _build)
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
    fake = _FakeEmbedder()
    seen = _install(monkeypatch, fake)

    report = flow_app.refresh_blocking(("00-resources",))

    assert isinstance(report, RefreshReport) and not report.locked
    assert seen["walks"] == [["test"]], "el walk entra tras exactamente el probe"
    assert fake.calls == ["test", "contenido real"]


def test_latency_gate_litellm_slow_probe_aborts_before_walk(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(b) probe lento (umbral de test -1) ⇒ excepción tipada, cero walk/escrituras."""
    _vault(tmp_path, "litellm", monkeypatch)
    meta = tmp_path / ".tepochcalli" / "index-meta.json"
    meta.parent.mkdir(parents=True, exist_ok=True)
    meta.write_text('{"last_refresh": "intacto"}\n', encoding="utf-8")
    fake = _FakeEmbedder()
    seen = _install(monkeypatch, fake)

    with pytest.raises(flow_app.ProviderLatencyGateError) as caught:
        flow_app.refresh_blocking(("00-resources",), latency_gate_threshold_ms=-1)

    assert caught.value.threshold_ms == -1
    assert caught.value.latency_ms >= 0
    assert seen["walks"] == [], "el gate aborta ANTES del walk: nada se procesa"
    assert fake.calls == ["test"]
    assert meta.read_text(encoding="utf-8") == '{"last_refresh": "intacto"}\n'
    # el lock quedó liberado tras el aborto
    fd = flow_app._acquire_refresh_lock(tmp_path)
    assert fd is not None
    flow_app._release_refresh_lock(fd)


def test_local_provider_makes_no_probe_call(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(c) local ⇒ cero inputs `test`: la primera llamada es contenido real."""
    _vault(tmp_path, "local", monkeypatch)
    fake = _FakeEmbedder()
    seen = _install(monkeypatch, fake)

    flow_app.refresh_blocking(("00-resources",))

    assert fake.calls == ["contenido real"]
    assert seen["walks"] == [[]]


def test_latency_gate_false_skips_probe_for_litellm(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(d) `latency_gate=False` (ruta `add_source`) ⇒ cero probe aun con API."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeEmbedder()
    _install(monkeypatch, fake)

    flow_app.refresh_blocking(("00-resources",), latency_gate=False)

    assert fake.calls == ["contenido real"]


def test_latency_gate_probe_auth_failure_propagates_unwrapped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(e) probe 401 ⇒ la excepción del proveedor tal cual, jamás la de latencia."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeEmbedder(fail=_AuthError("401 rechazado"))
    seen = _install(monkeypatch, fake)

    with pytest.raises(_AuthError):
        flow_app.refresh_blocking(("00-resources",))

    assert seen["walks"] == []


def test_locked_refresh_makes_zero_embedder_calls(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(f) lock ocupado ⇒ reporte `locked` SIN llamar al embedder (precedencia 1)."""
    _vault(tmp_path, "litellm", monkeypatch)
    fake = _FakeEmbedder()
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
    assert seen["builds"] == 0
