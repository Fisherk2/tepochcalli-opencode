"""Phase 6.15 gap 2: additive `health.cause` over the real MCP stdio wire.

The real `python -m tepochcalli_mcp` process starts with a CPU-only `torch` stub
on `PYTHONPATH` and `device="cuda"` in the vault TOML. `index_refresh` is refused
by the device guard and records the cause parent-side; `rag_status` in the SAME
process exposes `health.cause = "device_unavailable"` with the exact 4-block shape
and ADR-030 token ceiling. Zero network (nonet canary) and zero model download.
"""

from __future__ import annotations

import asyncio
import json
import os
from pathlib import Path

from mcp.types import CallToolResult
from model_cache import SAMPLE_MODEL, SAMPLE_REVISION
from support.mcp_server import (
    RAG_STATUS_BLOCKS,
    RAG_STATUS_INNER_KEYS,
    running_server,
    server_env,
    wire_payload,
)
from tepochcalli_mcp import budget, errors

_FAKE_TORCH = """from types import SimpleNamespace

cuda = SimpleNamespace(
    is_available=lambda: False,
    get_arch_list=lambda: [],
    get_device_capability=lambda _i: (6, 1),
    current_device=lambda: 0,
)
version = SimpleNamespace(hip=None)
"""


def test_device_refusal_publishes_additive_health_cause_on_the_stdio_wire(
    tmp_path: Path,
) -> None:
    """Gap 2: `index_refresh` device refusal ⇒ `rag_status.health.cause` on the wire."""
    # Arrange: local+cuda config with a CPU-only torch stub, no index, no model cache.
    (tmp_path / "00-resources").mkdir(parents=True, exist_ok=True)
    (tmp_path / ".tepochcalli").mkdir(parents=True, exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SAMPLE_REVISION}"\ndevice = "cuda"\n',
        encoding="utf-8",
    )
    fake_torch = tmp_path / "fake-torch"
    fake_torch.mkdir()
    (fake_torch / "torch.py").write_text(_FAKE_TORCH, encoding="utf-8")
    env = server_env(tmp_path)
    env["PYTHONPATH"] = f"{env.get('PYTHONPATH', '')}{os.pathsep}{fake_torch}"

    async def journey() -> tuple[
        CallToolResult, dict[str, object], CallToolResult, dict[str, object]
    ]:
        async with running_server(env) as session:
            refresh_result = await session.call_tool("index_refresh", {})
            refresh = wire_payload(refresh_result)
            status_result = await session.call_tool("rag_status", {})
            status = wire_payload(status_result)
            return refresh_result, refresh, status_result, status

    # Act
    refresh_result, refresh, status_result, status = asyncio.run(journey())

    # Assert
    assert refresh_result.is_error
    error = refresh["error"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["details"]["cause"] == "device_unavailable"  # type: ignore[index]

    assert not status_result.is_error
    assert list(status) == RAG_STATUS_BLOCKS
    for block in ("embedder", "index", "config"):
        assert list(status[block]) == RAG_STATUS_INNER_KEYS[block], block
    health = status["health"]
    assert list(health) == ["state", "reason", "fix_hint", "cause"]
    assert health["state"] == "degraded"
    assert health["reason"] == "E_INSUFFICIENT_VRAM"
    assert health["cause"] == "device_unavailable"
    assert health["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM_SHORT
    assert (
        budget.estimate_tokens(json.dumps(status, ensure_ascii=False))
        < budget.RAG_STATUS_TOKEN_CEILING
    )
