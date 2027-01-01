"""Translation `TEPOCHCALLI_ROOT` → `TEPOCHCALLI_VAULT_ROOT` in the composition root (T9).

The MCP contract (spec-mcp-server §Configuration loading) names the vault root
`TEPOCHCALLI_ROOT`: it is what `obsidian-workspace/opencode.json` injects
into `mcp.servers.tepochcalli-rag.environment`. Phase 1's flow resolves with
`TEPOCHCALLI_VAULT_ROOT`. **A single name for the vault:** the translation lives
in `tepochcalli_mcp/server.py` — the composition root, the only module knowing
both sides (ADR-005: the flow never sees `TEPOCHCALLI_ROOT`).

F-T7-2b lesson (T7): `monkeypatch.delenv(raising=False)` over an ABSENT key
does not register an undo on its stack — and the translation WRITES that key
during the test, which would survive teardown. Hence the `setenv` → `delenv`
dance: it leaves the key absent WITH the undo registered.
"""

from __future__ import annotations

import os
from pathlib import Path

import pytest
from tepochcalli_mcp import server


def test_contract_root_env_is_translated_to_the_flow_name(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With `TEPOCHCALLI_ROOT` set and `TEPOCHCALLI_VAULT_ROOT` absent ⇒ the root is the.

    contract's.
    """
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", "sentinel")  # registers undo (F-T7-2b)
    monkeypatch.delenv("TEPOCHCALLI_VAULT_ROOT")  # absent, but the undo stays anchored
    monkeypatch.setenv("TEPOCHCALLI_ROOT", str(tmp_path))

    assert server._vault_root() == tmp_path

    # The translation stays in the process env: the flow (e.g.
    # `refresh_blocking` → `resolve_vault_root`) sees the SAME vault without
    # ever knowing `TEPOCHCALLI_ROOT`.
    assert os.environ["TEPOCHCALLI_VAULT_ROOT"] == str(tmp_path)


def test_the_flow_root_env_wins_when_both_names_are_set(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """With both names set, the flow's wins (tests/`verify.py` already use it): not overwritten."""
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", str(tmp_path))
    monkeypatch.setenv("TEPOCHCALLI_ROOT", "/otra/raiz/que/no/debe/ganar")

    assert server._vault_root() == tmp_path
    assert os.environ["TEPOCHCALLI_VAULT_ROOT"] == str(tmp_path)


def test_the_returned_root_is_resolved_even_when_the_env_is_relative(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Phase 2 review (axis 7): env RELATIVE to the cwd ⇒ returned ABSOLUTE root (`.resolve()`).

    The harness may launch the stdio server from any cwd with a root
    like `.` (it is `opencode.json`'s literal); paths/walks/written_to cannot
    depend on the launch directory.
    """
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("TEPOCHCALLI_VAULT_ROOT", "recursos-relativos")

    root = server._vault_root()

    assert root.is_absolute()
    assert root == (tmp_path / "recursos-relativos").resolve()
