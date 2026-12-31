"""T6: complete `E_*` dialect — per-code contract, precedence and the key that never leaks.

Sources: specs/spec-mcp-server.md §Structured error codes (the 5 `E_*`
and their payloads) + §Error handling (legacy vs `E_*`); tasks/todo.md → T6 AC;
plan §9 critical risk “litellm's traceback leaks the API key”.

Architecture of the tests (and of the implementation), documented:

* **Zero network by construction:** the “fake provider” is injected with
`monkeypatch.setitem(sys.modules, "litellm", SimpleNamespace(embedding=…))`
(the wrapper imports litellm lazily ⇒ the real package is not even loaded)
and with `sentence_transformers.SentenceTransformer` patched for the local
branch. No real API call.
* **Precedence is proven by adjacent pairs** —
`E_NO_EMBEDDER > INDEX_EMPTY > E_MODEL_MISMATCH > E_API_AUTH` — with the
next link CHECKING that the previous step was not even invoked (factory or
`cited_chunks` with call recording): transitive by construction.
* **Key (plan §9):** the value exists only inside the litellm wrapper; it is
scrubbed with `str.replace(value, "***")` BEFORE raising and raised `from
None` (no chain) ⇒ neither payload, nor `repr`, nor the guard's
`logger.exception` can contain it — tested with `caplog`.
"""

from __future__ import annotations

import asyncio
import json
import logging
from pathlib import Path

import pytest
from tepochcalli_flow.config import DEFAULT_ENV_NAME_API_KEY, Config, EmbeddingConfig
from tepochcalli_flow.ports import CitedChunk
from tepochcalli_mcp import embedder, errors
from tepochcalli_mcp.tools import add_source as add_source_handler
from tepochcalli_mcp.tools import index_refresh as refresh_handler
from tepochcalli_mcp.tools import json_result
from tepochcalli_mcp.tools import search as search_handler

FAKE_KEY = "sk-t6-sup-secreto-999"
LEAK_SECRET = "sk-LEAK-TEST-fichero-mcp"
LITELLM_MODEL = "openai/text-embedding-3-small"
SAMPLE_MODEL = "paraphrase-multilingual-MiniLM-L12-v2"
"""Sample model declared by the fixture, NOT a product default."""


def _config(
    provider: str = "local", *, model: str = SAMPLE_MODEL, api_key: str | None = None
) -> Config:
    """Direct test config (the real loader is covered by `test_d15_provider_none`)."""
    return Config(
        models_dir=Path("/vault/.tepochcalli/models"),
        embedding=EmbeddingConfig(provider=provider, model=model, api_key=api_key),
    )


class _Backend:
    """Double of `SearchBackend` with call recording and injectable error."""

    def __init__(
        self,
        *,
        models: set[str] | None = None,
        cited_error: Exception | None = None,
        expected_model: str = SAMPLE_MODEL,
    ) -> None:
        self._models = {SAMPLE_MODEL} if models is None else models
        self._cited_error = cited_error
        self._expected = expected_model
        self.cited_calls = 0

    @property
    def expected_model(self) -> str:
        return self._expected

    async def index_models(self) -> set[str]:
        return self._models

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        self.cited_calls += 1
        if self._cited_error is not None:
            raise self._cited_error
        text = "chunk"
        return [
            CitedChunk(
                text=text,
                source_path="00-resources/a.md",
                heading=None,
                char_start=0,
                char_end=len(text),
                score=1.0,
            )
        ]


def _search(
    *,
    available: bool = True,
    backend: _Backend | None = None,
    backend_factory_raises: Exception | None = None,
) -> dict[str, object]:
    """Run `search` with double seams; by default, a healthy available backend."""
    real_backend = backend if backend is not None else _Backend()

    def _factory() -> _Backend:
        if backend_factory_raises is not None:
            raise backend_factory_raises
        return real_backend

    return asyncio.run(
        search_handler.search(
            "consulta",
            backend_factory=_factory,
            embedder_available=lambda: available,
        )
    )


# --- precedence: E_NO_EMBEDDER > INDEX_EMPTY > E_MODEL_MISMATCH > E_API_AUTH ----------


def test_no_embedder_precedes_everything_and_the_backend_is_never_built() -> None:
    """R1: `search` emits `E_NO_EMBEDDER` WITHOUT building the backend nor looking at the index."""
    payload = _search(available=False, backend_factory_raises=AssertionError("no debe construir"))

    assert payload == errors.no_embedder()


def test_index_empty_precedes_model_mismatch() -> None:
    """Empty index ⇒ `INDEX_EMPTY`, not `E_MODEL_MISMATCH` (empty ≠ misaligned)."""
    backend = _Backend(models=set())

    payload = _search(backend=backend)

    assert payload["error"]["code"] == "INDEX_EMPTY"  # type: ignore[index]


class _UnreadableIndex(_Backend):
    """Unreadable index at the edge: `index_models` raises lancedb's `ValueError`."""

    async def index_models(self) -> set[str]:
        raise ValueError("tabla chunks ilegible")


def test_unreadable_index_state_escalates_to_internal_not_validation_error() -> None:
    """`ValueError` reading the index state ⇒ `INTERNAL` (broken ≠ user validation).

    Phase 2 review (2026-10-27): an incompatible schema is NOT an invalid
    user argument — faking `VALIDATION_ERROR` disguised a failure of ours;
    now the backend's `ValueError` escalates and the guard turns it canonical
    `INTERNAL`. The handler stopped mapping that branch.
    """
    payload = _search(backend=_UnreadableIndex())

    assert payload == errors.internal()


def test_model_mismatch_precedes_api_auth_and_never_embeds_the_query() -> None:
    """Mismatch ⇒ `E_MODEL_MISMATCH` BEFORE crossing dims: `cited_chunks` is NOT invoked.

    (The API leg is not even reached — it is the “before crossing dims”
    of spec §E_MODEL_MISMATCH.)
    """
    backend = _Backend(models={"modelo-viejo"}, cited_error=embedder.EmbedderAuthError("ENV"))

    payload = _search(backend=backend)

    assert payload["error"]["code"] == "E_MODEL_MISMATCH"  # type: ignore[index]
    assert backend.cited_calls == 0, "the query embed must never happen under a mismatch"


def test_api_auth_is_emitted_when_all_prior_gates_pass() -> None:
    """With a healthy index and an aligned model, the credential failure ⇒ `E_API_AUTH`."""
    backend = _Backend(cited_error=embedder.EmbedderAuthError(DEFAULT_ENV_NAME_API_KEY))

    payload = _search(backend=backend)

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert error["code"] == "E_API_AUTH"
    assert DEFAULT_ENV_NAME_API_KEY in error["message"]
    assert error["fix_hint"] == errors.FIX_API_AUTH
    assert backend.cited_calls == 1


# --- the model/offline E_* mapped from the read path ----------------------


def test_offline_model_failure_maps_to_e_offline_no_cache() -> None:
    """Local load failure with offline mode ⇒ `E_OFFLINE_NO_CACHE` (not INTERNAL)."""
    payload = _search(
        backend=_Backend(cited_error=embedder.EmbedderOfflineError("LocalEntryNotFound: x"))
    )

    assert payload["error"]["code"] == "E_OFFLINE_NO_CACHE"  # type: ignore[index]
    assert payload["error"]["fix_hint"] == errors.FIX_OFFLINE_NO_CACHE  # type: ignore[index]


def test_model_materialization_failure_maps_to_e_model_invalid() -> None:
    """Local load failure WITHOUT offline (download error or not-a-model) ⇒ `E_MODEL_INVALID`."""
    payload = _search(
        backend=_Backend(cited_error=embedder.EmbedderModelError("ValueError: no es un modelo"))
    )

    assert payload["error"]["code"] == "E_MODEL_INVALID"  # type: ignore[index]


def test_insufficient_vram_from_read_path_maps_to_e_insufficient_vram() -> None:
    """EV-01: `E_INSUFFICIENT_VRAM` wire shape on the search read path."""
    payload = _search(
        backend=_Backend(cited_error=embedder.EmbedderInsufficientVramError.device_unavailable())
    )

    error = payload["error"]  # type: ignore[index]
    assert list(error) == ["code", "message", "fix_hint", "details"]
    assert error["code"] == "E_INSUFFICIENT_VRAM"
    assert error["fix_hint"] == errors.FIX_INSUFFICIENT_VRAM
    assert error["details"] == {
        "cause": "device_unavailable",
        "free_mib": 0,
        "required_mib": 0,
    }


def test_unavailable_embedder_maps_to_e_no_embedder_as_defensive_second_layer() -> None:
    """If someone built a cut with a `none` config (seam bypass) ⇒ `E_NO_EMBEDDER`.

    R1's second layer: the `embedder_available` seam is the primary one; this
    proves not even a bypass can return anything other than the correct
    dialect.
    """
    payload = _search(
        backend=_Backend(cited_error=embedder.EmbedderUnavailableError("provider none"))
    )

    assert payload == errors.no_embedder()


def test_api_throttling_failure_is_internal_with_scrubbed_log(
    caplog: pytest.LogCaptureFixture,
) -> None:
    """Uncovered API failure (rate limit/timeout/network) ⇒ legacy `INTERNAL` + log WITHOUT the key.

    The litellm wrapper scrubs before raising (`***`), so the only thing
    the guard logs is already clean; `details` stays `null` (legacy) and the
    detail lives only in the log.
    """
    scrubbed = f"RateLimitError 429 durante embed de {FAKE_KEY} con retry"
    backend = _Backend(cited_error=embedder.EmbedderApiError(scrubbed.replace(FAKE_KEY, "***")))

    with caplog.at_level(logging.ERROR):
        payload = _search(backend=backend)

    error = payload["error"]
    assert error["code"] == "INTERNAL"  # type: ignore[index]
    assert list(error) == ["code", "message", "details"]
    assert error["details"] is None  # type: ignore[index]
    assert FAKE_KEY not in json.dumps(payload)
    assert FAKE_KEY not in caplog.text, "the key value never reaches the log"
    assert "***" in caplog.text, "the scrubbed detail IS in the log (actionable)"


# --- the read factory: injected ops (cocoindex lives in the composition root) ----


class _AsyncOp:
    """Double of the cocoindex op: async `embed` with an injectable result or error."""

    def __init__(self, *, result: object = None, error: BaseException | None = None) -> None:
        self._result = result
        self._error = error
        self.calls: list[str] = []

    async def embed(self, text: str) -> object:
        self.calls.append(text)
        if self._error is not None:
            raise self._error
        return self._result


def _never_local(_path: Path, _device: str) -> _AsyncOp:
    raise AssertionError("la rama api no debe construir la op local")


def _never_api(_model: str, _key: str, _kwargs: dict[str, str]) -> _AsyncOp:
    raise AssertionError("no debe construir la op de API sin clave")


def _api_cut(
    op: _AsyncOp,
    *,
    config: Config | None = None,
    calls: list[tuple[str, str]] | None = None,
) -> object:
    """Build the API cut with the injected double op (same strategy as `server`)."""

    def _factory(model: str, api_key: str, _kwargs: dict[str, str]) -> _AsyncOp:
        if calls is not None:
            calls.append((model, api_key))
        return op

    return embedder.build_read_cut(
        config or _config("litellm", model=LITELLM_MODEL),
        local_op_factory=_never_local,
        api_op_factory=_factory,
    )


def _local_cut(op: _AsyncOp, monkeypatch: pytest.MonkeyPatch) -> object:
    """Local cut with the simulated stable path (no disk nor torch touched)."""
    monkeypatch.setattr(embedder, "require_local_model", lambda _config: Path("/models/estable"))
    return embedder.build_read_cut(
        _config(),
        local_op_factory=lambda _path, _device: op,
        api_op_factory=_never_api,
    )


def test_require_local_model_missing_snapshot_raises_model_error_with_guide(
    tmp_path: Path,
) -> None:
    """AC (d): missing snapshot ⇒ `EmbedderModelError` with the guide, no network."""
    config = Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(provider="local"),
    )

    with pytest.raises(embedder.EmbedderModelError, match="tepochcalli config embedder"):
        embedder.require_local_model(config)


def test_litellm_read_wrapper_raises_auth_error_on_401_without_key_in_message(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Op's 401 ⇒ `EmbedderAuthError` with ONLY the env-var name."""
    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)

    class _Fake401Error(Exception):
        status_code = 401

    op = _AsyncOp(error=_Fake401Error(f"unauthorized con {FAKE_KEY}"))
    calls: list[tuple[str, str]] = []
    cut = _api_cut(op, calls=calls)

    with pytest.raises(embedder.EmbedderAuthError) as exc_info:
        cut("una consulta")

    assert str(exc_info.value) == DEFAULT_ENV_NAME_API_KEY
    assert FAKE_KEY not in str(exc_info.value)
    assert FAKE_KEY not in repr(exc_info.value)
    assert calls == [(LITELLM_MODEL, FAKE_KEY)], "the op was built with the key"


def test_litellm_read_wrapper_returns_the_embedding_as_floats() -> None:
    """Success path: the op's vector normalizes to `list[float]`."""
    monkeypatch_env = pytest.MonkeyPatch()
    try:
        monkeypatch_env.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)
        op = _AsyncOp(result=[0.25, 1, "2.5"])
        cut = _api_cut(op)

        vector = cut("una consulta")

        assert vector == [0.25, 1.0, 2.5]
        assert all(type(value) is float for value in vector)
        assert op.calls == ["una consulta"]
    finally:
        monkeypatch_env.undo()


def test_litellm_read_wrapper_reads_the_key_from_the_toml_when_the_env_is_unset(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """With no env var, the key comes from `[embedding].api_key` (what the wizard writes)."""
    monkeypatch.delenv(DEFAULT_ENV_NAME_API_KEY, raising=False)
    op = _AsyncOp(result=[0.5])
    calls: list[tuple[str, str]] = []
    cut = _api_cut(
        op,
        config=_config("litellm", model=LITELLM_MODEL, api_key=LEAK_SECRET),
        calls=calls,
    )

    assert cut("una consulta") == [0.5]
    assert calls == [(LITELLM_MODEL, LEAK_SECRET)]
    assert LEAK_SECRET not in caplog.text


def test_litellm_read_wrapper_never_calls_the_provider_without_the_key(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """With no key ⇒ `EmbedderAuthError` BEFORE building the op (zero network)."""
    monkeypatch.delenv(DEFAULT_ENV_NAME_API_KEY, raising=False)
    calls: list[object] = []

    def _factory(_model: str, _key: str, _kwargs: dict[str, str]) -> _AsyncOp:
        calls.append((_model, _key))
        return _AsyncOp()

    with pytest.raises(embedder.EmbedderAuthError) as exc_info:
        embedder.build_read_cut(
            _config("litellm", model=LITELLM_MODEL),
            local_op_factory=_never_local,
            api_op_factory=_factory,
        )

    assert str(exc_info.value) == DEFAULT_ENV_NAME_API_KEY
    assert calls == [], "the key check is local: the op is not even built"


def test_litellm_read_wrapper_scrubs_the_key_from_non_auth_failures(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rate limit or other failure ⇒ `EmbedderApiError` with the key SCRUBBED and `from None`."""
    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)

    class _Fake429Error(Exception):
        status_code = 429

    op = _AsyncOp(error=_Fake429Error(f"429 rate limit con la clave {FAKE_KEY} en el cuerpo"))
    cut = _api_cut(op)

    with pytest.raises(embedder.EmbedderApiError) as exc_info:
        cut("una consulta")

    error = exc_info.value
    assert FAKE_KEY not in str(error)
    assert FAKE_KEY not in repr(error)
    assert "***" in str(error)
    assert error.__cause__ is None, "`from None`: the cause carrying the key is not chained"


@pytest.mark.parametrize("error_name", ["AuthenticationError", "PermissionDeniedError"])
def test_litellm_auth_errors_are_classified_by_class_name_without_status_code(
    monkeypatch: pytest.MonkeyPatch, error_name: str
) -> None:
    """401/403 arriving ONLY by class name (no `status_code`) ⇒ `EmbedderAuthError`."""
    monkeypatch.setenv(DEFAULT_ENV_NAME_API_KEY, FAKE_KEY)
    fake_error = type(error_name, (Exception,), {})
    cut = _api_cut(_AsyncOp(error=fake_error(f"rechazado con {FAKE_KEY}")))

    with pytest.raises(embedder.EmbedderAuthError) as exc_info:
        cut("una consulta")

    assert str(exc_info.value) == DEFAULT_ENV_NAME_API_KEY, "only the env-var name"
    assert FAKE_KEY not in str(exc_info.value)


def test_local_embedder_offline_failure_is_classified_as_offline_no_cache(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Local load failing WITH `HF_HUB_OFFLINE=1` ⇒ `EmbedderOfflineError` (by flag)."""
    monkeypatch.setenv("HF_HUB_OFFLINE", "1")
    cut = _local_cut(
        _AsyncOp(error=OSError("cannot find the files in the disk cache and traffic is disabled")),
        monkeypatch,
    )

    with pytest.raises(embedder.EmbedderOfflineError):
        cut("una consulta")


def test_local_embedder_failure_without_offline_is_classified_as_model_invalid(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Local load failing WITHOUT offline ⇒ `EmbedderModelError` (corrupt/not-an-embedding)."""
    monkeypatch.delenv("HF_HUB_OFFLINE", raising=False)
    monkeypatch.delenv("TRANSFORMERS_OFFLINE", raising=False)
    cut = _local_cut(
        _AsyncOp(error=ValueError("modelo corrupto o no es un embedding model")),
        monkeypatch,
    )

    with pytest.raises(embedder.EmbedderModelError):
        cut("una consulta")


def test_local_cut_device_unavailable_maps_to_insufficient_vram(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """EV-01: torch CPU-build AssertionError ⇒ `EmbedderInsufficientVramError`."""
    monkeypatch.delenv("HF_HUB_OFFLINE", raising=False)
    monkeypatch.delenv("TRANSFORMERS_OFFLINE", raising=False)
    cut = _local_cut(
        _AsyncOp(error=AssertionError("Torch not compiled with CUDA enabled")), monkeypatch
    )

    with pytest.raises(embedder.EmbedderInsufficientVramError) as caught:
        cut("una consulta")

    assert caught.value.cause == "device_unavailable"


class _FlakyOp(_AsyncOp):
    """Fails the first call (cold load under race, beta.14) and then serves."""

    async def embed(self, text: str) -> object:
        self.calls.append(text)
        if len(self.calls) == 1:
            raise RuntimeError("fallo transitorio de carga en frío")
        return [0.1, 0.2]


def test_local_embedder_retries_once_and_succeeds_after_transient_failure(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """Single retry (beta.15): a transient failure does not reach `E_MODEL_INVALID`."""
    monkeypatch.delenv("HF_HUB_OFFLINE", raising=False)
    monkeypatch.delenv("TRANSFORMERS_OFFLINE", raising=False)
    op = _FlakyOp()
    cut = _local_cut(op, monkeypatch)

    assert cut("una consulta") == [0.1, 0.2]
    assert op.calls == ["una consulta", "una consulta"], "exactly one retry"
    assert "fallo transitorio de carga en frío" in caplog.text, "the detail is never discarded"


def test_real_offline_factory_failure_surfaces_as_e_offline_in_search(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The local cut fails ⇒ the handler answers `E_OFFLINE_NO_CACHE` (real composition)."""
    monkeypatch.setenv("HF_HUB_OFFLINE", "1")
    monkeypatch.setattr(embedder, "require_local_model", lambda _config: Path("/models/estable"))
    config = _config()

    class _RealCutoffBackend(_Backend):
        async def cited_chunks(
            self, query: str, top_k: int, path_filter: str | None
        ) -> list[CitedChunk]:
            self.cited_calls += 1
            cut = embedder.build_read_cut(
                config,
                local_op_factory=lambda _path, _device: _AsyncOp(
                    error=OSError("sin cache y sin red")
                ),
                api_op_factory=_never_api,
            )
            # The real reader runs the cut in a thread (`asyncio.to_thread`);
            # so the op's `asyncio.run` has its own loop (not the handler's).
            await asyncio.to_thread(cut, query)
            return []

    payload = _search(backend=_RealCutoffBackend())

    assert payload["error"]["code"] == "E_OFFLINE_NO_CACHE"  # type: ignore[index]


# --- E_API_AUTH from index_refresh and add_source (same refresh seam) -----------------


def _auth_refresh(_roots: tuple[str, ...] = ()) -> dict[str, object]:
    """Raise the missing key as translated by the composition root's refresh seam.

    (server._refresh_once).
    """
    raise embedder.EmbedderAuthError(DEFAULT_ENV_NAME_API_KEY)


def test_index_refresh_maps_key_missing_to_e_api_auth(tmp_path: Path) -> None:
    """`index_refresh` emits `E_API_AUTH` when the flow rejects the missing key."""
    (tmp_path / "00-resources").mkdir()
    payload = asyncio.run(
        refresh_handler.index_refresh(
            vault_root=lambda: tmp_path,
            default_roots=lambda: ("00-resources",),
            refresh=_auth_refresh,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )

    error = payload["error"]
    assert error["code"] == "E_API_AUTH"  # type: ignore[index]
    assert error["fix_hint"] == errors.FIX_API_AUTH  # type: ignore[index]
    assert FAKE_KEY not in json.dumps(payload)


def test_index_refresh_maps_slow_probe_to_e_provider_latency(tmp_path: Path) -> None:
    """D-GATE beta.18: slow probe ⇒ `E_PROVIDER_LATENCY` with exact details."""
    (tmp_path / "00-resources").mkdir()

    def _slow_refresh(_roots: tuple[str, ...] = ()) -> dict[str, object]:
        raise embedder.EmbedderLatencyError(12001, 10_000, (11_000, 11_500, 12001))

    payload = asyncio.run(
        refresh_handler.index_refresh(
            vault_root=lambda: tmp_path,
            default_roots=lambda: ("00-resources",),
            refresh=_slow_refresh,
            embedder_available=lambda: True,
            index_exists=lambda: True,
        )
    )

    error = payload["error"]
    assert error["code"] == "E_PROVIDER_LATENCY"  # type: ignore[index]
    assert error["details"] == {  # type: ignore[index]
        "cause": "latency_gate",
        "latency_ms": 12001,
        "threshold_ms": 10_000,
        "attempts_ms": [11_000, 11_500, 12001],
        "attempts": 3,
    }
    assert error["fix_hint"] == errors.FIX_PROVIDER_LATENCY  # type: ignore[index]
    assert FAKE_KEY not in json.dumps(payload)


def test_add_source_maps_key_missing_to_e_api_auth(tmp_path: Path) -> None:
    """`add_source` also emits `E_API_AUTH` (spec §Codes lists it) — same refresh seam."""

    async def _convert(_uri: str) -> str:
        return "# convertido\n"

    payload = asyncio.run(
        add_source_handler.add_source(
            "https://example.org/paper",
            None,
            vault_root=lambda: tmp_path,
            convert=_convert,
            refresh=_auth_refresh,
            embedder_available=lambda: True,
            allowed_roots=lambda: ("00-resources",),
        )
    )

    error = payload["error"]
    assert error["code"] == "E_API_AUTH"  # type: ignore[index]
    assert error["fix_hint"] == errors.FIX_API_AUTH  # type: ignore[index]


# --- all 5 payloads together: the complete dialect -----------------------------------------


def test_all_e_codes_share_the_three_key_shape() -> None:
    """The 6 `E_*` (5 from D7.3 + beta.18's `E_PROVIDER_LATENCY`) with exact order."""
    payloads = [
        errors.no_embedder(),
        errors.api_auth(DEFAULT_ENV_NAME_API_KEY),
        errors.model_invalid(),
        errors.offline_no_cache(),
        errors.model_mismatch({"viejo"}, SAMPLE_MODEL),
        errors.provider_latency(12001, 10_000),
    ]
    codes = []
    for payload in payloads:
        error = payload["error"]
        assert list(error)[:3] == ["code", "message", "fix_hint"], list(error)
        assert isinstance(error["fix_hint"], str) and error["fix_hint"]
        codes.append(error["code"])

    assert codes == [
        "E_NO_EMBEDDER",
        "E_API_AUTH",
        "E_MODEL_INVALID",
        "E_OFFLINE_NO_CACHE",
        "E_MODEL_MISMATCH",
        "E_PROVIDER_LATENCY",
    ]
