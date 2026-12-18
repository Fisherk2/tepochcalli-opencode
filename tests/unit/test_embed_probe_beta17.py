"""F1.3-probe (beta.17): the flow's `embed-probe` subcommand.

With no base URL the wizard does not know the endpoint: it delegates to this subcommand,
which calls the installed LiteLLM op ONCE via the single construction
(`litellm_model_and_kwargs`, no base/version ⇒ id as-is). The key arrives
ONLY via the child's env (`TEPOCHCALLI_PROBE_*`): never in argv nor in the output.
The output is ONE scrubbed JSON line `{ok, dims, latency_ms, cause}`: on
failure only F1.5's closed cause token travels (`auth`, `not_found`,
`bad_request`, `rate_limited`, `timeout`, `network`), never `str(exc)`.
"""

from __future__ import annotations

import json
from types import SimpleNamespace

import pytest
import tepochcalli_flow.__main__ as cli

_SECRET = "sk-probe-secret-must-never-leak"


def test_embed_probe_ok_reports_dims_and_latency() -> None:
    """Success: dims = length of the first embedding; kwargs with no base nor prefix."""
    seen: dict[str, object] = {}

    def fake_embed(*, model: str, input: str, api_key: str, **kwargs: object) -> object:
        seen.update(model=model, input=input, api_key=api_key, kwargs=kwargs)
        return SimpleNamespace(data=[{"embedding": [0.0] * 5}])

    payload = cli.cmd_embed_probe("mistral/embed-1", _SECRET, "", embed_fn=fake_embed)
    assert payload["ok"] is True
    assert payload["dims"] == 5
    assert isinstance(payload["latency_ms"], int) and payload["latency_ms"] >= 0
    assert seen["model"] == "mistral/embed-1", "with no base: the id passes as-is (F1.2)"
    assert seen["input"] == "test"
    assert seen["api_key"] == _SECRET
    assert "api_base" not in (seen["kwargs"] or {})
    assert _SECRET not in json.dumps(payload)


@pytest.mark.parametrize(
    ("status", "expected"),
    [(401, "auth"), (403, "auth"), (404, "not_found"), (400, "bad_request"), (429, "rate_limited")],
)
def test_embed_probe_classifies_http_status(status: int, expected: str) -> None:
    """401/403⇒auth; 404⇒not_found; 400⇒bad_request; 429⇒rate_limited (F1.5)."""

    class _ProviderError(Exception):
        pass

    _ProviderError.status_code = status  # type: ignore[attr-defined]

    def fake_embed(**kwargs: object) -> object:
        raise _ProviderError(f"provider said no (key {_SECRET})")

    payload = cli.cmd_embed_probe("mistral/embed-1", _SECRET, "", embed_fn=fake_embed)
    assert payload == {"ok": False, "cause": expected}
    assert _SECRET not in json.dumps(payload), "the output never carries the key"


@pytest.mark.parametrize(
    ("exc", "expected"),
    [
        (TimeoutError("tardó demasiado"), "timeout"),
        (ConnectionError("sin ruta"), "network"),
    ],
)
def test_embed_probe_classifies_transport_errors(exc: BaseException, expected: str) -> None:
    """Transport timeout/network ⇒ closed cause, with no provider message."""

    def fake_embed(**kwargs: object) -> object:
        raise exc

    payload = cli.cmd_embed_probe("mistral/embed-1", _SECRET, "", embed_fn=fake_embed)
    assert payload == {"ok": False, "cause": expected}


def test_embed_probe_without_key_is_auth_and_never_calls() -> None:
    """With no key (empty env) the cause is `auth` and no call is made at all."""
    called = False

    def fake_embed(**kwargs: object) -> object:
        nonlocal called
        called = True
        return SimpleNamespace(data=[{"embedding": [1.0]}])

    payload = cli.cmd_embed_probe("mistral/embed-1", "", "", embed_fn=fake_embed)
    assert payload == {"ok": False, "cause": "auth"}
    assert not called


def test_embed_probe_main_reads_env_and_never_argv(
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`main(["embed-probe"])`: model/key/version travel ONLY via the child's env."""
    captured: dict[str, object] = {}

    def fake_cmd(model: str, api_key: str, api_version: str = "") -> dict[str, object]:
        captured.update(model=model, api_key=api_key, api_version=api_version)
        return {"ok": True, "dims": 3, "latency_ms": 9}

    monkeypatch.setattr(cli, "cmd_embed_probe", fake_cmd)
    monkeypatch.setenv("TEPOCHCALLI_PROBE_MODEL", "mistral/embed-1")
    monkeypatch.setenv("TEPOCHCALLI_PROBE_API_KEY", _SECRET)
    monkeypatch.setenv("TEPOCHCALLI_PROBE_API_VERSION", "")
    assert cli.main(["embed-probe"]) == 0
    assert captured == {
        "model": "mistral/embed-1",
        "api_key": _SECRET,
        "api_version": "",
    }
    out = capsys.readouterr().out
    payload = json.loads(out)
    assert payload == {"ok": True, "dims": 3, "latency_ms": 9}
    assert _SECRET not in out, "the key does not leave via stdout"
