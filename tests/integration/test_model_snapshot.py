"""T6/D59: missing snapshot ⇒ `E_MODEL_INVALID` and ZERO network (pure read path).

Sources of truth: tasks/todo.md → T6 AC (d) — the read path NEVER materializes
nor downloads; if `<models>/<slug>@<sha>/` does not exist it answers `E_MODEL_INVALID`
with the `tepochcalli config embedder` guide.

The MCP child runs under two independent locks: `HF_HUB_OFFLINE=1` with an
EMPTY HF cache (no model to load without downloading) and its own `sitecustomize`
that RECORDS and blocks any IPv4/IPv6 `connect`. So the test
distinguishes “correct error with no network” from “error from trying the network”: the
canary log must stay absent.

The index is created by hand (a `chunks` table with `model`): the model gate
passes and the flow reaches the query cut, which is where it must fail with no network.
"""

from __future__ import annotations

import asyncio
import os
from pathlib import Path

from model_cache import SAMPLE_MODEL, SAMPLE_REVISION
from support.mcp_server import running_server, wire_payload
from tepochcalli_flow.config import CONFIG_RELPATH, model_slug
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME

_CANARY = """
import os
import pathlib
import socket

_real_connect = socket.socket.connect


def _guard(self, address, *args, **kwargs):
    pathlib.Path(os.environ["NONET_LOG"]).write_text(f"connect {address!r}", encoding="utf-8")
    raise OSError(f"canario nonet: salida de red prohibida hacia {address!r}")


socket.socket.connect = _guard
"""


def test_missing_local_snapshot_returns_e_model_invalid_with_zero_network(
    tmp_path: Path,
) -> None:
    """No snapshot: `E_MODEL_INVALID`, reconfiguration guide and no directory created."""
    vault = tmp_path / "vault"
    (vault / ".tepochcalli" / "db").mkdir(parents=True)
    _write_local_config(vault)  # no default: the read path declares its model
    _create_model_only_table(vault)
    stable = vault / ".tepochcalli" / "models" / f"{model_slug(SAMPLE_MODEL)}@{SAMPLE_REVISION}"
    assert not stable.exists()

    canary_dir = tmp_path / "canary"
    canary_dir.mkdir()
    (canary_dir / "sitecustomize.py").write_text(_CANARY, encoding="utf-8")
    nonet_log = tmp_path / "nonet.log"
    empty_hf = tmp_path / "empty-hf"
    env = {
        **os.environ,
        "TEPOCHCALLI_VAULT_ROOT": str(vault),
        "HF_HOME": str(empty_hf),
        "SENTENCE_TRANSFORMERS_HOME": str(empty_hf),
        "HF_HUB_OFFLINE": "1",
        "PYTHONPATH": str(canary_dir),
        "NONET_LOG": str(nonet_log),
    }
    env.pop("COCOINDEX_DB", None)

    async def _search() -> dict[str, object]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": "citas con offsets"})
            return wire_payload(result)

    payload = asyncio.run(_search())

    error = payload["error"]
    assert error["code"] == "E_MODEL_INVALID", error  # type: ignore[index]
    assert "config embedder" in error["fix_hint"]  # type: ignore[index]
    assert not stable.exists(), "the read path neither materializes nor downloads (D59)"
    assert not nonet_log.exists(), (
        "the read path must not attempt the network (not even for the snapshot)"
    )


def _write_local_config(vault: Path) -> None:
    """Declare the sample model: with no default, the scenario chooses it explicitly."""
    config_path = vault / CONFIG_RELPATH
    config_path.parent.mkdir(parents=True, exist_ok=True)
    config_path.write_text(
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SAMPLE_REVISION}"\n',
        encoding="utf-8",
    )


def _create_model_only_table(vault: Path) -> None:
    """Create `chunks` with the `model` column (enough for `search`'s model gate)."""
    import lancedb

    async def _create() -> None:
        connection = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            await connection.create_table(TABLE_NAME, data=[{"model": SAMPLE_MODEL}])
        finally:
            connection.close()

    asyncio.run(_create())
