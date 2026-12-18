"""Configuration diagnostics: problems visible on the first call.

Contract: `config_problems` collects ALL bad roots (no fail-fast), the
contractual root and an invalid `TEPOCHCALLI_TOP_K`; `unknown_env` hunts names
that look like ours. Both cap at 3 elements with `… and N more`.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from tepochcalli_flow.config import Config
from tepochcalli_mcp import diagnostics


def _config(*roots: str) -> Config:
    """Minimal config with the given roots (`models_dir` does not participate)."""
    return Config(models_dir=Path("/vault/.tepochcalli/models"), indexer_roots=roots)


@pytest.fixture(autouse=True)
def _clean_env(monkeypatch: pytest.MonkeyPatch) -> None:
    """Isolates diagnostics from the test process's variables."""
    monkeypatch.delenv("TEPOCHCALLI_ROOT", raising=False)
    monkeypatch.delenv("TEPOCHCALLI_TOP_K", raising=False)


def _messages(problems: tuple[diagnostics.Problem, ...]) -> tuple[str, ...]:
    """Text of each `Problem`, to compare against the expected messages."""
    return tuple(problem.message for problem in problems)


def test_missing_root_suggests_the_closest_existing_dir(tmp_path: Path) -> None:
    """Nonexistent root with a typo: the message proposes the vault's real name (D64)."""
    (tmp_path / "documentos").mkdir()

    problems = diagnostics.config_problems(_config("Documentos"), tmp_path)

    assert _messages(problems) == (
        "INDEXER_DIR: 'Documentos' does not exist (did you mean 'documentos'?)",
    )


def test_root_outside_the_vault_is_named_as_such(tmp_path: Path) -> None:
    """A root escaping the vault ⇒ B′ boundary message (with no suggestion)."""
    problems = diagnostics.config_problems(_config("/etc"), tmp_path)

    assert _messages(problems) == ("INDEXER_DIR: outside the vault: '/etc'",)


def test_root_that_is_a_file_is_valid(tmp_path: Path) -> None:
    """D46: a root can be a loose file — it is not a problem."""
    (tmp_path / "nota.md").write_text("# nota\n", encoding="utf-8")

    assert diagnostics.config_problems(_config("nota.md"), tmp_path) == ()


def test_every_bad_root_is_reported_and_capped_at_three(tmp_path: Path) -> None:
    """Four bad roots ⇒ the first two + counter (cap 3, no new keys)."""
    problems = diagnostics.config_problems(_config("a", "b", "c", "d"), tmp_path)

    messages = _messages(problems)
    assert len(messages) == 3
    assert messages[0] == "INDEXER_DIR: 'a' does not exist"
    assert messages[1] == "INDEXER_DIR: 'b' does not exist"
    assert messages[2] == "… and 2 more"
    assert problems[2].blocking is True


def test_missing_contract_root_is_reported(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """`TEPOCHCALLI_ROOT` pointing at something nonexistent ⇒ named problem."""
    (tmp_path / "00-resources").mkdir()
    monkeypatch.setenv("TEPOCHCALLI_ROOT", "no-existe-xyz")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert _messages(problems) == (
        "TEPOCHCALLI_ROOT: 'no-existe-xyz' does not exist or is not a directory",
    )


def test_contract_root_that_is_a_file_is_reported(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`TEPOCHCALLI_ROOT` that exists but is not a directory ⇒ problem."""
    (tmp_path / "00-resources").mkdir()
    file_root = tmp_path / "vault.md"
    file_root.write_text("no soy un directorio\n", encoding="utf-8")
    monkeypatch.setenv("TEPOCHCALLI_ROOT", str(file_root))

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert _messages(problems) == (
        f"TEPOCHCALLI_ROOT: {str(file_root)!r} does not exist or is not a directory",
    )


@pytest.mark.parametrize("raw", ["cinco", "0", "-3", ""])
def test_invalid_top_k_is_reported(
    raw: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Non-integer or ≤0 `TEPOCHCALLI_TOP_K` ⇒ message with the used default (5)."""
    (tmp_path / "00-resources").mkdir()
    monkeypatch.setenv("TEPOCHCALLI_TOP_K", raw)

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert _messages(problems) == (f"TEPOCHCALLI_TOP_K: {raw!r} outside [1,20] (5 is used)",)


def test_valid_top_k_is_not_reported(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """A valid `TEPOCHCALLI_TOP_K` generates no problem."""
    (tmp_path / "00-resources").mkdir()
    monkeypatch.setenv("TEPOCHCALLI_TOP_K", "8")

    assert diagnostics.config_problems(_config(), tmp_path) == ()


def test_top_k_above_the_contract_range_is_reported(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """`TEPOCHCALLI_TOP_K=21` (integer, but outside [1,20]) ⇒ visible problem.

    Regression (gap #4): without this entry the user saw their search broken
    (default 21 ⇒ `VALIDATION_ERROR`) with no hint at all in
    `rag_status.config.problems`.
    """
    (tmp_path / "00-resources").mkdir()
    monkeypatch.setenv("TEPOCHCALLI_TOP_K", "21")

    problems = diagnostics.config_problems(_config(), tmp_path)

    assert _messages(problems) == ("TEPOCHCALLI_TOP_K: '21' outside [1,20] (5 is used)",)


def test_unknown_env_catches_lookalikes_and_spares_known_names() -> None:
    """Hunts namespace typos; does not touch PATH/HOME nor the contract variables."""
    environ = {
        "INDEXER_DRI": "00-resources",
        "TEPOCHALLI_ROOT": "/vault",
        "TEPOCHALLI_TOPX": "5",
        "PATH": "/usr/bin",
        "HOME": "/home/u",
        "TEPOCHCALLI_EMBED_API_KEY": "k",
        "TEPOCHCALLI_VAULT_ROOT": "/vault",
        "TEPOCHCALLI_ROOT": "/vault",
        "INDEXER_DIR": "00-resources",
        "TEPOCHCALLI_TOP_K": "5",
    }

    assert diagnostics.unknown_env(environ) == (
        "INDEXER_DRI",
        "TEPOCHALLI_ROOT",
        "TEPOCHALLI_TOPX",
    )


def test_unknown_env_is_ordered_and_capped_at_three() -> None:
    """Alphabetical order and cap 3 with a counter (`my_indexer_dir` enters via INDEXER)."""
    environ = {
        "TEPOCHALLI_Z": "1",
        "TEPOCHALLI_A": "1",
        "INDEXER_X": "1",
        "my_indexer_dir": "1",
    }

    assert diagnostics.unknown_env(environ) == ("INDEXER_X", "TEPOCHALLI_A", "… and 2 more")
