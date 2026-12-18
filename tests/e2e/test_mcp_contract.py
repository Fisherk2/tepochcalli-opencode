"""T8: D7.3 contract tests — the 4 tools' contract ASSERTED ON THE WIRE (plan §5/§6).

Sources of truth (the test is written against THE SPEC, not the implementation):

* specs/spec-mcp-server.md §API / Interface Design (the 4 tools and their
examples), §Error handling (“isError + canonical JSON payload, never
free text”), §Structured error codes (the 5 `E_*` with
`{error:{code,message,fix_hint}}`), §Budget (`rag_status` <250 since ADR-030).
* tasks/plan.md §5 “Data contract” (EXACT keys and order) +
“Error taxonomy” + §6 T8 AC (including CP-D).
* tasks/todo.md → T8 AC + debt D6-5 + decisions already taken (F-T7-1).

Test decisions, documented on purpose:

* **REAL `python -m tepochcalli_mcp` process over stdio with the SDK client**
(T1 pattern): the contract is graded where the harness sees it —
`content[0].text`, `is_error`, `structured_content` — not over the handler
invoked in-process. Each test launches ITS process with its
`TEPOCHCALLI_VAULT_ROOT`: cocoindex's global environment admits no two
vaults in the same process (T9 probe) and scenarios with their OWN config
(degraded, litellm without a key, foreign model, empty cache) cannot
contaminate each other nor the shared vault.
* **`structured_content is None` is asserted, not assumed** (finding H6 of the
T1 spike, verified in the v2 SDK source): the handlers are annotated
`-> CallToolResult`, the SDK treats that as *unstructured* output, nulls the
`outputSchema` and leaves `structured_content = None` **also on success**.
What is coherent with the shape is that `None`: the contract lives ONLY in
`content[0].text`. The why lives in `support.mcp_server.wire_payload`.
* **Un-normalized `last_refresh`**: Phase 1 writes
`datetime.now(UTC).isoformat()` ⇒ `"+00:00"`, while the spec example
shows `"Z"`. The contract freezes the FIELD, not the suffix — same
ISO-8601 instant. The test asserts “parseable ISO-8601 with UTC offset” and
records the divergence (lead's decision 2026-10-26: NO cosmetic
normalization code).
* **The 5 `E_*` on the wire with REAL scenarios** (`none` config,
litellm without a key, different model, empty offline cache, non-
materializable model): their precedence and constructors are already tested in
unit (`test_mcp_e_dialect.py`, `test_mcp_errors.py`) — here the SAME dialect is graded
crossing the process over stdio. D6-5 is paid in
`test_api_auth_travels_the_wire_from_search…` (the per-code contract test its
isolated network never managed to observe).
* **Zero network, zero LLM**: all children run with the
`tests/support/nonet/sitecustomize.py` canary — any AF_INET `connect` raises
`OSError`, the tool would answer `INTERNAL` and every success test would fail
on its own (self-demanding). An LLM API call IS an outbound connection:
ONE guard covers both ACs.
* **No assertion depends on the clock** (T3 drip anti-flake rule):
here ONLY shapes and tokens are measured (`budget.estimate_tokens`); latency
lives in `tests/benchmarks/bench_search.py`, never in the correctness
suite. `search` budget: T7's ≤1600 gate is not repeated (and
NO ≤1600 assert is put on the whole literal JSON: the spec formula would rule,
decision F-T7-1 already taken).
"""

from __future__ import annotations

import asyncio
import json
import shutil
from datetime import datetime, timedelta
from pathlib import Path

import pytest
from mcp.types import CallToolResult
from model_cache import SAMPLE_MODEL, SAMPLE_REVISION
from support.mcp_server import (
    ADD_SOURCE_FIELDS,
    ADD_SOURCE_INDEXED_FIELDS,
    RAG_STATUS_BLOCKS,
    RAG_STATUS_INNER_KEYS,
    REFRESH_FIELDS,
    SEARCH_RESULT_FIELDS,
    SEARCH_TOP_LEVEL_FIELDS,
    index_vault,
    running_server,
    server_env,
    wire_payload,
)
from tepochcalli_flow.config import DEFAULT_ENV_NAME_API_KEY, MODEL_DIR_ENV, model_slug
from tepochcalli_mcp import budget, errors

FIXTURE_VAULT = Path(__file__).parents[1] / "fixtures" / "vault_markdown"
"""Phase 1 fixture (md with headings + subtree + discarded binary)."""

GOLDEN_QUERY = "whitelist de extensiones indexables"
"""Deterministic golden query over the fixture (real vocabulary of `nota.md`)."""

FILTER_QUERY = "indexación del flujo"
"""`path_filter` test query — same anchor as T2 over this vault."""

STAGING_SOURCE = "# Staging T8\n\nFichero de staging para el contract test de add_source.\n"
"""`file:` source INSIDE the vault but outside `00-resources/` (T5 pattern)."""

INVALID_SEARCH_ARGUMENTS = {
    "top_k_fuera_de_rango": {"query": GOLDEN_QUERY, "top_k": 99},
    "glob_absoluto": {"query": GOLDEN_QUERY, "path_filter": "/absoluto/*.md"},
    "glob_con_escape": {"query": GOLDEN_QUERY, "path_filter": "00-resources/../secreto/*"},
    "glob_vacio": {"query": GOLDEN_QUERY, "path_filter": ""},
}
"""AC invalid args: `top_k` outside [1,20] and the 3 bad globs (.., absolute, empty)."""


def _write_toml(vault: Path, content: str) -> None:
    """Write `tepochcalli.toml` — each scenario's OWN config (isolation)."""
    config_dir = vault / ".tepochcalli"
    config_dir.mkdir(parents=True, exist_ok=True)
    (config_dir / "tepochcalli.toml").write_text(content, encoding="utf-8")


def _cloned_vault(indexed: Path, dst: Path, *, empty_models: bool = False) -> Path:
    """Copy of the indexed vault for a scenario with its OWN environment (F.I.R.S.T.).

    `symlinks=True` copies the `.tepochcalli/models` link as-is (same
    cache); `empty_models=True` replaces it with an EMPTY directory — the
    non-materializable-model scenarios start with no weights, without touching the
    module's shared vault.
    """
    shutil.copytree(indexed, dst, dirs_exist_ok=True, symlinks=True)
    if empty_models:
        models = dst / ".tepochcalli" / "models"
        models.unlink()
        models.mkdir()
    return dst


@pytest.fixture(scope="module")
def contract_vault(tmp_path_factory: pytest.TempPathFactory) -> tuple[Path, Path]:
    """Contract vault: md fixture + staging, indexed ONCE in a subprocess (T2 pattern)."""
    vault = tmp_path_factory.mktemp("vault-t8-contract")
    shutil.copytree(FIXTURE_VAULT, vault, dirs_exist_ok=True)
    staging = vault / "staging"
    staging.mkdir()
    (staging / "contrato.md").write_text(STAGING_SOURCE, encoding="utf-8")
    models_link = index_vault(vault)
    return vault, models_link


# --- the frozen shape of the 4 tools, request and response, on the wire --------------------


def test_each_tool_answers_the_frozen_contract_shape_over_the_wire(
    contract_vault: tuple[Path, Path],
) -> None:
    """The 4 tools: EXACT keys and order of request and response (plan §5, D7.3)."""
    vault, models_link = contract_vault
    env = server_env(vault, models_link)
    staging_uri = (vault / "staging" / "contrato.md").as_uri()

    async def journey() -> dict[str, list[str]]:
        shapes: dict[str, list[str]] = {}
        async with running_server(env) as session:
            # beta.13: the legacy client (initialize first, no probe
            # server/discover) negotiates a handshake-era version, never
            # the modern 2026-07-28 one — it is the `protocol: "legacy"` pin of the
            # managed entry, asserted here on the wire.
            assert session.protocol_version in {
                "2024-11-05",
                "2025-03-26",
                "2025-06-18",
                "2025-11-25",
            }, session.protocol_version
            # --- request shape: exactly the 4 tools and their input schemas ---
            tools = {tool.name: tool for tool in (await session.list_tools()).tools}
            assert sorted(tools) == [
                "add_source",
                "convert_base64",
                "convert_document",
                "index_refresh",
                "list_formats",
                "rag_status",
                "search",
            ]
            search_schema = tools["search"].input_schema
            assert list(search_schema["properties"]) == ["query", "top_k", "path_filter"]
            assert search_schema["required"] == ["query"]
            assert search_schema["properties"]["top_k"]["default"] == 5
            assert search_schema["properties"]["path_filter"]["default"] is None
            assert list(tools["add_source"].input_schema["properties"]) == ["uri", "subdir"]
            assert tools["add_source"].input_schema["required"] == ["uri"]
            assert list(tools["convert_base64"].input_schema["properties"]) == [
                "data",
                "output_path",
                "format",
                "filename",
            ]
            assert tools["convert_base64"].input_schema["required"] == ["data"]
            refresh_schema = tools["index_refresh"].input_schema
            assert refresh_schema["properties"] == {}, "no `directories` nor parameters"
            assert refresh_schema.get("required", []) == []
            assert tools["list_formats"].input_schema["properties"] == {}
            assert tools["list_formats"].input_schema.get("required", []) == []
            assert tools["rag_status"].input_schema["properties"] == {}
            # H6: handlers `-> CallToolResult` ⇒ no outputSchema; the shape lives
            # in content[0].text and `structured_content` stays None (wire_payload asserts it).
            assert all(tool.output_schema is None for tool in tools.values())

            # --- index_refresh: the report as-is, with the count identity ---
            result = await session.call_tool("index_refresh", {})
            refresh = wire_payload(result)
            assert not result.is_error, refresh
            shapes["index_refresh"] = list(refresh)
            assert refresh["locked"] is False
            assert refresh["scanned"] == refresh["indexed"] + refresh["skipped"]
            assert isinstance(refresh["elapsed_ms"], int) and refresh["elapsed_ms"] >= 0

            # --- search: 4 top-level keys + 7 fields per result ---
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            search = wire_payload(result)
            assert not result.is_error, search
            shapes["search"] = list(search)
            assert search["query"] == GOLDEN_QUERY
            assert isinstance(search["took_ms"], int)
            assert isinstance(search["truncated"], bool)
            results = search["results"]
            assert isinstance(results, list) and results, "the indexed vault must return citations"
            scores: list[float] = []
            for item in results:
                assert list(item) == SEARCH_RESULT_FIELDS
                assert isinstance(item["text"], str) and item["text"]
                assert str(item["source_path"]).startswith("00-resources/")
                assert (vault / str(item["source_path"])).is_file(), "real source_path"
                assert item["heading"] is None or isinstance(item["heading"], str)  # D13
                assert isinstance(item["char_start"], int) and isinstance(item["char_end"], int)
                assert 0 <= item["char_start"] < item["char_end"]
                assert isinstance(item["score"], float)
                assert 0.0 <= item["score"] <= 1.0
                # md-only fixture: the offsets cite the original file (spec §search)
                assert item["offsets_ref"] == "source"
                scores.append(item["score"])
            assert scores == sorted(scores, reverse=True), "guaranteed descending score"

            # --- rag_status: 4 blocks, internal order, healthy state and ADR-025 ceiling ---
            result = await session.call_tool("rag_status", {})
            status = wire_payload(result)
            assert not result.is_error, status
            shapes["rag_status"] = list(status)
            for block, keys in RAG_STATUS_INNER_KEYS.items():
                assert list(status[block]) == keys, block
            # C6 W1: additive field, boolean, with no reordering of the rest of the block.
            assert isinstance(status["embedder"]["trust_remote_code"], bool)
            assert status["embedder"]["trust_remote_code"] is False
            assert status["embedder"]["dims"] is None
            assert status["health"] == {"state": "ok", "reason": None, "fix_hint": None}
            last_refresh = status["index"]["last_refresh"]
            assert isinstance(last_refresh, str) and last_refresh, "derived from real indexed_at"
            # ISO-8601 with UTC offset. Phase 1 writes "+00:00"; the spec example
            # shows "Z" — same instant, different suffix. The contract
            # freezes the FIELD, not the suffix (lead decision 2026-10-26: no
            # cosmetic normalization; the divergence is documented HERE).
            parsed = datetime.fromisoformat(last_refresh)
            assert parsed.utcoffset() == timedelta(0), "UTC offset in the index ISO-8601"
            assert (
                budget.estimate_tokens(json.dumps(status, ensure_ascii=False))
                < budget.RAG_STATUS_TOKEN_CEILING
            )

            # --- add_source at the END of the journey: it mutates the vault ---
            result = await session.call_tool("add_source", {"uri": staging_uri})
            added = wire_payload(result)
            assert not result.is_error, added
            shapes["add_source"] = list(added)
            assert added["ok"] is True
            assert added["written_to"] == "00-resources/_inbox/contrato.md"
            assert list(added["indexed"]) == ADD_SOURCE_INDEXED_FIELDS
        return shapes

    shapes = asyncio.run(journey())
    # EXACT key order per tool — plan §5 “Data contract” (Hyrum/ADR-005).
    # F4.2 beta.17: final additive `files` only with binaries/problems in the pass.
    assert shapes["index_refresh"] in (REFRESH_FIELDS, [*REFRESH_FIELDS, "files"])
    assert shapes["search"] == SEARCH_TOP_LEVEL_FIELDS
    assert shapes["rag_status"] == RAG_STATUS_BLOCKS
    assert shapes["add_source"] == ADD_SOURCE_FIELDS


# --- on error: is_error + canonical JSON, NEVER free text ---------------------------------


def test_invalid_search_arguments_return_json_validation_error_on_the_wire(
    contract_vault: tuple[Path, Path],
) -> None:
    """Invalid args (`top_k`, `..`/absolute/empty globs) → `VALIDATION_ERROR` JSON on the wire.

    Each case comes out with `is_error = true` and parseable `content[0].text` with the
    LEGACY shape `{error:{code,message,details}}` (plan §Taxonomy) — the
    `wire_payload` result would already have failed the test if the text
    were prose.
    """
    vault, models_link = contract_vault
    env = server_env(vault, models_link)

    async def calls() -> dict[str, tuple[CallToolResult, dict[str, object]]]:
        out: dict[str, tuple[CallToolResult, dict[str, object]]] = {}
        async with running_server(env) as session:
            for name, arguments in INVALID_SEARCH_ARGUMENTS.items():
                result = await session.call_tool("search", arguments)
                out[name] = (result, wire_payload(result))
        return out

    for name, (result, payload) in asyncio.run(calls()).items():
        assert result.is_error, name
        assert list(payload) == ["error"], name
        error = payload["error"]
        assert list(error) == ["code", "message", "details"], name
        assert error["code"] == "VALIDATION_ERROR", name
        assert isinstance(error["message"], str) and error["message"], name
        assert error["details"] is None, name


def test_missing_index_answers_index_empty_as_json_error(tmp_path: Path) -> None:
    """Vault WITHOUT an index with a declared local embedder → legacy `INDEX_EMPTY` on the wire."""
    (tmp_path / "00-resources").mkdir(parents=True)
    _write_toml(
        tmp_path,
        f'[embedding]\nprovider = "local"\nmodel = "{SAMPLE_MODEL}"\n'
        f'revision = "{SAMPLE_REVISION}"\n',
    )  # no default: the scenario declares its model; INDEX_EMPTY loads no weights
    env = server_env(tmp_path)  # no model env: INDEX_EMPTY must not load weights

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error
    assert list(payload) == ["error"]
    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INDEX_EMPTY"
    assert error["message"] == "El índice no existe; ejecute index_refresh()."
    assert error["details"] is None


@pytest.mark.parametrize("tool", ["search", "index_refresh", "add_source", "rag_status"])
def test_escaping_model_dir_returns_validation_error_on_the_wire(tmp_path: Path, tool: str) -> None:
    """`MODEL_DIR` with `..` ⇒ `VALIDATION_ERROR` on the wire for all FOUR tools (B′).

    S1 e2e gap: the child's `MODEL_DIR` env escapes the vault and `load_config`
    raises `ModelDirError` (`ValueError`) in every tool that consults it — `search`
    via `embedder_available`, `index_refresh`/`add_source` via the roots,
    `rag_status` via the config seam. The shared guard (`internal_guard`)
    must translate it to canonical `VALIDATION_ERROR` before the generic
    `except Exception` — never `INTERNAL`: parseable JSON in `content[0].text` with
    `is_error = true`, no free text.
    """
    (tmp_path / "00-resources").mkdir()
    source = tmp_path / "00-resources" / "origen.md"
    source.write_text("# Origen\n", encoding="utf-8")
    env = server_env(tmp_path)
    env[MODEL_DIR_ENV] = "../fuera"  # `..` segments: vault escape (B′)
    arguments: dict[str, object] = {
        "search": {"query": GOLDEN_QUERY},
        "index_refresh": {},
        "add_source": {"uri": source.as_uri()},
        "rag_status": {},
    }[tool]

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool(tool, arguments)
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error, payload
    assert list(payload) == ["error"]
    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "VALIDATION_ERROR"
    assert "MODEL_DIR" in str(error["message"]), error
    assert error["details"] is None


def test_canonical_model_dir_symlink_is_accepted_on_the_wire(
    contract_vault: tuple[Path, Path],
) -> None:
    """`MODEL_DIR=".tepochcalli/models"` with that path as a symlink to another disk ⇒ not an.

    escape.

    S1 regression: the payload declares the canonical default and the fixture meets it by symlink
    (benchmarks and models the user moves outside the vault); `rag_status` answers `valid: true`
    with the canonical `model_dir`, never `VALIDATION_ERROR`.
    """
    vault, models_link = contract_vault
    assert models_link.is_symlink(), "the fixture links .tepochcalli/models outside the vault"
    env = server_env(vault, models_link)
    env[MODEL_DIR_ENV] = ".tepochcalli/models"

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("rag_status", {})
            return result, wire_payload(result)

    result, status = asyncio.run(call())
    assert not result.is_error, status
    assert status["config"] == {
        "path": ".tepochcalli/tepochcalli.toml",
        "model_dir": ".tepochcalli/models",
        "valid": True,
        "problems": [],
        "unknown_env": [],
        "extraction": {
            "max_file_bytes": 104_857_600,
            "max_total_chars": 20_000_000,
            "max_output_chars": 10_000_000,
        },
    }


# --- degraded installation (output 5 / D15): T8's end-to-end AC ------------------------


def test_degraded_install_returns_e_no_embedder_and_degraded_rag_status(tmp_path: Path) -> None:
    """`provider = "none"` ⇒ `search`/`index_refresh` = `E_NO_EMBEDDER` and degraded `rag_status`.

    The `health.fix_hint` is the literal of spec §rag_status. End-to-end over
    the real process: the precedence `E_NO_EMBEDDER` >
    `INDEX_EMPTY` is proven HERE (the vault has not even a db) — the
    vault rule forces the agent to report the guide, not the raw error.
    """
    _write_toml(tmp_path, '[embedding]\nprovider = "none"\n')
    (tmp_path / "00-resources").mkdir()  # the default `index_refresh()` requires the root (T8)
    env = server_env(tmp_path)  # degradation must never load weights

    async def journey() -> tuple[
        CallToolResult,
        dict[str, object],
        CallToolResult,
        dict[str, object],
        CallToolResult,
        dict[str, object],
    ]:
        async with running_server(env) as session:
            status_result = await session.call_tool("rag_status", {})
            status = wire_payload(status_result)
            search_result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            search = wire_payload(search_result)
            refresh_result = await session.call_tool("index_refresh", {})
            refresh = wire_payload(refresh_result)
            return status_result, status, search_result, search, refresh_result, refresh

    status_result, status, search_result, search, refresh_result, refresh = asyncio.run(journey())

    # rag_status: 4 exact blocks, degraded with its guide and ADR-030 ceiling (D7.3).
    assert not status_result.is_error
    assert list(status) == RAG_STATUS_BLOCKS
    for block, keys in RAG_STATUS_INNER_KEYS.items():
        assert list(status[block]) == keys, block
    assert status["embedder"] == {
        "mode": "none",
        "model": None,
        "dims": None,
        "provider": None,
        "trust_remote_code": False,
    }
    assert status["index"] == {
        "rows": 0,
        "model_matches_config": True,
        "last_refresh": None,
        "db_size_bytes": 0,
        "last_refresh_roots": [],
        "available_roots": ["00-resources"],
        "configured_roots": ["00-resources"],
    }
    assert status["health"] == {
        "state": "degraded",
        "reason": "E_NO_EMBEDDER",
        # Literal of the “install with Configure later” example of
        # spec-mcp-server §rag_status — the vault rule forces reporting
        # THIS text (anchored in the spec, not in `errors.FIX_NO_EMBEDDER`).
        "fix_hint": "Ejecuta `uvx tepochcalli config embedder` y luego `index_refresh()`",
    }
    assert (
        budget.estimate_tokens(json.dumps(status, ensure_ascii=False))
        < budget.RAG_STATUS_TOKEN_CEILING
    )

    # search: E_NO_EMBEDDER on the wire — it precedes INDEX_EMPTY (vault with no db).
    assert search_result.is_error
    assert search == errors.no_embedder(), "payload byte for byte equal to the domain constructor"
    assert list(search["error"]) == ["code", "message", "fix_hint"]

    # index_refresh: also an emitter (spec §Codes) — with no embedder there is no Δ cycle.
    assert refresh_result.is_error
    assert refresh == errors.no_embedder()


def _resources_paths(vault: Path) -> set[str]:
    """Snapshot of paths under `00-resources/` (vault-relative) — proof of NO writing."""
    resources = vault / "00-resources"
    if not resources.is_dir():
        return set()
    return {path.relative_to(vault).as_posix() for path in resources.rglob("*")}


def test_degraded_install_add_source_returns_e_no_embedder_and_writes_nothing(
    tmp_path: Path,
) -> None:
    """`provider = "none"` ⇒ `add_source` = `E_NO_EMBEDDER` and ZERO writing (spec §Codes).

    spec-mcp-server.md:151 requires `E_NO_EMBEDDER` for `search`, `index_refresh`
    **and `add_source`**; the neighbouring test walks the first two and leaves out the
    third. End-to-end against the real process, with a `file:` source
    INSIDE the vault that DOES exist: if the cut were missing, the real conversion
    would write the `.md` and the refresh would fail later (masking the
    correct code with `INTERNAL`). Hence both halves are asserted here:
    the dialect on the wire AND the absent side effect.
    """
    _write_toml(tmp_path, '[embedding]\nprovider = "none"\n')
    staging = tmp_path / "staging"
    staging.mkdir()
    source = staging / "degradado.md"
    source.write_text("# Degradado\n\nfuente real dentro del vault\n", encoding="utf-8")
    before = _resources_paths(tmp_path)
    env = server_env(tmp_path)  # degradation must never load weights

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("add_source", {"uri": source.as_uri()})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())

    assert result.is_error
    assert payload == errors.no_embedder(), "payload byte for byte equal to the domain constructor"
    assert _resources_paths(tmp_path) == before, "with no embedder NOTHING written in 00-resources/"
    assert not (tmp_path / "00-resources" / "_inbox").exists(), "not even the destination exists"


# --- the E_* CROSSING the process: real scenario by code and by stdio -----------------


def test_api_auth_travels_the_wire_from_search_on_litellm_without_key(
    contract_vault: tuple[Path, Path],
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """D6-5 paid: `E_API_AUTH` ON THE WIRE — real process, litellm WITHOUT a key, zero network.

    The per-code contract test debt D6-5 declared with no isolated RED (T6's
    `-k` pattern matched nothing): here the call goes out over stdio against
    `python -m tepochcalli_mcp` and the dialect is asserted exactly as the
    harness receives it — JSON in `content[0].text`, `is_error = true`, ONLY the
    name of the env var and never a key value. The key check is local: the
    child starts with the `nonet` canary and dials nothing.
    """
    vault, models_link = contract_vault
    clone = _cloned_vault(vault, tmp_path)
    _write_toml(clone, f'[embedding]\nprovider = "litellm"\nmodel = "{SAMPLE_MODEL}"\n')
    # BEFORE mounting the env: the child inherits `os.environ` without the key.
    monkeypatch.delenv(DEFAULT_ENV_NAME_API_KEY, raising=False)
    env = server_env(clone, models_link)

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error
    assert list(payload) == ["error"]
    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_API_AUTH"
    assert DEFAULT_ENV_NAME_API_KEY in error["message"], "names WHICH key (actionable)"
    assert error["fix_hint"] == errors.FIX_API_AUTH
    assert "sk-" not in result.content[0].text, "never a key value on the wire"


def test_model_mismatch_travels_the_wire_without_crossing_dims(
    contract_vault: tuple[Path, Path],
    tmp_path: Path,
) -> None:
    """`E_MODEL_MISMATCH` on the wire + legacy alias in `details` — search does NOT cross dims."""
    vault, _models_link = contract_vault
    clone = _cloned_vault(vault, tmp_path)
    _write_toml(
        clone,
        f'[embedding]\nprovider = "local"\nmodel = "modelo-de-otra-vida"\n'
        f'revision = "{SAMPLE_REVISION}"\n',
    )
    # NO model env: the mismatch precedes any embed — if it loaded weights,
    # the missing cache would leave it at `E_OFFLINE_NO_CACHE` and the test would fail.
    env = server_env(clone)

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error
    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert "modelo-de-otra-vida" in error["message"]
    assert SAMPLE_MODEL in error["message"]
    assert error["fix_hint"] == errors.FIX_MODEL_MISMATCH
    # Anchor to spec §INDEX_STALE_MODEL (beta.23: `index_refresh()` rebuilds):
    # without this the fix text travels self-referenced and a silent derivation
    # of the literal would pass unnoticed (the unit read only non-empty for this code).
    assert "index_refresh()" in error["fix_hint"]
    assert "reindex --confirm" not in error["fix_hint"]
    assert error["details"] == {"legacy_code": "INDEX_STALE_MODEL"}


def test_offline_without_cache_travels_the_wire_as_e_offline_no_cache(
    contract_vault: tuple[Path, Path],
    tmp_path: Path,
) -> None:
    """Snapshot with the expected files but UNREADABLE + offline ⇒ `E_OFFLINE_NO_CACHE`.

    T6: the snapshot's absence or missing weights is `E_MODEL_INVALID` (more
    precise, TD-29); this case keeps the `E_OFFLINE_NO_CACHE` contract for a
    snapshot that **passes** the cheap check (manifest + weights file) and
    still cannot be loaded with no network: the weights are garbage, not a model. The child
    runs with `HF_HUB_OFFLINE=1` and an empty `HF_HOME`.
    """
    vault, _models_link = contract_vault
    clone = _cloned_vault(vault, tmp_path, empty_models=True)
    stable = clone / ".tepochcalli" / "models" / f"{model_slug(SAMPLE_MODEL)}@{SAMPLE_REVISION}"
    stable.mkdir()
    (stable / "config.json").write_text("{}", encoding="utf-8")
    (stable / "model.safetensors").write_bytes(b"no es un safetensors")  # it is not a valid model
    # empty HF_HOME + HF_HUB_OFFLINE=1 (server_env sets it with model_cache):
    # the local load fails against a cache with no loadable model and NO network attempt.
    env = server_env(clone, clone / ".tepochcalli" / "models")

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error
    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_OFFLINE_NO_CACHE"
    assert error["fix_hint"] == errors.FIX_OFFLINE_NO_CACHE


def test_model_that_cannot_be_materialized_travels_the_wire_as_e_model_invalid(
    contract_vault: tuple[Path, Path],
    tmp_path: Path,
) -> None:
    """EMPTY cache with no offline mode ⇒ `E_MODEL_INVALID` — and zero sockets by construction.

    It is the other half of the T6 pair (offline vs invalid): with the offline flags
    removed the classifier must land on `E_MODEL_INVALID`. So as not to depend
    on huggingface_hub's wall-clock backoff (retries of up to ~25 s that
    would break the suite's anti-flake rule) nor open a single socket, the
    child starts with `HF_ENDPOINT` on a non-http scheme: httpx raises
    `UnsupportedProtocol` BEFORE any I/O — determinism with no sleeps and
    zero network stronger than the canary itself.
    """
    vault, _models_link = contract_vault
    clone = _cloned_vault(vault, tmp_path, empty_models=True)
    env = server_env(clone, clone / ".tepochcalli" / "models")
    env.pop("HF_HUB_OFFLINE", None)
    env.pop("TRANSFORMERS_OFFLINE", None)
    env["HF_ENDPOINT"] = "ftp://tepochcalli.invalid"

    async def call() -> tuple[CallToolResult, dict[str, object]]:
        async with running_server(env) as session:
            result = await session.call_tool("search", {"query": GOLDEN_QUERY})
            return result, wire_payload(result)

    result, payload = asyncio.run(call())
    assert result.is_error
    error = payload["error"]
    assert list(error) == ["code", "message", "fix_hint"]
    assert error["code"] == "E_MODEL_INVALID", payload
    assert error["fix_hint"] == errors.FIX_MODEL_INVALID


# --- path_filter: VALID globs with the 00-resources/ prefix ---------------------------------


def test_valid_path_filter_globs_prefilter_results_on_the_wire(
    contract_vault: tuple[Path, Path],
) -> None:
    """Valid glob under `00-resources/` really prefilters; no match ⇒ empty WITHOUT error."""
    vault, models_link = contract_vault
    env = server_env(vault, models_link)

    async def calls() -> dict[str, dict[str, object]]:
        out: dict[str, dict[str, object]] = {}
        async with running_server(env) as session:
            unfiltered = await session.call_tool("search", {"query": FILTER_QUERY, "top_k": 8})
            out["general"] = wire_payload(unfiltered)
            filtered = await session.call_tool(
                "search",
                {"query": FILTER_QUERY, "top_k": 8, "path_filter": "00-resources/sub/*"},
            )
            out["filtered"] = wire_payload(filtered)
            no_match = await session.call_tool(
                "search",
                {"query": FILTER_QUERY, "path_filter": "00-resources/no-existe/*.md"},
            )
            out["no_match"] = wire_payload(no_match)
        return out

    payloads = asyncio.run(calls())

    general = payloads["general"]["results"]
    assert general, "with no filter, the indexed vault answers"
    assert any(not str(item["source_path"]).startswith("00-resources/sub/") for item in general), (
        "with no filter, results must exist outside sub/ (otherwise prefilter is vacuous)"
    )

    filtered = payloads["filtered"]["results"]
    assert filtered, "00-resources/sub/* must return the nested note"
    assert all(str(item["source_path"]).startswith("00-resources/sub/") for item in filtered)

    assert payloads["no_match"]["results"] == [], "valid glob with no match: empty, not an error"
    assert "error" not in payloads["no_match"]
