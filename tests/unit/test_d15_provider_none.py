"""D15: `provider = "none"` como 3.er valor del loader — corrección de hechos, sin ADR (T6).

Fuentes: tasks/plan.md §2 «Decisiones derivadas» D15 (sin ADR: ADR-007 ya
decidió el estado `none`; lo que faltaba era que el loader pudiera EXPRESARLO);
specs/spec-embeddings.md §`tepochcalli.toml` (enmienda de valores de `provider`);
docs/WORKFLOW.md §8 (entrada D15).

Lo que D15 arregla: hasta T6 `config.py:56 EMBEDDING_PROVIDERS` era
`("local", "litellm")` y `_resolve_embedding` ADVERTÍA y caía al default
`local` — un `provider = "none"` se ejecutaba COMO `local` en silencio
justo cuando la instalación degradada (salida 5 del wizard) lo escribe.
"""

from __future__ import annotations

import logging
from pathlib import Path

import pytest
from tepochcalli_flow import config as flow_config
from tepochcalli_mcp import embedder

NONE_TOML = '[embedding]\nprovider = "none"\n'
UNKNOWN_TOML = '[embedding]\nprovider = "gpt-no-existe"\nmodel = "modelo-de-prueba"\n'
"""Modelo explícito para que el guardrail de provider se alcance sin default."""


def _write_config(vault: Path, content: str) -> None:
    """Escribe `tepochcalli.toml` en el vault temporal."""
    config_dir = vault / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(content, encoding="utf-8")


def test_loader_accepts_none_without_silent_fallback(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`provider = "none"` se acepta: valor conservado Y sin warning de «provider inválido»."""
    _write_config(tmp_path, NONE_TOML)

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == "none", "D15: none es el 3.er valor, no un default"
    assert "provider inválido" not in caplog.text, "la caída silenciosa a local es lo que D15 quita"


def test_absent_config_degrades_to_none_with_warning(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5: sin toml ni modelo ⇒ `none`, sin modelo inventado y aviso explícito."""
    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == "none"
    assert config.embedding.model == ""
    assert any("model" in message for message in caplog.messages)


def test_unknown_provider_still_warns_and_falls_back_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """El guardrail de Phase 1 NO se toca: valores desconocidos caen al default `none`."""
    _write_config(tmp_path, UNKNOWN_TOML)

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == flow_config.DEFAULT_EMBEDDING_PROVIDER
    assert "provider inválido" in caplog.text


def test_none_config_keeps_the_other_embedding_defaults(tmp_path: Path) -> None:
    """`none` conserva device/env_name_api_key, pero sin modelo declarado no inventa uno."""
    _write_config(tmp_path, NONE_TOML)

    config = flow_config.load_config(tmp_path)

    assert config.embedding.model == ""
    assert config.embedding.revision == ""
    assert config.embedding.device == flow_config.DEFAULT_EMBEDDING_DEVICE
    assert config.embedding.env_name_api_key == flow_config.DEFAULT_ENV_NAME_API_KEY


def test_non_sha_revision_degrades_to_none_without_invented_sha(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5: un branch/tag en el TOML no se pinea; degrada y conserva el valor declarado."""
    _write_config(tmp_path, '[embedding]\nmodel = "modelo-de-prueba"\nrevision = "main"\n')

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.revision == "main"
    assert config.embedding.model == "modelo-de-prueba"
    assert config.embedding.provider == "none"
    assert any("revision no-SHA" in message for message in caplog.messages)


def test_real_none_config_drives_the_e_no_embedder_seam() -> None:
    """Costura end-to-end con config REAL (antes solo con `Config` construido a mano)."""
    config = flow_config.Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=flow_config.EmbeddingConfig(provider="none"),
    )

    assert embedder.mode(config) == "none"
    assert embedder.is_available(config) is False, (
        "is_available deriva de mode: none ⇒ no disponible"
    )


def test_build_embedder_refuses_none_with_the_typed_error() -> None:
    """Segunda capa (R1): construir el corte con `none` ⇒ `EmbedderUnavailableError`.

    Si alguien bypassea la costura `is_available` y pide el embedder de todos
    modos, el fallo es tipado — nunca una descarga silenciosa de pesos.
    """
    config = flow_config.Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=flow_config.EmbeddingConfig(provider="none"),
    )

    def _must_not_build(*_args: object) -> object:
        raise AssertionError("con provider='none' no se construye ninguna op")

    with pytest.raises(embedder.EmbedderUnavailableError):
        embedder.build_read_cut(
            config,
            local_op_factory=_must_not_build,
            api_op_factory=_must_not_build,
        )
