"""D15: `provider = "none"` as the loader's 3rd value — facts correction, no ADR (T6).

Sources: tasks/plan.md §2 “Derived decisions” D15 (no ADR: ADR-007 already
decided the `none` state; what was missing was the loader being able to EXPRESS it);
specs/spec-embeddings.md §`tepochcalli.toml` (provider-values amendment);
docs/WORKFLOW.md §8 (D15 entry).

What D15 fixes: until T6 `config.py:56 EMBEDDING_PROVIDERS` was
`("local", "litellm")` and `_resolve_embedding` WARNED and fell back to the `local`
default — a `provider = "none"` ran AS `local` silently
exactly when the degraded installation (wizard output 5) writes it.
"""

from __future__ import annotations

import logging
from pathlib import Path

import pytest
from tepochcalli_flow import config as flow_config
from tepochcalli_mcp import embedder

NONE_TOML = '[embedding]\nprovider = "none"\n'
UNKNOWN_TOML = '[embedding]\nprovider = "gpt-no-existe"\nmodel = "modelo-de-prueba"\n'
"""Explicit model so the provider guardrail is reached with no default."""


def _write_config(vault: Path, content: str) -> None:
    """Write `tepochcalli.toml` in the temporary vault."""
    config_dir = vault / ".tepochcalli"
    config_dir.mkdir(parents=True)
    (config_dir / "tepochcalli.toml").write_text(content, encoding="utf-8")


def test_loader_accepts_none_without_silent_fallback(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`provider = "none"` is accepted: value kept AND with no «provider inválido» warning."""
    _write_config(tmp_path, NONE_TOML)

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == "none", "D15: none is the 3rd value, not a default"
    assert "provider inválido" not in caplog.text, "the silent local fallback is what D15 removes"


def test_absent_config_degrades_to_none_with_warning(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5: with neither toml nor model ⇒ `none`, with no invented model and an explicit.

    warning.
    """
    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == "none"
    assert config.embedding.model == ""
    assert any("model" in message for message in caplog.messages)


def test_unknown_provider_still_warns_and_falls_back_to_none(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Phase 1's guardrail is NOT touched: unknown values fall to the `none` default."""
    _write_config(tmp_path, UNKNOWN_TOML)

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.provider == flow_config.DEFAULT_EMBEDDING_PROVIDER
    assert "provider inválido" in caplog.text


def test_none_config_keeps_the_other_embedding_defaults(tmp_path: Path) -> None:
    """`none` keeps device/env_name_api_key, but with no declared model it invents none."""
    _write_config(tmp_path, NONE_TOML)

    config = flow_config.load_config(tmp_path)

    assert config.embedding.model == ""
    assert config.embedding.revision == ""
    assert config.embedding.device == flow_config.DEFAULT_EMBEDDING_DEVICE
    assert config.embedding.env_name_api_key == flow_config.DEFAULT_ENV_NAME_API_KEY


def test_non_sha_revision_degrades_to_none_without_invented_sha(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """C5.5: a branch/tag in the TOML is not pinned; it degrades and keeps the declared value."""
    _write_config(tmp_path, '[embedding]\nmodel = "modelo-de-prueba"\nrevision = "main"\n')

    with caplog.at_level(logging.WARNING):
        config = flow_config.load_config(tmp_path)

    assert config.embedding.revision == "main"
    assert config.embedding.model == "modelo-de-prueba"
    assert config.embedding.provider == "none"
    assert any("revision no-SHA" in message for message in caplog.messages)


def test_real_none_config_drives_the_e_no_embedder_seam() -> None:
    """End-to-end seam with a REAL config (before, only with a hand-built `Config`)."""
    config = flow_config.Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=flow_config.EmbeddingConfig(provider="none"),
    )

    assert embedder.mode(config) == "none"
    assert embedder.is_available(config) is False, (
        "is_available derives from mode: none ⇒ unavailable"
    )


def test_build_embedder_refuses_none_with_the_typed_error() -> None:
    """Second layer (R1): building the cut with `none` ⇒ `EmbedderUnavailableError`.

    If someone bypasses the `is_available` seam and asks for the embedder anyway,
    the failure is typed — never a silent weights download.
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
