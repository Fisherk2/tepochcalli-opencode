"""T3 (Phase 6): relevance eval — recall@5 over labelled queries (TD-15).

Sources of truth:

* `docs/TRD.md` §6.2 — threshold **set at T0/CP-0 (2026-11-12) and not revisable here**
(D-P6-8): **recall@5 = 1.0** with **n = 10** ES/EN labelled queries and
`search(top_k=5)` in a subprocess. If the run does not reach 1.0 the
finding is documented; labels are not relaxed.
* `tasks/todo.md` §T3 — the literal ACs.
* `specs/spec-mcp-server.md` §search — payload shape (real `source_path`,
nullable `heading`, `truncated`).

Test decisions, and the why of each:

* **OWN fixture (`tests/fixtures/relevance_vault/`, 20 ES/EN notes) instead of the
golden vault.** With 1 md + 1 pdf, labelling 10 queries would be tautological: the
top-5 would be filled by chunks of those two files and recall would not measure
retrieval. The notes are **recorded data** (not regenerated in the run);
the index is per-run and in a **subprocess** (`index_vault`), because
cocoindex's global environment admits no two vaults in one process
(Phase 1's T9 probe).
* **Near distractors**: 5 families of 4 notes (hydroponics, photovoltaics,
glaciers, epidemiology, compilers) so the top-5 is not trivial and
two queries of the same family compete for the same neighbours.
* **Single-chunk notes** (~1 KB, below the splitter's 1536 B budget). The
1600-token ceiling of `search` trims the payload **by score**:
with full-size chunks it would return 4 results and the denominator of
“recall@5” would stop being 5. The test asserts `truncated is False` and
`len(results) == 5` so the 5 is real; if someone fattens the notes, the
test fails with the reason in the message.
* **`heading` is labelled where it applies**: in one-chunk notes the chunk starts
at `char_start = 0` and `heading_before(0)` is `None` (D13: nullable). The two
long notes place the answer in a LATER `##` section, whose chunk does
cite a heading; there the label asserts it.
* **Zero latency assertions** (anti-flake rule): neither `took_ms` nor any
clock is read. Relevance is deterministic; time lives in `tests/benchmarks/`.
* **Anti-tautology guards**, one per invariant:
(a) `test_labels_are_distinct` — 10 labels ⇒ 10 distinct files, present
in the fixture (if someone collapses them, recall would be trivial);
(b) `test_metric_discriminates` — with labels shifted by one position, the
recall **drops below 1.0**: the metric discriminates, it does not always pass;
(c) `test_empty_vault_fails_the_gate` — empty vault ⇒ `search` answers
`INDEX_EMPTY`, zero results and the gate falls (`0.0 < 1.0`). No `skip`: if the
fixture disappeared, red is the correct behaviour.
* This test is a **correctness** one: it enters the daily suite, with no `slow` nor `heavy`.
"""

from __future__ import annotations

import asyncio
import json
import shutil
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

import pytest
from support.mcp_server import index_vault, running_server, server_env

FIXTURES = Path(__file__).parents[1] / "fixtures"
RELEVANCE_VAULT = FIXTURES / "relevance_vault"
"""RECORDED relevance vault (20 ES/EN notes) — copied to tmp, never regenerated."""

LABELS_FILE = FIXTURES / "relevance_queries.json"
"""Labels: `[{query, source_path, heading|null, lang}]` — data, not logic."""

TOP_K = 5
"""Threshold slots (§6.2)."""

RECALL_TARGET = 1.0
"""Threshold of `docs/TRD.md` §6.2 (T0/CP-0) — applied, not negotiated."""

LABEL_COUNT = 10
"""n of the threshold (§6.2)."""

RESOURCES = "00-resources"


@dataclass(frozen=True)
class Label:
    """One labelled query: the question and the file answering it."""

    query: str
    source_path: str
    heading: str | None
    lang: str


def labels() -> list[Label]:
    """Read the fixture labels (data) and fails loudly if keys are missing."""
    raw = json.loads(LABELS_FILE.read_text(encoding="utf-8"))
    assert isinstance(raw, list), "relevance_queries.json is a list of labels"
    out: list[Label] = []
    for entry in raw:
        assert isinstance(entry, dict), entry
        heading = entry["heading"]
        out.append(
            Label(
                query=str(entry["query"]),
                source_path=str(entry["source_path"]),
                heading=None if heading is None else str(heading),
                lang=str(entry["lang"]),
            )
        )
    return out


def recall(queries: Sequence[Label], found: Mapping[str, Sequence[str]], k: int = TOP_K) -> float:
    """Fraction of queries whose labelled `source_path` appears in the returned top-k.

    DOCUMENT recall (not chunk recall): it suffices that one chunk of the expected file
    be among the `k` results — that is what the agent needs to cite.
    """
    assert queries, "with no labels there is no recall to measure"
    hits = sum(1 for label in queries if label.source_path in list(found[label.query])[:k])
    return hits / len(queries)


def path_ranking(results: Mapping[str, dict[str, object]], query: str) -> list[str]:
    """`source_path` of the wire results, in score order."""
    payload = results[query]
    items = payload["results"]
    assert isinstance(items, list), payload
    return [str(item["source_path"]) for item in items]  # type: ignore[index]


def missing_report(
    queries: Sequence[Label], found: Mapping[str, Sequence[str]], k: int = TOP_K
) -> str:
    """Readable diagnostic: per failed query, what the top-k really returned."""
    lines = []
    for label in queries:
        ranked = list(found[label.query])[:k]
        if label.source_path not in ranked:
            lines.append(f"  ✗ {label.query!r} → esperaba {label.source_path}, top-{k}: {ranked}")
    return "\n".join(lines) or "  (ninguna consulta fallida)"


@pytest.fixture(scope="module")
def results_by_query(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, dict[str, object]]:
    """Copy the fixture to tmp, indexes it in a subprocess and runs the 10 queries over stdio.

    A single stdio session for the 10 queries (the loaded model lives between
    calls, as in the harness); a single indexing for the three tests
    consuming the result. The fixture is copied because the index is written to
    `<vault>/.tepochcalli/db/`: the repo is untouched.
    """
    vault = tmp_path_factory.mktemp("vault-t3-relevance")
    shutil.copytree(RELEVANCE_VAULT, vault, dirs_exist_ok=True)
    models_link = index_vault(vault)
    env = server_env(vault, models_link)

    async def run() -> dict[str, dict[str, object]]:
        payloads: dict[str, dict[str, object]] = {}
        async with running_server(env) as session:
            for label in labels():
                result = await session.call_tool("search", {"query": label.query, "top_k": TOP_K})
                text = result.content[0].text  # type: ignore[union-attr]
                payload = json.loads(text)
                assert not result.is_error, f"search failed for {label.query!r}: {payload}"
                payloads[label.query] = payload
        return payloads

    return asyncio.run(run())


# --- guard (a): the labels distinguish 10 real files ---------------------------


def test_labels_are_distinct() -> None:
    """10 labels, 10 DISTINCT present files: recall is not trivial.

    If someone collapsed the labels to a single file (or two), the top-5 would
    hit it by construction and the test would stop measuring retrieval.
    """
    entries = labels()
    assert len(entries) == LABEL_COUNT, f"the §6.2 threshold is n={LABEL_COUNT}, not {len(entries)}"
    assert len({label.query for label in entries}) == LABEL_COUNT, "there are repeated queries"
    assert len({label.source_path for label in entries}) == LABEL_COUNT, (
        "labels must point at 10 distinct files (otherwise the top-5 hits by itself)"
    )
    for label in entries:
        assert label.source_path.startswith(f"{RESOURCES}/"), label.source_path
        assert (RELEVANCE_VAULT / label.source_path).is_file(), (
            f"orphan label: {label.source_path} does not exist in the fixture"
        )
    assert {label.lang for label in entries} == {"es", "en"}, (
        "the set must cover ES and EN (T4 measures FTS drift with these labels)"
    )


# --- the gate: recall@5 = 1.0 -----------------------------------------------------------


def test_recall_at_5_is_one(results_by_query: dict[str, dict[str, object]]) -> None:
    """The §6.2 threshold: the 10 labelled answers appear in the top-5.

    It also asserts the top-5 is of 5: `truncated is False` and 5 results. Without
    that the real denominator would be smaller and “recall@5” would lie.
    """
    entries = labels()
    for label in entries:
        payload = results_by_query[label.query]
        assert payload["truncated"] is False, (
            f"1600-token budget trimmed {label.query!r}: top-5 must be 5 (fixture notes too big)"
        )
        assert len(path_ranking(results_by_query, label.query)) == TOP_K, label.query
    found = {label.query: path_ranking(results_by_query, label.query) for label in entries}
    value = recall(entries, found)
    assert value == RECALL_TARGET, (
        f"recall@{TOP_K}={value:.2f} < threshold {RECALL_TARGET} (§6.2, set at T0).\n"
        f"{missing_report(entries, found)}"
    )


def test_heading_labels_match_the_cited_section(
    results_by_query: dict[str, dict[str, object]],
) -> None:
    """When the label declares a `heading`, that file's result cites it.

    `heading` is nullable (D13) and only applies to files split into more
    than one chunk: the chunk starting at `char_start = 0` has no previous heading.
    """
    documented = [label for label in labels() if label.heading is not None]
    assert documented, "the fixture must label at least one real heading (long notes)"
    for label in documented:
        items = results_by_query[label.query]["results"]
        assert isinstance(items, list)
        cited = [
            str(item["heading"])  # type: ignore[index]
            for item in items
            if str(item["source_path"]) == label.source_path  # type: ignore[index]
        ]
        assert label.heading in cited, (
            f"{label.query!r}: expected heading {label.heading!r} in a chunk of "
            f"{label.source_path}; the top-5 cited {cited}"
        )


# --- guard (b): the metric discriminates -------------------------------------------------


def test_metric_discriminates(results_by_query: dict[str, dict[str, object]]) -> None:
    """With labels shifted by one position, recall DROPS below 1.0.

    It proves the previous test's 1.0 does not come from an always-passing test:
    same answers, rotated labels ⇒ the metric falls. If it stayed at 1.0, the
    label set would not be discriminating and the gate would be a tautology.
    """
    entries = labels()
    shifted = [
        Label(
            query=entries[index].query,
            source_path=entries[(index + 1) % len(entries)].source_path,
            heading=None,
            lang=entries[index].lang,
        )
        for index in range(len(entries))
    ]
    found = {label.query: path_ranking(results_by_query, label.query) for label in entries}
    value = recall(shifted, found)
    assert value < RECALL_TARGET, (
        f"recall with shifted labels = {value:.2f}: the metric does not discriminate "
        f"(real and rotated labels give the same)"
    )


# --- guard (c): with no vault there is no green ------------------------------------------------


def test_empty_vault_fails_the_gate(tmp_path: Path) -> None:
    """An EMPTY vault answers `INDEX_EMPTY` and the gate falls: 0.0 < 1.0, never `skip`.

    If the fixture disappeared (or someone emptied `00-resources/`), the test must
    turn red for the right reason: there is nothing to retrieve.
    """
    vault = tmp_path / "vault-t3-empty"
    (vault / RESOURCES).mkdir(parents=True)
    # With no declared model the gate fails earlier with E_NO_EMBEDDER (C5.5). The test
    # wants to check INDEX_EMPTY: the fixture must declare a model and its SHA.
    models_link = index_vault(vault)

    async def run() -> list[dict[str, object]]:
        payloads: list[dict[str, object]] = []
        async with running_server(server_env(vault, models_link)) as session:
            for label in labels():
                result = await session.call_tool("search", {"query": label.query, "top_k": TOP_K})
                payloads.append(json.loads(result.content[0].text))  # type: ignore[union-attr]
        return payloads

    payloads = asyncio.run(run())
    for payload in payloads:
        assert "results" not in payload, f"an empty vault returns no results: {payload}"
        assert payload["error"]["code"] == "INDEX_EMPTY", payload  # type: ignore[index]
    empty = {label.query: [] for label in labels()}
    assert recall(labels(), empty) == 0.0 < RECALL_TARGET
