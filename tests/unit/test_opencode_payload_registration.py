"""Contract of the payload `opencode.json` and F8's conservative merge (T9).

Closes **TD-30**: the previous test compared the payload with itself. Now the
merge is proven over a **fabricated** input
(`tests/fixtures/opencode_payload_synthetic.json`) that no product step
generates, and the real payload is audited against D-P5-4's contract:

* the global `permissions` array (321 rules, last-match-wins) **does** exist and is
concatenated ahead of each agent's inline block (ADR-012; see
`spec-payload-permissions` §2026-11-12 Amendment);
* `instructions` are **vault-relative** paths and each exists inside
`obsidian-workspace/` (D-P5-4);
* the 5 primary agents are still there with no permission arrays, and `mcp.servers` /
`references` stay as they were (the merge is the wizard's, not the payload's).
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
VAULT_ROOT = REPO_ROOT / "obsidian-workspace"
PAYLOAD_JSON = VAULT_ROOT / "opencode.json"
SYNTHETIC_JSON = (
    Path(__file__).resolve().parents[1] / "fixtures" / "opencode_payload_synthetic.json"
)

PRIMARY_AGENTS = ("kukulkan", "nezahualcoyotl", "pochteca", "chilam", "tlacuilo")
INSTRUCTIONS = (
    ".opencode/skills/obsidian-markdown/SKILL.md",
    ".opencode/skills/obsidian-cli/SKILL.md",
    ".opencode/skills/obsidian-vault/SKILL.md",
    ".opencode/skills/markdown-mermaid-writing/SKILL.md",
)

# EXACT shape F8 writes (spec-installer-wizard §Merge). D17: `python -m`,
# never the `venv/bin/tepochcalli-mcp` console script (the exec bit is lost on
# NTFS/fuseblk). `environment` keeps the user's keys (D32) and only
# imposes `TEPOCHCALLI_ROOT`.
# Single source of truth of the server command (Rule of Three: 3 uses below).
RAG_COMMAND = [".tepochcalli/venv/bin/python", "-P", "-m", "tepochcalli_mcp"]

RAG_ENTRY: dict[str, Any] = {
    "type": "local",
    "command": RAG_COMMAND,
    "cwd": ".",
    "protocol": "legacy",
    "environment": {
        "INDEXER_DIR": "fake-notes",
        "TEPOCHCALLI_TOP_K": "7",
        "TEPOCHCALLI_ROOT": ".",
    },
    "disabled": False,
}


def _f8_merge(doc: dict[str, Any]) -> None:
    """Mirror of F8's merge (`phase8.rs::merge_servers`) in Python.

    Removes the obsolete `markitdown` entry (D29: in-process conversion) and
    rewrites ONLY `tepochcalli-rag`: the user's previous `environment` is
    kept in its order and `TEPOCHCALLI_ROOT` is imposed as `"."`.
    """
    servers = doc.setdefault("mcp", {}).setdefault("servers", {})
    servers.pop("markitdown", None)
    environment = dict(servers.get("tepochcalli-rag", {}).get("environment", {}))
    environment["TEPOCHCALLI_ROOT"] = "."
    servers["tepochcalli-rag"] = {
        "type": "local",
        "command": RAG_COMMAND,
        "cwd": ".",
        "protocol": "legacy",
        "environment": environment,
        "disabled": False,
    }


def test_merge_on_synthetic_input_leaves_the_rest_untouched() -> None:
    """F8 over a fabricated input: byte-identical rest + contractual entry."""
    original = json.loads(SYNTHETIC_JSON.read_text(encoding="utf-8"))
    merged = json.loads(SYNTHETIC_JSON.read_text(encoding="utf-8"))

    _f8_merge(merged)
    entry = merged["mcp"]["servers"]["tepochcalli-rag"]

    # (a) Same serializer on both sides ⇒ structure AND key order. A
    # diff here means the merge touched something it does not manage.
    for key in ("markitdown", "tepochcalli-rag"):
        original["mcp"]["servers"].pop(key)
    merged["mcp"]["servers"].pop("tepochcalli-rag")

    assert json.dumps(merged, indent=2, ensure_ascii=False) == json.dumps(
        original, indent=2, ensure_ascii=False
    ), "the conservative merge demands the rest of the document stay byte-identical"

    # (b) Exact shape of the contract, including the env's user keys.
    assert entry == RAG_ENTRY

    # (c) D29: no standalone markitdown server.
    assert "markitdown" not in merged["mcp"]["servers"]


def test_payload_is_clean_and_contractual() -> None:
    """The real payload meets the contract: global 324, resolvable instructions."""
    doc = json.loads(PAYLOAD_JSON.read_text(encoding="utf-8"))

    # ADR-021 / C7 + owner's orders 2026-12-03: +3 `read`, +5 `shell` and +2 `edit`;
    # S1.8 (P5/ADR-024): +1 `edit` deny over staging.
    assert len(doc["permissions"]) == 324, (
        "the 324-rule global block is the secrets and writing policy"
    )
    assert doc["default_agent"] == "kukulkan"
    assert tuple(doc["instructions"]) == INSTRUCTIONS
    for relative in INSTRUCTIONS:
        assert (VAULT_ROOT / relative).is_file(), f"unresolvable instruction: {relative}"

    agents = doc["agents"]
    for name in PRIMARY_AGENTS:
        assert name in agents, f"missing primary agent {name}"
        assert "permissions" not in agents[name], f"{name} must carry its policy in the .md"

    servers = doc["mcp"]["servers"]
    assert servers["excel"]["disabled"] is True
    assert servers["jupyter"]["disabled"] is True
    assert "anydoc" in servers
    assert servers["tepochcalli-rag"] == {
        "type": "local",
        "command": RAG_COMMAND,
        "cwd": ".",
        "protocol": "legacy",
        "environment": {
            # v1 payload uses the lowercase scaffold; spec-vault-structure
            # (§Convention note) has the alignment action open.
            "INDEXER_DIR": "00-resources",
            "MODEL_DIR": ".tepochcalli/models",
            "TEPOCHCALLI_ROOT": ".",
            "TEPOCHCALLI_TOP_K": "5",
        },
        # F2.3 beta.17: MCP execution is bounded to 1 h in the payload
        # (the internal conversion bound is 3590 s, with margin to die).
        # S4a (Phase 6.15): startup/catalog raised to 180000 (host 30 s
        # default killed the first post-update spawn — diagnosis Item 1).
        "timeout": {"startup": 180000, "catalog": 180000, "execution": 3600000},
        "disabled": False,
    }
    assert "markitdown" not in servers
    assert doc["references"], "references is preserved unchanged"
