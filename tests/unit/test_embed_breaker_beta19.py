"""Adenda D-ATTEMPTS beta.19: breaker W=3 por pasada y timeouts de la op (120 s).

* Estado del breaker (unidad): 3 fallos consecutivos disparan y latcha; el
  éxito resetea consecutivos pero jamás deslatchea; `check()` disparado lanza
  el fallo de fase embed con la última cause.
* Chequeo en el cuerpo del núcleo: con el breaker disparado en el contexto,
  `_extract_and_embed` aborta ANTES de extraer (fichero inexistente a
  propósito: si el chequeo no mandara, fallararía en extracción/contexto).
* Timeouts por captura de kwargs/atributos (nunca esperando 120 s): la op de
  escritura del lifespan se construye con `timeout_seconds=EMBED_TIMEOUT_SECONDS`
  (capturado en el seam `_build_embedder`, patrón del lifespan de
  `test_pipeline_integration`), el constructor real recibe `timeout=120`, y la
  factory de lectura MCP (`backend._api_op`) construye con el mismo 120.
"""

from __future__ import annotations

import asyncio
import sys
from collections.abc import AsyncIterator, Iterator
from datetime import timedelta
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import app_chunks
from tepochcalli_flow.config import EMBED_TIMEOUT_SECONDS, Config, EmbeddingConfig

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})


@pytest.fixture(autouse=True)
def _scrub_llm_modules() -> Iterator[None]:
    """La construcción real de `LiteLLMEmbedder` carga `litellm`.

    Se restituye la sesión tras cada test (mismo patrón que
    `test_flow_embedder_factory`).
    """
    yield
    for name in [n for n in list(sys.modules) if n.split(".")[0] in LLM_MODULES]:
        del sys.modules[name]


# --- 5. estado del breaker ---------------------------------------------------


def test_breaker_trips_on_third_consecutive_failure_with_last_cause() -> None:
    """2 fallos no disparan; el 3º sí, con la última cause en el token."""
    breaker = app_chunks._EmbedBreaker()
    breaker.observe_failure("rate_limited")
    breaker.observe_failure("rate_limited")
    assert breaker.tripped is False
    breaker.check()  # sin disparo: no-op

    breaker.observe_failure("timeout")

    assert breaker.tripped is True
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        breaker.check()
    assert caught.value.cause_token == "timeout"


def test_breaker_success_resets_consecutive_but_never_unlatches() -> None:
    """Éxito resetea consecutivos; tras el disparo NO deslatchea ni cambia la cause."""
    breaker = app_chunks._EmbedBreaker()
    breaker.observe_failure("auth")
    breaker.observe_failure("auth")
    breaker.observe_success()
    breaker.observe_failure("auth")
    assert breaker.tripped is False, "2 + éxito + 1 no dispara (reset de consecutivos)"
    breaker.check()

    breaker.observe_failure("auth")
    breaker.observe_failure("auth")
    assert breaker.tripped is True
    breaker.observe_success()

    assert breaker.tripped is True, "el latcheo manda sobre cualquier reset"
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        breaker.check()
    assert caught.value.cause_token == "auth"


# --- 6. chequeo pre-extracción en el cuerpo del núcleo -----------------------


def test_core_body_aborts_before_extraction_when_breaker_tripped(
    tmp_path: Path,
) -> None:
    """Con breaker disparado en el contexto, el cuerpo aborta sin extraer ni embeber.

    El fichero no existe: cualquier camino que no sea el chequeo previo
    fallaría en extracción o en contexto del engine, jamás con la cause fijada.
    """
    breaker = app_chunks._EmbedBreaker()
    for _ in range(3):
        breaker.observe_failure("rate_limited")
    previous = app_chunks._set_pass_breaker(breaker)
    try:
        with pytest.raises(app_chunks._EmbedPhaseError) as caught:
            asyncio.run(
                app_chunks._extract_and_embed(
                    "cualquiera",
                    tmp_path / "no_existe.md",
                    Config(models_dir=tmp_path),
                )
            )
    finally:
        app_chunks._reset_pass_breaker(previous)

    assert caught.value.cause_token == "rate_limited"


# --- 8. timeouts 120 por captura ----------------------------------------------


def _litellm_config() -> Config:
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm",
            model="openai/text-embedding-3-small",
            api_key="sk-fake-adenda",
        ),
    )


def test_write_op_construction_passes_timeout_120_to_the_pin() -> None:
    """`_build_embedder(..., timeout_seconds=EMBED_TIMEOUT_SECONDS)` ⇒ op con timeout 120.

    Y sin el parámetro, el default del pin (600 s) intacto: el gate pasa su
    propio timeout=umbral por el mismo seam.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    con_timeout = flow_app._build_embedder(_litellm_config(), timeout_seconds=EMBED_TIMEOUT_SECONDS)
    assert isinstance(con_timeout, LiteLLMEmbedder)
    assert (
        con_timeout._timeout == timedelta(seconds=EMBED_TIMEOUT_SECONDS) == timedelta(seconds=120)
    )

    sin_timeout = flow_app._build_embedder(_litellm_config())
    assert isinstance(sin_timeout, LiteLLMEmbedder)
    assert sin_timeout._timeout == timedelta(minutes=10)


class _RecordingBuilder:
    """Stub mínimo del `EnvironmentBuilder` del lifespan (patrón T6)."""

    def __init__(self) -> None:
        self.settings = SimpleNamespace(db_path=None)
        self.provided: list[tuple[object, object]] = []

    def provide(self, key: object, value: object) -> None:
        self.provided.append((key, value))

    def set_exception_handler(self, handler: object) -> None:
        self.handler = handler


async def _advance_and_close(lifespan: AsyncIterator[None]) -> None:
    await lifespan.__anext__()
    await lifespan.aclose()


def test_lifespan_builds_write_op_with_embed_timeout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """El lifespan pasa `timeout_seconds=EMBED_TIMEOUT_SECONDS` al construir la op.

    Captura en el seam `_build_embedder` conduciendo el lifespan real con un
    builder registrable (patrón `test_litellm_provider_wires_lifespan...`).
    """
    (tmp_path / ".tepochcalli").mkdir(exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n'
        'api_key = "sk-fake-adenda"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv(flow_app.VAULT_ROOT_ENV, str(tmp_path))
    monkeypatch.setenv("COCOINDEX_DB", str(tmp_path / "engine-state"))

    captured: dict[str, object] = {}

    def _capturing_build(config: object, **kwargs: object) -> object:
        captured.update(kwargs)
        return object()

    monkeypatch.setattr(flow_app, "_build_embedder", _capturing_build)
    builder = _RecordingBuilder()
    asyncio.run(_advance_and_close(flow_app.provide_resources(builder)))  # type: ignore[arg-type]

    assert captured.get("timeout_seconds") == EMBED_TIMEOUT_SECONDS == 120
    assert [k for k, _ in builder.provided if k is flow_app.EMBEDDER]


def test_read_op_factory_builds_with_timeout_120() -> None:
    """La factory de lectura MCP (`backend._api_op`) conserva timeout=120 en la forma 3b.

    N1b (lectura acotada a 120 s) sigue vigente en la op directa single-shot que
    sustituyó a la op de cocoindex en lectura (§Enmienda beta.20): ya no es
    `LiteLLMEmbedder`, pero el deadline de construcción es el mismo 120 s.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder
    from tepochcalli_mcp.backend import _api_op

    op = _api_op("openai/text-embedding-3-small", "sk-fake-adenda", {})

    assert not isinstance(op, LiteLLMEmbedder), "forma 3b: sin la op de cocoindex"
    assert op._timeout == EMBED_TIMEOUT_SECONDS == 120  # type: ignore[attr-defined]
