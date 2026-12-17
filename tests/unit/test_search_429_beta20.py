"""`search` forma 3b beta.20: llamada directa single-shot de API en el read path.

Spec-mcp-server §Enmienda beta.20 (SP3): SP3 falsó la forma 3a — ni
`num_retries=0` ni `max_retries=0` hacen emerger el 429 al primer intento en
litellm 1.110.4/1.113.5. El corte de lectura de `search` usa la forma **3b**:
UNA llamada directa a `litellm.aembedding`, sin la capa de reintentos de
cocoindex (`LiteLLMEmbedder`), con el loop serializado y `api_cut` intactos.

* 429 en el transporte fake ⇒ `EmbedderApiError` con `cause="rate_limited"`, 1
  sola llamada (cero reintentos) y tiempo ≪ 120 s; por el handler `search` ⇒
  `INTERNAL` + `details.cause="rate_limited"`, clave jamás en el JSON.
* Éxito ⇒ vector `[0.25, 0.5]`, 1 llamada, kwargs normalizados por
  `litellm_model_and_kwargs` (`openai/<id>` + `api_base`, o `azure/…` +
  `api_version`), `api_key`, `timeout=120` y `max_retries=0`.
* Respuesta sin vector ⇒ fallo clasificable (`bad_request`), nunca silencio.
* Clave ausente ⇒ `EmbedderAuthError` sin tocar el transporte.
"""

from __future__ import annotations

import asyncio
import json
import sys
import time
import types
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow.config import EMBED_TIMEOUT_SECONDS, Config, EmbeddingConfig
from tepochcalli_mcp import backend, embedder
from tepochcalli_mcp.tools import search as search_handler

FAKE_KEY = "sk-beta20-clave-falsa-no-debe-salir"
API_BASE = "https://opencode.ai/inference/go/openai/v1"
KEY_ENV = "FAKE_BETA20_ENV"


class RateLimitError(Exception):
    """429 por nombre de clase (patrón litellm, sin `status_code`)."""


class _StatusError(Exception):
    """Error con `status_code` (la rama que manda en la tabla única)."""

    def __init__(self, status_code: int, message: str = "provider error") -> None:
        super().__init__(message)
        self.status_code = status_code


class _FakeTransport:
    """Fake de `litellm.aembedding`: cuenta llamadas y guiona la respuesta."""

    def __init__(self, result: object = None, error: BaseException | None = None) -> None:
        self.calls: list[dict[str, object]] = []
        self._result = result
        self._error = error

    async def __call__(self, **kwargs: object) -> object:
        self.calls.append(kwargs)
        if self._error is not None:
            raise self._error
        return self._result


def _install_transport(monkeypatch: pytest.MonkeyPatch, transport: _FakeTransport) -> None:
    """Módulo `litellm` falso en `sys.modules`: lo ve el import perezoso de la op."""
    fake_module = types.ModuleType("litellm")
    fake_module.aembedding = transport  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "litellm", fake_module)


@pytest.fixture(autouse=True)
def _clean_env(monkeypatch: pytest.MonkeyPatch) -> None:
    """La env de la clave no contamina: la precedencia env > fichero manda."""
    monkeypatch.delenv(KEY_ENV, raising=False)


def _config(
    *,
    api_key: str | None = FAKE_KEY,
    api_base: str | None = None,
    api_version: str | None = None,
) -> Config:
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm",
            model="id-pelado",
            api_key=api_key,
            env_name_api_key=KEY_ENV,
            api_base=api_base,
            api_version=api_version,
        ),
    )


# --- 429: single-shot, cause rate_limited y en segundos -----------------------


@pytest.mark.parametrize(
    "error_factory",
    [
        lambda: _StatusError(429, f"429 PROVIDER-BODY-MARKER {FAKE_KEY}"),
        lambda: RateLimitError(f"429 PROVIDER-BODY-MARKER {FAKE_KEY}"),
    ],
    ids=["status_code_429", "RateLimitError"],
)
def test_read_cut_429_single_call_rate_limited_fast(
    monkeypatch: pytest.MonkeyPatch, error_factory: object
) -> None:
    """Corte real (`backend._read_embedder`): 1 llamada, `rate_limited` y ≪120 s."""
    transport = _FakeTransport(error=error_factory())  # type: ignore[operator]
    _install_transport(monkeypatch, transport)
    cut = backend._read_embedder(_config())

    started = time.perf_counter()
    with pytest.raises(embedder.EmbedderApiError) as caught:
        cut("consulta")
    elapsed = time.perf_counter() - started

    assert caught.value.cause == "rate_limited"
    assert len(transport.calls) == 1, "forma 3b: cero reintentos internos"
    assert elapsed < 2.0, f"el 429 emerge en segundos, no agota los 120 s ({elapsed:.2f} s)"
    assert FAKE_KEY not in str(caught.value), "la clave jamás en el mensaje"
    assert transport.calls[0]["timeout"] == EMBED_TIMEOUT_SECONDS == 120
    assert transport.calls[0]["max_retries"] == 0


class _CutBackend:
    """Backend mínimo: el índice «existe» y `cited_chunks` corre el corte real."""

    def __init__(self, cut: object) -> None:
        self._cut = cut

    @property
    def expected_model(self) -> str:
        return "id-pelado"

    async def index_models(self) -> set[str]:
        return {"id-pelado"}

    async def cited_chunks(self, query: str, top_k: int, path_filter: str | None) -> list[object]:
        await asyncio.to_thread(self._cut, query)  # type: ignore[arg-type]
        return []


def test_search_handler_429_maps_to_internal_rate_limited_scrubbed(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Por el handler `search`: `INTERNAL` + `details.cause="rate_limited"`, sin clave."""
    transport = _FakeTransport(error=RateLimitError(f"429 PROVIDER-BODY-MARKER {FAKE_KEY}"))
    _install_transport(monkeypatch, transport)
    backend_fake = _CutBackend(backend._read_embedder(_config()))

    started = time.perf_counter()
    payload = asyncio.run(
        search_handler.search(
            "consulta",
            backend_factory=lambda: backend_fake,  # type: ignore[arg-type]
            embedder_available=lambda: True,
        )
    )
    elapsed = time.perf_counter() - started

    error_payload = payload["error"]
    assert error_payload["code"] == "INTERNAL"  # type: ignore[index]
    assert error_payload["details"]["cause"] == "rate_limited"  # type: ignore[index]
    assert FAKE_KEY not in json.dumps(payload), "la clave no sale ni en el payload"
    assert len(transport.calls) == 1
    assert elapsed < 2.0, f"el handler responde en segundos, no en 120 s ({elapsed:.2f} s)"


# --- éxito: vector y kwargs normalizados --------------------------------------


@pytest.mark.parametrize(
    "response",
    [
        SimpleNamespace(data=[SimpleNamespace(embedding=[0.25, 0.5])]),
        {"data": [{"index": 0, "embedding": [0.25, 0.5]}]},
    ],
    ids=["object_response", "dict_response"],
)
@pytest.mark.parametrize(
    ("api_base", "api_version", "expected_model", "expected_extra"),
    [
        (API_BASE, None, "openai/id-pelado", {"api_base": API_BASE}),
        (None, "2024-10-21", "azure/id-pelado", {"api_version": "2024-10-21"}),
    ],
    ids=["api_base", "api_version_azure"],
)
def test_direct_op_returns_vector_with_normalized_kwargs(
    monkeypatch: pytest.MonkeyPatch,
    response: object,
    api_base: str | None,
    api_version: str | None,
    expected_model: str,
    expected_extra: dict[str, str],
) -> None:
    """1 llamada con modelo efectivo, clave, timeout=120, max_retries=0 y args F1.2."""
    transport = _FakeTransport(result=response)
    _install_transport(monkeypatch, transport)
    cut = backend._read_embedder(_config(api_base=api_base, api_version=api_version))

    assert cut("consulta") == [0.25, 0.5]
    assert len(transport.calls) == 1
    assert transport.calls[0] == {
        "model": expected_model,
        "input": "consulta",
        "api_key": FAKE_KEY,
        "timeout": EMBED_TIMEOUT_SECONDS,
        "max_retries": 0,
        **expected_extra,
    }, "kwargs del transporte = firma directa de litellm.aembedding, sin capa extra"


# --- respuesta sin vector ⇒ fallo clasificable (no silencio) -------------------


@pytest.mark.parametrize(
    "response",
    [
        SimpleNamespace(data=[]),
        SimpleNamespace(data=[SimpleNamespace(embedding=None)]),
        None,
    ],
    ids=["empty_data", "no_embedding", "no_data_attr"],
)
def test_direct_op_missing_vector_is_classifiable(
    monkeypatch: pytest.MonkeyPatch, response: object
) -> None:
    """Sin vector en `response.data`: `EmbedderModelError` con causa `bad_request`."""
    _install_transport(monkeypatch, _FakeTransport(result=response))
    cut = backend._read_embedder(_config())

    with pytest.raises(embedder.EmbedderModelError) as caught:
        cut("consulta")

    assert caught.value.cause == "bad_request"


# --- clave ausente ⇒ auth sin red ---------------------------------------------


def test_direct_op_without_api_key_is_auth_error_without_transport(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Sin clave: `EmbedderAuthError` antes de construir la op (0 llamadas)."""
    transport = _FakeTransport(result=SimpleNamespace(data=[]))
    _install_transport(monkeypatch, transport)

    with pytest.raises(embedder.EmbedderAuthError) as caught:
        backend._read_embedder(_config(api_key=None))

    assert caught.value.env_name_api_key == KEY_ENV
    assert transport.calls == []
