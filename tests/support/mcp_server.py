"""Shared helpers of the `tepochcalli-rag` MCP server tests (R4 extraction of T8).

This module is the single home of the helpers that were duplicated with
different signatures in sub-phases B/C (risk R4 of CP-B):

* `running_server` (stdio + `initialize`) — `test_mcp_server` (`vault_root`
variant) and `test_mcp_{refresh,rag_status,add_source}` (`env` variant).
* `server_env` — 3 signatures: optional `model_cache` (T3/T4) vs required with
`allow_loopback` (T5).
* `WARM_SCRIPT` + warm-up — identical in T3, T4 and T5.
* subprocess indexing (`UPDATE_SCRIPT` + canonical env) —
`test_mcp_search._build_vault` (T2) and `test_mcp_budget_adversarial` (T7).

**Signature reconciliation WITHOUT changing behaviour**: `server_env` accepts
optional `model_cache` (the T3/T4 calls without cache still get no model env)
and the `allow_loopback` keyword (T5 removes the `nonet` canary only for its
local HTTP server); `running_server` receives the full `env` (the fourth
variant of `test_mcp_server` keeps mounting its own with `vault_root` as
adapter). On extraction, **no assertion changed behaviour**: the
modules kept their tests identical and the suite stayed green.

The **wire** invariant (`wire_payload`) and the shape constants the T8 e2e tests pin from the spec
also live here — never from the
implementation: if the contract changes in code, the test fails and forces a
decision, instead of following the package's literal.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import TextIO

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.types import CallToolResult
from model_cache import (
    SAMPLE_MODEL,
    SAMPLE_REVISION,
    link_model_cache,
    offline_env,
    resolve_model_cache,
)
from tepochcalli_flow import app as flow_app
from tepochcalli_flow.layout import DB_RELPATH

NONET_DIR = Path(__file__).parent / "nonet"
"""Zero-network canary (`sitecustomize.py`) — goes to the children's `PYTHONPATH`."""

WARM_SCRIPT = (
    "from sentence_transformers import SentenceTransformer\n"
    f"SentenceTransformer({SAMPLE_MODEL!r}, device='cpu', revision={SAMPLE_REVISION!r})\n"
    "print('warm ok')\n"
)
"""Warms the model cache ONCE (cold: the only allowed download)."""

UPDATE_SCRIPT = "from tepochcalli_flow.app import app; app.update_blocking()"
"""Indexes `00-resources/` of the vault at `TEPOCHCALLI_VAULT_ROOT` — the SAME one as T2/T7."""

REFRESH_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms", "locked", "roots"]
"""Exact order of `asdict(RefreshReport)` — plan §5 “Data contract”."""

SEARCH_TOP_LEVEL_FIELDS = ["query", "took_ms", "truncated", "results"]
"""Exact order of the `search` payload — plan §5."""

SEARCH_RESULT_FIELDS = [
    "text",
    "source_path",
    "heading",
    "char_start",
    "char_end",
    "score",
    "offsets_ref",
]
"""The 7 fields frozen per `search` result — plan §5 (Hyrum/ADR-005)."""

ADD_SOURCE_FIELDS = ["ok", "written_to", "indexed"]
"""Exact order of the `add_source` payload — plan §5."""

ADD_SOURCE_INDEXED_FIELDS = ["scanned", "indexed", "skipped", "elapsed_ms"]
"""The 4 fields of the `indexed` sub-object — WITHOUT `locked` (frozen plan §5)."""

RAG_STATUS_BLOCKS = ["embedder", "index", "config", "health"]
"""The 4 exact blocks of `rag_status` — D7.3/ADR-007."""

RAG_STATUS_INNER_KEYS = {
    "embedder": ["mode", "model", "dims", "provider", "trust_remote_code"],
    "index": [
        "rows",
        "model_matches_config",
        "last_refresh",
        "db_size_bytes",
        "last_refresh_roots",
        "available_roots",
        "configured_roots",
    ],
    "config": ["path", "model_dir", "valid", "problems", "unknown_env", "extraction"],
    "health": ["state", "reason", "fix_hint"],
}
"""Exact order INSIDE each `rag_status` block — literal spec §rag_status."""


def server_env(
    vault: Path,
    model_cache: Path | None = None,
    *,
    allow_loopback: bool = False,
) -> dict[str, str]:
    """Full env of the child: own vault + `nonet` canary + offline model if a cache is passed.

    * `vault` → `TEPOCHCALLI_VAULT_ROOT` (the child does NOT see the repo index).
    * `model_cache` → `HF_HOME`/`SENTENCE_TRANSFORMERS_HOME` + `HF_HUB_OFFLINE=1`
    (the previous warm/index run already left the weights cached); WITHOUT a cache the model
    env is not set — used by T4 (malformed toml), T6 (litellm with no
    key) and T8 (validation/mismatch: scenarios that never load a model).
    * `allow_loopback=False` injects `tests/support/nonet` via `PYTHONPATH`:
    any AF_INET `connect` raises `OSError` in the child (M3(b) canary).
    T5 removes it ONLY for its local HTTP test server.
    """
    pythonpath: list[str] = []
    if not allow_loopback:
        pythonpath.append(str(NONET_DIR))
    if existing := os.environ.get("PYTHONPATH"):
        pythonpath.append(existing)
    env = {
        **os.environ,
        flow_app.VAULT_ROOT_ENV: str(vault),
    }
    if pythonpath:
        env["PYTHONPATH"] = os.pathsep.join(pythonpath)
    if model_cache is not None:
        env["HF_HOME"] = str(model_cache)
        env["SENTENCE_TRANSFORMERS_HOME"] = str(model_cache)
        env["HF_HUB_OFFLINE"] = (
            "1"  # the warm/index run already left it cached: after this, zero downloads
        )
    return env


@asynccontextmanager
async def running_server(
    env: dict[str, str] | None = None, *, errlog: TextIO = sys.stderr
) -> AsyncIterator[ClientSession]:
    """Start `python -m tepochcalli_mcp` over stdio and returns the client session.

    `env=None` inherits the parent's environment (the `vault_root=None` variant of
    `test_mcp_server`); with a full env the child runs isolated with its vault.
    `errlog` receives the child's stderr (a file with `fileno()`, not
    `StringIO`): the refresh progress trace is read from there, never from
    stdout (the JSON-RPC channel).
    """
    params = StdioServerParameters(
        command=sys.executable, args=["-P", "-m", "tepochcalli_mcp"], env=env
    )
    async with stdio_client(params, errlog=errlog) as (read, write):
        async with ClientSession(read, write) as session:
            await session.initialize()
            yield session


def warm_model(vault: Path) -> Path:
    """Warms the model cache ONCE and returns the vault's `models` symlink.

    Cold, this is the ONLY window with network allowed (subprocess without
    canary); after it, `server_env(vault, link)` sets `HF_HUB_OFFLINE=1` and
    the children run without downloading anything.
    """
    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)
    proc = subprocess.run(
        [sys.executable, "-c", WARM_SCRIPT],
        env={
            **os.environ,
            "HF_HOME": str(models_link),
            "SENTENCE_TRANSFORMERS_HOME": str(models_link),
            **offline_env(cache),
        },
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, f"model warm-up failed:\n{proc.stderr}"
    return models_link


def index_vault(vault: Path) -> Path:
    """Indexes `vault` in a SUBPROCESS (canonical T2/T7 env) and returns its `models` symlink.

    cocoindex's global environment does not admit two vaults in the same
    process (Phase 1 T9 probe), so ALL indexing runs here, in a child:
    same env as `test_mcp_search._build_vault` and
    `test_mcp_budget_adversarial._build_adversarial_vault` before the
    R4 extraction — including the inherited `COCOINDEX_DB`, which is removed so
    the child does not reuse the parent's DB.
    """
    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)
    env = {
        **os.environ,
        flow_app.VAULT_ROOT_ENV: str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", UPDATE_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, f"subprocess indexing failed:\n{proc.stdout}\n{proc.stderr}"
    assert (vault / DB_RELPATH).exists(), "the update did not materialize LanceDB in the vault"
    return models_link


def wire_payload(result: CallToolResult) -> dict[str, object]:
    """Extract the JSON payload of a `CallToolResult` and asserts the wire invariants.

    * a SINGLE `TextContent` in `content`;
    * `content[0].text` **parseable JSON** — never free text
    (spec-mcp-server §Error handling: `json.loads` raises on prose);
    * `structured_content is None` — **shape coherence** (finding H6
    of the T1 spike, verified in the v2 SDK source): the handlers are
    annotated `-> CallToolResult`, the SDK treats that as *unstructured* output,
    nulls the `outputSchema` and leaves `structured_content = None` **also on
    success**. It is asserted explicitly (not just assumed) so that nobody
    chases a structured JSON the SDK will not give: the plan §5 contract
    lives ONLY in `content[0].text`.
    """
    assert result.structured_content is None, (
        "H6: handlers `-> CallToolResult` ⇒ unstructured output "
        f"⇒ structured_content must be None, not {result.structured_content!r}"
    )
    assert len(result.content) == 1, f"contract delivers ONE TextContent, not {len(result.content)}"
    assert result.content[0].type == "text", result.content[0].type
    payload = json.loads(result.content[0].text)  # parseable JSON: the failure if it is free text
    assert isinstance(payload, dict), f"the payload is a JSON object, not {type(payload).__name__}"
    return payload
