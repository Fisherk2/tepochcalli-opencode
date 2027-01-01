"""Parser of the TD-34 verifier (`tests/e2e/verify_payload_refs.py`).

pytest does not collect the verifier (its name does not start with `test_`); this
test only covers the extraction, which is the part that can err in
silence: a false negative lets an orphan through to T15's QA.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "e2e" / "verify_payload_refs.py"
_spec = importlib.util.spec_from_file_location("verify_payload_refs", SCRIPT)
assert _spec and _spec.loader
vpr = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(vpr)


def test_chain_inherits_skill_kind() -> None:
    """`a` + `b` skills types both, not only the one carrying the word behind it."""
    refs = vpr.typed_refs("Write tasks. **Load** `obsidian-markdown` + `obsidian-vault` skills.")
    assert sorted(refs) == [
        (1, "skill", "obsidian-markdown"),
        (1, "skill", "obsidian-vault"),
    ]


def test_tool_and_mcp_names_are_not_references() -> None:
    """Only the typed counts: `tepochcalli-rag` MCP and `search` tool are not skills."""
    line = "**Load** `tepochcalli-mcp` skill and use `tepochcalli-rag` MCP; `search` tool."
    cited = [name for _, kind, name in vpr.typed_refs(line) if kind == "skill"]
    assert cited == ["tepochcalli-mcp"]


def test_delegate_and_frontmatter_and_permission_pair() -> None:
    """Covers `agent:`, the `resource:` permission pair and explicit delegation."""
    text = (
        "---\n"
        "agent: chilam\n"
        "permissions:\n"
        "  - action: subagent\n"
        '    resource: "research-analyst"\n'
        "---\n"
        "**Delegate** `knowledge-synthesizer` subagent.\n"
    )
    assert sorted(vpr.typed_refs(text)) == [
        (2, "agent", "chilam"),
        (5, "agent", "research-analyst"),
        (7, "subagent", "knowledge-synthesizer"),
    ]


def test_fenced_blocks_are_ignored() -> None:
    """A name inside a fenced block is an example, not a load."""
    text = "```bash\n# **Load** `not-a-skill` skill\n```\n**Load** `pdf` skill.\n"
    assert vpr.typed_refs(text) == [(4, "skill", "pdf")]
