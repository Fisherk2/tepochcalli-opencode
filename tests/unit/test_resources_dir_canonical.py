"""Case guard: the canonical name of the user's entry is `00-resources/`.

D9.1 in lowercase (2026-11-13 amendment of `spec-vault-structure.md`; TD-8 is the
precedent with `01-Tasks/` → `01-tasks/`). A case divergence between layers is
**invisible on macOS/Windows and silent on Linux**: the wizard creates one folder,
the index points at another and nothing fails — what the user writes where the
installer tells them simply does not get indexed.

The three literals that must coincide (and that this gate compares against the flow's,
which is the one the MCP imports):

* `tepochcalli_flow.citation.RESOURCES_DIR` — default root + `add_source` destination;
* `INDEXER_DIR` of `obsidian-workspace/opencode.json` — the set the payload indexes;
* `pub const RESOURCES_DIR` of `crates/tepochcalli/src/application/installer.rs` —
the folder the wizard materializes (read as text: pytest does not compile Rust).
"""

from __future__ import annotations

import json
import re
from pathlib import Path

from tepochcalli_flow import citation

REPO_ROOT = Path(__file__).resolve().parents[2]
VAULT_JSON = REPO_ROOT / "obsidian-workspace" / "opencode.json"
INSTALLER_RS = REPO_ROOT / "crates" / "tepochcalli" / "src" / "application" / "installer.rs"

EXPECTED = "00-resources"
"""The single literal. A change here is an owner's decision, not a refactor."""

INSTALLER_CONST = re.compile(r'pub const RESOURCES_DIR: &str = "([^"]+)";')


def test_flow_resources_dir_is_lowercase() -> None:
    """The flow default (which the MCP inherits) is the lowercase literal."""
    assert citation.RESOURCES_DIR == EXPECTED


def test_payload_indexer_dir_includes_the_canonical_folder() -> None:
    """The payload's `INDEXER_DIR` declares exactly the folder the flow indexes."""
    config = json.loads(VAULT_JSON.read_text(encoding="utf-8"))
    roots = config["mcp"]["servers"]["tepochcalli-rag"]["environment"]["INDEXER_DIR"]
    assert [root.strip() for root in roots.split(",")] == [EXPECTED]


def test_installer_constant_matches_the_flow_literal() -> None:
    """The wizard creates the same folder the flow indexes (the bug this gate avoids)."""
    source = INSTALLER_RS.read_text(encoding="utf-8")
    match = INSTALLER_CONST.search(source)
    assert match, f"no `pub const RESOURCES_DIR` in {INSTALLER_RS}"
    assert match.group(1) == citation.RESOURCES_DIR
