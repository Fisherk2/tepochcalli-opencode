"""F4.3 beta.17 (S7): additive `rag_status` — host, last probe and conversion in progress.

Contract (spec-mcp-server §beta.17 Amendment): `embedder.api_base_host` only if
there is an `api_base` (only the host); `embedder.last_probe` only if there is a probe result
persisted in config; `index.conversion_in_progress` present as `true`
ONLY during a conversion. Everything omitted if absent. Ceiling <250 tokens (ADR-030).
"""

from __future__ import annotations

import asyncio
import json
import logging
import threading
from collections.abc import Awaitable, Callable
from pathlib import Path

from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_mcp import budget
from tepochcalli_mcp.tools import _convert_tail as tail
from tepochcalli_mcp.tools import rag_status as status_handler

SANE_META: status_handler.IndexMeta = {
    "rows": 5,
    "models": {"modelo-api"},
    "last_refresh": "2026-10-21T14:32:10+00:00",
    "db_size_bytes": 18_400_000,
}


def _config(**embedding_overrides: object) -> Config:
    fields: dict[str, object] = {"provider": "litellm", "model": "modelo-api"}
    fields.update(embedding_overrides)
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(**fields),  # type: ignore[arg-type]
    )


async def _call_async(
    *,
    config: Config,
    conversion_in_progress: Callable[[], bool] | None = None,
) -> dict[str, object]:
    async def _meta() -> status_handler.IndexMeta:
        return SANE_META

    seams: dict[str, object] = {
        "config_factory": lambda: config,
        "vault_root": lambda: Path("/vault"),
        "index_meta": _meta,
        "config_valid": lambda: True,
        "last_refresh_roots": lambda: (),
        "available_roots": lambda: ("00-resources",),
        "configured_roots": lambda: ("00-resources",),
        "problems": lambda: (),
        "unknown_env": lambda: (),
    }
    if conversion_in_progress is not None:
        seams["conversion_in_progress"] = conversion_in_progress
    coro: Awaitable[dict[str, object]] = status_handler.rag_status(**seams)  # type: ignore[arg-type]
    return await coro


def _call(
    *,
    config: Config,
    conversion_in_progress: Callable[[], bool] | None = None,
) -> dict[str, object]:
    return asyncio.run(_call_async(config=config, conversion_in_progress=conversion_in_progress))


def test_rag_status_beta17_api_base_host_exposes_only_the_host() -> None:
    """With an `api_base`: only the host (no scheme, port, path nor query)."""
    config = _config(api_base="https://opencode.ai:8443/inference/go/openai/v1?x=1")

    payload = _call(config=config)

    assert payload["embedder"]["api_base_host"] == "opencode.ai"  # type: ignore[index]


def test_rag_status_beta17_api_base_host_omitted_without_valid_base() -> None:
    """With no base, or with a base with no parseable host: the field is omitted (never a.

    new error).
    """
    assert "api_base_host" not in _call(config=_config())["embedder"]  # type: ignore[arg-type]
    assert "api_base_host" not in _call(config=_config(api_base="sin-esquema"))["embedder"]  # type: ignore[arg-type]


def test_rag_status_beta17_last_probe_only_when_persisted() -> None:
    """`last_probe` comes from the fields persisted in config; without them it is omitted."""
    ok = _call(config=_config(last_probe_dims=1024, last_probe_latency_ms=250))
    assert ok["embedder"]["last_probe"] == {"dims": 1024, "latency_ms": 250}  # type: ignore[index]

    failed = _call(config=_config(last_probe_cause="timeout"))
    assert failed["embedder"]["last_probe"] == {"cause": "timeout"}  # type: ignore[index]

    assert "last_probe" not in _call(config=_config())["embedder"]  # type: ignore[arg-type]


def test_rag_status_beta17_conversion_in_progress_only_during_conversion(
    tmp_path: Path,
) -> None:
    """Live flag: present as `true` only while the tail converts (slow fake)."""
    started = threading.Event()

    async def hanging(*_args: object, **_kwargs: object) -> str:
        started.set()
        await asyncio.sleep(60)
        return "# nunca"  # pragma: no cover

    async def scenario() -> tuple[dict[str, object], dict[str, object]]:
        task = asyncio.create_task(
            tail.write_converted(
                run_convert=hanging,
                target=tmp_path / "salida.md",
                source_uri="documentos/lento.docx",
                vault_root=tmp_path,
                tool="convert_document",
                logger=logging.getLogger("test-rag-status-beta17"),
            )
        )
        await asyncio.to_thread(started.wait, 10)
        during = await _call_async(
            config=_config(), conversion_in_progress=tail.conversion_in_progress
        )
        task.cancel()
        try:
            await task
        except asyncio.CancelledError:
            pass
        after = await _call_async(
            config=_config(), conversion_in_progress=tail.conversion_in_progress
        )
        return during, after

    during, after = asyncio.run(scenario())

    assert during["index"]["conversion_in_progress"] is True  # type: ignore[index]
    assert "conversion_in_progress" not in after["index"]  # type: ignore[arg-type]


def test_rag_status_beta17_budget_under_250_with_all_fields_present() -> None:
    """The three additives (+ `config.extraction`) present still stay <250 tokens (ADR-030)."""
    config = _config(
        api_base="https://opencode.ai/inference/go/openai/v1",
        last_probe_dims=1024,
        last_probe_latency_ms=250,
    )

    payload = _call(config=config, conversion_in_progress=lambda: True)

    assert payload["embedder"]["api_base_host"] == "opencode.ai"  # type: ignore[index]
    assert payload["embedder"]["last_probe"] == {"dims": 1024, "latency_ms": 250}  # type: ignore[index]
    assert payload["index"]["conversion_in_progress"] is True  # type: ignore[index]
    cost = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
    assert cost < budget.RAG_STATUS_TOKEN_CEILING, cost
