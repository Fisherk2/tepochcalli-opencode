"""T8 e2e: “question → tool-call → cited JSON” over the RECORDED golden vault (plan §6).

Sources of truth: tasks/todo.md → T8 AC (real e2e + recorded fixture + CP-D);
tasks/plan.md §6 T8; specs/spec-mcp-server.md §search (real `source_path`,
`heading`, `offsets_ref`) and §Testing “Golden answers” (md + PDF with reproducible
offsets).

Test decisions, documented on purpose:

* **RECORDED golden fixture in `tests/fixtures/golden_vault/`** (md note +
txt transcript + PDF): the files live in the repo and are NOT regenerated on
each run — the test only COPIES them to a tmp and indexes them (the index is
per-run, in a SUBPROCESS with `index_vault`, T2/T7 pattern: cocoindex's
global environment does not admit two vaults in the same process,
T9 probe).
* **One test = ONE stdio session = one full journey**: the `python -m
tepochcalli_mcp` process answers `index_refresh` (idempotent over the
fixture's index), then the two questions — state and loaded model
live BETWEEN calls, as the harness sees them in production.
* **Closes CP-B's inherited point 2**: the DIRECT cut “slice of the
original reproduces `text`” starting from a `search` result over the
WIRE (md and txt) — what CP-B approved as inherited and commissioned to T8 — plus
`offsets_ref == "extract"` and null `heading` on the PDF (offsets cite the
text extracted by markitdown, never the binary: D50/D54). The golden covers
the contract's THREE citation spaces: md and txt (`source`) + pdf (`extract`).
* **Zero network and zero LLM**: the child runs with the `nonet` canary and
`HF_HUB_OFFLINE=1`; the only window without canary is the fixture's indexing
in its subprocess (where cold, the download the rest of the suite persists is allowed).
Any dial during the journey would break the
refresh and the test would fail on its own (self-demanding).
* **No clock assertions**: report counts and shapes are
deterministic; latency is NOT measured here (T3 anti-flake rule — the p95 lives
in `tests/benchmarks/bench_search.py`).
"""

from __future__ import annotations

import asyncio
import shutil
from pathlib import Path

import pytest
from support.mcp_server import (
    REFRESH_FIELDS,
    SEARCH_RESULT_FIELDS,
    SEARCH_TOP_LEVEL_FIELDS,
    index_vault,
    running_server,
    server_env,
    wire_payload,
)

GOLDEN_VAULT = Path(__file__).parents[1] / "fixtures" / "golden_vault"
"""RECORDED golden vault (md + PDF) — copied to tmp, never regenerated in the run."""

GOLDEN_MD = "00-resources/nota_dorada.md"
GOLDEN_TXT = "00-resources/transcripcion_dorada.txt"
GOLDEN_PDF = "00-resources/articulo_dorado.pdf"

MD_QUERY = "espectrómetro de partículas y reducción de datos"
"""Question over the golden md — real vocabulary of `nota_dorada.md`."""

TXT_QUERY = "brújula de inclinación y rumbo magnético"
"""Question over the golden txt — continuous prose with no headings (D13: null `heading`)."""

PDF_QUERY = "metodo de prueba y resultados del parseo con Docling"
"""Question over the golden PDF — vocabulary of its extracted sections."""


def test_journey_from_question_to_cited_json_over_the_stdio_process(
    tmp_path_factory: pytest.TempPathFactory,
) -> None:
    """e2e T8: real process over stdio → Δ cycle → question → reproducible cited JSON.

    Each result carries a real `source_path` (the file EXISTS in the golden
    vault), a derived `heading` in md and reproducible offsets: in md the slice
    of the original file reproduces `text` byte for byte; in the PDF
    `offsets_ref == "extract"` and null `heading` (D54; T3 AC).
    """
    vault = tmp_path_factory.mktemp("vault-t8-golden")
    shutil.copytree(GOLDEN_VAULT, vault, dirs_exist_ok=True)
    models_link = index_vault(vault)  # md + PDF indexed in a subprocess (window without canary)
    env = server_env(vault, models_link)

    async def journey() -> tuple[dict, dict, dict, dict]:
        async with running_server(env) as session:
            refresh_result = await session.call_tool("index_refresh", {})
            refresh = wire_payload(refresh_result)
            md_result = await session.call_tool(
                "search", {"query": MD_QUERY, "path_filter": GOLDEN_MD}
            )
            md = wire_payload(md_result)
            txt_result = await session.call_tool(
                "search", {"query": TXT_QUERY, "path_filter": GOLDEN_TXT}
            )
            txt = wire_payload(txt_result)
            pdf_result = await session.call_tool(
                "search", {"query": PDF_QUERY, "path_filter": GOLDEN_PDF}
            )
            pdf = wire_payload(pdf_result)
            # The journey's four steps succeed: an error here is diagnostic text.
            assert not refresh_result.is_error, refresh
            assert not md_result.is_error, md
            assert not txt_result.is_error, txt
            assert not pdf_result.is_error, pdf
            return refresh, md, txt, pdf

    refresh, md, txt, pdf = asyncio.run(journey())

    # 1) Δ cycle through the tool: idempotent over the fixture's index.
    #    Exactly the golden's 3 indexable files (md + txt + PDF); the PDF counts in
    #    scanned — F-T7-2 closed, now over stdio.
    # F4.2 beta.17: the golden carries a memoized PDF ⇒ additive `files` present.
    assert list(refresh) in (REFRESH_FIELDS, [*REFRESH_FIELDS, "files"])
    assert (refresh["scanned"], refresh["indexed"], refresh["skipped"]) == (3, 0, 3), (
        "the golden has exactly 3 already-memoized indexable files: nothing to rewrite"
    )
    assert refresh["locked"] is False

    # 2) md: real source_path + heading + the SLICE OF THE ORIGINAL reproduces `text` (CP-B #2).
    assert list(md) == SEARCH_TOP_LEVEL_FIELDS
    md_results = md["results"]
    assert md_results, "the md question must return golden citations"
    for item in md_results:
        assert list(item) == SEARCH_RESULT_FIELDS
        source = vault / str(item["source_path"])
        assert source.is_file(), f"real source_path missing: {item['source_path']}"
        original = source.read_text(encoding="utf-8")
        assert original[int(item["char_start"]) : int(item["char_end"])] == item["text"], (
            f"F1 identity broken in [{item['char_start']}, {item['char_end']}) "
            f"of {item['source_path']}"
        )
        assert item["offsets_ref"] == "source", "md: the offsets cite the original file"
    assert any(item["heading"] is not None for item in md_results), (
        "some md chunk must cite its ATX heading (D13: nullable heading, not nulled)"
    )

    # 2b) txt: real source_path + offsets against the ORIGINAL + NULL heading (D13).
    assert list(txt) == SEARCH_TOP_LEVEL_FIELDS
    txt_results = txt["results"]
    assert txt_results, "the txt question must return golden citations"
    for item in txt_results:
        assert list(item) == SEARCH_RESULT_FIELDS
        assert (vault / str(item["source_path"])).is_file(), item["source_path"]
        assert item["source_path"] == GOLDEN_TXT, "the path_filter bounds the citation to the txt"
        original = (vault / str(item["source_path"])).read_text(encoding="utf-8")
        assert original[int(item["char_start"]) : int(item["char_end"])] == item["text"], (
            f"F1 identity broken in [{item['char_start']}, {item['char_end']}) of {GOLDEN_TXT}"
        )
        assert item["offsets_ref"] == "source", "txt: the offsets cite the original file"
        assert item["heading"] is None, (
            "D13: prose with no ATX headings ⇒ null `heading` (never an empty string)"
        )

    # 3) PDF: real source_path + NULL heading (D54) + offsets_ref == "extract".
    #    The ABSENCE of a heading is the contract, not a failure: the golden does NOT require it.
    assert list(pdf) == SEARCH_TOP_LEVEL_FIELDS
    pdf_results = pdf["results"]
    assert pdf_results, "the pdf question must return golden citations"
    for item in pdf_results:
        assert list(item) == SEARCH_RESULT_FIELDS
        assert (vault / str(item["source_path"])).is_file(), item["source_path"]
        assert item["offsets_ref"] == "extract", (
            "the PDF cites the text extracted by markitdown, never the binary (D50)"
        )
        assert item["heading"] is None, (
            "D54: markitdown does not preserve headings; the PDF invents none"
        )
