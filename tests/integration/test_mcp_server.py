"""T1 contract of the `tepochcalli-rag` MCP server: stdio, tools/list and placeholders.

Updated in T2: `search` is no longer a placeholder.

Fail-fast anchoring spike (tasks/plan.md §3, T1): validates against the REAL client SDK
(mcp==2.3.0) that the `python -m tepochcalli_mcp` process
1) starts over stdio and answers `initialize`,
2) declares exactly the 4 frozen-contract tools with their
input schemas,
3) emits ONLY JSON-RPC on stdout (never free text), and
4) answers each tool with the EXACT shape of tasks/plan.md §5.

**T2:** `search` stopped being a placeholder — it implements the real path and against
a vault WITHOUT an index answers `INDEX_EMPTY` (canonical, not empty); its success
shape lives in `tests/integration/test_mcp_search.py`. T3-T5 filled in the
other 3 tools. The complete D7.3 contract test lives since T8 in
`tests/e2e/test_mcp_contract.py`; this file keeps anchoring the skeleton
(stdio startup, `tools/list` and stdout exclusive to JSON-RPC).
"""

from __future__ import annotations

import asyncio
import json
import os
import subprocess
import sys
import threading
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from pathlib import Path

import pytest
import tepochcalli_mcp
from mcp import ClientSession
from model_cache import link_model_cache, offline_env, resolve_model_cache
from support.mcp_server import running_server
from tepochcalli_flow import citation

# The contract's 4 frozen tools (spec-mcp-server §API / plan §5), with
# the keys of their input schema and the required ones — the order of the
# properties is fixed by each tool's signature.
_EXPECTED_INPUT_KEYS: dict[str, list[str]] = {
    "search": ["query", "top_k", "path_filter"],
    "index_refresh": [],
    "add_source": ["uri", "subdir"],
    "rag_status": [],
    "convert_document": ["path", "output_path", "format"],
    "convert_base64": ["data", "output_path", "format", "filename"],
    "list_formats": [],
}
_EXPECTED_REQUIRED: dict[str, list[str]] = {
    "search": ["query"],
    "index_refresh": [],
    "add_source": ["uri"],
    "rag_status": [],
    "convert_document": ["path"],
    "convert_base64": ["data"],
    "list_formats": [],
}


def test_tepochcalli_mcp_imports_and_exposes_version() -> None:
    """`tepochcalli_mcp` imports and exposes a non-empty `__version__` (Phase 1 pattern)."""
    version = tepochcalli_mcp.__version__
    assert isinstance(version, str)
    assert version


def test_mcp_sdk_resolves_to_site_packages_without_shadowing() -> None:
    """`import mcp` resolves to the SDK, not to the project's `mcp/` directory (T1 AC).

    The editable install puts paths on `sys.path`; if any let the top-level
    `mcp` name resolve to the package container, the SDK would
    break silently. The AC demands checking the three imports.
    """
    import mcp
    import tepochcalli_flow  # noqa: F401  (third import of the anti-shadowing AC)

    mcp_file = str(mcp.__file__).replace("\\", "/")
    assert "site-packages/mcp/" in mcp_file, f"shadowing: mcp resolves to {mcp_file}"


@asynccontextmanager
async def _running_server(vault_root: Path | None = None) -> AsyncIterator[ClientSession]:
    """Start `python -m tepochcalli_mcp` over stdio and returns a client session.

    One-line adapter over `support.mcp_server.running_server` (R4/T8):
    this single variant mounts the env from `vault_root` (None ⇒ inherit the
    parent's), as always. `vault_root` sets `TEPOCHCALLI_VAULT_ROOT` in the
    child process: T2 uses it so `search` answers `INDEX_EMPTY` in a
    DETERMINISTIC way (a temporary vault with no `.tepochcalli/db/`), without depending on the
    repo's local index. Deliberately WITHOUT the `nonet` canary: nothing is indexed
    or searched here, the process is only started and shapes are read.
    """
    env = None if vault_root is None else {**os.environ, "TEPOCHCALLI_VAULT_ROOT": str(vault_root)}
    async with running_server(env) as session:
        yield session


def test_tools_list_returns_exactly_four_tools_with_expected_schemas() -> None:
    """`tools/list` returns exactly the 4 tools with their expected input schemas."""

    async def go() -> list[dict[str, object]]:
        async with _running_server() as session:
            tools = (await session.list_tools()).tools
            return [
                {
                    "name": t.name,
                    "required": t.input_schema.get("required", []),
                    "properties": list(t.input_schema.get("properties", {}).keys()),
                    "top_k_default": t.input_schema.get("properties", {})
                    .get("top_k", {})
                    .get("default"),
                    "path_filter_default": t.input_schema.get("properties", {})
                    .get("path_filter", {})
                    .get("default"),
                    "output_schema": t.output_schema,
                }
                for t in tools
            ]

    listed = asyncio.run(go())
    assert sorted(t["name"] for t in listed) == sorted(_EXPECTED_INPUT_KEYS)
    for tool in listed:
        name = str(tool["name"])
        assert tool["properties"] == _EXPECTED_INPUT_KEYS[name], name
        assert tool["required"] == _EXPECTED_REQUIRED[name], name
        # The contract fixes top_k=5 and path_filter=None by default (plan §5).
        if name == "search":
            assert tool["top_k_default"] == 5
            assert tool["path_filter_default"] is None
        # Handlers return explicit CallToolResult => no outputSchema
        # (mcp 2.3.0: `-> CallToolResult` is treated as unstructured output).
        assert tool["output_schema"] is None, name


def test_top_k_default_follows_the_environment_without_touching_the_schema() -> None:
    """`TEPOCHCALLI_TOP_K=7` ⇒ `search.top_k` with `default: 7`; signature and required intact.

    The default comes from `budget.TOP_K_DEFAULT` (derived from the environment at import):
    the tool's signature does not change, only its default value.
    """
    env = {**os.environ, "TEPOCHCALLI_TOP_K": "7"}

    async def go() -> dict[str, object]:
        async with running_server(env) as session:
            search = next(t for t in (await session.list_tools()).tools if t.name == "search")
            schema = search.input_schema
            properties = schema.get("properties", {})
            return {
                "default": properties["top_k"]["default"],
                "properties": list(properties),
                "required": schema.get("required", []),
            }

    listed = asyncio.run(go())

    assert listed == {
        "default": 7,
        "properties": ["query", "top_k", "path_filter"],
        "required": ["query"],
    }


def test_top_k_out_of_range_env_does_not_break_the_search_default(tmp_path: Path) -> None:
    """`TEPOCHCALLI_TOP_K=21` ⇒ default 5 on the wire: `search` with no `top_k` does not.

    mis-validate.

    Regression (gap #4): the schema's 21 default made `effective_top_k(21)` explode ⇒ EVERY
    argument-less `search` returned `VALIDATION_ERROR`. Empty vault with no model: the path ends at
    `INDEX_EMPTY` (or success), never at validation.
    """
    (tmp_path / "00-resources").mkdir()
    env = {**os.environ, "TEPOCHCALLI_TOP_K": "21", "TEPOCHCALLI_VAULT_ROOT": str(tmp_path)}

    async def go() -> tuple[object, str | None]:
        async with running_server(env) as session:
            tools = (await session.list_tools()).tools
            search_tool = next(t for t in tools if t.name == "search")
            default = search_tool.input_schema["properties"]["top_k"]["default"]
            result = await session.call_tool("search", {"query": "pregunta de prueba"})
            payload = json.loads(result.content[0].text)
            error = payload.get("error")
            return default, error.get("code") if isinstance(error, dict) else None

    default, code = asyncio.run(go())

    assert default == 5, f"the schema default was {default}, not 5"
    assert code != "VALIDATION_ERROR", f"argument-less search returned {code}"


def test_stdout_carries_only_jsonrpc_frames() -> None:
    """Each stdout line of the process parses as JSON-RPC (T1 AC: logs to stderr).

    Raw sequence over stdin (without the SDK client, which hides the
    transport): `initialize` + `notifications/initialized` + `tools/list`.
    **stdin stays OPEN until both answers are read** and only then
    closes so the server terminates: closing it immediately after writing
    races with flushing the second answer — the SDK's stdio transport
    cancels its `stdout_writer` when leaving the task group on receiving EOF
    (`mcp/server/stdio.py`) and the `tools/list` answer is lost. T2 probe:
    with atomic write+close the test flakes 1 in 3 runs; a
    real client keeps stdio open while awaiting answers. A 60 s watchdog
    kills the process so `readline` cannot hang.
    """
    requests = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "t1-spike", "version": "0"},
            },
        },
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
    ]
    proc = subprocess.Popen(
        [sys.executable, "-P", "-m", "tepochcalli_mcp"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    watchdog = threading.Timer(60.0, proc.kill)
    watchdog.start()
    frames: list[dict[str, object]] = []
    try:
        assert proc.stdin is not None and proc.stdout is not None
        proc.stdin.write("\n".join(json.dumps(r) for r in requests) + "\n")
        proc.stdin.flush()
        while len(frames) < 2:
            line = proc.stdout.readline()
            if not line:
                break
            if line.strip():
                frames.append(json.loads(line))
        proc.stdin.close()
        proc.wait(timeout=30)
    finally:
        watchdog.cancel()
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert proc.returncode == 0, proc.stderr.read() if proc.stderr else ""
    assert frames, "the server emitted nothing on stdout"
    for frame in frames:
        assert frame["jsonrpc"] == "2.0", frame
    ids = {frame.get("id") for frame in frames}
    assert {1, 2} <= ids, f"missing answers for initialize/tools/list: {ids}"


def test_each_tool_returns_placeholder_with_exact_contract_shape(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Each tool answers the EXACT shape of §5 (keys and order); two are already real.

    `search` (T2) and `index_refresh` (T3) are invoked against a real but
    empty temporary vault: `search` answers canonical `INDEX_EMPTY` (`is_error=true`,
    JSON in `content[0].text`) and `index_refresh` runs Phase 1's Δ cycle
    —with `00-resources/` present and the model cached (symlink + offline,
    fixture pattern)— and returns the honest report `(0,0,0)`. The refresh
    materializes the embedder BY CONSTRUCTION (schema dims, even with no
    files), so the test fixes the cache before starting the server.
    `search`'s SUCCESS shape is pinned by `test_mcp_search.py` over an indexed
    vault and the full journey's by `test_mcp_refresh.py`; `add_source`
    (real since T5) uses a `file:` INSIDE the temporary vault —its shape is
    also pinned by `test_mcp_add_source.py`— and `rag_status` (T4) the four
    blocks; no step of this test touches the network.
    """
    (tmp_path / citation.RESOURCES_DIR).mkdir()
    cache = resolve_model_cache()
    link_model_cache(tmp_path, cache)
    for key, value in offline_env(cache).items():
        monkeypatch.setenv(key, value)

    async def go() -> dict[str, list[str]]:
        payloads: dict[str, list[str]] = {}
        async with _running_server(tmp_path) as session:
            result = await session.call_tool("search", {"query": "pregunta de prueba"})
            assert result.is_error
            search = json.loads(result.content[0].text)
            assert search["error"]["code"] == "INDEX_EMPTY"
            payloads["search"] = list(search)

            result = await session.call_tool("index_refresh", {})
            assert not result.is_error, result.content[0].text
            refresh = json.loads(result.content[0].text)
            # Vault with no indexable files: the Δ cycle is honest — zero counts, no lock.
            assert (refresh["scanned"], refresh["indexed"], refresh["skipped"]) == (0, 0, 0)
            assert refresh["locked"] is False
            payloads["index_refresh"] = list(refresh)

            staging = tmp_path / "staging.md"
            staging.write_text(
                "# Staging T5\n\nFichero minimo para ejercitar add_source sin red.\n",
                encoding="utf-8",
            )
            result = await session.call_tool("add_source", {"uri": staging.as_uri()})
            assert not result.is_error, result.content[0].text
            add = json.loads(result.content[0].text)
            assert add["ok"] is True
            assert list(add["indexed"]) == ["scanned", "indexed", "skipped", "elapsed_ms"]
            payloads["add_source"] = list(add)

            result = await session.call_tool("rag_status", {})
            assert not result.is_error
            status = json.loads(result.content[0].text)
            # Exact order also inside each block (plan §5).
            assert list(status["embedder"]) == [
                "mode",
                "model",
                "dims",
                "provider",
                "trust_remote_code",  # C6: additive field, last of the block
            ]
            assert list(status["index"]) == [
                "rows",
                "model_matches_config",
                "last_refresh",
                "db_size_bytes",
                "last_refresh_roots",
                "available_roots",
                "configured_roots",
            ]
            assert list(status["config"]) == [
                "path",
                "model_dir",
                "valid",
                "problems",
                "unknown_env",
                "extraction",
            ]
            assert list(status["health"]) == ["state", "reason", "fix_hint"]
            payloads["rag_status"] = list(status)
        return payloads

    shapes = asyncio.run(go())
    # Exact key order per tool (tasks/plan.md §5 “Data contract”).
    assert shapes["search"] == ["error"]  # Real T2: INDEX_EMPTY over a vault with no index
    assert shapes["index_refresh"] == [
        "scanned",
        "indexed",
        "skipped",
        "elapsed_ms",
        "locked",
        "roots",
    ]
    assert shapes["add_source"] == ["ok", "written_to", "indexed"]
    assert shapes["rag_status"] == ["embedder", "index", "config", "health"]


def test_mcp_package_layout_matches_packaging_map() -> None:
    """The editable-installed package lives in `mcp/tepochcalli_mcp/` (§pyproject correction).

    `package-dir` maps `tepochcalli_mcp` -> `mcp/tepochcalli_mcp`
    verbatim (T1 spike, setuptools): the on-disk layout and the map must
    coincide for `uv sync` and the build to stay reproducible.
    """
    init = Path(tepochcalli_mcp.__file__)
    assert init.parent.name == "tepochcalli_mcp"
    assert init.parent.parent.name == "mcp"
