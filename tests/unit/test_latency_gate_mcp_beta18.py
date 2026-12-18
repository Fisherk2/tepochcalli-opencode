"""D-GATE beta.18 in the composition root: translations and `add_source` with no gate.

Minimal assertable seam (stated): `tepochcalli_flow.app.refresh_blocking` is faked
—the composition root imports it when calling— and the `latency_gate` kwarg
`_refresh_once`/`_refresh_configured` pass it is recorded. No network.
"""

from __future__ import annotations

import asyncio
import json
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.models import RefreshReport
from tepochcalli_mcp import embedder, server
from tepochcalli_mcp.tools import index_refresh as refresh_handler


class _AuthError(Exception):
    status_code = 401


class _RateLimitedError(Exception):
    status_code = 429


def _vault(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    (tmp_path / "00-resources").mkdir()
    (tmp_path / ".tepochcalli").mkdir()
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "fake-model"\n'
        'env_name_api_key = "FAKE_KEY_ENV"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("INDEXER_DIR", "00-resources")
    monkeypatch.setenv("FAKE_KEY_ENV", "sk-secret-real")
    return tmp_path


def _report() -> RefreshReport:
    return RefreshReport(
        scanned=1, indexed=1, skipped=0, elapsed_ms=1, locked=False, roots=("00-resources",)
    )


def test_add_source_seam_passes_latency_gate_false(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`_refresh_configured` (`add_source`'s internal route) ⇒ `latency_gate=False`."""
    _vault(tmp_path, monkeypatch)
    seen: dict[str, object] = {}

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        seen["directories"] = directories
        seen["latency_gate"] = latency_gate
        return _report()

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)
    report = server._refresh_configured()

    assert seen == {"directories": ("00-resources",), "latency_gate": False}
    assert report["indexed"] == 1


def test_index_refresh_seam_defaults_to_gate_on(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`_refresh_once` with no flag (`index_refresh` tool) ⇒ gate ON by default."""
    _vault(tmp_path, monkeypatch)
    seen: dict[str, object] = {}

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        seen["latency_gate"] = latency_gate
        return _report()

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)
    server._refresh_once(("00-resources",))

    assert seen["latency_gate"] is True


def test_slow_probe_translates_and_last_refresh_roots_unchanged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Flow latency ⇒ `EmbedderLatencyError`; intact `_last_refresh_roots_state`."""
    _vault(tmp_path, monkeypatch)
    monkeypatch.setattr(server, "_last_refresh_roots_state", ("00-resources",))

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        raise flow_app.ProviderLatencyGateError(12001, 10_000, (11_000, 11_500, 12001))

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)

    with pytest.raises(embedder.EmbedderLatencyError) as caught:
        server._refresh_once(("00-resources",))

    assert (caught.value.latency_ms, caught.value.threshold_ms) == (12001, 10_000)
    # beta.19: per-attempt attempts travel additively (numbers only).
    assert caught.value.attempts_ms == (11_000, 11_500, 12001)
    assert server._last_refresh_roots_state == ("00-resources",)


def test_probe_auth_failure_translates_to_auth_without_leaking_key(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """401 probe (message carrying the key) ⇒ `EmbedderAuthError`, never latency."""
    _vault(tmp_path, monkeypatch)

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        raise _AuthError("401: rejected key sk-secret-real")

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)

    with pytest.raises(embedder.EmbedderAuthError) as caught:
        server._refresh_once(("00-resources",))

    assert caught.value.cause == "auth"
    assert str(caught.value) == "FAKE_KEY_ENV"
    assert "sk-secret-real" not in str(caught.value)


def test_provider_body_never_reaches_domain_exception_or_tool_json(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Low beta.18: provider text travels neither in the exception nor in the tool JSON.

    Seam: the handler uses the real `server._refresh_once` as its `refresh` seam;
    the fake lives in `flow_app.refresh_blocking` and raises a 429 whose message
    carries the `PROVIDER-BODY-MARKER` marker.
    """
    _vault(tmp_path, monkeypatch)

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        raise _RateLimitedError("429 PROVIDER-BODY-MARKER sk-secret-real")

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)

    with pytest.raises(embedder.EmbedderApiError) as caught:
        server._refresh_once(("00-resources",))
    assert caught.value.cause == "rate_limited"
    assert str(caught.value) == ""
    assert "PROVIDER-BODY-MARKER" not in str(caught.value)

    payload = asyncio.run(
        refresh_handler.index_refresh(
            vault_root=lambda: tmp_path,
            default_roots=lambda: ("00-resources",),
            refresh=server._refresh_once,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )
    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "INTERNAL"  # type: ignore[index]
    assert error["details"] == {"cause": "rate_limited"}  # type: ignore[index]
    assert "PROVIDER-BODY-MARKER" not in json.dumps(payload)


def test_latency_details_carry_attempts_without_provider_text(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """beta.19: `details` adds `attempts_ms`/`attempts`; with no provider text.

    Seam: the handler uses the real `server._refresh_once`; the flow fake
    aborts the gate with 3 attempts. Nothing of the provider body may
    appear: the domain exception only carries numbers.
    """
    _vault(tmp_path, monkeypatch)

    def _fake(directories: object = None, *, latency_gate: bool = True) -> RefreshReport:
        raise flow_app.ProviderLatencyGateError(12001, 10_000, (11_000, 11_500, 12001))

    monkeypatch.setattr(flow_app, "refresh_blocking", _fake)

    payload = asyncio.run(
        refresh_handler.index_refresh(
            vault_root=lambda: tmp_path,
            default_roots=lambda: ("00-resources",),
            refresh=server._refresh_once,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )
    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "E_PROVIDER_LATENCY"  # type: ignore[index]
    assert error["details"] == {  # type: ignore[index]
        "cause": "latency_gate",
        "latency_ms": 12001,
        "threshold_ms": 10_000,
        "attempts_ms": [11_000, 11_500, 12001],
        "attempts": 3,
    }
    assert "PROVIDER-BODY-MARKER" not in json.dumps(payload)
