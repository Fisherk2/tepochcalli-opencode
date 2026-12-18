"""S1.4: canonical `MODEL_DIR` — default, override, B′ boundary and warning (Phase 6.13).

Sources of truth:

* tasks/plan.md §S1 + tasks/todo.md S1.1–S1.4.
* docs/adr/adr-023-instalacion-por-etapas.md §4.3 — plural `MODEL_DIR`
`.tepochcalli/models`, read by wizard, MCP and flow.
* docs/adr/adr-024-update-backup-merge.md — Update never touches `MODEL_DIR`.

Contract under test: with no env ⇒ default + DEBUG, zero failure; relative or
absolute inside the vault ⇒ used; escaping `..`/symlink ⇒ `ModelDirError`
(`ValueError`: the MCP edge maps it to `VALIDATION_ERROR`) BEFORE the first
write; inside the vault but outside `.tepochcalli/` ⇒ warning and it continues.
`diagnostics` publishes the resolved value in `rag_status.config` and reports the
two bad cases in `problems`.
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
    """Isolates `MODEL_DIR` from the test process's environment."""
    monkeypatch.delenv(MODEL_DIR_ENV, raising=False)


def _config(*roots: str, models_dir: Path | None = None) -> Config:
    """Minimal config with the given `models_dir` (canonical default if omitted)."""
    return Config(
        models_dir=models_dir or Path("/vault/.tepochcalli/models"),
        indexer_roots=roots,
    )


# --- S1.1: resolution in the flow -------------------------------------------------


def test_default_without_env_uses_canonical_models_dir(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """With no env ⇒ `vault/.tepochcalli/models` + DEBUG, zero failure."""
    caplog.set_level(logging.DEBUG, logger="tepochcalli_flow.config")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == tmp_path / ".tepochcalli" / "models"
    assert any("MODEL_DIR ausente" in message for message in _debug_messages(caplog))


def test_canonical_relative_value_with_symlinked_models_is_accepted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The payload sends `.tepochcalli/models` and that path is a symlink to another disk.

    S1 regression: accepted as the canonical default (resolves to the same destination) and
    returned UNRESOLVED — `HF_HOME` publishes the vault symlink's path.
    """
    vault = tmp_path / "vault"
    (vault / ".tepochcalli").mkdir(parents=True)
    outside = tmp_path / "ext"
    outside.mkdir()
    (vault / ".tepochcalli" / "models").symlink_to(outside, target_is_directory=True)
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/models")

    cfg = load_config(vault)

    assert cfg.models_dir == vault / ".tepochcalli" / "models"  # textual: UNRESOLVED
    assert cfg.models_dir.resolve() == outside.resolve()


def test_canonical_absolute_value_with_symlinked_models_is_accepted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The absolute form of the same symlink is also the canonical default."""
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
    """Another symlink inside `.tepochcalli/` escaping ⇒ `ModelDirError` (B′)."""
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
    """Relative override inside `.tepochcalli/` ⇒ used with no warning."""
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/custom")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == (tmp_path / ".tepochcalli" / "custom").resolve()


def test_absolute_override_inside_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Absolute override resolving inside ⇒ used as-is."""
    target = tmp_path / ".tepochcalli" / "m"
    monkeypatch.setenv(MODEL_DIR_ENV, str(target))

    assert load_config(tmp_path).models_dir == target.resolve()


def test_dotdot_raises_before_any_write(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`..` ⇒ `ModelDirError` and no directory created (B′)."""
    monkeypatch.setenv(MODEL_DIR_ENV, "../fuera")

    with pytest.raises(ModelDirError):
        load_config(tmp_path)

    assert not (tmp_path / "fuera").exists()
    assert not (tmp_path / ".tepochcalli" / "models").exists()


def test_escape_error_message_does_not_leak_the_vault_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The B′ message travels to the client (`validation_error(str(exc))`): only the raw value."""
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
    """External absolute ⇒ `ModelDirError` (it is `ValueError` → `VALIDATION_ERROR`)."""
    monkeypatch.setenv(MODEL_DIR_ENV, "/etc/tepochcalli-models")

    with pytest.raises(ModelDirError):
        load_config(tmp_path)


def test_symlink_escape_raises(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """An inside symlink resolving outside ⇒ `ModelDirError` (B′)."""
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
    """Inside the vault but outside `.tepochcalli/` ⇒ warning, still used."""
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    monkeypatch.setenv(MODEL_DIR_ENV, "mis-modelos")

    cfg = load_config(tmp_path)

    assert cfg.models_dir == (tmp_path / "mis-modelos").resolve()
    assert any("fuera de .tepochcalli/" in message for message in _warning_messages(caplog))


# --- S1.2/S1.3: diagnostics in the MCP --------------------------------------------


def test_model_dir_is_a_known_env() -> None:
    """`MODEL_DIR` does not appear as an unknown variable."""
    assert MODEL_DIR_ENV in diagnostics.KNOWN_ENV
    assert diagnostics.unknown_env({MODEL_DIR_ENV: ".tepochcalli/models"}) == ()


def test_sane_model_dir_env_has_no_problems(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A healthy `MODEL_DIR` env inside `.tepochcalli/` ⇒ no entries.

    `config_problems` takes from `Config` only the `indexer_roots`; `MODEL_DIR`
    it reads from the environment (`model_dir_problems`), hence the minimal `Config`.
    """
    monkeypatch.setenv(MODEL_DIR_ENV, ".tepochcalli/models")

    assert diagnostics.model_dir_problems(tmp_path) == ()
    assert diagnostics.config_problems(_config(), tmp_path) == ()


def test_missing_model_dir_has_no_problems(tmp_path: Path) -> None:
    """With no env ⇒ the canonical default always holds (zero failure)."""
    assert diagnostics.model_dir_problems(tmp_path) == ()


def test_dotdot_is_reported_with_validation_error_semantics(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`..` ⇒ entry in `problems` with `VALIDATION_ERROR` semantics."""
    monkeypatch.setenv(MODEL_DIR_ENV, "../fuera")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert len(problems) == 1
    assert "MODEL_DIR" in problems[0].message
    assert "VALIDATION_ERROR" in problems[0].message
    assert problems[0].blocking is True


def test_symlink_escape_is_reported(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Escaping symlink ⇒ entry in `problems` with `VALIDATION_ERROR`."""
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
    """Outside `.tepochcalli/` but inside ⇒ warning in `problems`, continues."""
    monkeypatch.setenv(MODEL_DIR_ENV, "mis-modelos")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert len(problems) == 1
    assert "fuera de .tepochcalli/" in problems[0].message
    assert problems[0].blocking is False

    # The WARNING does not invalidate: `rag_status` answers `valid: true` and publishes it
    # in `problems` anyway (spec §2026-12-07 Amendment).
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
    """An escaping `MODEL_DIR` ⇒ BLOCKING problem ⇒ `rag_status` publishes `valid: false`."""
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


# --- S1.2: `rag_status.config` publishes the resolved value -------------------------


def test_rag_status_config_publishes_the_resolved_model_dir() -> None:
    """`config.model_dir` is the short relative form of the resolved `models_dir`."""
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
    """S1 gap: an escaping `MODEL_DIR` ⇒ `VALIDATION_ERROR`, never `INTERNAL`.

    `load_config` raises `ModelDirError` (`ValueError`) at the config seam;
    `internal_guard` translates it to `errors.validation_error` before the generic
    `except Exception`, so the handler needs no `try` of its own.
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
    """Anchor in the vault's runtime, not in an inherited-from-above `.tepochcalli`."""
    assert (
        diagnostics.display_model_dir(
            Path("/x/.tepochcalli/vaults/v/.tepochcalli/models"),
            Path("/x/.tepochcalli/vaults/v"),
        )
        == ".tepochcalli/models"
    )


def test_display_model_dir_without_anchor_is_absolute() -> None:
    """Outside the runtime there is no anchor: published absolute, as it arrived."""
    assert (
        diagnostics.display_model_dir(Path("/vault/mis-modelos"), Path("/vault"))
        == "/vault/mis-modelos"
    )


async def _empty_meta() -> status_handler.IndexMeta:
    """Empty index: with no rows there is no mismatch evidence (literal example)."""
    return {"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0}


def _debug_messages(caplog: pytest.LogCaptureFixture) -> list[str]:
    """DEBUG messages emitted by `tepochcalli_flow.config`."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno == logging.DEBUG
    ]


def _warning_messages(caplog: pytest.LogCaptureFixture) -> list[str]:
    """WARNING-or-worse messages emitted by `tepochcalli_flow.config`."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == "tepochcalli_flow.config" and record.levelno >= logging.WARNING
    ]
