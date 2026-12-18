"""T7: ADVERSARIAL budget fixtures — ≤1600 tokens in ALL of them (plan §6, CP-C AC).

Sources of truth:

* tasks/todo.md T7 + tasks/plan.md §6 T7 — adversarial fixtures (CJK/emoji unicode,
query >10 000 chars → `VALIDATION_ERROR` via the ADAPTER, 1536-byte chunk,
PDF with tables, multibyte chunk); `search` payload ≤1600 tokens in
all of them; with a cut ⇒ `truncated: true` and score order respected.
* specs/spec-mcp-server.md §Token budget — 1600 ceiling over the estimated sum
(chars/4 + 25 per result); `rag_status` <200 covered by T4
(`test_mcp_rag_status.py`, already green).
* docs/BACKLOG.md criterion 4 — ≤2000 tokens/query including context (the
1600 ceiling leaves ≥400 of margin for question + answer).

Test decisions, documented on purpose (T2/T6 convention):

* **Indexing ALWAYS in a subprocess** with its own `TEPOCHCALLI_VAULT_ROOT`
(same pattern and shared indexer as T2 — today
`support.mcp_server.index_vault`, T8's R4 extraction): cocoindex's global
environment admits no two vaults in the parent process.
* **Reuse of T2**: `IndexedVault`, `_search` and `_backend_on` are
imported from T2's module; the adversarial vault's COMPOSITION lives in this
directory's `conftest.py` as a SESSION fixture (P0-1): T7 and T6
share ONE indexing of the same content instead of two.
* **Fixture premises via `parsers`** (Phase 1's real chunker, no network): the
chunk size (1536 BYTES, D11), multibyte-ness and the PDF table are
deterministic properties of `parsers.extract_text`/`chunk_document`; what
`search` returns over the MD sources is verified apart WITH real retrieval
(`path_filter` to anchor each fixture). The PDF is additionally tested at
handler level (post-retrieval budget) AND with real retrieval over the index
(F-T7-2 closed: `app.index_file` now delegates to `parsers.extract_text`).
* **Zero clock assertions** (T3 anti-flake rule): only tokens are measured here
— latency lives in `tests/benchmarks/bench_search.py` (local measurement,
never in the correctness suite).

T7 findings this module records (measured, not estimated):

* **F-T7-1 — the JSON wrapper is not in plan §5's formula.** The contract gate
(Σ `estimate_tokens(text)` ≤ 1600, the “estimated sum” of spec §Budget that
`apply_budget` guarantees) holds in ALL fixtures; but the complete JSON
(`content[0].text`) adds **≈ +150 tokens** of wrapper — query echo + JSON keys + paths —
that plan §5 does not account for. Measured worst case in this module: contract **1590**
→ serialized **1740**. Hence `_assert_within_budget` gates the contract, BOUNDS the wrapper
excess (≤200 tokens) and PUBLISHES both numbers on every failure: trimming more
would demand changing plan §5's frozen formula (a docs decision, forbidden
here — proposed to the lead for T10).
* **F-T7-2 — the flow did NOT index PDFs (CLOSED with this fix).** `app.index_file`
(flow/) read EVERYTHING with `read_text(utf-8)`; a PDF failed with `UnicodeDecodeError`
and the per-file failure is ABSORBED into `skipped` (rc=0, no abort), so
a vault with PDFs indexes them silently… never. The Docling branch
(`parsers.extract_text`) exists and works (this module proves it) but
was NEVER hooked into `index_file` — Phase 1 tests call `parsers`
directly and did not see it. Proof reproduced here with a traceback
(`'utf-8' codec can't decode byte 0xe2 in position 10` over the PDF header).
**Fix applied:** `index_file` delegates to `parsers.extract_text(file_path)`
(via `asyncio.to_thread`: Docling runs in a thread and does not saturate the
environment loop), the PDF really indexes and this module proves it end to
end: rows with F1 identity over the extracted markdown + real `search` with
`offsets_ref == "extract"`.
"""

from __future__ import annotations

import asyncio
import json
from collections.abc import Iterator, Sequence
from pathlib import Path

import pytest
from model_cache import SAMPLE_MODEL
from tepochcalli_flow import citation, parsers
from tepochcalli_flow.layout import DB_RELPATH, TABLE_NAME
from tepochcalli_flow.parsers import DocumentChunk
from tepochcalli_flow.ports import CitedChunk
from tepochcalli_mcp import budget
from tepochcalli_mcp.server import _VaultSearchBackend
from tepochcalli_mcp.tools.search import SearchBackend
from test_mcp_search import (
    IndexedVault,
    _backend_on,
    _search,
)

# Same filter as `test_pdf.py` (TD-9): the INTERNAL DeprecationWarnings of
# Docling when using its own default API are neither from this code nor from
# ours. Module scope (as there) to preserve the suite rule:
# exactly ONE warning — TD-9's expected FutureWarning.
pytestmark = [
    pytest.mark.filterwarnings("ignore:`force_full_page_ocr` is deprecated:DeprecationWarning"),
    pytest.mark.filterwarnings(
        "ignore:This field is deprecated. Use `generate_page_images=True`:DeprecationWarning"
    ),
]

TABLE_PDF = Path(__file__).parents[1] / "fixtures" / "pdf" / "tablas_t7.pdf"
"""Adversarial PDF WITH a gridded TABLE (regenerable: `gen_fixture_pdf.py <dest> --tabla`)."""

DENSE_ANCHOR = "zarpatoria"
"""Unique lexical term of the dense fixture — the query forcing the cut."""

DENSE_SECTIONS = 8
"""Sections of the dense fixture: ≥8 chunks near the 1536-byte cap."""

CJK_QUERY = "東京の天気とメトリクスの観測 🚀"
"""Unicode adversarial fixture: CJK + emoji query."""

EMOJI_LATIN_QUERY = "métricas 📊 de cobertura 🚀 pediatría"
"""Adversarial fixture: emoji embedded in latin-1 text."""

DENSE_QUERY = f"{DENSE_ANCHOR} segmentación de texto denso"
"""Query over the dense fixture (with anchoring `path_filter`, it is deterministic)."""

PDF_QUERY = "presupuesto de latencia embed ensamblado ipc"
"""Query whose vocabulary lives in the adversarial PDF's TABLE."""

GOLDEN_QUERY = "whitelist de extensiones indexables"
"""Short golden query — the base case inside the same payload."""

CONTRACT_CEILING = budget.PAYLOAD_TOKEN_CEILING
"""Contract ceiling: 1600 tokens (plan §5, criterion 4)."""

WRAPPER_TOKENS_BOUND = 200
"""Diagnosed bound (T7) for the full JSON's excess over plan §5.

Measured in this module: ≤150 tokens (short query echo + JSON keys + paths);
200 leaves slack and turns any wrapper widening (e.g.
longer float scores) into a VISIBLE failure. It is NOT a contract ceiling: the
1600 lives over plan §5's formula — see finding F-T7-1 of the docstring.
"""

_DENSE_SENTENCES = (
    f"La segmentación de {DENSE_ANCHOR} mide cuántos bytes caben antes de partir el texto.",
    "Cada oración se repite con variación mínima para que el separador llene chunks completos.",
    "El presupuesto de mil seiscientos tokens obliga a descartar los resultados de menor score.",
    "Esta prosa deliberadamente larga empuja al RecursiveSplitter contra su tope de bytes.",
    f"Nota de método: {DENSE_ANCHOR} es un vocablo único que ninguna otra fuente contiene.",
    "Los offsets de carácter se miden sobre el markdown crudo, igual que en cualquier otra nota.",
    "La repetición es determinista: ni el orden de las secciones ni su número cambian.",
    "Un chunk de mil quinientos bytes cuesta trescientos setenta y cinco tokens más la citación.",
)

_CJK_SENTENCES = (
    "東京の天気は曇りで、観測メトリクスは安定しています。",
    "中国語の分词と検索は多字节文字の慎重な処理を必要とします。",
    "データの前処理は重要です 🚀 絵文字も含む本文をそのまま索引化する。",
    "检索预算以字符计数为准，而不是字节数 📊。",
    "気象観測の記録は毎日同じ形式で保存されます。",
    "多字节文本的成本按字符估算，emoji 也占用一个字符位置。",
)


def _dense_content() -> str:
    """Dense prose (~30 KB, 8 sections) for chunks near the 1536-byte cap."""
    sections = [f"# Documento denso sobre {DENSE_ANCHOR}\n"]
    for index in range(DENSE_SECTIONS):
        body = " ".join(
            _DENSE_SENTENCES[(index + offset) % len(_DENSE_SENTENCES)] for offset in range(32)
        )
        sections.append(f"\n## Sección {index} de {DENSE_ANCHOR}\n\n{body}\n")
    return "".join(sections)


def _cjk_content() -> str:
    """Dense CJK + emoji (~4 500 chars ≈ 13 KB): multibyte chunks, bytes ≫ chars."""
    sections = ["# 東京の天気観測ノート\n"]
    for index in range(6):
        body = " ".join(
            _CJK_SENTENCES[(index + offset) % len(_CJK_SENTENCES)] for offset in range(8)
        )
        sections.append(f"\n## 観測 {index}\n\n{body}\n")
    return "".join(sections)


# The adversarial vault and its builder live in this directory's `conftest.py`
# (SESSION fixture shared with `test_mcp_token_budget` — P0-1): here it is only
# consumed. The PDF is COPIED and really INDEXED there (F-T7-2 fix:
# `index_file` delegates to `parsers.extract_text`, Docling runs inside the
# subprocess): its presence in the index is what makes the search test over
# the indexed PDF firm.


@pytest.fixture(scope="module")
def backend(adversarial_vault: IndexedVault) -> Iterator[_VaultSearchBackend]:
    """Real backend over the adversarial vault — PRIMED (T2's M3 pattern, `_backend_on`)."""
    yield from _backend_on(adversarial_vault)


@pytest.fixture(scope="module")
def pdf_markdown() -> str:
    """Text of the tabular PDF extracted by markitdown (real `parsers` branch)."""
    return parsers.extract_text(TABLE_PDF)


@pytest.fixture(scope="module")
def pdf_chunks(pdf_markdown: str) -> list[DocumentChunk]:
    """REAL chunks of the tabular PDF (`chunk_document` over its markdown, F1 intact)."""
    return parsers.chunk_document(pdf_markdown, "00-resources/tablas.pdf")


def _read_pdf_rows(vault: Path) -> list[dict[str, object]]:
    """`tablas.pdf` rows in LanceDB — read-only (T2's `_count_chunks` pattern)."""
    import lancedb

    async def _go() -> list[dict[str, object]]:
        db = await lancedb.connect_async(str(vault / DB_RELPATH))
        try:
            table = await db.open_table(TABLE_NAME)
            arrow = await table.to_arrow()
        finally:
            db.close()
        return [row for row in arrow.to_pylist() if row["source_path"] == "00-resources/tablas.pdf"]

    return asyncio.run(_go())


class _StaticBackend:
    """Minimal double of the `SearchBackend` port with REAL given chunks.

    Pattern sanctioned by T2 for budget: `apply_budget` runs AFTER
    retrieval, so delivering the PDF's real `DocumentChunk`s converted
    to the `CitedChunk` port exercises handler and budget identical to production —
    only who picks the chunks changes.
    """

    def __init__(self, chunks: Sequence[CitedChunk]) -> None:
        """Store the chunks `cited_chunks` will return (up to `top_k`)."""
        self._chunks = list(chunks)

    @property
    def expected_model(self) -> str:
        """Configured model — the same as the real vault's rows."""
        return SAMPLE_MODEL

    async def index_models(self) -> set[str]:
        """“Index with a known model”: the default, same as the golden vault."""
        return {SAMPLE_MODEL}

    async def cited_chunks(
        self, query: str, top_k: int, path_filter: str | None
    ) -> list[CitedChunk]:
        """Return the fixture's first `top_k` chunks, in order (scores already descending)."""
        del query, path_filter  # the fixture does not search: it delivers its fixed list
        return self._chunks[:top_k]


def _cited_chunks(chunks: Sequence[DocumentChunk]) -> list[CitedChunk]:
    """Real `DocumentChunk` → `CitedChunk` port with descending synthetic scores (T2 pattern)."""
    return [
        CitedChunk(
            text=chunk.text,
            source_path=chunk.source_path,
            heading=chunk.heading,
            char_start=chunk.char_start,
            char_end=chunk.char_end,
            score=1.0 - index * 0.01,
            offsets_ref=citation.offsets_ref_for(chunk.doc_kind),
        )
        for index, chunk in enumerate(chunks)
    ]


def _assert_within_budget(payload: dict[str, object]) -> None:
    """≤1600 by the contract formula + bounded and PUBLISHED wrapper (F-T7-1).

    * `contract` = Σ `estimate_tokens(text)` over the results — the “estimated
    sum” of spec §Budget that `apply_budget` guarantees: IT is the 1600
    gate, and the one plan §5 defines the payload ceiling over.
    * `serialized` = `estimate_tokens` of the COMPLETE JSON (`ensure_ascii=False`,
    identical to `content[0].text`): its EXCESS over the contract (query echo +
    JSON keys + paths, ≈150 measured) is bounded to `WRAPPER_TOKENS_BOUND` and
    BOTH numbers travel in any failure message — see finding F-T7-1 of the
    module docstring before touching this gate.
    """
    assert "error" not in payload, payload
    results = payload["results"]
    assert isinstance(results, list)
    contract = sum(budget.estimate_tokens(str(result["text"])) for result in results)
    scores = [float(result["score"]) for result in results]
    serialized = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
    assert contract <= CONTRACT_CEILING, (
        f"contract cost {contract} > {CONTRACT_CEILING} (serialized={serialized})"
    )
    assert 0 <= serialized - contract <= WRAPPER_TOKENS_BOUND, (
        f"wrapper {serialized - contract} tokens "
        f"out of bound (contract={contract}, serialized={serialized})"
    )
    assert scores == sorted(scores, reverse=True), scores


# --- fixture premises: Phase 1's chunker produces what the AC asks -------------


def test_dense_fixture_yields_near_cap_chunks_of_at_most_1536_bytes() -> None:
    """1536-byte chunk (D11): ≥8 chunks, some near the cap, NEVER >1536.

    The splitter packs at sentence boundaries, so chunks land
    NEAR the cap (not exact at 1536); the premise that matters for the cut
    is the last one: 8 such chunks do not fit in 1600, so `top_k=8` ALWAYS cuts.
    """
    chunks = parsers.chunk_document(_dense_content(), "00-resources/denso.md")
    sizes = [len(chunk.text.encode("utf-8")) for chunk in chunks]

    assert len(sizes) >= 8, f"the dense fixture needs ≥8 chunks to force a cut: {len(sizes)}"
    assert max(sizes) >= 1400, f"no chunk near the 1536 cap: {sizes}"
    assert max(sizes) <= 1536, f"D11 cap broken: {max(sizes)} bytes"
    cheapest = min(sizes) // 4 + budget.CITATION_OVERHEAD_TOKENS
    assert 8 * cheapest > CONTRACT_CEILING, (
        f"8 chunks of {cheapest} tokens would not exceed 1600: "
        f"the cut would stop being guaranteed (sizes={sizes})"
    )


def test_cjk_fixture_yields_multibyte_chunks_where_bytes_far_outweigh_chars() -> None:
    """Multibyte chunk: bytes ≥ 2× chars in at least one CJK-fixture chunk."""
    chunks = parsers.chunk_document(_cjk_content(), "00-resources/cjk.md")

    multibyte = [
        chunk
        for chunk in chunks
        if len(chunk.text.encode("utf-8")) >= 900
        and len(chunk.text.encode("utf-8")) >= 2 * len(chunk.text)
    ]
    assert multibyte, "no CJK chunk is truly multibyte (bytes ≥ 2× chars)"


# --- real search over each adversarial fixture ------------------------------------------


def test_cjk_emoji_query_returns_results_within_both_budget_readings(
    backend: SearchBackend,
) -> None:
    """CJK+emoji query: answers with no error, round through JSON and ≤1600."""
    payload = _search(backend, CJK_QUERY)

    assert payload.get("error") is None
    round_trip = json.loads(json.dumps(payload, ensure_ascii=False))
    assert round_trip == payload
    _assert_within_budget(payload)


def test_emoji_latin_mixed_query_stays_within_budget(backend: SearchBackend) -> None:
    """Emoji embedded in latin-1: the estimator counts CHARS, not bytes (adversarial fixture)."""
    _assert_within_budget(_search(backend, EMOJI_LATIN_QUERY))


def test_dense_cut_is_flagged_truncated_with_score_order_and_full_results(
    backend: SearchBackend,
) -> None:
    """The dense fixture with `top_k=8` exceeds 1600 ⇒ cut, `truncated` and intact order."""
    payload = _search(backend, DENSE_QUERY, 8, path_filter="00-resources/denso.md")

    results = payload["results"]
    assert payload["truncated"] is True, "8 chunks of ~400 tokens do not fit in 1600"
    assert 0 < len(results) < 8
    assert any(len(str(result["text"]).encode("utf-8")) >= 1400 for result in results), (
        "the ~1536-byte chunk premise must survive retrieval"
    )
    _assert_within_budget(payload)


def test_multibyte_chunks_survive_retrieval_within_budget(backend: SearchBackend) -> None:
    """Retrieval anchored to the CJK fixture: real multibyte chunks within the ceiling."""
    payload = _search(backend, CJK_QUERY, 8, path_filter="00-resources/cjk.md")

    results = payload["results"]
    assert results, "path_filter cjk.md must return chunks"
    assert all(str(result["source_path"]).endswith("cjk.md") for result in results)
    assert any(
        len(str(result["text"]).encode("utf-8")) >= 900
        and len(str(result["text"]).encode("utf-8")) >= 2 * len(str(result["text"]))
        for result in results
    ), "retrieval must bring a truly multibyte chunk"
    _assert_within_budget(payload)


def test_pdf_with_table_is_extracted_as_markdown_table_by_markitdown(
    pdf_markdown: str,
) -> None:
    """“PDF with tables” premise: markitdown emits the grid as a markdown TABLE.

    ≥10 lines starting with `|` (13 rows + separator of the
    `gen_fixture_pdf.py --tabla` grid) with their cells: the table IS extracted.
    """
    pipe_lines = [line for line in pdf_markdown.splitlines() if line.strip().startswith("|")]

    assert len(pipe_lines) >= 10, f"markitdown did not emit a markdown table: {pdf_markdown!r}"
    assert "Etapa" in pdf_markdown and "120 ms" in pdf_markdown


def test_pdf_table_chunks_flow_through_the_real_handler_within_budget(
    pdf_chunks: list[DocumentChunk],
) -> None:
    """“PDF with tables” in the REAL handler: citations over `tablas.pdf`, ≤1600, D11 intact.

    The PDF's REAL chunks (markitdown → `chunk_document`) enter the handler
    through the `SearchBackend` port with synthetic scores (T2's budget
    pattern): the cut is POST-retrieval, so the exercised budget is production's
    — real retrieval over the same indexed PDF is covered by
    `test_search_over_the_indexed_pdf_returns_its_table_chunks`.
    """
    backend = _StaticBackend(_cited_chunks(pdf_chunks))

    payload = _search(backend, PDF_QUERY, 8)

    results = payload["results"]
    assert results, "the PDF fixture must produce chunks"
    assert all(str(result["source_path"]) == "00-resources/tablas.pdf" for result in results)
    assert any("|" in str(result["text"]) for result in results), (
        "no chunk delivers markdown-table content"
    )
    sizes = [len(chunk.text.encode("utf-8")) for chunk in pdf_chunks]
    assert max(sizes) <= 1536, f"D11 cap also governs the PDF's markdown: {sizes}"
    _assert_within_budget(payload)


def test_search_over_the_indexed_pdf_returns_its_table_chunks(
    backend: SearchBackend,
) -> None:
    """End-to-end AC “PDF with tables” via SEARCH: F-T7-2 closed, the PDF IS indexed."""
    payload = _search(backend, PDF_QUERY, 8, path_filter="00-resources/tablas.pdf")

    assert payload["results"], "path_filter tablas.pdf must return the PDF's chunks"
    assert all(
        str(result["source_path"]) == "00-resources/tablas.pdf" for result in payload["results"]
    )
    assert all(
        result["offsets_ref"] == citation.OFFSETS_REF_EXTRACT for result in payload["results"]
    ), "a PDF's offsets cite the extracted markdown (frozen T7 decision)"
    _assert_within_budget(payload)


def test_pdf_is_indexed_as_rows_whose_offsets_cite_the_extracted_markdown(
    adversarial_vault: IndexedVault,
) -> None:
    """Acceptance AC (F-T7-2 closed): the PDF inside `00-resources/` ends up INDEXED.

    Every row of `tablas.pdf` exists in the table with `doc_kind="pdf"` and its
    F1 identity holds over the text markitdown extracted — never over
    the binary (D50). The search itself goes apart, in
    `test_search_over_the_indexed_pdf_returns_its_table_chunks`.
    """
    rows = _read_pdf_rows(adversarial_vault.vault)

    assert rows, "the PDF must produce rows in the chunks table (F-T7-2)"
    markdown = parsers.extract_text(TABLE_PDF)
    for row in rows:
        assert row["doc_kind"] == "pdf"
        assert citation.verify_slice_identity(
            markdown, int(row["char_start"]), int(row["char_end"]), str(row["text"])
        ), f"F1 identity broken in [{row['char_start']}, {row['char_end']})"


def test_short_golden_query_stays_within_budget(backend: SearchBackend) -> None:
    """The BASE case (short query over the golden one) also stays under the ceiling."""
    _assert_within_budget(_search(backend, GOLDEN_QUERY))


def test_oversized_query_is_rejected_by_the_adapter_with_a_small_error_payload(
    backend: SearchBackend,
) -> None:
    """Query >10 000 chars: ADAPTER (reader) `VALIDATION_ERROR` and error payload ≤1600."""
    payload = _search(backend, "x" * 10_001)

    assert payload["error"]["code"] == "VALIDATION_ERROR"
    serialized = budget.estimate_tokens(json.dumps(payload, ensure_ascii=False))
    assert serialized <= CONTRACT_CEILING, serialized


@pytest.mark.parametrize(
    ("label", "query", "top_k", "path_filter"),
    [
        ("cjk_emoji", CJK_QUERY, 5, None),
        ("emoji_latin", EMOJI_LATIN_QUERY, 5, None),
        ("denso_corte", DENSE_QUERY, 8, "00-resources/denso.md"),
        ("cjk_multibyte", CJK_QUERY, 8, "00-resources/cjk.md"),
        ("dorada", GOLDEN_QUERY, 5, None),
        ("top_k_maximo", "métricas de cobertura", 20, None),
    ],
)
def test_every_adversarial_payload_stays_under_1600_tokens(
    backend: SearchBackend, label: str, query: str, top_k: int, path_filter: str | None
) -> None:
    """AC: ≤1600 tokens IN ALL fixtures — gated contract + published wrapper.

    The tabular-PDF case is not here: its budget is covered by
    `test_pdf_table_chunks_flow_through_the_real_handler…` (handler) and
    `test_search_over_the_indexed_pdf_returns_its_table_chunks` (real retrieval).
    """
    payload = _search(backend, query, top_k, path_filter=path_filter)

    assert list(payload) == ["query", "took_ms", "truncated", "results"], label
    _assert_within_budget(payload)
