"""D9.3 gate: last-match-wins simulator of the payload's EFFECTIVE policy.

An agent's effective policy is `global ++ inline` (spec-payload-permissions
§2026-11-12 Amendment): the `permissions` array of
`obsidian-workspace/opencode.json` is concatenated ahead of the agent frontmatter's
`permissions` block and the LAST matching rule wins. Glob: `*` = zero or
more characters (including `/`), `?` = one character; with no match, `ask`.

The probe table is the **current v1 payload policy**. If a block or the
global loses or reorders a rule, this test falls. The interpreter is an independent copy:
it imports no payload nor wizard code.
"""

from __future__ import annotations

import json
import re
from collections import Counter
from functools import cache, lru_cache
from pathlib import Path

import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
VAULT_ROOT = REPO_ROOT / "obsidian-workspace"
AGENTS_DIR = VAULT_ROOT / ".opencode" / "agents"
GLOBAL_JSON = VAULT_ROOT / "opencode.json"

PRIMARY_AGENTS = ("kukulkan", "nezahualcoyotl", "pochteca", "chilam", "tlacuilo")

# Secret paths the global block DOES deny (spec-payload-permissions
# §2026-11-12 Amendment). If a rule disappears tomorrow, the test falls.
SECRET_PATHS = (
    ".env",
    "sub/.env",
    ".env.local",
    "config/.env",
    "secrets.env",
    ".npmrc",
    "id_rsa",
    "server.pem",
    ".ssh/id_rsa",
    ".aws/credentials",
    "service-account-prod.json",
    "credentials.json",
    ".kube/config",
)

# Real config (ADR-021): the embedder key lives at the runtime root.
CONFIG_READ_PATH = ".tepochcalli/tepochcalli.toml"
CONFIG_EXAMPLE_READ_PATH = ".tepochcalli/tepochcalli.toml.example"
BACKUP_READ_PATH = ".tepochcalli-backup-20261201-101500/tepochcalli.toml"
STAGING_EDIT_PATH = ".tepochcalli-staging-20261201-101500/opencode.json"

# Explicit table: (agent, action, resource, expected effect). 9+6+6+15+6 = 42.
PROBES: tuple[tuple[str, str, str, str], ...] = (
    # Pochteca (9): single write 01-tasks/research/**; open web.
    ("pochteca", "edit", "01-tasks/research/x.md", "allow"),
    ("pochteca", "edit", "02-drafts/x.md", "deny"),
    ("pochteca", "edit", "01-tasks/x.md", "deny"),
    ("pochteca", "edit", "00-resources/x.md", "deny"),
    ("pochteca", "read", "00-resources/x.md", "allow"),
    ("pochteca", "webfetch", "*", "allow"),
    ("pochteca", "websearch", "*", "allow"),
    ("pochteca", "shell", "touch foo", "deny"),
    ("pochteca", "subagent", "nezahualcoyotl", "deny"),
    # Nezahualcóyotl (6): 01-tasks/** except 01-tasks/resources/**; no web.
    ("nezahualcoyotl", "edit", "01-tasks/plan.md", "allow"),
    ("nezahualcoyotl", "edit", "01-tasks/resources/x.md", "deny"),
    ("nezahualcoyotl", "edit", "02-drafts/x.md", "deny"),
    ("nezahualcoyotl", "read", "*", "allow"),
    ("nezahualcoyotl", "webfetch", "*", "deny"),
    ("nezahualcoyotl", "subagent", "*", "deny"),
    # Chilam (6): writes in all trays via `edit * allow`; open web.
    ("chilam", "edit", "03-citations/x.md", "allow"),
    ("chilam", "edit", "04-review/x.md", "allow"),
    ("chilam", "edit", "02-drafts/x.md", "allow"),
    ("chilam", "edit", "00-resources/x.md", "allow"),
    ("chilam", "webfetch", "*", "allow"),
    ("chilam", "subagent", "nezahualcoyotl", "deny"),
    # Tlacuilo (15): `edit * allow` with no deny-list in the v1 payload.
    ("tlacuilo", "edit", "05-outputs/x.csv", "allow"),
    ("tlacuilo", "edit", "02-drafts/x.md", "allow"),
    ("tlacuilo", "edit", "00-resources/x.md", "allow"),
    ("tlacuilo", "edit", "01-tasks/x.md", "allow"),
    ("tlacuilo", "edit", "03-citations/x.md", "allow"),
    ("tlacuilo", "edit", "04-review/x.md", "allow"),
    ("tlacuilo", "edit", ".git/config", "allow"),
    ("tlacuilo", "edit", "AGENTS.md", "allow"),
    ("tlacuilo", "edit", "opencode.json", "allow"),
    ("tlacuilo", "edit", "tepochcalli.toml", "allow"),
    ("tlacuilo", "edit", ".obsidian/app.json", "allow"),
    ("tlacuilo", "edit", ".opencode/agents/x.md", "allow"),
    ("tlacuilo", "edit", ".tepochcalli/config/x", "allow"),
    ("tlacuilo", "shell", "*", "ask"),
    ("tlacuilo", "subagent", "nezahualcoyotl", "deny"),
    # Kukulkán (6): routes, reads and navigates; `edit * ask`.
    ("kukulkan", "edit", "02-drafts/x.md", "ask"),
    ("kukulkan", "read", "*", "allow"),
    ("kukulkan", "webfetch", "*", "allow"),
    ("kukulkan", "websearch", "*", "allow"),
    ("kukulkan", "shell", "touch foo", "deny"),
    ("kukulkan", "subagent", "nezahualcoyotl", "deny"),
)

# effective `subagent *`: the global asks `ask`; the inline block decides afterwards.
SUBAGENT_BROAD = {
    "kukulkan": "allow",
    "nezahualcoyotl": "deny",
    "pochteca": "allow",
    "chilam": "allow",
    "tlacuilo": "allow",
}


def _agent_path(name: str) -> Path:
    """Path of a primary agent's `.md`."""
    return AGENTS_DIR / f"{name}.md"


@lru_cache(maxsize=1)
def _global_rules() -> tuple[dict[str, str], ...]:
    """Global `permissions` array of `opencode.json` (298 rules after S5a)."""
    doc = json.loads(GLOBAL_JSON.read_text(encoding="utf-8"))
    assert isinstance(doc, dict), "opencode.json is not an object"
    rules = doc["permissions"]
    assert isinstance(rules, list), "global `permissions` is not a list"
    return tuple(rules)


@cache
def _inline_rules(name: str) -> tuple[dict[str, str], ...]:
    """Return an agent's YAML frontmatter `permissions` list."""
    text = _agent_path(name).read_text(encoding="utf-8")
    frontmatter = yaml.safe_load(text.split("---", 2)[1])
    assert isinstance(frontmatter, dict), f"{name}: frontmatter is not a map"
    rules = frontmatter["permissions"]
    assert isinstance(rules, list), f"{name}: `permissions` is not a list"
    return tuple(rules)


def _effective_rules(name: str) -> list[dict[str, str]]:
    """Effective policy: global ++ inline (blocks are appended at the end)."""
    return [*_global_rules(), *_inline_rules(name)]


def _glob_to_regex(pattern: str) -> re.Pattern[str]:
    """Anchored glob: escapes the literal and translates `*`→`.*` (crosses `/`) and `?`→`.`."""
    translated = re.escape(pattern).replace(r"\*", ".*").replace(r"\?", ".")
    # `/**/` matches zero or more segments: covers the toml at the backup's root (spec §S7).
    translated = translated.replace("/.*.*/", "/(?:.*/)?")
    return re.compile(rf"^{translated}$")


def _last_match_index(
    rules: list[dict[str, str]] | tuple[dict[str, str], ...], action: str, resource: str
) -> int | None:
    """Index of the last rule matching (action, resource), or None."""
    found: int | None = None
    for index, rule in enumerate(rules):
        if rule["action"] != action:
            continue
        if _glob_to_regex(rule["resource"]).match(resource):
            found = index
    return found


def _decide(
    rules: list[dict[str, str]] | tuple[dict[str, str], ...], action: str, resource: str
) -> str:
    """Effect of the last matching rule; `ask` if none matches."""
    index = _last_match_index(rules, action, resource)
    return "ask" if index is None else rules[index]["effect"]


def _candidate(rule: dict[str, str]) -> str:
    """Fabricated resource that should match the rule (dead-rule detector)."""
    return rule["resource"].replace("**", "probe").replace("*", "probe")


def test_global_block_holds_the_secret_policy() -> None:
    """298 global rules (3 `read` + 5 `shell` + 3 `edit` of the runtime) and 0 inline `read`."""
    assert len(_global_rules()) == 298
    for agent in PRIMARY_AGENTS:
        assert not [rule for rule in _inline_rules(agent) if rule["action"] == "read"], (
            f"{agent}: the inline block no longer declares `read`; the policy lives in the global"
        )


def test_probe_table_has_the_42_cases_of_the_spec() -> None:
    """The table covers the 42 probes with the spec's 9/6/6/15/6 distribution."""
    assert len(PROBES) == 42
    assert Counter(probe[0] for probe in PROBES) == {
        "pochteca": 9,
        "nezahualcoyotl": 6,
        "chilam": 6,
        "tlacuilo": 15,
        "kukulkan": 6,
    }


@pytest.mark.parametrize(("agent", "action", "resource", "expected"), PROBES)
def test_probe_matches_the_spec(agent: str, action: str, resource: str, expected: str) -> None:
    """Each spec probe: the effective effect is exactly the expected one."""
    real = _decide(_effective_rules(agent), action, resource)
    assert real == expected, f"{agent}: {action} {resource} expected={expected} real={real}"


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
@pytest.mark.parametrize("path", SECRET_PATHS)
def test_secrets_are_never_readable(agent: str, path: str) -> None:
    """All 5 agents keep denying the secrets the global block denies."""
    assert _decide(_effective_rules(agent), "read", path) == "deny", f"{agent} can read {path}"


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_tepochcalli_config_is_denied(agent: str) -> None:
    """ADR-021: no primary agent reads the config carrying the embedder key."""
    rules = _effective_rules(agent)
    assert _decide(rules, "read", CONFIG_READ_PATH) == "deny"
    assert _decide(rules, "read", BACKUP_READ_PATH) == "deny"
    assert _decide(rules, "read", CONFIG_EXAMPLE_READ_PATH) == "allow"


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_tepochcalli_config_is_denied_via_shell(agent: str) -> None:
    """Owner's order 2026-12-03: shell mirror of the 3 `read` rules (ADR-021)."""
    rules = _effective_rules(agent)
    assert _decide(rules, "shell", f"cat {CONFIG_READ_PATH}") == "deny"
    assert _decide(rules, "shell", f"cat ./{CONFIG_READ_PATH}") == "deny"
    assert _decide(rules, "shell", f"cat {BACKUP_READ_PATH}") == "deny"
    assert _decide(rules, "shell", f"cat {CONFIG_EXAMPLE_READ_PATH}") == "allow"
    assert _decide(rules, "shell", f"cat ./{CONFIG_EXAMPLE_READ_PATH}") == "allow"


# Real effect of `edit` over the runtime, per agent: the global deny of
# `opencode.json` only rules where the inline block does not rewrite it afterwards
# (V2: “Agent rules are appended after global rules”). Owner's decision
# 2026-12-03: do not touch agents; each agent's inline block wins by order.
INLINE_EDIT_OVERRIDES = {
    "kukulkan": "ask",
    "chilam": "allow",
    "tlacuilo": "allow",
}


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_tepochcalli_runtime_edit_policy_is_pinned(agent: str) -> None:
    """Pins who may write the runtime — including the known gap.

    The two agents whose inline does not rewrite the global deny stay protected.
    The three of `INLINE_EDIT_OVERRIDES` win by rule order; if someone
    adds the inline deny, this test fails and must be updated on purpose.
    Staging (P5/ADR-024) carries its own deny: same expectation as the backup.
    """
    rules = _effective_rules(agent)
    expected = INLINE_EDIT_OVERRIDES.get(agent, "deny")
    assert _decide(rules, "edit", CONFIG_READ_PATH) == expected
    assert _decide(rules, "edit", BACKUP_READ_PATH) == expected
    assert _decide(rules, "edit", STAGING_EDIT_PATH) == expected


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_env_example_remains_readable(agent: str) -> None:
    """The `.env.example allow` exception is still the last one."""
    assert _decide(_effective_rules(agent), "read", ".env.example") == "allow"


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_subagent_policy_matches_payload(agent: str) -> None:
    """Effective `subagent *` per role and blocking of the other 4 primaries by name."""
    rules = _effective_rules(agent)
    assert _decide(rules, "subagent", "any-child-agent") == SUBAGENT_BROAD[agent]
    for child in PRIMARY_AGENTS:
        if child == agent:
            continue
        assert _decide(rules, "subagent", child) == "deny", f"{agent} can invoke {child}"


@pytest.mark.parametrize("agent", PRIMARY_AGENTS)
def test_no_rule_is_shadowed(agent: str) -> None:
    """Inside the inline block, each rule is the last one matching itself."""
    rules = _inline_rules(agent)
    for rule in rules:
        candidate = _candidate(rule)
        assert _decide(rules, rule["action"], candidate) == rule["effect"], (
            f"{agent}: rule shadowed by a later one: {rule}"
        )


# S5a frozen corpus (Phase 6.15, D-9): (action, candidate, decision) for the
# 26 pre-prune shadowed entries — shell 121, 130, 135, 136, 138-143,
# 151-155, 165, 183-187, 207, 267-268; read 293, 306 (1-based, pre-prune
# array). Candidates are `_candidate(rule)` of each removed rule; expected
# effects were computed over the pre-prune 324-rule array BEFORE pruning
# (every one `deny`, delivered by a later broader deny). If a kept shadower
# is removed or its effect flips, the matching probe falls.
PRUNED_SHADOW_PROBES: tuple[tuple[str, str, str], ...] = (
    ("shell", "probe ./.env", "deny"),  # was 121 `* ./.env`
    ("shell", "probe .npmrc", "deny"),  # was 130 `* .npmrc`
    ("shell", "probe credentials.json", "deny"),  # was 135
    ("shell", "probe service-accountprobe.json", "deny"),  # was 136
    ("shell", "probe .aws/credentials", "deny"),  # was 138
    ("shell", "probe .kube/config", "deny"),  # was 139
    ("shell", "probe .netrc", "deny"),  # was 140
    ("shell", "probe .pgpass", "deny"),  # was 141
    ("shell", "probe .git-credentials", "deny"),  # was 142
    ("shell", "probe .docker/config.json", "deny"),  # was 143
    ("shell", "probe credentials.json probe", "deny"),  # was 151
    ("shell", "probe service-accountprobe.json probe", "deny"),  # was 152
    ("shell", "probe .netrc probe", "deny"),  # was 153
    ("shell", "probe .pgpass probe", "deny"),  # was 154
    ("shell", "probe .git-credentials probe", "deny"),  # was 155
    ("shell", "find probe -exec rm probe", "deny"),  # was 165 `find * -exec rm *`
    ("shell", "probe.netrc", "deny"),  # was 183 `*.netrc`
    ("shell", "probe.kube/config", "deny"),  # was 184 `*.kube/config`
    ("shell", "probe.pgpass", "deny"),  # was 185 `*.pgpass`
    ("shell", "probe.git-credentials", "deny"),  # was 186
    ("shell", "probecredentials.json", "deny"),  # was 187 `*credentials.json`
    ("shell", "truncate table probe", "deny"),  # was 207 `truncate table *`
    ("shell", "probe/.ssh/id_probe", "deny"),  # was 267 `*/.ssh/id_*`
    ("shell", "probe .ssh/id_probe", "deny"),  # was 268 `* .ssh/id_*`
    ("read", "credentials.json", "deny"),  # was 293
    ("read", ".docker/config.json", "deny"),  # was 306
)


def test_global_no_rule_is_shadowed() -> None:
    """Global array: each rule is the last one matching its own candidate.

    Strengthens the inline check above (effect only) to last-match position,
    so a deny shadowed by a later broader deny — same effect, still dead —
    fails the gate instead of passing silently.
    """
    rules = _global_rules()
    shadowed = [
        f"{index + 1}: {rule['action']} {rule['effect']} {rule['resource']!r}"
        for index, rule in enumerate(rules)
        if _last_match_index(rules, rule["action"], _candidate(rule)) != index
        or _decide(rules, rule["action"], _candidate(rule)) != rule["effect"]
    ]
    assert not shadowed, "shadowed global rules: " + "; ".join(shadowed)


def test_global_no_rule_has_dead_glob_shape() -> None:
    """No `[...]` in a resource: brackets are literals in this glob engine.

    `_glob_to_regex` escapes literals and only translates `*`/`?`, so a
    regex-style class such as `[^$]` can never match a real command or path.
    """
    dead = [
        f"{index + 1}: {rule['resource']!r}"
        for index, rule in enumerate(_global_rules())
        if re.search(r"\[[^\]]*\]", rule["resource"])
    ]
    assert not dead, "dead-by-shape global rules: " + "; ".join(dead)


def test_export_path_deny_is_live_and_in_place() -> None:
    """S5a: `export PATH=*` deny kept in place (after `unset PATH`).

    The pre-prune `export PATH=[^$]*` never matched a real command, so
    `export PATH=...` fell through to `shell ask *`. The fixed rule is not
    shadowed by any later deny (no later pattern matches its candidate), so
    it stays — this is the one intentional decision change of S5a.
    """
    rules = _global_rules()
    fixed = {"action": "shell", "resource": "export PATH=*", "effect": "deny"}
    assert fixed in rules
    index = rules.index(fixed)
    assert rules[index - 1]["resource"] == "unset PATH"
    assert rules[index + 1]["resource"] == "mkfs *"
    assert _decide(rules, "shell", "export PATH=/tmp/opencode") == "deny"


@pytest.mark.parametrize(("action", "resource", "expected"), PRUNED_SHADOW_PROBES)
def test_pruned_shadow_probe_keeps_pre_prune_decision(
    action: str, resource: str, expected: str
) -> None:
    """Each removed rule's candidate still decides as before pruning (D-9)."""
    assert _decide(_global_rules(), action, resource) == expected


def test_star_crosses_slash_and_last_match_wins() -> None:
    """`*` crosses `/`: the final allow wins over the earlier broad deny."""
    rules = [
        {"action": "edit", "resource": "*", "effect": "deny"},
        {"action": "edit", "resource": "05-outputs/**", "effect": "allow"},
    ]
    assert _decide(rules, "edit", "05-outputs/a/b.csv") == "allow"


def test_star_matches_nested_paths() -> None:
    """A leading `*` matches multi-level paths (`sub/.env` counts for `*.env`)."""
    rules = [{"action": "read", "resource": "*.env", "effect": "deny"}]
    assert _decide(rules, "read", "deep/sub/.env") == "deny"


def test_question_mark_matches_exactly_one_character() -> None:
    """`?` matches exactly one character, neither zero nor two."""
    rules = [{"action": "edit", "resource": "notes/?.md", "effect": "allow"}]
    assert _decide(rules, "edit", "notes/a.md") == "allow"
    assert _decide(rules, "edit", "notes/ab.md") == "ask"


def test_no_matching_rule_defaults_to_ask() -> None:
    """With no matching rule (action or resource), the default effect is `ask`."""
    rules = [{"action": "edit", "resource": "01-tasks/**", "effect": "allow"}]
    assert _decide(rules, "read", "whatever") == "ask"
    assert _decide(rules, "edit", "02-drafts/x.md") == "ask"
