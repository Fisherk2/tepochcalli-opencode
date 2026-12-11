"""S1.4: `MODEL_DIR` canónico — default, override, frontera B′ y warning (Phase 6.13).

Fuentes de verdad:

* tasks/plan.md §S1 + tasks/todo.md S1.1–S1.4.
* docs/adr/adr-023-instalacion-por-etapas.md §4.3 — `MODEL_DIR` plural
  `.tepochcalli/models`, leído por wizard, MCP y flow.
* docs/adr/adr-024-update-backup-merge.md — Update nunca toca `MODEL_DIR`.

Contrato bajo test: sin la env ⇒ default + DEBUG, cero fallo; relativa o
absoluta dentro del vault ⇒ se usa; `..`/symlink que escapa ⇒ `ModelDirError`
(`ValueError`: el borde MCP lo mapea a `VALIDATION_ERROR`) ANTES del primer
escrito; dentro del vault pero fuera de `.tepochcalli/` ⇒ warning y continúa.
`diagnostics` publica el valor resuelto en `rag_status.config` y reporta los
dos casos malos en `problems`.
"""

from __future__ import annotations

import asyncio
import logging
from pathlib import Path

import pytest
from tepochcalli_flow.config import (
    MODEL_DIR_ENV,
    Config,
    ModelDirError,
    load_config,
)
from tepochcalli_mcp import diagnostics
from tepochcalli_mcp.tools import rag_status as status_handler


@pytest.fixture(autouse=True)
def _clean_model_dir_env(monkeypatch: pytest.MonkeyPatch) -> None:
    """Aísla `MODEL_DIR` del entorno del proceso de test."""
    monkeypatch.delenv(MODEL_DIR_ENV, raising=False)


def _config(*roots: str, models_dir: Path | None = None) -> Config:
    """Config mínima con el `models_dir` dado (default canónico si se omite)."""
    return Config(
        models_dir=models_dir or Path("/vault/.tepochcalli/models"),
        indexer_roots=roots,
    )


# --- S1.1: resolución en el flow -------------------------------------------------


def test_default_without_env_uses_canonical_models_dir(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """Sin la env ⇒ `vault/.tepochcalli/models` + DEBUG, cero fallo."""
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == tmp_path / ".tepochcalli" / "models"
    assert any("MODEL_DIR ausente" in message for message in _debug_messages(caplog))


def test_canonical_relative_value_with_symlinked_models_is_accepted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """El payload envía `.tepochcalli/models` y ese path es symlink a otro disco.

    Regresión S1: se acepta como default canónico (resuelve al mismo destino) y
    se devuelve SIN resolver — `HF_HOME` publica la ruta del symlink del vault.
    """
    vault = tmp_path / "vault"
    (vault / ".tepochcalli").mkdir(parents=True)
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / ".tepochcalli" / "models").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/models")

    cfg = load_config(vault)

    assert cfg.models_dir == vault / ".tepochcalli" / "models"  # textual: SIN resolver
    assert cfg.models_dir.resolve() == outside.resolve()


def test_canonical_absolute_value_with_symlinked_models_is_accepted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """La forma absoluta del mismo symlink también es el default canónico."""
    vault = tmp_path / "vault"
    (vault / ".tepochcalli").mkdir(parents=True)
    outside = tmp_path / "ext"
    outside.mkdir()
    link = vault / ".tepochcalli" / "models"
    link.symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, str(link))

    cfg = load_config(vault)

    assert cfg.models_dir == link


def test_symlink_escape_that_is_not_the_canonical_default_raises(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Otro symlink dentro de `.tepochcalli/` que escapa ⇒ `ModelDirError` (B′)."""
    vault = tmp_path / "vault"
    (vault / ".tepochcalli").mkdir(parents=True)
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / ".tepochcalli" / "otro").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/otro")

    with pytest.raises(ModelDirError):
        load_config(vault)


def test_relative_override_inside_tepochcalli(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Override relativo dentro de `.tepochcalli/` ⇒ se usa sin warning."""
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/custom")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == (tmp_path / ".tepochcalli" / "custom").resolve()


def test_absolute_override_inside_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Override absoluto que resuelve dentro ⇒ se usa tal cual."""
    target = tmp_path / ".tepochcalli" / "m"
    monkeypatch.setenv(MODEL_DIR_ENV, str(target))

    assert load_config(tmp_path).models_dir == target.resolve()


def test_dotdot_raises_before_any_write(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`..` ⇒ `ModelDirError` y ningún directorio creado (B′)."""
    monkeypatch.setenv(MODEL_DIR_ENV, "../fuera")

    with pytest.raises(ModelDirError):
        load_config(tmp_path)

    assert not (tmp_path / "fuera").exists()
    assert not (tmp_path / ".tepochcalli" / "models").exists()


def test_escape_error_message_does_not_leak_the_vault_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """El mensaje de B′ viaja al cliente (`validation_error(str(exc))`): solo el valor crudo."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / "link").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, "link/models")

    with pytest.raises(ModelDirError) as excinfo:
        load_config(vault)

    message = str(excinfo.value)
    assert "link/models" in message
    assert str(vault.resolve()) not in message
    assert str(Path.home()) not in message


def test_absolute_path_outside_the_vault_raises(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Absoluta externa ⇒ `ModelDirError` (es `ValueError` → `VALIDATION_ERROR`)."""
    monkeypatch.setenv(MODEL_DIR_ENV, "/etc/tepochcalli-models")

    with pytest.raises(ModelDirError):
        load_config(tmp_path)


def test_symlink_escape_raises(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Symlink dentro que resuelve fuera ⇒ `ModelDirError` (B′)."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / "link").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, "link/models")

    with pytest.raises(ModelDirError):
        load_config(vault)

    assert not (outside / "models").exists()


def test_outside_tepochcalli_inside_vault_warns_and_continues(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Dentro del vault pero fuera de `.tepochcalli/` ⇒ warning, se usa igual."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    monkeypatch.setenv(MODEL_DIR_ENV, "mis-modelos")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == (tmp_path / "mis-modelos").resolve()
    assert any("fuera de .tepochcalli/" in message for message in _warning_messages(caplog))


# --- S1.2/S1.3: diagnóstico en el MCP --------------------------------------------


def test_model_dir_is_a_known_env() -> None:
    """`MODEL_DIR` no aparece como variable desconocida."""
    assert MODEL_DIR_ENV in diagnostics.KNOWN_ENV
    assert diagnostics.unknown_env({MODEL_DIR_ENV: ".tepochcalli/models"}) == ()


def test_sane_model_dir_env_has_no_problems(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """La env `MODEL_DIR` sana dentro de `.tepochcalli/` ⇒ sin entradas.

    `config_problems` solo toma del `Config` los `indexer_roots`; el `MODEL_DIR`
    lo lee del entorno (`model_dir_problems`), por eso el `Config` es mínimo.
    """
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/models")

    assert diagnostics.model_dir_problems(tmp_path) == ()
    assert diagnostics.config_problems(_config(), tmp_path) == ()


def test_missing_model_dir_has_no_problems(tmp_path: Path) -> None:
    """Sin la env ⇒ el default canónico siempre vale (cero fallo)."""
    assert diagnostics.model_dir_problems(tmp_path) == ()


def test_dotdot_is_reported_with_validation_error_semantics(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`..` ⇒ entrada en `problems` con semántica `VALIDATION_ERROR`."""
    monkeypatch.setenv(MODEL_DIR_ENV, "../fuera")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert len(problems) == 1
    assert "MODEL_DIR" in problems[0].message
    assert "VALIDATION_ERROR" in problems[0].message
    assert problems[0].blocking is True


def test_symlink_escape_is_reported(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Symlink que escapa ⇒ entrada en `problems` con `VALIDATION_ERROR`."""
    vault = tmp_path / "vault"
    vault.mkdir()
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / "link").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, "link/models")

    problems = diagnostics.model_dir_problems(vault)

    assert len(problems) == 1
    assert "VALIDATION_ERROR" in problems[0].message
    assert problems[0].blocking is True


def test_outside_tepochcalli_is_a_warning_that_keeps_going(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Fuera de `.tepochcalli/` pero dentro ⇒ warning en `problems`, continúa."""
    monkeypatch.setenv(MODEL_DIR_ENV, "mis-modelos")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert len(problems) == 1
    assert "fuera de .tepochcalli/" in problems[0].message
    assert problems[0].blocking is False

    # El AVISO no invalida: `rag_status` responde `valid: true` y lo publica
    # igualmente en `problems` (spec §Enmienda 2026-12-07).
    payload = asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: _config(models_dir=(tmp_path / "mis-modelos").resolve()),
            vault_root=lambda: tmp_path,
            index_meta=_empty_meta,
            config_valid=lambda: True,
            last_refresh_roots=lambda: (),
            available_roots=lambda: ("00-resources",),
            configured_roots=lambda: ("00-resources",),
            problems=lambda: problems,
            unknown_env=lambda: (),
        )
    )

    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == [problems[0].message]  # type: ignore[index]


def test_escaping_model_dir_problem_flips_valid_false(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`MODEL_DIR` que escapa ⇒ problema BLOQUEANTE ⇒ `rag_status` publica `valid: false`."""
    monkeypatch.setenv(MODEL_DIR_ENV, "../fuera")
    problems = diagnostics.config_problems(_config(), tmp_path)

    payload = asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: _config(),
            vault_root=lambda: tmp_path,
            index_meta=_empty_meta,
            config_valid=lambda: True,
            last_refresh_roots=lambda: (),
            available_roots=lambda: ("00-resources",),
            configured_roots=lambda: ("00-resources",),
            problems=lambda: problems,
            unknown_env=lambda: (),
        )
    )

    assert payload["config"]["valid"] is False  # type: ignore[index]
    assert any("MODEL_DIR" in message for message in payload["config"]["problems"])  # type: ignore[index]


# --- S1.2: `rag_status.config` publica el valor resuelto -------------------------


def test_rag_status_config_publishes_the_resolved_model_dir() -> None:
    """`config.model_dir` es la forma relativa corta del `models_dir` resuelto."""
    models_dir = Path("/vault/.tepochcalli/models")
    payload = asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: _config(models_dir=models_dir),
            vault_root=lambda: Path("/vault"),
            index_meta=_empty_meta,
            config_valid=lambda: True,
            last_refresh_roots=lambda: (),
            available_roots=lambda: ("00-resources",),
            configured_roots=lambda: ("00-resources",),
            problems=lambda: (),
            unknown_env=lambda: (),
        )
    )

    assert payload["config"]["model_dir"] == ".tepochcalli/models"  # type: ignore[index]


def test_rag_status_with_escaping_model_dir_is_validation_error() -> None:
    """Gap S1: `MODEL_DIR` que escapa ⇒ `VALIDATION_ERROR`, nunca `INTERNAL`.

    `load_config` lanza `ModelDirError` (`ValueError`) en el seam de config;
    `internal_guard` lo traduce a `errors.validation_error` antes del `except
    Exception` genérico, así que el handler no necesita su propio `try`.
    """

    def _boom() -> Config:
        raise ModelDirError("MODEL_DIR con segmentos '..' (escape del vault): '../fuera'")

    payload = asyncio.run(
        status_handler.rag_status(
            config_factory=_boom,
            vault_root=lambda: Path("/vault"),
            index_meta=_empty_meta,
            config_valid=lambda: True,
            last_refresh_roots=lambda: (),
            available_roots=lambda: ("00-resources",),
            configured_roots=lambda: ("00-resources",),
            problems=lambda: (),
            unknown_env=lambda: (),
        )
    )

    error = payload["error"]  # type: ignore[index]
    assert error["code"] == "VALIDATION_ERROR"  # type: ignore[index]
    assert "MODEL_DIR" in str(error)


def test_display_model_dir_uses_the_deepest_tepochcalli_anchor() -> None:
    """Ancla en el runtime del vault, no en un `.tepochcalli` heredado de arriba."""
    assert (
        diagnostics.display_model_dir(
            Path("/x/.tepochcalli/vaults/v/.tepochcalli/models"),
            Path("/x/.tepochcalli/vaults/v"),
        )
        == ".tepochcalli/models"
    )


def test_display_model_dir_without_anchor_is_absolute() -> None:
    """Fuera del runtime no hay ancla: se publica absoluta, como entró."""
    assert (
        diagnostics.display_model_dir(Path("/vault/mis-modelos"), Path("/vault"))
        == "/vault/mis-modelos"
    )


async def _empty_meta() -> status_handler.IndexMeta:
    """Índice vacío: sin filas no hay evidencia de desajuste (ejemplo literal)."""
    return {"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0}


def _debug_messages(caplog: pytest.LogCaptureFixture) -> list[str]:
    """Mensajes DEBUG emitidos por `tepochcalli_flow.config`."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno == logging.DEBUG
    ]


def _warning_messages(caplog: pytest.LogCaptureFixture) -> list[str]:
    """Mensajes WARNING-or-peor emitidos por `tepochcalli_flow.config`."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno >= logging.WARNING
    ]
