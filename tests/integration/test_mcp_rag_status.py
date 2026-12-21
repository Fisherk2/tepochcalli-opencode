"""T4: `rag_status` end-to-end — real healthy state, malformed toml and <250 tokens (plan §6).

Sources of truth: tasks/todo.md T4 (3 states + tokens assert <250 since
[ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md), Accepted 2026-12-17;
the <220 of [ADR-025](../../../../docs/adr/deprecated/adr-025-techo-rag-status-220.md)
is superseded);
specs/spec-mcp-server.md §Tool `rag_status` (literal shape) + §Budget;
the T4-T10 drip rule: **zero time-dependent assertions**.

Test decisions, documented:

* **Server as a SUBPROCESS over stdio** with its own `TEPOCHCALLI_VAULT_ROOT`
(same pattern as `test_mcp_server`/`test_mcp_refresh`): cocoindex's global
environment admits no two vaults in the parent process, and the tool is
exercised as the harness sees it.
* **Zero-network canary** = `tests/support/nonet/sitecustomize.py` via
`PYTHONPATH` in the child + `HF_HUB_OFFLINE=1` when there is a model: `rag_status`
does NOT even load the embedder (it is the cheap tool), and the healthy state's
`index_refresh` runs offline after the warm-up (the fixture's single download window,
house pattern).
* **Each test uses ITS vault** — independent of each other and of run
order: the healthy state's `valid: true` (ABSENT toml) cannot contaminate
the malformed one's `valid: false`.
* The `none` and `different model` states are NOT reachable through the real
server (the loader admits no `none` — D15/T6; the real vault is indexed with
the config model): they live in the unit
`tests/unit/test_mcp_rag_status_handler.py` with seams, as the AC asks.
"""

from __future__ import annotations

import asyncio
import json
from pathlib import Path

import pytest
from mcp import ClientSession
from model_cache import SAMPLE_MODEL, SAMPLE_REVISION
from support.mcp_server import (
    RAG_STATUS_INNER_KEYS,
    running_server,
    server_env,
    warm_model,
)
from tepochcalli_flow import citation
from tepochcalli_mcp import budget, errors

TOML_RELPATH = ".tepochcalli/tepochcalli.toml"
"""Literal of `config.path` (spec §rag_status) — relative, with `/` on every OS."""

ALPHA = (
    "# Alpha — nota para el estado sano\n\n"
    "Dos párrafos de prosa para que el ciclo delta del hijo tenga chunks que\n"
    "indexar antes de pedir el diagnóstico del RAG.\n\n"
    "## Detalle\n\n"
    "Segundo párrafo con métricas, cohorte y seguimiento de referencia.\n"
)
BETA = (
    "# Beta — segunda nota\n\n"
    "Fichero estable del vault T4: completa el índice mínimo del estado sano.\n"
)


async def _call(session: ClientSession, tool: str, arguments: dict[str, object]) -> dict:
    """Tool call over stdio: parsed JSON payload, with `is_error` as a precondition."""
    result = await session.call_tool(tool, arguments)
    assert not result.is_error, f"{tool} failed: {result.content[0].text}"
    return json.loads(result.content[0].text)


def _assert_tokens_under_ceiling(payload: dict) -> None:
    """D7.3: the tool is cheap by design — §Budget ceiling (`RAG_STATUS_TOKEN_CEILING`).

    Previous alias: `_assert_tokens_under_200` (200 ceiling until ADR-025, Accepted 2026-12-08).
    """
    cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
    assert cost < budget.RAG_STATUS_TOKEN_CEILING, cost


def _write_local_config(vault: Path) -> None:
    """Declare the sample model: with no default, the healthy scenario chooses it."""
    path = vault / TOML_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SAMPLE_REVISION}"\n',
        encoding="utf-8",
    )


# --- state 1: healthy (real vault indexed by the tool itself) ---------------------------


def test_sane_install_reports_the_full_block_contract(
    tmp_path_factory: pytest.TempPathFactory,
) -> None:
    """Real vault (2 md) → the tool's `index_refresh` → healthy `rag_status`, <250 tokens.

    (ADR-030).
    """
    vault = tmp_path_factory.mktemp("vault-t4-ok")
    resources = vault / citation.RESOURCES_DIR
    resources.mkdir(parents=True)
    (resources / "alpha.md").write_text(ALPHA, encoding="utf-8")
    (resources / "beta.md").write_text(BETA, encoding="utf-8")

    models_link = warm_model(vault)

    env = server_env(vault, models_link)

    async def go() -> dict:
        async with running_server(env) as session:
            refresh = await _call(session, "index_refresh", {})
            assert refresh["indexed"] >= 1, "the healthy state needs a REAL index"
            return await _call(session, "rag_status", {})

    payload = asyncio.run(go())

    assert list(payload) == ["embedder", "index", "config", "health"]
    for block, keys in RAG_STATUS_INNER_KEYS.items():
        assert list(payload[block]) == keys, block

    embedder_block = payload["embedder"]
    assert embedder_block == {
        "mode": "local",
        "model": SAMPLE_MODEL,
        "dims": None,  # no default, the tool invents no dims
        "provider": None,
        "trust_remote_code": False,  # additive record, does not authorize remote code
    }
    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}

    index_block = payload["index"]
    assert index_block["rows"] >= 1
    assert index_block["model_matches_config"] is True
    last_refresh = index_block["last_refresh"]
    assert isinstance(last_refresh, str) and last_refresh, "derived from the real indexed_at"
    assert index_block["db_size_bytes"] > 0, "the .tepochcalli/db/ walk finds the DB"
    assert index_block["last_refresh_roots"] == ["00-resources"], (
        "the tool's refresh recorded its session root (D42)"
    )
    assert index_block["available_roots"] == ["00-resources"], (
        "first indexable level of the vault (D67); dot ones stay out"
    )
    assert index_block["configured_roots"] == ["00-resources"], (
        "INDEXER_DIR roots (additive beta.15 field)"
    )

    config_block = payload["config"]
    assert config_block["path"] == TOML_RELPATH, "relative and with / on every OS (literal spec)"
    assert config_block["valid"] is True, "fixture toml well parsed (T4 decision)"
    assert config_block["problems"] == [], "vault with 00-resources: no environment problems"
    assert config_block["unknown_env"] == []

    _assert_tokens_under_ceiling(payload)


# --- state 2: malformed toml (informative, does not degrade health) ----------------------


def test_malformed_toml_reports_valid_false_without_degrading_health(tmp_path: Path) -> None:
    """`valid: false` ONLY requires a present-and-broken toml; health stays `ok` (T4 decision).

    Own vault WITHOUT index or model: `rag_status` loads no embedder and
    writes nothing — the cheapest call of the contract, with the `nonet` canary.
    """
    toml_path = tmp_path / TOML_RELPATH
    toml_path.parent.mkdir(parents=True)
    toml_path.write_text("[embedding\nmodel = 'roto", encoding="utf-8")  # malformed TOML
    (tmp_path / citation.RESOURCES_DIR).mkdir()  # default root present: no problems
    env = server_env(tmp_path)

    try:

        async def go() -> dict:
            async with running_server(env) as session:
                return await _call(session, "rag_status", {})

        payload = asyncio.run(go())
    finally:
        toml_path.unlink(missing_ok=True)

    assert payload["config"] == {
        "path": TOML_RELPATH,
        "model_dir": ".tepochcalli/models",
        "valid": False,
        "problems": [],
        "unknown_env": [],
        "extraction": {
            "max_file_bytes": 104_857_600,
            "max_total_chars": 20_000_000,
            "max_output_chars": 10_000_000,
        },
    }
    assert payload["embedder"]["mode"] == "none", "no default model: broken toml degrades"
    assert payload["health"] == {
        "state": "degraded",
        "reason": "E_NO_EMBEDDER",
        "fix_hint": errors.FIX_NO_EMBEDDER,
    }, "E_NO_EMBEDDER does cover the missing embedder; valid stays informative"
    assert payload["index"] == {
        "rows": 0,
        "model_matches_config": True,
        "last_refresh": None,
        "db_size_bytes": 0,
        "last_refresh_roots": [],
        "available_roots": ["00-resources"],
        "configured_roots": ["00-resources"],
    }
    _assert_tokens_under_ceiling(payload)


# --- state 3: mistyped `INDEXER_DIR` (diagnostics on the 1st call) ---------------


def test_bad_indexer_dir_is_visible_in_rag_status_and_still_validation_error(
    tmp_path: Path,
) -> None:
    """Mistyped root ⇒ `config.valid: false` + `problems`; `index_refresh` gives `VALIDATION_ERROR`.

    Before, the failure only appeared when indexing and `rag_status` said `valid: true`;
    now it is visible on the first call WITHOUT indexing anything, and `health` stays
    `ok` (an existing index would keep serving: no new `E_*`, D39).
    """
    (tmp_path / citation.RESOURCES_DIR).mkdir()
    _write_local_config(tmp_path)  # no default: the scenario declares its model
    env = {**server_env(tmp_path), "INDEXER_DIR": "no-existe"}

    async def go() -> tuple[dict, object]:
        async with running_server(env) as session:
            status = await _call(session, "rag_status", {})
            result = await session.call_tool("index_refresh", {})
            return status, result

    status, result = asyncio.run(go())

    config_block = status["config"]
    assert config_block["valid"] is False
    problems = config_block["problems"]
    assert isinstance(problems, list) and problems
    assert str(problems[0]).startswith("INDEXER_DIR: 'no-existe'")
    assert status["health"] == {"state": "ok", "reason": None, "fix_hint": None}

    assert result.is_error  # type: ignore[attr-defined]
    error = json.loads(result.content[0].text)["error"]  # type: ignore[attr-defined]
    assert error["code"] == "VALIDATION_ERROR", "never INTERNAL: the edge judges the root"
    _assert_tokens_under_ceiling(status)


def test_lookalike_indexer_env_is_listed_in_unknown_env(tmp_path: Path) -> None:
    """`INDEXER_DRI` (typo of `INDEXER_DIR`) ⇒ `config.unknown_env` lists it on the wire.

    POSITIVE branch of `diagnostics.unknown_env` with a real server: nobody reads the typo,
    but diagnostics hunts it on the first call
    (spec-mcp-server §rag_status). `health` stays `ok` — an unknown
    name is informative, it degrades nothing (D39).
    """
    (tmp_path / citation.RESOURCES_DIR).mkdir()
    _write_local_config(tmp_path)  # no default: the scenario declares its model
    env = {**server_env(tmp_path), "INDEXER_DRI": "00-resources"}

    async def go() -> dict:
        async with running_server(env) as session:
            return await _call(session, "rag_status", {})

    payload = asyncio.run(go())

    assert payload["config"]["unknown_env"] == ["INDEXER_DRI"]
    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}
    _assert_tokens_under_ceiling(payload)
