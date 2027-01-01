"""T6: BACKLOG.md criterion 4 — the FULL consultation < 2000 tokens, with a real tokenizer.

Sources of truth:

* docs/BACKLOG.md §1 / C4: “token consumption per
query is below 2000 tokens (including context)”.
* specs/spec-mcp-server.md §Token budget — the payload's **1600** ceiling
is over the ESTIMATOR (`chars/4 + 25`), not over a real tokenizer;
that invariant is graded by `test_mcp_budget_adversarial.py`.
* tasks/plan.md §Task T6 + docs/TRD.md §6.1 row 4 — the missing figure is the
end-to-end TOTAL (query + payload + answer with citations) really measured.

What this module measures and why this way:

* **REFERENCE tokenizer `o200k_base` of `tiktoken`** (version in the
evidence JSON). The payload harness runs models served by the
OpenCode Zen gateway (`opencode/big-pickle`, `minimax-m3.1-flash-free`,
`glm-5.3-flash-free`…), whose tokenizers are not in the repo nor distributed
under a stable name: the DOCUMENTED reference one is used and
stated (T6 AC). `o200k_base` is the encoding of the gpt-4o/gpt-5 family
(tiktoken `MODEL_TO_ENCODING`, https://github.com/openai/tiktoken) and is the
most demanding modern public BPE on ES/CJK material; `cl100k`
is published alongside in the evidence so the choice is auditable.
* **The payload is the WIRE's**: serialized with `json_result` — the same
server packager producing `content[0].text` — and the dict is NOT recounted by
hand.
* **The answer is the MINIMAL SKELETON the payload requires**: one
claim per returned result, anchored in the format the prompts prescribe
(`source_path » heading (chars x–y)`, specs/spec-payload-agents.md
and specs/spec-payload-commands.md). It is a LOWER BOUND of the answer
(the agent's additional prose is not counted here): the margin left
even to 2000 is published in tokens and turned into extra sentences by
`test_the_guard_is_not_vacuous…`.
* **SHARED adversarial fixture**, not duplicated: `adversarial_vault` is the
SESSION fixture of the `integration/` conftest (unicode, CJK, emoji,
tables, long lists) and `_backend_on` comes from T7. The index is built
in a subprocess ONCE per session and consumed by T7 and this module (P0-1:
before, each module indexed the same vault — two ~50 s passes; same
premise as T7, cocoindex's global environment admits no two vaults in
the parent process, so ALL indexing runs in a subprocess).
* **No latency** (T3 anti-flake rule): only tokens are counted here.

Finding this module records (measured, not estimated):
`F-T6-1` — see docs/acceptance/token-budget.md.
"""

from __future__ import annotations

import json
import os
from collections.abc import Iterator
from pathlib import Path

import pytest
from support.token_budget import (
    QUERY_TOKEN_CEILING,
    TOKENIZER_ENCODING,
    TOKENIZER_VERSION,
    TokenBudget,
    measure,
)
from tepochcalli_mcp.server import _VaultSearchBackend
from test_mcp_budget_adversarial import (
    CJK_QUERY,
    DENSE_QUERY,
    EMOJI_LATIN_QUERY,
    GOLDEN_QUERY,
    PDF_QUERY,
)
from test_mcp_search import IndexedVault, _backend_on, _search


@pytest.fixture(scope="module")
def backend(adversarial_vault: IndexedVault) -> Iterator[_VaultSearchBackend]:
    """Real backend over the SHARED session adversarial vault — its `_backend_on` from T7.

    The index is built ONCE per session by the `adversarial_vault` fixture
    of this directory's conftest (P0-1): before, this module re-indexed the
    same adversarial vault as T7 (~50 s duplicated).
    """
    yield from _backend_on(adversarial_vault)


EVIDENCE_ENV = "TEPOCHCALLI_TOKEN_EVIDENCE"
"""Path of the evidence JSON; absent ⇒ the test only guards (writes nothing)."""

CASES = [
    ("dorada_corta", GOLDEN_QUERY, 5, None),
    ("cjk_emoji", CJK_QUERY, 5, None),
    ("emoji_latin", EMOJI_LATIN_QUERY, 5, None),
    ("denso_corte", DENSE_QUERY, 5, "00-resources/denso.md"),
    ("pdf_tablas", PDF_QUERY, 5, "00-resources/tablas.pdf"),
    ("top_k_maximo", "métricas de cobertura", 20, None),
    ("error_query", "x" * 10_001, 5, None),
]
"""Faces of the adversarial fixture: `top_k=5` (AC), `top_k=20` (useful worst case) and the
pathological
query (10 001 chars ⇒ `VALIDATION_ERROR`) — its text is ALSO counted: a query
rejected by the tool is not a free query, it is a query the agent already wrote."""


def _write_evidence(budgets: list[TokenBudget], probe: TokenBudget) -> None:
    """Dump the measured breakdown to the evidence JSON if the env requests it (T6 AC)."""
    target = os.environ.get(EVIDENCE_ENV)
    if not target:
        return
    path = Path(target)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "command": f'{EVIDENCE_ENV}="{path}" just python-test-file token_budget',
                "ceiling": QUERY_TOKEN_CEILING,
                "tokenizer": TOKENIZER_ENCODING,
                "tiktoken_version": TOKENIZER_VERSION,
                "cases": [budget.as_dict() for budget in budgets],
                "sensitivity_probe": probe.as_dict(),
            },
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )


def test_every_adversarial_consultation_stays_under_2000_tokens(backend: object) -> None:
    """AC criterion 4: query + server payload + cited answer < 2000 in ALL faces.

    LIVE guard (not a number in a document): if the server ceiling, the
    chunker or the citation format fatten the query above 2000, this
    test turns red with the breakdown table in the message.

    And it is not vacuous: the SAME measurement with 2 sentences per result (one more than the
    minimal skeleton) crosses the bound ⇒ the leftover margin is exactly the
    extra prose the agent may add.
    """
    budgets = [
        measure(case, query, _search(backend, query, top_k, path_filter=path_filter))
        for case, query, top_k, path_filter in CASES
    ]
    probe = measure(
        "sensibilidad_2_frases",
        DENSE_QUERY,
        _search(backend, DENSE_QUERY, 5, path_filter="00-resources/denso.md"),
        claims_per_result=2,
    )
    _write_evidence(list(budgets), probe)
    table = "\n".join(budget.line() for budget in budgets)
    worst = max(budgets, key=lambda budget: budget.total_tokens)

    assert worst.total_tokens < QUERY_TOKEN_CEILING, (
        f"{worst.case}: total {worst.total_tokens} ≥ "
        f"{QUERY_TOKEN_CEILING} tokens ({TOKENIZER_ENCODING} {TOKENIZER_VERSION})\n"
        f"{table}"
    )
    assert probe.total_tokens > QUERY_TOKEN_CEILING, (
        f"vacuous guard: 2 sentences/result cost {probe.total_tokens} "
        f"≤ {QUERY_TOKEN_CEILING}\n{probe.line()}\n{table}"
    )


def test_error_payloads_are_counted_never_skipped(backend: object) -> None:
    """An ERROR payload is also a consultation: counted and guarded the same.

    Choosing what is counted is where a budget gets dressed up. Here the error
    (`VALIDATION_ERROR` of a >10 000-char query) enters with `results=0`, its
    declared `error` and **its query counted**: text the agent already
    wrote is not free because the tool rejects it.
    """
    budget = measure("error_query", "x" * 10_001, _search(backend, "x" * 10_001))

    assert budget.error == "VALIDATION_ERROR", budget.line()
    assert budget.results == 0
    assert budget.payload_tokens > 0 and budget.query_tokens > 0, budget.line()
    assert budget.total_tokens < QUERY_TOKEN_CEILING, budget.line()


def test_published_payload_figure_is_the_wire_text_of_the_real_handler(backend: object) -> None:
    """Published figure (a) is the real `content[0].text`, not a reconstruction.

    The breakdown separates payload (wire) from query and answer so that each
    number of docs/acceptance/token-budget.md has its origin in code.
    """
    payload = _search(backend, GOLDEN_QUERY, 5)
    budget = measure("dorada_corta", GOLDEN_QUERY, payload)

    assert budget.payload_tokens > 0 and budget.query_tokens > 0 and budget.answer_tokens > 0
    assert budget.total_tokens == budget.query_tokens + budget.payload_tokens + budget.answer_tokens
    assert budget.results == len(payload["results"])  # type: ignore[arg-type]
