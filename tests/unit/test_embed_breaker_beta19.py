"""D-ATTEMPTS beta.19 addendum: per-pass W=3 breaker and op timeouts (120 s).

* Breaker state (unit): 3 consecutive failures trip and latch; success
resets consecutive counts but never unlatches; a tripped `check()` raises
the embed-phase failure with the last cause.
* Check in the core body: with the breaker tripped in the context,
`_extract_and_embed` aborts BEFORE extracting (a deliberately nonexistent file:
if the check did not rule, it would fail in extraction/context).
* Timeouts by kwargs/attribute capture (never waiting 120 s): the lifespan's write
op is built with `timeout_seconds=EMBED_TIMEOUT_SECONDS`
(captured at the `_build_embedder` seam, `test_pipeline_integration` lifespan pattern),
the real constructor receives `timeout=120`, and the MCP read factory (`backend._api_op`)
builds with the same 120.
"""

from __future__ import annotations

import asyncio
import logging
import os
import sys
from collections.abc import AsyncIterator, Iterator
from datetime import timedelta
from pathlib import Path
from types import SimpleNamespace

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import app_chunks
from tepochcalli_flow import progress as flow_progress
from tepochcalli_flow.config import (
    EMBED_TIMEOUT_SECONDS,
    Config,
    EmbeddingConfig,
    provider_cause_token,
)
from tepochcalli_flow.models import RefreshReport

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})


@pytest.fixture(autouse=True)
def _scrub_llm_modules() -> Iterator[None]:
    """Real `LiteLLMEmbedder` construction loads `litellm`.

    The session is restored after each test (same pattern as
    `test_flow_embedder_factory`).
    """
    yield
    for name in [n for n in list(sys.modules) if n.split(".")[0] in LLM_MODULES]:
        del sys.modules[name]


# --- 5. breaker state ---------------------------------------------------


def test_breaker_trips_on_third_consecutive_failure_with_last_cause() -> None:
    """2 failures do not trip; the 3rd does, with the last cause in the token."""
    breaker = app_chunks._EmbedBreaker()
    breaker.observe_failure("rate_limited")
    breaker.observe_failure("rate_limited")
    assert breaker.tripped is False
    breaker.check()  # untripped: no-op

    breaker.observe_failure("timeout")

    assert breaker.tripped is True
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        breaker.check()
    assert caught.value.cause_token == "timeout"


def test_breaker_success_resets_consecutive_but_never_unlatches() -> None:
    """Success resets consecutive counts; after tripping it does NOT unlatch nor change.

    the cause.
    """
    breaker = app_chunks._EmbedBreaker()
    breaker.observe_failure("auth")
    breaker.observe_failure("auth")
    breaker.observe_success()
    breaker.observe_failure("auth")
    assert breaker.tripped is False, "2 + success + 1 does not trip (consecutive reset)"
    breaker.check()

    breaker.observe_failure("auth")
    breaker.observe_failure("auth")
    assert breaker.tripped is True
    breaker.observe_success()

    assert breaker.tripped is True, "latching rules over any reset"
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        breaker.check()
    assert caught.value.cause_token == "auth"


# --- 6. pre-extraction check in the core body -----------------------


def test_core_body_aborts_before_extraction_when_breaker_tripped(
    tmp_path: Path,
) -> None:
    """With the breaker tripped in the context, the body aborts with no extraction nor embedding.

    The file does not exist: any path that is not the prior check
    would fail in extraction or in engine context, never with the fixed cause.
    """
    breaker = app_chunks._EmbedBreaker()
    for _ in range(3):
        breaker.observe_failure("rate_limited")
    previous = app_chunks._set_pass_breaker(breaker)
    try:
        with pytest.raises(app_chunks._EmbedPhaseError) as caught:
            asyncio.run(
                app_chunks._extract_and_embed(
                    "cualquiera",
                    tmp_path / "no_existe.md",
                    Config(models_dir=tmp_path),
                )
            )
    finally:
        app_chunks._reset_pass_breaker(previous)

    assert caught.value.cause_token == "rate_limited"


# --- 8. 120 timeouts by capture ----------------------------------------------


def _litellm_config() -> Config:
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(
            provider="litellm",
            model="openai/text-embedding-3-small",
            api_key="sk-fake-adenda",
        ),
    )


def test_write_op_construction_passes_timeout_120_to_the_pin() -> None:
    """`_build_embedder(..., timeout_seconds=EMBED_TIMEOUT_SECONDS)` ⇒ op with a 120 timeout.

    And without the parameter, the pin's default (600 s) intact: the gate passes its
    own timeout=threshold through the same seam.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder

    con_timeout = flow_app._build_embedder(_litellm_config(), timeout_seconds=EMBED_TIMEOUT_SECONDS)
    assert isinstance(con_timeout, LiteLLMEmbedder)
    assert (
        con_timeout._timeout == timedelta(seconds=EMBED_TIMEOUT_SECONDS) == timedelta(seconds=120)
    )

    sin_timeout = flow_app._build_embedder(_litellm_config())
    assert isinstance(sin_timeout, LiteLLMEmbedder)
    assert sin_timeout._timeout == timedelta(minutes=10)


class _RecordingBuilder:
    """Minimal stub of the lifespan's `EnvironmentBuilder` (T6 pattern)."""

    def __init__(self) -> None:
        self.settings = SimpleNamespace(db_path=None)
        self.provided: list[tuple[object, object]] = []

    def provide(self, key: object, value: object) -> None:
        self.provided.append((key, value))

    def set_exception_handler(self, handler: object) -> None:
        self.handler = handler


async def _advance_and_close(lifespan: AsyncIterator[None]) -> None:
    await lifespan.__anext__()
    await lifespan.aclose()


def test_lifespan_builds_write_op_with_embed_timeout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The lifespan passes `timeout_seconds=EMBED_TIMEOUT_SECONDS` when building the op.

    Capture at the `_build_embedder` seam driving the real lifespan with a
    recordable builder (`test_litellm_provider_wires_lifespan...` pattern).
    """
    (tmp_path / ".tepochcalli").mkdir(exist_ok=True)
    (tmp_path / ".tepochcalli" / "tepochcalli.toml").write_text(
        '[embedding]\nprovider = "litellm"\nmodel = "openai/text-embedding-3-small"\n'
        'api_key = "sk-fake-adenda"\n',
        encoding="utf-8",
    )
    monkeypatch.setenv(flow_app.VAULT_ROOT_ENV, str(tmp_path))
    monkeypatch.setenv("COCOINDEX_DB", str(tmp_path / "engine-state"))

    captured: dict[str, object] = {}

    def _capturing_build(config: object, **kwargs: object) -> object:
        captured.update(kwargs)
        return object()

    monkeypatch.setattr(flow_app, "_build_embedder", _capturing_build)
    builder = _RecordingBuilder()
    asyncio.run(_advance_and_close(flow_app.provide_resources(builder)))  # type: ignore[arg-type]

    assert captured.get("timeout_seconds") == EMBED_TIMEOUT_SECONDS == 120
    assert [k for k, _ in builder.provided if k is flow_app.EMBEDDER]


def test_read_op_factory_builds_with_timeout_120() -> None:
    """The MCP read factory (`backend._api_op`) keeps timeout=120 in form 3b.

    N1b (read bounded to 120 s) stays in force in the direct single-shot op that
    replaced the cocoindex op in reading (§beta.20 Amendment): it is no longer
    `LiteLLMEmbedder`, but the construction deadline is the same 120 s.
    """
    from cocoindex.ops.litellm import LiteLLMEmbedder
    from tepochcalli_mcp.backend import _api_op

    op = _api_op("openai/text-embedding-3-small", "sk-fake-adenda", {})

    assert not isinstance(op, LiteLLMEmbedder), "form 3b: with no cocoindex op"
    assert op._timeout == EMBED_TIMEOUT_SECONDS == 120  # type: ignore[attr-defined]


# --- T01 beta.26 (W1 flow): the swallowed embed cause becomes legible --------


class OutOfMemoryError(Exception):
    """Fake torch class name (pinned torch stub: `torch._C.OutOfMemoryError`)."""


class AcceleratorError(Exception):
    """Fake torch class name (pinned torch stub: `torch._C.AcceleratorError`)."""


def _capture_embed_phase_error(inner: BaseException) -> app_chunks._EmbedPhaseError:
    """Wrap `inner` exactly as the embed segment does and capture the wrapper."""
    with pytest.raises(app_chunks._EmbedPhaseError) as caught:
        try:
            raise inner
        except Exception as exc:
            raise app_chunks._EmbedPhaseError("embed phase failed") from exc
    return caught.value


def test_provider_cause_token_recognises_oom_by_class_and_message() -> None:
    """OOM chains tokenise `out_of_memory` by class name or CUDA OOM message."""
    assert provider_cause_token(OutOfMemoryError("allocation failed")) == "out_of_memory"
    assert (
        provider_cause_token(
            AcceleratorError(
                "CUDA error: out of memory. GPU 0 has a total memory of 2048 MiB\n"
                "Search for cudaErrorMemoryAllocation for more information"
            )
        )
        == "out_of_memory"
    )
    wrapped = _capture_embed_phase_error(AcceleratorError("CUDA out of memory"))
    assert provider_cause_token(wrapped) == "out_of_memory"


def test_provider_cause_token_recognises_device_unavailable_chain() -> None:
    """Device-missing chains tokenise `device_unavailable`, never `out_of_memory`."""
    assert (
        provider_cause_token(
            AcceleratorError("CUDA error: no CUDA device available (cudaErrorNoDevice)")
        )
        == "device_unavailable"
    )
    wrapped = _capture_embed_phase_error(RuntimeError("device unavailable: no CUDA device"))
    assert provider_cause_token(wrapped) == "device_unavailable"


def test_provider_cause_token_existing_vocabulary_unchanged() -> None:
    """Guard: the historical closed tokens still classify as before (top-level)."""
    assert provider_cause_token(ConnectionError("sin ruta")) == "network"
    assert provider_cause_token(TimeoutError("tardó")) == "timeout"


def test_embed_phase_error_exposes_cause_token_and_type_keeping_message() -> None:
    """The wrapper exposes the inner cause; message and breaker preset intact."""
    wrapped = _capture_embed_phase_error(AcceleratorError("CUDA out of memory"))
    assert str(wrapped) == "embed phase failed"
    assert wrapped.cause_token == "out_of_memory"
    assert wrapped.cause_type == "AcceleratorError"

    breaker_cut = app_chunks._EmbedPhaseError("embed breaker tripped", cause_token="rate_limited")
    assert breaker_cut.cause_token == "rate_limited"
    assert breaker_cut.cause_type == ""


def test_discarded_detail_scrubs_secret_and_bounds_to_300(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The Discarded detail is the inner cause through `_scrub_secret`, <=300 chars."""
    monkeypatch.setattr(flow_app, "_WRITE_API_KEY", "sk-secret-marker")
    inner = AcceleratorError("CUDA out of memory api_key=sk-secret-marker " + "x" * 400)
    wrapped = _capture_embed_phase_error(inner)

    detail = flow_app._scrub_secret(str(inner))[:300]

    assert wrapped.cause_token == "out_of_memory"
    assert wrapped.cause_type == "AcceleratorError"
    assert len(detail) <= 300
    assert "sk-secret-marker" not in detail
    assert "***" in detail


def test_discarded_embed_failed_warning_logs_inner_cause_scrubbed_and_capped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """`app.py` logs inner cause_type, a secret-scrubbed 300-char detail and cause."""
    secret = "sk-secret-marker"
    monkeypatch.setattr(flow_app, "_WRITE_API_KEY", secret)
    inner = AcceleratorError("CUDA error: out of memory api_key=" + secret + " " + "x" * 400)
    wrapped = _capture_embed_phase_error(inner)
    assert wrapped.cause_type == "AcceleratorError"
    assert wrapped.cause_token == "out_of_memory"

    work = app_chunks._FileWork(relative_path="00-resources/note.md", content_hash="deadbeef")

    class _FakeCoco:
        @staticmethod
        def component_subpath(name: str, key: str) -> str:
            return f"{name}:{key}"

        @staticmethod
        async def use_mount(*_args: object, **_kwargs: object) -> object:
            raise wrapped

        @staticmethod
        async def mount_each(*_args: object, **_kwargs: object) -> None:
            return None

    class _FakeTable:
        def declare_vector_index(self, column: str) -> None:
            return None

        def declare_fts_index(self, column: str) -> None:
            return None

    async def _mount_table_target(*_args: object, **_kwargs: object) -> _FakeTable:
        return _FakeTable()

    async def _indexable_items(
        _vault_root: Path, _roots: object, *, extraction: object = None
    ) -> tuple[
        list[tuple[str, app_chunks._FileWork]],
        int,
        tuple[tuple[str, bool], ...],
        tuple[object, ...],
    ]:
        return ([("00-resources/note.md", work)], 1, (("00-resources/note.md", False),), ())

    async def _table_schema(*_args: object, **_kwargs: object) -> object:
        return object()

    monkeypatch.setattr(flow_app, "coco", _FakeCoco)
    monkeypatch.setattr(flow_app.lancedb, "mount_table_target", _mount_table_target)
    monkeypatch.setattr(flow_app.lancedb.TableSchema, "from_class", _table_schema)
    monkeypatch.setattr(flow_app, "_indexable_items", _indexable_items)
    monkeypatch.setattr(flow_app, "resolve_vault_root", lambda: tmp_path)
    monkeypatch.setattr(
        flow_app.flow_config, "load_config", lambda _root: Config(models_dir=tmp_path)
    )

    with caplog.at_level(logging.WARNING, logger="tepochcalli_flow.app"):
        asyncio.run(flow_app.build_flow._orig_async_fn())  # type: ignore[attr-defined]

    records = [r for r in caplog.records if "embed_failed" in r.getMessage()]
    assert len(records) == 1
    assert records[0].levelno == logging.WARNING
    line = records[0].getMessage()
    assert line.startswith("Discarded 00-resources/note.md: embed_failed — AcceleratorError: ")
    assert line.endswith(" cause=out_of_memory")
    detail = line.split("— AcceleratorError: ", 1)[1].rsplit(" cause=out_of_memory", 1)[0]
    assert secret not in line, "the resolved write API key must never reach the log"
    assert "***" in detail
    assert len(detail) == 300, "an inner detail longer than 300 chars is capped"
    assert detail.count("x") < 400
    assert detail.startswith("CUDA error: out of memory api_key=*** ")


def test_refresh_progress_lines_carry_pid_and_phase(caplog: pytest.LogCaptureFixture) -> None:
    """Refresh lines name the process and phase; stdout is never touched here."""
    report = RefreshReport(
        scanned=1, indexed=1, skipped=0, elapsed_ms=3, locked=False, roots=("00-resources",)
    )
    with caplog.at_level(logging.INFO, logger="tepochcalli_flow.progress"):
        flow_progress.refresh_started(("00-resources",), phase="preflight")
        flow_progress.refresh_finished(report, phase="pass")

    assert f"pid={os.getpid()}" in caplog.text
    assert "phase=preflight" in caplog.text
    assert "phase=pass" in caplog.text
