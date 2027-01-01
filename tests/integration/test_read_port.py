"""T9: `ChunkReader` read port + LanceDB adapter — queryable row (M4).

Sources of truth:

* specs/spec-mcp-server.md §search — FROZEN shape of the result
`{text, source_path, heading, char_start, char_end, score}`; nullable
`heading` (D13) and ALWAYS present; `path_filter` as a vault-relative glob
with the `*`→`%` translation to `LIKE`; descending hybrid ANN+FTS `score`
∈ [0,1]; extension fields additive only (Hyrum, ADR-005).
* specs/spec-rag-engine.md §Target LanceDB + indexes — the `chunks` table with
ANN over `embedding` + FTS over `text` (both declared by T6) is the store
behind the port (§Engine-migration escape hatch).
* docs/adr/adr-005-mcp-ports-adapters.md — “precise citation is structural,
not optional”: the port ALWAYS returns the six fields.
* tasks/todo.md → T9 AC — protocol with no LanceDB/CocoIndex deps, normalized
score, `path_filter` glob, CLI verifier, ANN+FTS <500ms p95 (preliminary).

Test decisions, documented on purpose:

* **The indexed vault is built in a SUBPROCESS.** `app.update_blocking()`
uses cocoindex's global environment: a second call IN THE SAME
process reuses the first one's environment and writes to the wrong vault
(empirical T9 probe, confirmed). The fixture launches the update in
a `subprocess` with its own `TEPOCHCALLI_VAULT_ROOT` —real isolation— and
with the network off when the resolved cache already contains the model
(`model_cache.offline_env`: external `HF_HOME` > T1 spike if it exists >
`~/.cache/huggingface`, symlink inside the vault; cold, the single
download CI persists with `actions/cache` is allowed, T11).
* **The reader only READS.** The verifier test snapshots
`<vault>/.tepochcalli/db/` before/after the CLI run and asserts
byte for byte (mtime_ns + size) that nothing changed.
* **PRELIMINARY latency.** 10 queries over the golden corpus (~7 chunks):
a smoke assertion, not a bench — the 10k/1k bench is Phase 6 (T10).
"""

from __future__ import annotations

import asyncio
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Iterator
from dataclasses import dataclass, fields
from pathlib import Path
from typing import Any, get_type_hints

import pytest
from model_cache import SAMPLE_MODEL, link_model_cache, offline_env, resolve_model_cache
from sentence_transformers import SentenceTransformer
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import citation
from tepochcalli_flow import config as flow_config
from tepochcalli_flow.adapters import lancedb_reader
from tepochcalli_flow.adapters.lancedb_reader import (
    LanceDBChunkReader,
    path_filter_to_like_predicate,
)
from tepochcalli_flow.layout import DB_RELPATH
from tepochcalli_flow.ports import ChunkReader, CitedChunk

FIXTURE_VAULT = Path(__file__).parents[1] / "fixtures" / "vault_markdown"

CONTRACT_FIELDS = [
    "text",
    "source_path",
    "heading",
    "char_start",
    "char_end",
    "score",
    "offsets_ref",
]

PLAIN_TXT_CONTENT = (
    "Texto plano de prueba sin jerarquía de headings.\n\n"
    "Segundo párrafo: un archivo sin ningún heading padre debe producir chunks "
    "cuyo campo `heading` exista en el resultado con valor null —nunca una "
    "cadena vacía— según D13 en spec-rag-engine.md §Target LanceDB.\n"
)

UNDERSCORE_CONTENT = (
    "# Nota con guion bajo\n\n"
    "Este archivo se llama `con_guion_bajo.md`: su ruta literal contiene un "
    "guion bajo, que un LIKE sin escapar confundiría con el comodín de un "
    "solo carácter. El glob exacto debe casar SOLO con esta nota.\n"
)

UPDATE_SCRIPT = "from tepochcalli_flow.app import app; app.update_blocking()"

VERIFY_TIMEOUT_S = 900
# 900 s, not 300: importing cocoindex+lancedb+pyarrow takes ~250 s on fuseblk and
# `test-engine` runs with 3 xdist workers (the product uses 900 s for the same reason).

GOLDEN_QUERIES = [
    "whitelist de extensiones indexables",
    "citas con offsets de carácter exactos",
    "anidamiento libre de carpetas",
    "archivos ocultos y privacidad",
    "parseo de markdown y texto plano",
    "heading nulo en archivo sin jerarquía",
    "guion bajo en el nombre del archivo",
    "solape entre chunks consecutivos",
    "qué formatos indexa el flujo",
    "derivación de metadatos por chunk",
]
"""10 fixed queries for the preliminary latency measurement (deterministic)."""


@dataclass(frozen=True)
class IndexedVault:
    """T9 temporary vault already indexed by the real flow (subprocess)."""

    vault: Path
    """Temporary vault root."""

    model_cache: Path
    """Model cache the `.tepochcalli/models` symlink points at."""


@pytest.fixture(scope="module")
def indexed_vault(tmp_path_factory: pytest.TempPathFactory) -> Iterator[IndexedVault]:
    """Temporary vault with the golden fixture + plano.txt + guion_bajo, indexed.

    The update runs in a subprocess (see module docstring): isolated cocoindex
    environment, model from the cache `model_cache` resolves
    (external or spike) and network off when that cache already contains it.
    """
    vault = tmp_path_factory.mktemp("vault-t9")
    shutil.copytree(FIXTURE_VAULT, vault, dirs_exist_ok=True)
    (vault / citation.RESOURCES_DIR / "plano.txt").write_text(PLAIN_TXT_CONTENT, encoding="utf-8")
    (vault / citation.RESOURCES_DIR / "con_guion_bajo.md").write_text(
        UNDERSCORE_CONTENT, encoding="utf-8"
    )

    cache = resolve_model_cache()
    models_link = link_model_cache(vault, cache)

    env = {
        **os.environ,
        flow_app.VAULT_ROOT_ENV: str(vault),
        "HF_HOME": str(models_link),
        "SENTENCE_TRANSFORMERS_HOME": str(models_link),
        **offline_env(cache),
    }
    env.pop("COCOINDEX_DB", None)
    proc = subprocess.run(
        [sys.executable, "-c", UPDATE_SCRIPT],
        env=env,
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert proc.returncode == 0, (
        f"update_blocking() failed in subprocess:\n{proc.stdout}\n{proc.stderr}"
    )
    assert (vault / DB_RELPATH).exists(), "the update did not materialize LanceDB in the vault"
    yield IndexedVault(vault=vault, model_cache=models_link)


@pytest.fixture(scope="module")
def reader(indexed_vault: IndexedVault) -> LanceDBChunkReader:
    """Real adapter over the indexed vault, with the configured MiniLM embedder."""
    monkeypatch = pytest.MonkeyPatch()
    try:
        monkeypatch.setenv("HF_HOME", str(indexed_vault.model_cache))
        monkeypatch.setenv("SENTENCE_TRANSFORMERS_HOME", str(indexed_vault.model_cache))
        monkeypatch.setenv("HF_HUB_OFFLINE", "1")
        model = SentenceTransformer(SAMPLE_MODEL, device="cpu")
        yield LanceDBChunkReader(
            db_uri=indexed_vault.vault / DB_RELPATH,
            embed=lambda query: model.encode(query).tolist(),
        )
    finally:
        monkeypatch.undo()


# --- frozen contract of the result (spec-mcp-server §search) ----------------


def test_chunk_result_shape_is_the_frozen_contract() -> None:
    """`CitedChunk` exposes EXACTLY the 6 frozen fields, in spec order."""
    assert [field.name for field in fields(CitedChunk)] == CONTRACT_FIELDS


def test_chunk_result_heading_is_nullable_and_the_rest_required() -> None:
    """D13 in the result: `heading: str | None`; the other five, non-null."""
    hints = get_type_hints(CitedChunk)
    assert hints["heading"] == str | None
    for name in CONTRACT_FIELDS:
        if name != "heading":
            assert hints[name] is not Any, f"{name} must be required and not annotated Any"


def test_lancedb_adapter_satisfies_the_port() -> None:
    """The LanceDB adapter implements the `ChunkReader` protocol (structural)."""
    assert isinstance(LanceDBChunkReader.__new__(LanceDBChunkReader), ChunkReader)


def test_cited_chunk_row_mapping_pins_offsets_ref_from_doc_kind() -> None:
    """`offsets_ref` is derived from the persisted row's `doc_kind`: pdf→extract, md→source."""
    base = dict(
        text="t",
        source_path="00-resources/a.md",
        heading=None,
        char_start=0,
        char_end=1,
        _relevance_score=1.0,
    )
    rows: list[dict[str, Any]] = [
        {**base, "doc_kind": "md"},
        {**base, "doc_kind": "pdf", "source_path": "00-resources/articulo.pdf"},
    ]

    chunks = lancedb_reader._to_cited_chunks(rows)

    assert [chunk.offsets_ref for chunk in chunks] == ["source", "extract"]


def test_search_returns_the_frozen_shape_with_nullable_heading(
    reader: LanceDBChunkReader,
) -> None:
    """Every return carries the 6 fields; `heading` is str or None, never absent."""
    results = _search(reader, "markdown indexado con citas", top_k=10)
    assert results, "the general query returned zero chunks"
    paths = set()
    for chunk in results:
        assert isinstance(chunk, CitedChunk)
        assert isinstance(chunk.text, str) and chunk.text
        assert isinstance(chunk.source_path, str)
        assert chunk.heading is None or isinstance(chunk.heading, str)
        assert isinstance(chunk.char_start, int)
        assert isinstance(chunk.char_end, int)
        assert chunk.char_start < chunk.char_end
        assert isinstance(chunk.score, float)
        paths.add(chunk.source_path)
    assert any(chunk.heading is None for chunk in results), (
        "plano.txt produces chunks with null heading (D13)"
    )
    assert any(isinstance(chunk.heading, str) for chunk in results), (
        "nota.md produces chunks with a parent heading"
    )
    assert "00-resources/con_guion_bajo.md" in paths


def test_scores_are_normalised_to_unit_interval_and_descending(
    reader: LanceDBChunkReader,
) -> None:
    """`score` ∈ [0,1] and guaranteed descending order (spec-mcp-server §search)."""
    results = _search(reader, "offsets y citas exactas", top_k=8)
    assert results
    scores = [chunk.score for chunk in results]
    assert all(0.0 <= score <= 1.0 for score in scores), scores
    assert scores == sorted(scores, reverse=True), scores


# --- path_filter: vault-relative glob (equiv. * → % from Phase 2) -------------


def test_path_filter_glob_narrows_results_to_the_matching_subtree(
    reader: LanceDBChunkReader,
) -> None:
    """`sub/*` only returns `sub/` chunks; `*.md` excludes `.txt` (LIKE semantics).

    `*` translates to SQL LIKE's `%` (spec-mcp-server §search), which DOES cross
    `/`: `00-resources/*.md` also includes nested `.md` files —a different match
    than the shell's, and that IS the frozen equivalence Phase 2
    will filter with in SQL—.
    """
    general = _search(reader, "indexación del flujo", top_k=10)
    assert {chunk.source_path for chunk in general} >= {
        "00-resources/nota.md",
        "00-resources/sub/carpeta/anidada.md",
    }

    sub = _search(reader, "indexación del flujo", top_k=10, path_filter="00-resources/sub/*")
    assert sub, "the 00-resources/sub/* glob returned zero chunks"
    assert all(chunk.source_path.startswith("00-resources/sub/") for chunk in sub)

    md_only = _search(reader, "indexación del flujo", top_k=10, path_filter="00-resources/*.md")
    assert md_only
    assert all(chunk.source_path.endswith(".md") for chunk in md_only)
    assert "00-resources/sub/carpeta/anidada.md" in {chunk.source_path for chunk in md_only}, (
        "`*`≡`%` crosses `/`: nested .md files also match (LIKE semantics, §search)"
    )
    assert all(chunk.source_path != "00-resources/plano.txt" for chunk in md_only)


def test_path_filter_exact_glob_with_literal_underscore_matches_only_it(
    reader: LanceDBChunkReader,
) -> None:
    """The literal `_` of `con_guion_bajo.md` is escaped: exact matching."""
    exact = _search(
        reader,
        "guion bajo en el nombre",
        top_k=5,
        path_filter="00-resources/con_guion_bajo.md",
    )
    assert exact
    assert all(chunk.source_path == "00-resources/con_guion_bajo.md" for chunk in exact)

    # `?` is the single-character wildcard: it matches `con_guion_bajo` with any
    # character at the `_` position — Phase 2 semantics, unescaped.
    wildcarded = _search(
        reader,
        "guion bajo en el nombre",
        top_k=5,
        path_filter="00-resources/con?guion_bajo.md",
    )
    assert wildcarded
    assert all(chunk.source_path == "00-resources/con_guion_bajo.md" for chunk in wildcarded)


def test_path_filter_to_like_predicate_pins_the_phase2_equivalence() -> None:
    """The glob→LIKE translation is frozen: `*`→`%`, `?`→`_`, escaping and quotes."""
    assert path_filter_to_like_predicate("00-resources/sub/*") == (
        "source_path LIKE '00-resources/sub/%' ESCAPE '\\'"
    )
    # `**` translates as two `%` and the literal `/` is kept: `%%/%` ≡ `%`
    # in LIKE (`%` crosses `/`), semantically identical to plain `*`.
    assert path_filter_to_like_predicate("00-resources/lit/**/*.pdf") == (
        "source_path LIKE '00-resources/lit/%%/%.pdf' ESCAPE '\\'"
    )
    assert path_filter_to_like_predicate("00-resources/?.md") == (
        "source_path LIKE '00-resources/_.md' ESCAPE '\\'"
    )
    # literal `_` escaped; literal `%` escaped; doubled quote (safe SQL).
    assert path_filter_to_like_predicate("00-resources/a_b.md") == (
        "source_path LIKE '00-resources/a\\_b.md' ESCAPE '\\'"
    )
    assert path_filter_to_like_predicate("00-resources/100%.md") == (
        "source_path LIKE '00-resources/100\\%.md' ESCAPE '\\'"
    )
    assert path_filter_to_like_predicate("00-resources/o'brien.md") == (
        "source_path LIKE '00-resources/o''brien.md' ESCAPE '\\'"
    )
    # Glob multibyte is kept as-is in the pattern (UTF-8 in LIKE).
    assert path_filter_to_like_predicate("00-resources/lit/ñ-日-o'brien.md") == (
        "source_path LIKE '00-resources/lit/ñ-日-o''brien.md' ESCAPE '\\'"
    )


def test_path_filter_to_like_predicate_rejects_globs_beyond_the_cap() -> None:
    """W-08: the MCP edge's 1024-char cap is re-validated in the adapter.

    Defense in depth WITHOUT duplicating the translation: the same length
    literal, two edges (`mcp.paths` —here the adapter—).
    """
    ok = "00-resources/" + "a" * (1024 - len("00-resources/"))
    assert path_filter_to_like_predicate(ok).startswith("source_path LIKE ")
    with pytest.raises(ValueError, match="1024"):
        path_filter_to_like_predicate("00-resources/" + "a" * 1025)


def test_invalid_inputs_are_rejected_at_the_boundary(
    reader: LanceDBChunkReader,
) -> None:
    """Port-edge validation: empty query, top_k<1, absolute glob or `..`."""
    with pytest.raises(ValueError, match="query is empty"):
        _search(reader, "   ")
    with pytest.raises(ValueError, match="top_k"):
        _search(reader, "markdown", top_k=0)
    with pytest.raises(ValueError, match="relative to the vault"):
        _search(reader, "markdown", path_filter="/absoluto/*.md")
    with pytest.raises(ValueError, match=r"\.\."):
        _search(reader, "markdown", path_filter="00-resources/../secreto/*.md")
    with pytest.raises(ValueError, match=r"\.\."):  # normalized backslash → same escaping
        _search(reader, "markdown", path_filter="00-resources\\..\\secreto\\*.md")
    with pytest.raises(ValueError, match="budget"):  # query cap (10k frontier)
        _search(reader, "x" * 10_001)


# --- hybrid ANN + FTS ----------------------------------------------------------


def test_hybrid_query_exercises_both_ann_and_fts_indexes(
    reader: LanceDBChunkReader,
) -> None:
    """The adapter's search plan uses KNN (ANN) + FTS + RRF fusion."""
    plan = asyncio.run(reader.explain_plan("citas de markdown"))
    assert "KNNVectorDistance" in plan, f"no ANN leg:\n{plan}"
    assert "_score" in plan, f"no FTS leg:\n{plan}"
    assert "RRFReranker" in plan, f"no RRF fusion:\n{plan}"


def test_explain_plan_rejects_invalid_inputs_and_honours_the_path_filter(
    reader: LanceDBChunkReader,
) -> None:
    """T9 diagnostic with the SAME edge as `search`, and the prefilter applied to the plan.

    `explain_plan` must reject an empty query and `top_k < 1` just like `search`
    (ValueError at the port edge, spec-mcp-server §search) and, with
    a `path_filter`, the plan must include the frozen SQL predicate
    (`source_path LIKE ...`): the filter applies as a PREFILTER over both
    legs, not after fusion.
    """
    with pytest.raises(ValueError, match="query is empty"):
        asyncio.run(reader.explain_plan("   "))
    with pytest.raises(ValueError, match="top_k"):
        asyncio.run(reader.explain_plan("markdown", top_k=0))

    plan = asyncio.run(reader.explain_plan("citas", top_k=3, path_filter="00-resources/sub/*"))

    assert "KNNVectorDistance" in plan
    assert "source_path LIKE" in plan, plan
    assert "00-resources/sub/%" in plan, plan


def test_lexical_and_semantic_queries_both_return_cited_hits(
    reader: LanceDBChunkReader,
) -> None:
    """Both the exact lexical term and the paraphrase return valid citations."""
    lexico = _search(reader, "whitelist", top_k=3)
    assert lexico
    assert any("whitelist" in chunk.text.lower() for chunk in lexico), (
        "the FTS leg must bring the chunk containing 'whitelist'"
    )

    semantico = _search(reader, "¿qué formatos acepta el pipeline?", top_k=3)
    assert semantico
    for chunk in semantico:
        assert chunk.source_path.startswith("00-resources/")
        assert 0.0 <= chunk.score <= 1.0


@pytest.mark.slow
def test_search_latency_p95_under_500ms_preliminary(reader: LanceDBChunkReader) -> None:
    """PRELIMINARY: p95 < 500ms over 10 queries of the golden corpus (~7 chunks).

    **`@pytest.mark.slow`** — it is a MEASUREMENT, not a correctness assertion, and
    with n=10 the p95 (nearest-rank) is the sample **maximum**: any
    outlier topples it. Empirically measured: in the full suite this test
    fails while isolated it passes comfortably (39ms), because Docling (~2GB
    RSS) and MiniLM push the machine into **swap** (1.5GB used) and a query that
    pays a page-fault exceeds 500ms. What is measured there is the machine's memory,
    not the searcher's latency — hence it lives outside the correctness
    suite (`addopts = "-m 'not slow'"`, the filter T11 already prescribed).

    Smoke assertion, NOT a bench: the corpus has ~7 chunks and
    brute-force already meets it (spec-rag-engine §Target), so this figure does NOT
    extrapolate to 10k/1k (Phase 6 / T10 measures for real). It includes the query
    embed, which is spec-mcp-server §Budgets' measurement point.

    Run: `uv run python -m pytest -m slow`.
    """
    _search(reader, "calentamiento del embedder", top_k=1)  # warm-up: lazy loading
    latencies_ms: list[float] = []
    for query in GOLDEN_QUERIES:
        start = time.perf_counter()
        results = _search(reader, query, top_k=5)
        elapsed_ms = (time.perf_counter() - start) * 1000.0
        assert results, f"golden query with no results: {query!r}"
        latencies_ms.append(elapsed_ms)
    p95 = sorted(latencies_ms)[9]  # nearest-rank: ceil(0.95 * 10) = 10th element
    print(f"\n[T9 latencia preliminar] p95={p95:.1f}ms muestras={latencies_ms}")
    assert p95 < 500.0, f"preliminary p95 {p95:.1f}ms >= 500ms: {latencies_ms}"


# --- CLI verifier (M4) --------------------------------------------------------


def test_verify_cli_counts_rows_and_prints_cited_chunks_read_only(
    indexed_vault: IndexedVault,
) -> None:
    """The verifier opens the real vault, counts rows, cites results and does NOT write."""
    db_dir = indexed_vault.vault / ".tepochcalli" / "db"
    before = _snapshot(db_dir)

    env = {
        **os.environ,
        "HF_HOME": str(indexed_vault.model_cache),
        "SENTENCE_TRANSFORMERS_HOME": str(indexed_vault.model_cache),
        "HF_HUB_OFFLINE": "1",
    }
    proc = subprocess.run(
        [
            sys.executable,
            "-m",
            "tepochcalli_flow.verify",
            str(indexed_vault.vault),
            "--query",
            "whitelist de extensiones",
            "--top-k",
            "3",
        ],
        env=env,
        capture_output=True,
        text=True,
        timeout=VERIFY_TIMEOUT_S,
        check=False,
    )
    assert proc.returncode == 0, f"verifier failed:\n{proc.stdout}\n{proc.stderr}"
    assert (
        "Rows in `chunks`" in proc.stdout and str(_expected_row_count(indexed_vault)) in proc.stdout
    )
    assert "00-resources/" in proc.stdout  # cited source_path
    assert "score=" in proc.stdout
    assert "heading=" in proc.stdout
    assert "[char_start=" in proc.stdout
    # T2 (j): the verifier resolves `source_path` against the vault and checks the slice.
    assert "slice=OK" in proc.stdout
    assert "slice=BROKEN" not in proc.stdout

    assert _snapshot(db_dir) == before, (
        "the verifier modified .tepochcalli/db/ (it must only read!)"
    )


def test_verify_cli_exits_nonzero_on_missing_vault(tmp_path: Path) -> None:
    """A vault with no indexed DB exits with code 2 and an actionable message, with no traceback."""
    proc = subprocess.run(
        [sys.executable, "-m", "tepochcalli_flow.verify", str(tmp_path)],
        capture_output=True,
        text=True,
        timeout=VERIFY_TIMEOUT_S,
        check=False,
    )
    assert proc.returncode == 2
    assert "does not exist" in proc.stderr.lower()


def test_verify_cli_exits_3_on_broken_db(tmp_path: Path) -> None:
    """Present DB but missing `chunks` table → exit 3 and actionable message, with no traceback."""
    cache = resolve_model_cache()
    link_model_cache(tmp_path, cache)  # the CLI sets HF_HOME=<vault>/.tepochcalli/models
    env = {**os.environ, **offline_env(cache)}
    (tmp_path / ".tepochcalli" / "db" / "tepochcalli.lance").mkdir(parents=True)

    proc = subprocess.run(
        [sys.executable, "-m", "tepochcalli_flow.verify", str(tmp_path)],
        env=env,
        capture_output=True,
        text=True,
        timeout=VERIFY_TIMEOUT_S,
        check=False,
    )
    assert proc.returncode == 3, f"stderr:\n{proc.stderr}\nstdout:\n{proc.stdout}"
    assert "Traceback" not in proc.stderr
    assert "chunks" in proc.stderr


def test_verify_cli_rejects_top_k_below_one(tmp_path: Path) -> None:
    """`--top-k 0` → argparse error (argparse's exit 2) with an actionable message."""
    proc = subprocess.run(
        [sys.executable, "-m", "tepochcalli_flow.verify", str(tmp_path), "--top-k", "0"],
        capture_output=True,
        text=True,
        timeout=VERIFY_TIMEOUT_S,
        check=False,
    )
    assert proc.returncode == 2
    assert "--top-k" in proc.stderr


def _search(
    reader: LanceDBChunkReader,
    query: str,
    *,
    top_k: int = flow_config.DEFAULT_TOP_K,
    path_filter: str | None = None,
) -> list[CitedChunk]:
    """Run `search` in its own loop (each test, isolated)."""
    return asyncio.run(reader.search(query, top_k, path_filter))


def _expected_row_count(indexed_vault: IndexedVault) -> int:
    """Count the expected rows by opening the table once (read-only)."""
    import lancedb

    async def _count() -> int:
        db = await lancedb.connect_async(str(indexed_vault.vault / DB_RELPATH))
        try:
            table = await db.open_table("chunks")
            return await table.count_rows()
        finally:
            db.close()

    return asyncio.run(_count())


def _snapshot(root: Path) -> dict[str, tuple[int, int | None]]:
    """(mtime_ns, size) per relative path — detects any write or creation."""
    out: dict[str, tuple[int, int | None]] = {}
    for path in sorted(root.rglob("*")):
        out[str(path.relative_to(root))] = (
            path.stat().st_mtime_ns,
            path.stat().st_size if path.is_file() else None,
        )
    return out
