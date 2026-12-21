"""T4: `rag_status` handler — 4 frozen blocks, actionable health and <250 tokens (plan §6).

Sources of truth:

* tasks/plan.md §6 T4 AC + tasks/todo.md T4.
* specs/spec-mcp-server.md §Tool `rag_status` — the TWO JSON examples are the
literal reference of the shape; §Token budget (<250 by construction
since [ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md),
Accepted 2026-12-17: `config.extraction` adds 26 measured tokens; the 220
ceiling of [ADR-025](../../../../docs/adr/deprecated/adr-025-techo-rag-status-220.md) is
superseded at that point).
* ADR-007/D7.3 — `reason` exclusively from the `E_*` taxonomy; before any
`E_*` the agent calls this tool and reports the exact `fix_hint`.

Contract decisions (equal in the handler's docstring and in the
tool's description, which is what the agent reads):

* `mode`: `litellm` ⇒ `api`, `local` ⇒ `local`; `none` only with a hand-built
`Config` — the real loader does not admit it until T6/D15. The source is
`embedder.mode`, the SAME one `is_available` derives from (T3 seam).
* `provider`: `null` in `local` and `none` (LITERAL spec examples); in
`api` = `config.embedding.provider` (today it can only be `litellm`: the only thing
the D11 config can name).
* `dims`: `null` — with no default model (ADR-020/C5.5) the tool knows no
dims of any embedder without loading it nor asking the network; the shape is kept.
* `model_matches_config` = `models ⊆ {config.model}`: EMPTY INDEX ⇒ true
(literal spec example: `rows: 0` with `matches: true`); with rows ⇒
all of the expected model — equivalent to the AC's `==` in the only non-
empty case.
* `config.valid` = **the toml could be read and parsed**; `false` ONLY if it exists
and is malformed/unreadable; ABSENT ⇒ `true` (optional file, canonical defaults
— “exists” alone means nothing, hence it is not an existence
check: the loader never fails).
* `health`: `none` ⇒ `degraded`+`E_NO_EMBEDDER` (precedence) ⇒ mismatch ⇒
`degraded`+`E_MODEL_MISMATCH` ⇒ otherwise `ok`/`null`/`null`. `reason` only
admits `E_*`, so an EMPTY index with a healthy embedder is `ok` (no
`E_*` applies). `config.valid` does not degrade health: it is informative.
"""

from __future__ import annotations

import asyncio
import json
import logging
from pathlib import Path

import pytest
from tepochcalli_flow.config import (
    CONFIG_RELPATH,
    Config,
    EmbeddingConfig,
    ExtractionConfig,
    load_config,
)
from tepochcalli_mcp import budget, embedder, errors
from tepochcalli_mcp.diagnostics import Problem
from tepochcalli_mcp.tools import json_result
from tepochcalli_mcp.tools import rag_status as status_handler

SAMPLE_MODEL = "paraphrase-multilingual-MiniLM-L12-v2"
"""Sample model declared by the fixture, NOT a product default."""

SANE_META: status_handler.IndexMeta = {
    "rows": 5,
    "models": {SAMPLE_MODEL},
    "last_refresh": "2026-10-21T14:32:10+00:00",
    "db_size_bytes": 18_400_000,
}


def _config(
    *,
    provider: str = "local",
    model: str = SAMPLE_MODEL,
    trust_remote_code: bool = False,
    extraction: ExtractionConfig | None = None,
    api_base: str | None = None,
    last_probe_dims: int = 0,
    last_probe_latency_ms: int = 0,
) -> Config:
    """Hand-built config — the real loader cannot express `none` (D15/T6)."""
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider=provider,
            model=model,
            trust_remote_code=trust_remote_code,
            api_base=api_base,
            last_probe_dims=last_probe_dims,
            last_probe_latency_ms=last_probe_latency_ms,
        ),
        extraction=extraction if extraction is not None else ExtractionConfig(),
    )


def _call(
    *,
    config: Config | None = None,
    meta: status_handler.IndexMeta | None = None,
    config_valid: bool = True,
    meta_error: Exception | None = None,
    last_refresh_roots: tuple[str, ...] = (),
    available_roots: tuple[str, ...] = ("00-resources",),
    configured_roots: tuple[str, ...] = ("00-resources",),
    problems: tuple[Problem, ...] = (),
    unknown_env: tuple[str, ...] = (),
    conversion_in_progress: bool = False,
) -> dict[str, object]:
    """Invoke the handler in its own loop with double seams (each test, isolated)."""
    resolved = config if config is not None else _config()
    resolved_meta = meta if meta is not None else SANE_META

    async def _meta_seam() -> status_handler.IndexMeta:
        if meta_error is not None:
            raise meta_error
        return resolved_meta

    return asyncio.run(
        status_handler.rag_status(
            config_factory=lambda: resolved,
            vault_root=lambda: Path("/vault"),
            index_meta=_meta_seam,
            config_valid=lambda: config_valid,
            last_refresh_roots=lambda: last_refresh_roots,
            available_roots=lambda: available_roots,
            configured_roots=lambda: configured_roots,
            problems=lambda: problems,
            unknown_env=lambda: unknown_env,
            conversion_in_progress=lambda: conversion_in_progress,
        )
    )


# --- frozen shape: 4 blocks, exact order --------------------------------------


def test_four_blocks_with_exact_key_order_inside_each_block() -> None:
    """Literal shape of spec §rag_status: 4 blocks and per-block key order."""
    payload = _call()

    assert list(payload) == ["embedder", "index", "config", "health"]
    assert list(payload["embedder"]) == [  # type: ignore[arg-type]
        "mode",
        "model",
        "dims",
        "provider",
        "trust_remote_code",
    ]
    assert list(payload["index"]) == [
        "rows",
        "model_matches_config",
        "last_refresh",
        "db_size_bytes",
        "last_refresh_roots",
        "available_roots",
        "configured_roots",
    ]
    assert list(payload["config"]) == [
        "path",
        "model_dir",
        "valid",
        "problems",
        "unknown_env",
        "extraction",
    ]
    assert list(payload["health"]) == ["state", "reason", "fix_hint"]


def test_sane_install_reports_ok_with_the_spec_values() -> None:
    """Healthy install (spec example 1): ok/null/null + derived index block."""
    payload = _call()

    embedder = payload["embedder"]
    assert embedder["mode"] == "local"  # type: ignore[index]
    assert embedder["model"] == SAMPLE_MODEL
    assert embedder["dims"] is None  # no default, the tool knows no dims
    assert embedder["provider"] is None  # literal ex.: local ⇒ null provider
    assert embedder["trust_remote_code"] is False  # record, not authorization
    index = payload["index"]
    assert index["rows"] == 5
    assert index["model_matches_config"] is True
    assert index["last_refresh"] == SANE_META["last_refresh"]  # derived, passthrough
    assert index["db_size_bytes"] == 18_400_000
    health = payload["health"]
    assert health == {"state": "ok", "reason": None, "fix_hint": None}


def test_index_reports_the_session_roots_and_the_available_roots() -> None:
    """AC (e)/(j): the session's `last_refresh_roots` and the vault's `available_roots` (D67).

    Beta.15: additive `configured_roots` echoes the `INDEXER_DIR` set
    even if it differs from the `available_roots` inventory — both coexist.
    """
    payload = _call(
        last_refresh_roots=("materiales", "documentos"),
        available_roots=("00-resources", "documentos", "materiales"),
        configured_roots=("materiales", "documentos"),
    )

    index = payload["index"]
    assert index["last_refresh_roots"] == ["materiales", "documentos"]  # type: ignore[index]
    assert index["available_roots"] == ["00-resources", "documentos", "materiales"]  # type: ignore[index]
    assert index["configured_roots"] == ["materiales", "documentos"]  # type: ignore[index]


def test_index_roots_are_empty_before_any_refresh() -> None:
    """With no refresh in the session ⇒ `last_refresh_roots: []` (in memory, not persisted)."""
    payload = _call(last_refresh_roots=())

    assert payload["index"]["last_refresh_roots"] == []  # type: ignore[index]


def test_config_path_is_the_relative_toml_literal() -> None:
    """`config.path` relative BY CONSTRUCTION — the exact literal of the spec."""
    payload = _call()

    config_block = payload["config"]
    assert config_block == {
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


def _write_toml(tmp_path: Path, text: str) -> None:
    """Write the fixture's `tepochcalli.toml` under the temporary vault."""
    path = tmp_path / CONFIG_RELPATH
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def test_extraction_reports_engine_defaults_when_section_absent(tmp_path: Path) -> None:
    """With no `[extraction]`: the wire carries the engine's effective defaults, last in.

    `config`.
    """
    payload = _call(config=load_config(tmp_path))

    config_block = payload["config"]
    assert config_block["extraction"] == {  # type: ignore[index]
        "max_file_bytes": 104_857_600,
        "max_total_chars": 20_000_000,
        "max_output_chars": 10_000_000,
    }
    assert list(config_block)[-1] == "extraction"  # type: ignore[arg-type]


def test_extraction_valid_override_via_load_config_is_echoed_exactly(tmp_path: Path) -> None:
    """Valid TOML override ⇒ the wire echoes the effective integers (post-sanitization)."""
    _write_toml(
        tmp_path,
        "[extraction]\n"
        "max_file_bytes = 209715200\n"
        "max_total_chars = 30000000\n"
        "max_output_chars = 15000000\n",
    )

    payload = _call(config=load_config(tmp_path))

    assert payload["config"]["extraction"] == {  # type: ignore[index]
        "max_file_bytes": 209_715_200,
        "max_total_chars": 30_000_000,
        "max_output_chars": 15_000_000,
    }


def test_extraction_invalid_override_falls_back_in_log_only(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    """`max_total_chars = -1` ⇒ field default + warning in the LOG; `problems` stays `[]`.

    Current, stated limitation (ADR-030): `[extraction]` loader warnings are
    NOT surfaced into `config.problems[]` — they live only
    in the log — so `valid` stays `true` and `problems` empty.
    """
    caplog.set_level(logging.WARNING, logger="tepochcalli_flow.config")
    _write_toml(tmp_path, "[extraction]\nmax_total_chars = -1\n")

    config = load_config(tmp_path)  # the loader never raises over this section
    payload = _call(config=config)

    assert payload["config"]["extraction"]["max_total_chars"] == 20_000_000  # type: ignore[index]
    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == []  # type: ignore[index]
    assert any("max_total_chars" in record.message for record in caplog.records), (
        "log warning naming the rejected field"
    )


def test_config_problems_flip_valid_false_and_are_listed_verbatim() -> None:
    """A bad `INDEXER_DIR` ⇒ `valid: false` and the message in `problems` (diagnostics)."""
    message = "INDEXER_DIR: 'documentos' no existe (¿'documentos'?)"
    payload = _call(problems=(Problem(message, blocking=True),), unknown_env=("INDEXER_DRI",))

    config_block = payload["config"]
    assert config_block["valid"] is False  # type: ignore[index]
    assert config_block["problems"] == [message]  # type: ignore[index]
    assert config_block["unknown_env"] == ["INDEXER_DRI"]  # type: ignore[index]
    assert payload["health"]["state"] == "ok"  # type: ignore[index]


def test_accepted_model_dir_warning_keeps_valid_true() -> None:
    """An accepted-path WARNING does not invalidate: `valid: true` with the message in.

    `problems`.
    """
    message = "MODEL_DIR: 'mis-modelos' fuera de .tepochcalli/ (se usa igual)"
    payload = _call(problems=(Problem(message, blocking=False),))

    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == [message]  # type: ignore[index]


def test_advisory_severity_is_structural_not_a_text_suffix() -> None:
    """`valid` depends on `Problem.blocking`, not on the text: rewriting it does not change it."""
    message = "cualquier texto nuevo sin el sufijo histórico"
    payload = _call(problems=(Problem(message, blocking=False),))

    assert payload["config"]["valid"] is True  # type: ignore[index]
    assert payload["config"]["problems"] == [message]  # type: ignore[index]


def test_empty_index_is_ok_with_null_last_refresh() -> None:
    """Empty index + healthy embedder ⇒ `ok` (no `E_*` applies) and `last_refresh: null`."""
    payload = _call(meta={"rows": 0, "models": set(), "last_refresh": None, "db_size_bytes": 0})

    index = payload["index"]
    assert index["rows"] == 0
    assert index["model_matches_config"] is True, "empty ⇒ true (literal spec ex.)"
    assert index["last_refresh"] is None
    assert index["db_size_bytes"] == 0
    assert payload["health"] == {"state": "ok", "reason": None, "fix_hint": None}


# --- the AC's 3 states (healthy / no embedder / different model) ---------------------


def test_no_embedder_state_is_degraded_with_the_exact_fix_hint() -> None:
    """`none` mode ⇒ `degraded` + `E_NO_EMBEDDER` + the spec's literal fix_hint.

    Proven with a hand-built `Config` (the seam): `flow/config.py`'s loader
    — FORBIDDEN until T6/D15 — cannot yet express `none`.
    """
    payload = _call(config=_config(provider="none"))

    assert payload["embedder"] == {
        "mode": "none",
        "model": None,
        "dims": None,
        "provider": None,
        "trust_remote_code": False,
    }  # spec literal ex. 2 + additive field
    assert payload["health"] == {
        "state": "degraded",
        "reason": "E_NO_EMBEDDER",
        "fix_hint": "Run `uvx tepochcalli config embedder` and then `index_refresh()`",
    }


def test_model_mismatch_state_is_degraded_with_legacy_fix_hint() -> None:
    """Rows of ANOTHER model ⇒ `degraded` + `E_MODEL_MISMATCH`, with no dims crossing."""
    meta: status_handler.IndexMeta = {
        "rows": 3,
        "models": {"modelo-viejo"},
        "last_refresh": "2026-10-21T14:32:10+00:00",
        "db_size_bytes": 4096,
    }

    payload = _call(meta=meta)

    assert payload["index"]["model_matches_config"] is False  # type: ignore[index]
    health = payload["health"]
    assert health["state"] == "degraded"  # type: ignore[index]
    assert health["reason"] == "E_MODEL_MISMATCH"  # type: ignore[index]
    assert health["fix_hint"] == errors.FIX_MODEL_MISMATCH  # type: ignore[index]


def test_no_embedder_takes_precedence_over_model_mismatch() -> None:
    """Precedence: with no embedder, the provider's `E_*` wins even if the index is stale."""
    meta: status_handler.IndexMeta = {
        "rows": 3,
        "models": {"modelo-viejo"},
        "last_refresh": None,
        "db_size_bytes": 0,
    }

    payload = _call(config=_config(provider="none"), meta=meta)

    assert payload["health"]["reason"] == "E_NO_EMBEDDER"  # type: ignore[index]


def test_config_valid_false_is_informational_and_never_degrades_health() -> None:
    """`valid: false` (malformed toml) does NOT degrade health: no `E_*` covers it."""
    payload = _call(config_valid=False)

    assert payload["config"]["valid"] is False
    assert payload["health"]["state"] == "ok"  # type: ignore[index]


# --- mode/provider/dims mapping (T3's and this tool's source) -------------------------


def test_mode_maps_loader_values_to_the_d7_3_vocabulary() -> None:
    """`litellm` ⇒ `api`; `local` ⇒ `local`; `none` (hand-built Config) ⇒ `none`.

    The SINGLE source is `embedder.mode` — `is_available` derives from it (T3's
    precedence seam), so both tools read the same fact.
    """
    assert embedder.mode(_config()) == "local"
    assert embedder.mode(_config(provider="litellm")) == "api"
    assert embedder.mode(_config(provider="none")) == "none"


def test_provider_is_null_except_in_api_mode_where_it_names_the_config_key() -> None:
    """spec: `null` in local/none; in api, the key the config may name."""
    assert status_handler._provider_of("local", _config()) is None
    assert status_handler._provider_of("none", _config(provider="none")) is None
    assert status_handler._provider_of("api", _config(provider="litellm")) == "litellm"


def test_dims_are_never_invented() -> None:
    """C5.5: with no default model, the `embedder` block reports `dims: null` in every mode."""
    for provider in ("local", "litellm", "none"):
        embedder_block = _call(config=_config(provider=provider))["embedder"]
        assert embedder_block["dims"] is None  # type: ignore[index]


def test_trust_remote_code_is_additive_and_read_from_config() -> None:
    """The field is additive: `dims` stays null and no previous key moves."""
    payload = _call(config=_config(trust_remote_code=True))

    embedder_block = payload["embedder"]
    assert embedder_block["trust_remote_code"] is True
    assert embedder_block["dims"] is None
    assert list(embedder_block) == ["mode", "model", "dims", "provider", "trust_remote_code"]  # type: ignore[arg-type]


# --- budget: <250 tokens (D7.3: cheap by design; ADR-030) -----------------------


def test_payload_stays_under_250_tokens_in_every_state() -> None:
    """The states under §Budget's ceiling (aliases: `..._220_...`, `..._200_...`).

    [ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md) (Accepted
    2026-12-17): `config.extraction` adds 26 measured tokens and the corrected
    diagnostic state (with real `Problem`s) measures 240 with the fragment —
    ADR-025's 220 ceiling no longer fits. Step-0 measurement (real estimator):
    healthy 192 · none 203 · mismatch 215 · 3 roots 217 · diagnostic 240.
    """
    for payload in (
        _call(),
        _call(config=_config(provider="none")),
        _call(
            meta={"rows": 3, "models": {"modelo-viejo"}, "last_refresh": None, "db_size_bytes": 0}
        ),
        # T8: three roots in both arrays stay under the ceiling (no trimming).
        # Beta.15: `configured_roots` with three roots also fits (<250).
        _call(
            last_refresh_roots=("00-resources", "documentos", "materiales"),
            available_roots=("00-resources", "documentos", "materiales"),
            configured_roots=("00-resources", "documentos", "materiales"),
        ),
        # Diagnostics: 3 problems (the cap) + 3 unknown variables stay under the ceiling.
        # REAL `Problem`s: passing `str` made `AttributeError` → INTERNAL and the
        # pin measured the error (57 tokens), not the diagnostic (214 with no fragment).
        _call(
            problems=(
                Problem("INDEXER_DIR: 'documentos' no existe (¿'documentos'?)"),
                Problem("INDEXER_DIR: fuera del vault: '/etc'"),
                Problem("TEPOCHCALLI_TOP_K: 'cinco' fuera de [1,20]"),
            ),
            unknown_env=("INDEXER_DRI", "TEPOCHALLI_ROOT", "TEPOCHALLI_TOPX"),
        ),
        # `[extraction]` override (9/8/8 digits): same cost as the defaults.
        _call(
            config=_config(
                extraction=ExtractionConfig(
                    max_file_bytes=209_715_200,
                    max_total_chars=30_000_000,
                    max_output_chars=15_000_000,
                )
            )
        ),
        # Beta.17 with extraction: host + last probe + conversion in progress, all present.
        _call(
            config=_config(
                provider="litellm",
                model="modelo-api",
                api_base="https://opencode.ai/inference/go/openai/v1",
                last_probe_dims=1024,
                last_probe_latency_ms=250,
            ),
            meta={
                "rows": 5,
                "models": {"modelo-api"},
                "last_refresh": "2026-10-21T14:32:10+00:00",
                "db_size_bytes": 18_400_000,
            },
            conversion_in_progress=True,
        ),
    ):
        cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
        assert cost < budget.RAG_STATUS_TOKEN_CEILING, cost


# --- the shared guard (G1) also covers this handler --------------------------------


def test_unexpected_index_failure_is_canonical_internal() -> None:
    """A failure ≠ ValueError of the index seam ⇒ canonical `INTERNAL` with `is_error`."""
    payload = _call(meta_error=OSError("tabla corrupta con detalle privado"))

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INTERNAL"
    assert "detalle privado" not in error["message"]
