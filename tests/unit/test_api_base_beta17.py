"""F1 beta.17 (S3): `api_base`/`api_version`, single construction and classification.

Frozen contract: spec-embeddings §beta.17 Amendment (F1.1 validation,
F1.2 single construction, Azure exception) and spec-mcp-server §beta.17 Amendment
(404/BadRequest ⇒ `E_MODEL_INVALID`, 401/403 ⇒ `E_API_AUTH`, 429/timeout/network ⇒
`INTERNAL` — all three with additive `details.cause` and no key, no new codes).
"""

from __future__ import annotations

import asyncio
import json
import logging
from pathlib import Path

import pytest
from tepochcalli_flow import config as flow_config
from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_mcp import embedder
from tepochcalli_mcp.tools import search as search_handler

FAKE_KEY = "sk-beta17-clave-falsa-no-debe-salir"
API_BASE = "https://opencode.ai/inference/go/openai/v1"
CONFIG_RELPATH = Path(".tepochcalli/tepochcalli.toml")


def _load(tmp_path: Path, embedding_lines: str) -> flow_config.Config:
    """Write a minimal `tepochcalli.toml` and loads it through the real loader."""
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "id-pelado"\n' + embedding_lines,
        encoding="utf-8",
    )
    return flow_config.load_config(tmp_path)


# --- F1.1: parsing and validation in the loader ------------------------------------


def test_api_base_beta17_https_public_is_accepted(tmp_path: Path) -> None:
    """Valid public https base ⇒ intact `litellm` provider and present field."""
    cfg = _load(tmp_path, f'api_base = "{API_BASE}"\n')

    assert cfg.embedding.provider == "litellm"
    assert cfg.embedding.api_base == API_BASE
    assert cfg.embedding.api_version is None


@pytest.mark.parametrize(
    "base",
    ["http://127.0.0.1:11434/v1", "http://localhost:11434/v1", "http://[::1]:11434/v1"],
)
def test_api_base_beta17_http_loopback_is_accepted(tmp_path: Path, base: str) -> None:
    """`http` only on loopback ⇒ accepted (local proxy like Ollama)."""
    cfg = _load(tmp_path, f'api_base = "{base}"\n')

    assert cfg.embedding.provider == "litellm"
    assert cfg.embedding.api_base == base


@pytest.mark.parametrize(
    "base",
    [
        "http://api.example.com/v1",  # non-loopback http
        "https://usuario:clave@api.example.com/v1",  # userinfo
        "https://api.example.com/v1?api_key=x",  # query
        "https://api.example.com/v1#frag",  # fragment
        "https://api.example.com/v1/embeddings",  # final /embeddings suffix
    ],
)
def test_api_base_beta17_malformed_degrades_to_none(
    tmp_path: Path, base: str, caplog: pytest.LogCaptureFixture
) -> None:
    """Malformed base ⇒ degrades to `none` with a warning; the loader never raises."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = _load(tmp_path, f'api_base = "{base}"\n')

    assert cfg.embedding.provider == "none"
    assert "api_base" in caplog.text


def test_api_version_beta17_present_is_kept_and_absent_defaults_none(tmp_path: Path) -> None:
    """Present and valid `api_version` (Azure route) ⇒ kept as-is."""
    cfg = _load(tmp_path, 'api_version = "2024-10-21"\n')

    assert cfg.embedding.provider == "litellm"
    assert cfg.embedding.api_version == "2024-10-21"
    assert cfg.embedding.api_base is None


@pytest.mark.parametrize("version", ["2024 10 21", ""])
def test_api_version_beta17_malformed_degrades_to_none(
    tmp_path: Path, version: str, caplog: pytest.LogCaptureFixture
) -> None:
    """Empty or whitespace `api_version` ⇒ `none` + warning, with no raise."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")

    cfg = _load(tmp_path, f'api_version = "{version}"\n')

    assert cfg.embedding.provider == "none"
    assert "api_version" in caplog.text


# --- F1.2: single construction (pure helper) -------------------------------------


def test_litellm_args_beta17_base_prefixes_bare_id() -> None:
    """With a base: bare id ⇒ `openai/<id>` + `api_base` kwarg."""
    helper = flow_config.litellm_model_and_kwargs

    assert helper("qwen3-embedding-8b", API_BASE, None) == (
        "openai/qwen3-embedding-8b",
        {"api_base": API_BASE},
    )


def test_litellm_args_beta17_base_does_not_double_the_prefix() -> None:
    """With a base and an already `openai/…` id: no double prefix."""
    helper = flow_config.litellm_model_and_kwargs

    assert helper("openai/qwen3-embedding-8b", API_BASE, None) == (
        "openai/qwen3-embedding-8b",
        {"api_base": API_BASE},
    )


def test_litellm_args_beta17_no_base_passes_id_through_untouched() -> None:
    """With neither base nor version: intact id (native `mistral/…`) and no kwargs."""
    helper = flow_config.litellm_model_and_kwargs

    assert helper("mistral/mistral-embed", None, None) == ("mistral/mistral-embed", {})
    assert helper("id-pelado", None, None) == ("id-pelado", {})


def test_litellm_args_beta17_azure_deployment_and_version() -> None:
    """Azure route: deployment ⇒ `azure/<deployment>` + `api_version` (+ base if any)."""
    helper = flow_config.litellm_model_and_kwargs

    assert helper("mi-deployment", None, "2024-10-21") == (
        "azure/mi-deployment",
        {"api_version": "2024-10-21"},
    )
    assert helper("azure/mi-deployment", "https://recurso.example.com", "2024-10-21") == (
        "azure/mi-deployment",
        {"api_base": "https://recurso.example.com", "api_version": "2024-10-21"},
    )


def test_read_cut_beta17_factory_receives_effective_model_and_kwargs() -> None:
    """Read path: the factory receives (effective model, key, kwargs) already normalized."""
    captured: list[tuple[str, str, dict[str, str] | None]] = []

    class _Op:
        async def embed(self, text: str) -> object:
            return [0.5]

    def _factory(model: str, api_key: str, kwargs: dict[str, str] | None = None) -> _Op:
        captured.append((model, api_key, kwargs))
        return _Op()

    config = Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm", model="qwen3-embedding-8b", api_key=FAKE_KEY, api_base=API_BASE
        ),
    )
    cut = embedder.build_read_cut(
        config,
        local_op_factory=lambda _p, _d: _Op(),  # type: ignore[arg-type]
        api_op_factory=_factory,  # type: ignore[arg-type]
    )

    assert cut("consulta") == [0.5]
    assert captured == [("openai/qwen3-embedding-8b", FAKE_KEY, {"api_base": API_BASE})]


# --- F1.5: provider-failure classification in `search` ---------------------


class _FailingOp:
    """Fake op always raising the given provider exception."""

    def __init__(self, error: BaseException) -> None:
        self._error = error

    async def embed(self, text: str) -> object:
        raise self._error


class _CutBackend:
    """Minimal backend: the index “exists” and `cited_chunks` runs the real cut."""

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


def _status_error(name: str, status: int | None) -> BaseException:
    namespace: dict[str, object] = {"status_code": status} if status is not None else {}
    return type(name, (Exception,), namespace)(f"fallo del proveedor con {FAKE_KEY}")


@pytest.mark.parametrize(
    ("error", "code", "cause"),
    [
        (_status_error("ProviderNotFound", 404), "E_MODEL_INVALID", "not_found"),
        (_status_error("BadRequestError", None), "E_MODEL_INVALID", "bad_request"),
        (_status_error("ProviderAuth", 401), "E_API_AUTH", "auth"),
        (_status_error("ProviderRateLimit", 429), "INTERNAL", "rate_limited"),
        (TimeoutError(f"timeout con {FAKE_KEY}"), "INTERNAL", "timeout"),
        (ConnectionError(f"red caída con {FAKE_KEY}"), "INTERNAL", "network"),
    ],
)
def test_classification_beta17_provider_errors(error: BaseException, code: str, cause: str) -> None:
    """Provider ⇒ frozen code + `details.cause`; the fake key never leaves."""
    cut = embedder.api_cut(
        _FailingOp(error), api_key=FAKE_KEY, env_name_api_key="API_KEY_ENV_FALSA"
    )
    backend = _CutBackend(cut)

    payload = asyncio.run(
        search_handler.search(
            "consulta",
            backend_factory=lambda: backend,  # type: ignore[arg-type]
            embedder_available=lambda: True,
        )
    )

    error_payload = payload["error"]
    assert error_payload["code"] == code  # type: ignore[index]
    assert error_payload["details"]["cause"] == cause  # type: ignore[index]
    assert FAKE_KEY not in json.dumps(payload), "the key leaves neither in the payload"
    assert FAKE_KEY not in str(error_payload), "nor in the serialized error"
