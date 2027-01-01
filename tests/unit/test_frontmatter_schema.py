"""Syntax/schema guardrails of the payload frontmatters (form only).

Authorized scope: only (a) syntax/schema of agent, command and skill frontmatters
against the official OpenCode V2 documentation.
Nothing of content (bodies, budgets, hash, language, citations).

Rules and sources (consulted on 2026-11-09):

* Agents — https://opencode.ai/docs/agents/ : the frontmatter is a mapping
validatable as `Config.AgentEncoded` of the official schema
https://opencode.ai/config.json (vendored at
`tests/fixtures/opencode-config.schema.json`). That schema is
`additionalProperties: false`, so it also rejects the deprecated V1
keys (`temperature`, `top_p`, `prompt`, `permission`, `tools`,
`disable`, `maxSteps`) that the docs forbid in V2. `permissions` is additionally validated
against `Permission.Ruleset`: each rule demands `action`, `resource` and
`effect`, with `effect` in {allow, ask, deny} and no extra keys.
* Commands — https://opencode.ai/docs/commands/ : the frontmatter keys
are `Config.CommandEncoded` MINUS `template` (“Do not put template in
Markdown frontmatter; the body supplies it”). `subtask` stays
valid: a deprecated alias the docs accept, not rejected.
* Skills — https://opencode.ai/docs/skills/ : frontmatter present, `name` and
`description` non-empty strings (with no `description` the skill is not announced
to the model). No closed list of extra keys: the docs admit portability
fields (`license`, `compatibility`, `metadata`) and the real payload also
carries `allowed-tools`, `author`, `origin`, `version` and `reference`.
* `name` == directory invariant (`920acdd` bug): a SKILL.md's `name`
must equal its parent directory's name — a misaligned rename left the
frontmatter divergent and the check was manual. The guardrail over the
real payload is accompanied by a synthetic case proving the assertion
fires.

Tests over real data are born green (the frontmatters already comply): that is
the nature of a guardrail. The gatekeeper bites in the negative controls,
which demand `jsonschema.ValidationError` over mutated instances.
"""

from __future__ import annotations

import copy
import json
from pathlib import Path
from typing import Any

import jsonschema
import pytest
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
PAYLOAD_DIR = REPO_ROOT / "obsidian-workspace" / ".opencode"
AGENTS_DIR = PAYLOAD_DIR / "agents"
COMMANDS_DIR = PAYLOAD_DIR / "commands"
SKILLS_DIR = PAYLOAD_DIR / "skills"
SCHEMA_PATH = REPO_ROOT / "tests" / "fixtures" / "opencode-config.schema.json"

SCHEMA: dict[str, Any] = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))

# Root `$ref` to the official `$defs`: validates instances as `Config.AgentEncoded`
# (additionalProperties: false ⇒ deprecated V1 keys are rejected).
AGENT_SCHEMA: dict[str, Any] = {"$ref": "#/$defs/Config.AgentEncoded", "$defs": SCHEMA["$defs"]}

# Derived from `Config.CommandEncoded`: with no `template` (the .md body
# supplies it) and without its `required` (it only demanded `template`).
COMMAND_SCHEMA: dict[str, Any] = copy.deepcopy(SCHEMA["$defs"]["Config.CommandEncoded"])
COMMAND_SCHEMA["properties"].pop("template", None)
COMMAND_SCHEMA.pop("required", None)

# Minimum rule of the skills docs: non-empty `name` and `description`. With
# no `additionalProperties: false` on purpose: the docs admit extra fields.
SKILL_SCHEMA: dict[str, Any] = {
    "type": "object",
    "required": ["name", "description"],
    "properties": {
        "name": {"type": "string", "minLength": 1},
        "description": {"type": "string", "minLength": 1},
    },
}


def _frontmatter(path: Path) -> dict[str, Any]:
    """Extract the first YAML block of a `.md` and demands it be a mapping.

    Repo pattern (see `test_payload_permissions.py`): with no frontmatter or
    a frontmatter that is not a map ⇒ `AssertionError` with the path.
    """
    text = path.read_text(encoding="utf-8")
    assert text.startswith("---"), f"{path}: no YAML frontmatter"
    data = yaml.safe_load(text.split("---", 2)[1])
    assert isinstance(data, dict), f"{path}: the frontmatter is not a mapping"
    return data


def _validation_errors(paths: list[Path], schema: dict[str, Any]) -> list[str]:
    """Validate each path's frontmatter against `schema` and gathers the errors.

    Accumulates ALL failures (not just the first) so a red guardrail
    says at a glance which files breach and why.
    """
    errors: list[str] = []
    for path in paths:
        try:
            jsonschema.validate(_frontmatter(path), schema)
        except jsonschema.ValidationError as exc:
            errors.append(f"{path.relative_to(REPO_ROOT)}: {exc.message}")
    return errors


def test_agent_frontmatters_are_valid_against_the_official_agent_schema() -> None:
    """Every agent frontmatter validates as `Config.AgentEncoded` (agents docs)."""
    # shortcut: flat glob — the payload is flat; if paths are ever nested
    # (`.opencode/agents/team/x.md`), switch to `rglob("*.md")`.
    paths = sorted(AGENTS_DIR.glob("*.md"))
    assert paths, "a payload with no agents would leave this guardrail empty"
    errors = _validation_errors(paths, AGENT_SCHEMA)
    assert not errors, "frontmatters de agente inválidos:\n" + "\n".join(errors)


def test_command_frontmatters_are_valid_against_the_official_command_schema() -> None:
    """Every command frontmatter validates as `CommandEncoded` with no `template` (docs)."""
    paths = sorted(COMMANDS_DIR.glob("*.md"))
    assert paths, "a payload with no commands would leave this guardrail empty"
    errors = _validation_errors(paths, COMMAND_SCHEMA)
    assert not errors, "frontmatters de comando inválidos:\n" + "\n".join(errors)


def test_skill_frontmatters_declare_a_non_empty_name_and_description() -> None:
    """Every SKILL.md carries non-empty `name` and `description` (minimum skills rule)."""
    # shortcut: a single level — the skills docs say a directory with
    # SKILL.md is not searched inside; if grouping directories are added
    # (`skills/teams/x/SKILL.md`), widen the pattern.
    paths = sorted(SKILLS_DIR.glob("*/SKILL.md"))
    assert paths, "a payload with no skills would leave this guardrail empty"
    errors = _validation_errors(paths, SKILL_SCHEMA)
    assert not errors, "frontmatters de skill inválidos:\n" + "\n".join(errors)


def _assert_skill_names_match_directories(skills_dir: Path) -> None:
    """Demands each SKILL.md's `name` equal its parent directory's name.

    Post-`920acdd` invariant: a skill renamed its folder and the frontmatter
    stayed divergent; verification was manual. Accumulates ALL mismatches
    (same pattern as `_validation_errors`) so a red guardrail lists at
    a glance which skills breach, with which values and at which path.
    """
    # shortcut: a single level — same reason as the skills-schema glob.
    paths = sorted(skills_dir.glob("*/SKILL.md"))
    assert paths, f"{skills_dir}: with no skills this guardrail would be empty"
    errors: list[str] = []
    for path in paths:
        directory = path.parent.name
        declared = _frontmatter(path).get("name")
        if declared != directory:
            errors.append(f"{path}: name={declared!r} != directorio={directory!r}")
    assert not errors, "skills con `name` divergente del directorio:\n" + "\n".join(errors)


def test_skill_frontmatter_name_equals_the_parent_directory_name() -> None:
    """Each real SKILL.md declares `name` == its directory's name (920acdd).

    Guardrail born green (the invariant holds today): its value is cutting
    half-renames like `920acdd`'s before they reach the payload.
    """
    _assert_skill_names_match_directories(SKILLS_DIR)


def test_skill_name_guardrail_fires_when_name_diverges_from_directory(tmp_path: Path) -> None:
    """Sensitivity: a `name` different from the directory DOES fire the assertion.

    Without this control, the guardrail over the real payload would pass at first
    without proving the assertion bites — the synthetic case is the proof.
    """
    skill_dir = tmp_path / "skill-renombrada"
    skill_dir.mkdir()
    (skill_dir / "SKILL.md").write_text(
        "---\nname: skill-original\ndescription: sintética\n---\n\nCuerpo.\n",
        encoding="utf-8",
    )

    with pytest.raises(AssertionError) as excinfo:
        _assert_skill_names_match_directories(tmp_path)
    message = str(excinfo.value)
    assert all(
        fragment in message for fragment in (str(skill_dir), "skill-original", "skill-renombrada")
    ), f"the message must cite the path and both values: {message}"


# --- Negative controls: validation MUST fail over mutated instances. ---


def test_agent_schema_rejects_the_deprecated_v1_temperature_key() -> None:
    """`temperature` is a deprecated V1 key the V2 docs forbid ⇒ rejected."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"description": "x", "temperature": 0.5}, AGENT_SCHEMA)


def test_agent_schema_rejects_an_unknown_mode() -> None:
    """`mode` only admits primary|subagent|all (official-schema enum)."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"mode": "banana"}, AGENT_SCHEMA)


def test_agent_schema_rejects_a_color_that_is_not_a_hex_triplet() -> None:
    """`color` demands `^#[0-9a-fA-F]{6}$` (official-schema pattern)."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"color": "red"}, AGENT_SCHEMA)


def test_agent_schema_rejects_zero_steps() -> None:
    """`steps` is an integer > 0 (official schema's exclusiveMinimum 0)."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"steps": 0}, AGENT_SCHEMA)


def test_agent_schema_rejects_a_permission_rule_without_effect() -> None:
    """Each `permissions` rule demands `action`+`resource`+`effect` (Ruleset)."""
    instance = {"permissions": [{"action": "edit", "resource": "*"}]}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(instance, AGENT_SCHEMA)


def test_command_schema_rejects_template_in_frontmatter() -> None:
    """The commands docs forbid `template` in the frontmatter: the body supplies it."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"description": "x", "template": "hola"}, COMMAND_SCHEMA)


def test_command_schema_accepts_the_deprecated_subtask_alias() -> None:
    """`subtask` is a VALID deprecated alias (docs): accept it, do not reject it."""
    jsonschema.validate({"description": "x", "subtask": True}, COMMAND_SCHEMA)


def test_skill_schema_rejects_a_missing_description() -> None:
    """With no `description` the skill is not announced to the model (skills docs)."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"name": "x"}, SKILL_SCHEMA)


def test_skill_schema_rejects_an_empty_description() -> None:
    """`description: ""` does not meet the non-empty-string minimum."""
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate({"name": "x", "description": ""}, SKILL_SCHEMA)


def test_skill_schema_accepts_extra_portability_fields() -> None:
    """The docs admit `license`/`compatibility`/`metadata` and payload fields."""
    instance = {
        "name": "x",
        "description": "y",
        "license": "MIT",
        "compatibility": "opencode",
        "metadata": {"k": "v"},
        "allowed-tools": ["Read"],
        "version": "1.0.0",
    }
    jsonschema.validate(instance, SKILL_SCHEMA)
