"""Guardrail of `obsidian-workspace/opencode.json` against the official V2 schema.

Authorized scope: only (b) the payload `opencode.json`'s shape —
nothing of content (agents, permissions, hashes).

Source: https://opencode.ai/config.json downloaded on 2026-11-09 and vendored
byte for byte at `tests/fixtures/opencode-config.schema.json` (draft 2020-12,
`$id` = that URL, `additionalProperties: false` at the root). Validating against the
schema also covers: unknown top-level keys, `model` pattern
(`provider/model`), shape of `agents.*` (`Config.AgentEncoded`),
`mcp.servers.*` (`Mcp.LocalConfigEncoded` with boolean `disabled`),
`references` (Git/Local) and `plugins` (array).

Additionally, the file must declare `"$schema": "https://opencode.ai/config.json"`
— the `$id` URL the official schema itself declares (fixture `$id`).

Tests over real data are born green (the payload already complies): that is the
nature of a guardrail. The gatekeeper bites in the negative controls, which
demand `jsonschema.ValidationError` over the mutated payload.
"""

from __future__ import annotations

import copy
import json
from pathlib import Path
from typing import Any

import jsonschema
import pytest

REPO_ROOT = Path(__file__).resolve().parents[2]
PAYLOAD_JSON = REPO_ROOT / "obsidian-workspace" / "opencode.json"
SCHEMA_PATH = REPO_ROOT / "tests" / "fixtures" / "opencode-config.schema.json"

SCHEMA: dict[str, Any] = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))
OFFICIAL_SCHEMA_URL = "https://opencode.ai/config.json"


def _payload() -> dict[str, Any]:
    """Load the payload's real `opencode.json` (mutations start from it)."""
    return json.loads(PAYLOAD_JSON.read_text(encoding="utf-8"))


def test_payload_opencode_json_validates_against_the_official_schema() -> None:
    """The payload's `opencode.json` validates against the complete official schema."""
    jsonschema.validate(_payload(), SCHEMA)


def test_payload_opencode_json_declares_the_official_schema_url() -> None:
    """`$schema` declares the official schema's `$id` URL (config docs)."""
    assert _payload().get("$schema") == OFFICIAL_SCHEMA_URL


def test_schema_rejects_an_unknown_top_level_key() -> None:
    """`additionalProperties: false` at the root ⇒ a mistyped key (`formaatter`) fails."""
    mutated = copy.deepcopy(_payload())
    mutated["formaatter"] = {"args": []}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(mutated, SCHEMA)


def test_schema_rejects_a_model_without_provider_slash() -> None:
    """`model` demands `provider/model` (pattern `^[^/#]+/[^#]+(?:#[^#]+)?$`)."""
    mutated = copy.deepcopy(_payload())
    mutated["model"] = "sin-slash"
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(mutated, SCHEMA)


def test_schema_rejects_a_non_boolean_mcp_disabled_flag() -> None:
    """`mcp.servers.*.disabled` is boolean (Mcp.LocalConfigEncoded): a string fails."""
    instance = {"mcp": {"servers": {"svc": {"type": "local", "command": ["x"], "disabled": "yes"}}}}
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.validate(instance, SCHEMA)
