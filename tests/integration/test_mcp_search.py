"""T2: `search` end-to-end over a really-indexed vault — warm path (plan §5).

Sources of truth:

* tasks/plan.md §5 “Data contract” + §6 T2 — shape `{query, took_ms,
truncated, results:[…7 fields…]}`, descending `score` in [0,1], `took_ms`
>0 (includes the embed, measured inside the handler), effective `top_k`
`min(requested, 8)`, 1600 budget with `truncated`, `INDEX_EMPTY` and
`E_MODEL_MISMATCH` without crossing dims.
* specs/spec-mcp-server.md §search / §Token budget / §errors.

Test decisions, documented on purpose (same patterns as T9/M3):

* **Indexing ALWAYS in a subprocess** with its own `TEPOCHCALLI_VAULT_ROOT`:
cocoindex's global environment admits no two vaults in the same process
(T9 empirical probe, see `test_read_port.py`).
* **Two fixtures, two levels** (decision on the plan's 60 s threshold):
the SMALL vault (golden fixture + `plano.txt`, ~9 chunks) runs in the correctness
suite — all contract tests live there; the vault of
**≥100 chunks** (T2 verification AC: generated corpus + `grande.md`)
costs **~170 s of indexing** (measured), so its single test is
marked `@pytest.mark.slow` and stays out of CI, DEMANDED here: the normal
suite DOES have `search` integration against a really-indexed vault.
* **Zero network and zero LLM** (T2 AC): M3(b)'s socket guard is repeated —
full search with AF_INET/AF_INET6 `connect` blocked and not a single
attempt; plus the LLM-modules seal in `sys.modules`.
* Tests with `_FakeBackend` (misaligned model, validation precedence,
budget cut) exercise the handler WITHOUT indexing a vault
with another model — `E_MODEL_MISMATCH` is a string comparison, not a
dims crossing.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import os
import shutil
import socket
import sys
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from pathlib import Path

import pytest
from model_cache import SAMPLE_MODEL
from support.mcp_server import index_vault
from tepochcalli_flow import citation
from tepochcalli_flow.config import load_config
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_flow.ports import CitedChunk
from tepochcalli_mcp import budget
from tepochcalli_mcp.server import _VaultSearchBackend
from tepochcalli_mcp.tools import json_result
from tepochcalli_mcp.tools import search as search_handler
from tepochcalli_mcp.tools.search import SearchBackend

FIXTURE_VAULT = Path(__file__).parents[1] / "fixtures" / "vault_markdown"

CONTRACT_RESULT_FIELDS = [
    "text",
    "source_path",
    "heading",
    "char_start",
    "char_end",
    "score",
    "offsets_ref",
]

LLM_MODULES = frozenset({"litellm", "openai", "anthropic"})

GOLDEN_QUERY = "whitelist de extensiones indexables"
"""Deterministic golden query over the Phase 1 fixture (real corpus vocabulary)."""

VOCABULARY = [
    "pediatría",
    "métrica",
    "cobertura",
    "vacunación",
    "mortalidad",
    "cohorte",
    "prevalencia",
    "diagnóstico",
    "tratamiento",
    "seguimiento",
    "protocolo",
    "ensayo",
    "eficacia",
    "seguridad",
    "dosis",
]

GRANDE_UNIQUE_TERM = "zumbianko"
"""Unique lexical term of `grande.md` — the query forcing the budget cut."""

PLANO_CONTENT = (
    "Texto plano de prueba sin jerarquía de headings: su chunk nace con "
    "heading null (D13) y el campo igualmente presente en el resultado.\n"
)


def _generated_corpus() -> str:
    """12 files × 20 sections of ~700 chars: ≥100 chunks with rotating vocabulary."""
    blocks: list[str] = []
    for file_index in range(12):
        sections: list[str] = [f"# Tema {file_index} del corpus generado\n"]
        for section_index in range(20):
            words = [
                VOCABULARY[(file_index * 20 + section_index + offset) % len(VOCABULARY)]
                for offset in range(60)
            ]
            sections.append(
                f"## Sección {section_index}\n\n"
                f"Paragraph {file_index}.{section_index}: " + " ".join(words) + ".\n"
            )
        blocks.append("".join(sections))
    return "\n".join(blocks)


GRANDE_CONTENT = f"# Documento grande sobre {GRANDE_UNIQUE_TERM}\n\n" + "\n\n".join(
    f"## Capítulo {chapter}\n\n"
    + f"El fenómeno {GRANDE_UNIQUE_TERM} aparece en el capítulo {chapter} con "
    + "detalle suficiente para llenar chunks completos de mil quinientos bytes. "
    + "Esta prosa deliberadamente larga repite conceptos de métrica, cohorte y "
    + "seguimiento para que el segmentador empaque cada capítulo cerca del tamaño "
    + "máximo de chunk del flow, forzando que ocho resultados de este documento "
    + "excedan el presupuesto de mil seiscientos tokens del contrato de search. "
    + "La repetición es determinista: ni una consulta aleatoria ni un ordenador "
    + "distinto cambiarán el número de chunks que este archivo produce en total. "
    + f"Conclusión parcial del capítulo {chapter}: {GRANDE_UNIQUE_TERM} sigue aquí.\n"
    for chapter in range(12)
)


@dataclass(frozen=True)
class IndexedVault:
    """T2 temporary vault already indexed by the real flow (subprocess)."""

    vault: Path
    """Temporary vault root."""

    model_cache: Path
    """Model cache the `.tepochcalli/models` symlink points at."""


def _build_vault(
    tmp_path_factory: pytest.TempPathFactory,
    name: str,
    *,
    with_generated_corpus: bool,
    min_rows: int | None = None,
) -> IndexedVault:
    """Golden fixture (+ plano) indexed in a subprocess; optionally with a ≥100 corpus.

    The update runs in a subprocess via `support.mcp_server.index_vault` (R4/T8):
    isolated cocoindex environment and network off when the resolved cache already
    contains the model (`model_cache.offline_env`, inside `index_vault`).
    `min_rows` asserts the AC premise (≥100).
    """
    vault = tmp_path_factory.mktemp(name)
    shutil.copytree(FIXTURE_VAULT, vault, dirs_exist_ok=True)
    (vault / citation.RESOURCES_DIR / "plano.txt").write_text(PLANO_CONTENT, encoding="utf-8")
    if with_generated_corpus:
        (vault / citation.RESOURCES_DIR / "generado.md").write_text(
            _generated_corpus(), encoding="utf-8"
        )
        (vault / citation.RESOURCES_DIR / "grande.md").write_text(GRANDE_CONTENT, encoding="utf-8")

    models_link = index_vault(vault)  # child: canonical env + UPDATE_SCRIPT (db assert included)
    if min_rows is not None:
        assert _count_chunks(vault) >= min_rows, f"expected ≥{min_rows} real chunks"
    return IndexedVault(vault=vault, model_cache=models_link)


@pytest.fixture(scope="module")
def indexed_vault(tmp_path_factory: pytest.TempPathFactory) -> IndexedVault:
    """SMALL vault (golden + plano, ~9 chunks) for the correctness suite."""
    return _build_vault(tmp_path_factory, "vault-t2-small", with_generated_corpus=False)


@pytest.fixture(scope="module")
def big_vault(tmp_path_factory: pytest.TempPathFactory) -> IndexedVault:
    """Vault of ≥100 chunks (T2 AC) — ONLY for `slow`-marked tests (~170 s)."""
    return _build_vault(
        tmp_path_factory,
        "vault-t2-big",
        with_generated_corpus=True,
        min_rows=100,
    )


def _backend_on(indexed: IndexedVault) -> Iterator[_VaultSearchBackend]:
    """Real backend over `indexed`, with cached MiniLM, offline and PRIMED.

    **Prime (M3 pattern: warm BEFORE the guard):** the FIRST construction of the
    reader — `SentenceTransformer` included, inside `cited_chunks`— can
    probe the network in-process (T6 probe: the 41 IPv6 `httpcore` dials with the
    cache complete on disk; neither in-process `HF_HUB_OFFLINE` —its constants freeze
    at import— nor the warm disk avoid it on that first load).
    The fixture runs ONE real search WITHOUT canary with the SAME env and the
    SAME code the test will later use: the reader stays cached in the
    backend and the canary measures ONLY the search (zero dials), which is what its
    name promises. Cold, `offline_env` allows the single download here.
    """
    monkeypatch = pytest.MonkeyPatch()
    try:
        monkeypatch.setenv("HF_HOME", str(indexed.model_cache))
        monkeypatch.setenv("SENTENCE_TRANSFORMERS_HOME", str(indexed.model_cache))
        monkeypatch.setenv("HF_HUB_OFFLINE", "1")
        backend = _VaultSearchBackend(indexed.vault, load_config(indexed.vault))
        asyncio.run(backend.cited_chunks("calentamiento del lector", 1, None))
        yield backend
    finally:
        monkeypatch.undo()


@pytest.fixture(scope="module")
def backend(indexed_vault: IndexedVault) -> Iterator[_VaultSearchBackend]:
    """Backend over the small vault — module-scoped: the model loads ONCE."""
    yield from _backend_on(indexed_vault)


@pytest.fixture(scope="module")
def big_backend(big_vault: IndexedVault) -> Iterator[_VaultSearchBackend]:
    """Backend over the ≥100-chunk vault — consumed only by the `slow` test."""
    yield from _backend_on(big_vault)


def _search(
    backend: SearchBackend,
    query: str,
    top_k: int = 5,
    path_filter: str | None = None,
) -> dict[str, object]:
    """Run the handler in its own loop (each test, isolated).

    The backend goes as a FACTORY (G1 decision) and the available embedder as a
    constant-True seam (R1/T6: in the `search` suite the local provider is
    always there — `E_NO_EMBEDDER` precedence is proven in
    `test_mcp_e_dialect.py`).
    """
    return asyncio.run(
        search_handler.search(
            query,
            top_k,
            path_filter,
            backend_factory=lambda: backend,
            embedder_available=lambda: True,
        )
    )


def _cited_chunk(index: int, *, chars: int = 20, score: float | None = None) -> CitedChunk:
    """Synthetic chunk: cheap `chars` by default (the budget does not cut them)."""
    text = f"chunk-{index:02d}-" + "x" * max(0, chars - 11)
    return CitedChunk(
        text=text,
        source_path=f"00-resources/sintetico-{index}.md",
        heading=None,
        char_start=0,
        char_end=len(text),
        score=1.0 - index * 0.01 if score is None else score,
    )


def _count_chunks(vault: Path) -> int:
    """Rows of the `chunks` table — the ≥100 fixture premise (read-only)."""
    import lancedb

    async def _count() -> int:
        db = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await db.open_table(TABLE_NAME)
            return await table.count_rows()
        finally:
            db.close()

    return asyncio.run(_count())


class _FakeBackend:
    """Minimal double of the `SearchBackend` port: given chunks and models."""

    def __init__(
        self,
        *,
        chunks: Sequence[CitedChunk] = (),
        index_models: set[str] | None = None,
        expected_model: str = SAMPLE_MODEL,
        error: Exception | None = None,
        models_error: Exception | None = None,
    ) -> None:
        self._chunks = list(chunks)
        self._models = {SAMPLE_MODEL} if index_models is None else index_models
        self._expected = expected_model
        self._error = error
        self._models_error = models_error
        self.received_top_k: int | None = None
        """The `top_k` the handler delivered to the reader — pin of the effective one."""

    @property
    def expected_model(self) -> str:
        return self._expected

    async def index_models(self) -> set[str]:
        if self._models_error is not None:
            raise self._models_error  # G1: non-ValueError failure in the state phase
        return self._models

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        self.received_top_k = top_k
        if self._error is not None:
            raise self._error
        return self._chunks[:top_k]


# --- frozen contract of the result (small real vault) ------------------------


def test_search_shape_is_the_frozen_contract_with_ordered_keys(backend: SearchBackend) -> None:
    """`{query, took_ms, truncated, results}` and the 7 fields per result, in order."""
    payload = _search(backend, GOLDEN_QUERY)

    assert list(payload) == ["query", "took_ms", "truncated", "results"]
    assert payload["query"] == GOLDEN_QUERY
    assert isinstance(payload["took_ms"], int)
    assert isinstance(payload["truncated"], bool)
    results = payload["results"]
    assert isinstance(results, list) and results
    for result in results:
        assert list(result) == CONTRACT_RESULT_FIELDS
        assert isinstance(result["text"], str) and result["text"]
        assert isinstance(result["source_path"], str)
        assert result["source_path"].startswith("00-resources/")
        assert result["heading"] is None or isinstance(result["heading"], str)  # D13
        assert isinstance(result["char_start"], int)
        assert isinstance(result["char_end"], int)
        assert result["char_start"] < result["char_end"]
        assert isinstance(result["score"], float)
        assert isinstance(result["offsets_ref"], str)


def test_scores_are_in_unit_interval_and_descending(backend: SearchBackend) -> None:
    """`score` ∈ [0,1] and guaranteed descending order (spec-mcp-server §search)."""
    results = _search(backend, "citas con offsets de carácter exactos", 8)["results"]

    scores = [result["score"] for result in results]
    assert scores
    assert all(0.0 <= score <= 1.0 for score in scores), scores
    assert scores == sorted(scores, reverse=True), scores


def test_took_ms_is_positive_and_integer_for_a_real_search(backend: SearchBackend) -> None:
    """`took_ms` > 0: the clock runs from handler entry and INCLUDES the embed."""
    payload = _search(backend, "parseo de markdown y texto plano")

    assert payload["took_ms"] > 0


def test_requested_top_k_below_default_returns_at_most_that_many(backend: SearchBackend) -> None:
    """`top_k=3` over the real corpus respects the request when valid."""
    results = _search(backend, "whitelist de extensiones", 3)["results"]

    assert 0 < len(results) <= 3


# --- top_k: default, effective cap and contract range ---------------------------


def test_default_top_k_reaches_the_reader_as_five() -> None:
    """With no `top_k`, the reader receives 5 — EXACT pin of the default via the double."""
    fake = _FakeBackend(chunks=[_cited_chunk(index) for index in range(3)])

    payload = _search(fake, "pregunta barata")

    assert fake.received_top_k == budget.TOP_K_DEFAULT == 5
    assert len(payload["results"]) == 3, "cheap chunks: the budget does not cut"
    assert payload["truncated"] is False


def test_requested_top_k_is_clamped_to_the_hard_cap_before_the_reader() -> None:
    """`top_k=20` is valid but the reader receives `min(20, 8)` = 8 (plan §5)."""
    fake = _FakeBackend(chunks=[_cited_chunk(index) for index in range(10)])

    payload = _search(fake, "pregunta barata", 20)

    assert fake.received_top_k == budget.TOP_K_CAP == 8
    assert len(payload["results"]) == 8


@pytest.mark.parametrize("invalid", [0, -3, 21, 1000])
def test_top_k_outside_the_contract_range_is_a_validation_error(
    backend: SearchBackend, invalid: int
) -> None:
    """Outside [1,20] → `VALIDATION_ERROR` with the legacy shape (plan §5)."""
    payload = _search(backend, "métricas", invalid)

    error = payload["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "VALIDATION_ERROR"


def test_oversized_query_is_a_validation_error_via_the_adapter(backend: SearchBackend) -> None:
    """A query >10 000 chars is rejected by the ADAPTER (`QUERY_MAX_CHARS`) and the.

    handler maps it.
    """
    payload = _search(backend, "x" * 10_001)

    assert payload["error"]["code"] == "VALIDATION_ERROR"


def test_empty_query_is_a_validation_error_via_the_adapter(backend: SearchBackend) -> None:
    """Empty query: port `ValueError` → `VALIDATION_ERROR` at the MCP edge."""
    payload = _search(backend, "   ")

    assert payload["error"]["code"] == "VALIDATION_ERROR"


def test_unicode_query_returns_results_without_escapes(backend: SearchBackend) -> None:
    """Unicode adversarial fixture (CJK/emoji): the handler answers and serializes with no.

    escapes.
    """
    payload = _search(backend, "métricas 日本語 🚀 vacunación")

    assert payload["query"] == "métricas 日本語 🚀 vacunación"
    assert payload.get("error") is None
    round_trip = json.loads(json.dumps(payload, ensure_ascii=False))
    assert round_trip == payload


# --- path_filter at the MCP edge ---------------------------------------------------


def test_invalid_path_filter_is_a_validation_error_before_touching_the_index() -> None:
    """Absolute glob or with `..` → `VALIDATION_ERROR` validated in `paths.py` (untranslated)."""
    backend = _FakeBackend()

    absolute = _search(backend, "métricas", path_filter="/absoluto/*.md")
    traversal = _search(backend, "métricas", path_filter="00-resources/../secreto/*")

    assert absolute["error"]["code"] == "VALIDATION_ERROR"
    assert traversal["error"]["code"] == "VALIDATION_ERROR"


def test_valid_path_filter_restricts_results_to_the_subtree(backend: SearchBackend) -> None:
    """The validated glob reaches THE ADAPTER and prefilters: only the requested subtree."""
    general = _search(backend, "indexación del flujo", 8)
    assert general["results"]
    assert any(
        not str(result["source_path"]).startswith("00-resources/sub/")
        for result in general["results"]
    ), "with no filter there must be results outside sub/ (otherwise the test is vacuous)"

    filtered = _search(backend, "indexación del flujo", 8, path_filter="00-resources/sub/*")

    assert filtered["results"]
    assert all(
        str(result["source_path"]).startswith("00-resources/sub/") for result in filtered["results"]
    )


# --- deterministic budget (criterion 4) ------------------------------------------


def test_budget_cut_sets_truncated_at_the_handler_level() -> None:
    """Budget cut via double: ceiling respected, `truncated` and intact score."""
    costly = [_cited_chunk(index, chars=1500) for index in range(6)]  # 400 tokens each
    fake = _FakeBackend(chunks=costly)

    payload = _search(fake, "pregunta", 8)

    results = payload["results"]
    assert payload["truncated"] is True
    assert 0 < len(results) < 6
    total = sum(budget.estimate_tokens(str(result["text"])) for result in results)
    assert total <= budget.PAYLOAD_TOKEN_CEILING, total
    scores = [result["score"] for result in results]
    assert scores == sorted(scores, reverse=True)
    assert results[0]["score"] == max(chunk.score for chunk in costly), (
        "the highest-score one is NEVER discarded"
    )


@pytest.mark.slow
def test_hundred_chunk_vault_search_shape_and_budget(
    big_backend: SearchBackend, big_vault: IndexedVault
) -> None:
    """T2 verification AC: ≥100 real chunks, full shape and cut budget.

    The ≥100-chunk fixture costs ~170 s of indexing (measured; >60 s) ⇒
    a `slow` test, outside the correctness suite — the normal suite covers
    `search` with this file's small real vault.
    """
    assert _count_chunks(big_vault.vault) >= 100

    payload = _search(big_backend, "métricas y cobertura del corpus generado", 20)

    assert list(payload) == ["query", "took_ms", "truncated", "results"]
    results = payload["results"]
    # `top_k=20` ⇒ effective 8; the budget may cut EARLIER (real chunks
    # of ~1344 chars ≈ 361 tokens ⇒ ~4 fit): the cap is pinned exactly with the
    # double in `test_requested_top_k_is_clamped_to_the_hard_cap_before_the_reader`.
    assert 0 < len(results) <= budget.TOP_K_CAP
    for result in results:
        assert list(result) == CONTRACT_RESULT_FIELDS
    scores = [result["score"] for result in results]
    assert scores == sorted(scores, reverse=True)
    assert all(0.0 <= score <= 1.0 for score in scores)

    truncated_payload = _search(
        big_backend, GRANDE_UNIQUE_TERM, 8, path_filter="00-resources/grande.md"
    )
    truncated_results = truncated_payload["results"]
    assert 2 <= len(truncated_results) < 8, "grande.md produces more chunks than fit"
    assert truncated_payload["truncated"] is True
    total = sum(budget.estimate_tokens(str(result["text"])) for result in truncated_results)
    assert total <= budget.PAYLOAD_TOKEN_CEILING, total


# --- taxonomy: INDEX_EMPTY and E_MODEL_MISMATCH -----------------------------------------


def test_missing_index_returns_index_empty(tmp_path: Path) -> None:
    """Vault with no DB → legacy `INDEX_EMPTY`, WITHOUT loading the embedder (cheap by design)."""
    backend = _VaultSearchBackend(tmp_path, load_config(tmp_path))

    payload = _search(backend, "cualquier pregunta")

    error = payload["error"]
    assert error["code"] == "INDEX_EMPTY"
    assert list(error) == ["code", "message", "details"]


def test_index_model_different_from_config_returns_e_model_mismatch() -> None:
    """Index model ≠ config → `E_MODEL_MISMATCH` + legacy alias, without crossing dims."""
    backend = _FakeBackend(index_models={"modelo-viejo"}, expected_model=SAMPLE_MODEL)

    payload = _search(backend, "métricas")

    error = payload["error"]
    assert error["code"] == "E_MODEL_MISMATCH"
    assert error["details"]["legacy_code"] == "INDEX_STALE_MODEL"


def test_validation_precedes_index_checks() -> None:
    """Edge precedence: invalid args → `VALIDATION_ERROR` without looking at the index."""
    backend = _FakeBackend(index_models=set())  # empty index: must decide nothing

    payload = _search(backend, "métricas", 0)

    assert payload["error"]["code"] == "VALIDATION_ERROR"


def test_unexpected_backend_failure_maps_to_internal() -> None:
    """Unexpected failure → legacy `INTERNAL`; the detail lives in the log, never in the payload."""
    backend = _FakeBackend(error=RuntimeError("detalle interno con traceback falso"))

    payload = _search(backend, "métricas")

    error = payload["error"]
    assert error["code"] == "INTERNAL"
    assert "traceback falso" not in error["message"]


# --- G1: the shared guard covers state AND startup ------------------------------


def test_g1_unexpected_error_in_index_state_phase_is_canonical_internal() -> None:
    """G1: a failure ≠ `ValueError` in the index STATE phase → canonical `INTERNAL`.

    Before G1 that exception escaped to the SDK, which answered with free text
    (spec-mcp-server §Error handling: “canonical JSON payload, never free
    text”). The payload also passes through the real packager: `is_error = true`
    and the detail never travels to the client.
    """
    fake = _FakeBackend(models_error=RuntimeError("tabla chunks sin columna model"))

    payload = _search(fake, "métricas")

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert list(error) == ["code", "message", "details"]
    assert error["code"] == "INTERNAL"
    assert "columna model" not in error["message"], "the detail lives in the log, not the client"


def test_g1_backend_startup_failure_is_canonical_internal() -> None:
    """G1: backend STARTUP (`_backend()` in server) runs UNDER the guard.

    The handler receives a FACTORY, not the instance: resolving the vault root
    and loading the config happen inside the already-guarded handler — a failure there
    also answers canonical `INTERNAL`, never SDK free text.
    """

    def _boom() -> SearchBackend:
        raise RuntimeError("resolve_vault_root ilegible")

    payload = asyncio.run(
        search_handler.search("pregunta", backend_factory=_boom, embedder_available=lambda: True)
    )

    result = json_result(payload)
    assert result.is_error is True
    error = json.loads(result.content[0].text)["error"]
    assert error["code"] == "INTERNAL"
    assert "ilegible" not in error["message"]


def test_error_payloads_are_json_canonical_in_the_wire_form() -> None:
    """The error payload survives `content[0].text`: parseable JSON, no free text."""
    backend = _FakeBackend()  # the index is never touched: validation fails earlier
    error_payload = _search(backend, "métricas", 99)

    text = json.dumps(error_payload, ensure_ascii=False)
    assert json.loads(text) == error_payload
    assert error_payload["error"]["code"] == "VALIDATION_ERROR"


# --- zero network and zero LLM (M3 canary repeated in T2) ------------------------------------


def test_search_completes_with_outbound_network_blocked_and_zero_llm(
    backend: SearchBackend,
) -> None:
    """Full real search with AF_INET/AF_INET6 blocked: zero attempts, zero LLM.

    The socket guard is what would really forbid any egress —including
    an LLM API call—; `HF_HUB_OFFLINE=1` keeps the HF client from even attempting
    to contact (model already cached → 0 attempts, M3(b)).
    """
    attempts: list[object] = []
    with _outbound_blocked(attempts):
        payload = _search(backend, "diagnóstico y tratamiento según la whitelist", 5)

    assert payload["results"], "the search with blocked network returned empty"
    assert attempts == [], f"network egress attempts: {attempts[:5]}"
    imported = sorted(name for name in sys.modules if name.split(".")[0] in LLM_MODULES)
    assert imported == [], f"LLM modules imported during the search: {imported}"


@contextlib.contextmanager
def _outbound_blocked(attempts: list[object]) -> Iterator[None]:
    """Blocks AF_INET/AF_INET6 `connect` recording each attempt (M3(b)).

    Deliberately duplicated from `test_pipeline_integration._outbound_blocked`
    (rule of three not yet reached; both are their respective
    phase's hermeticity seal).
    """
    real_connect = socket.socket.connect

    def _guard(self: socket.socket, address: object, *args: object, **kwargs: object) -> None:
        if self.family in (socket.AF_INET, socket.AF_INET6):
            attempts.append(address)
            raise OSError("T2: salida de red bloqueada durante la búsqueda")
        return real_connect(self, address, *args, **kwargs)  # type: ignore[attr-defined]

    socket.socket.connect = _guard  # type: ignore[method-assign]
    old_offline = os.environ.get("HF_HUB_OFFLINE")
    os.environ["HF_HUB_OFFLINE"] = "1"
    try:
        yield
    finally:
        socket.socket.connect = real_connect  # type: ignore[method-assign]
        if old_offline is None:
            os.environ.pop("HF_HUB_OFFLINE", None)
        else:
            os.environ["HF_HUB_OFFLINE"] = old_offline
