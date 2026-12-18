"""T2: server token budget — estimator and deterministic truncation (plan §5).

Sources of truth:

* tasks/plan.md §5 “Token budget” — `cost = len(text)//4 + 25`,
**1600** ceiling, descending-score cut, `truncated: true` when cutting.
* specs/spec-mcp-server.md §Token budget — the estimator is chars/4
(approx. ES/EN) and the ≥400-token margin leaves the question and the agent's
answer inside BACKLOG.md's 2000 bound (criterion 4).
* `top_k` ∈ [1,20] (outside → `VALIDATION_ERROR`), effective `min(requested, 8)`.

Pure server domain: no infrastructure — only `tepochcalli_flow.ports`
(Phase 1's frozen port). Cut by score: the highest score is NEVER discarded;
ties keep stable order (highest to lowest).
"""

from __future__ import annotations

import pytest
from tepochcalli_flow.ports import CitedChunk
from tepochcalli_mcp import budget


def _chunk(score: float, text: str = "x" * 400, *, heading: str | None = None) -> CitedChunk:
    """Synthetic chunk for the budget: text dictates the cost, score the order."""
    return CitedChunk(
        text=text,
        source_path="00-resources/a.md",
        heading=heading,
        char_start=0,
        char_end=len(text),
        score=score,
    )


def test_estimate_tokens_is_chars_over_four_plus_citation_overhead() -> None:
    """Latin weight: 4 chars/token + the 25 of citation (path+heading+offsets)."""
    assert budget.estimate_tokens("") == budget.CITATION_OVERHEAD_TOKENS
    assert budget.estimate_tokens("x" * 400) == 100 + budget.CITATION_OVERHEAD_TOKENS
    assert budget.estimate_tokens("x" * 403) == 100 + budget.CITATION_OVERHEAD_TOKENS  # //4
    assert budget.estimate_tokens("x" * 404) == 101 + budget.CITATION_OVERHEAD_TOKENS


def test_estimate_tokens_weights_cjk_one_token_per_character() -> None:
    """CJK weight: 1 token PER CHARACTER — the 2000 bound is REAL in Chinese/Japanese.

    (axis-9 review).
    """
    cjk = "日" * 400  # 400 chars (it used to estimate 100; the real tokenizer consumes ~400)
    assert budget.estimate_tokens(cjk) == 400 + budget.CITATION_OVERHEAD_TOKENS
    mixed = "cohorte 日" * 100  # 900 chars: 800 latin / 100 CJK
    assert budget.estimate_tokens(mixed) == 800 // 4 + 100 + budget.CITATION_OVERHEAD_TOKENS


def test_estimate_tokens_counts_emoji_as_heavy() -> None:
    """Emoji (U+1F300+) also weighs 1 token per character — multibyte does not escape the bound."""
    assert budget.estimate_tokens("🧪" * 100) == 100 + budget.CITATION_OVERHEAD_TOKENS


def test_estimate_tokens_weights_hangul_dingbats_and_flags_one_per_character() -> None:
    """W-07: syllabic hangul, dingbats/symbols and flags weigh 1 token PER character.

    Exact counts: 10 syllables → 30 tokens (not `30//4`); general
    punctuation (0x2000–0x206F) DOES stay in the light arc.
    """
    assert budget.estimate_tokens("한국어" * 10) == 30 + budget.CITATION_OVERHEAD_TOKENS
    assert budget.estimate_tokens("🇲🇽") == 2 + budget.CITATION_OVERHEAD_TOKENS, "flag"
    assert budget.estimate_tokens("✂✈") == 2 + budget.CITATION_OVERHEAD_TOKENS, "dingbats"
    punctuation = "—…–"
    assert budget.estimate_tokens(punctuation) == budget.CITATION_OVERHEAD_TOKENS, (
        "0x2000–0x206F is NOT heavy: 3 light chars → 3//4 = 0"
    )
    mixed = "cohorte ✂" * 100
    assert budget.estimate_tokens(mixed) == 800 // 4 + 100 + budget.CITATION_OVERHEAD_TOKENS


def test_constants_pin_the_contract_numbers() -> None:
    """The contract literals live as constants, not repeated (plan §5)."""
    assert budget.CITATION_OVERHEAD_TOKENS == 25
    assert budget.PAYLOAD_TOKEN_CEILING == 1600
    assert budget.TOP_K_MIN == 1
    assert budget.TOP_K_MAX == 20
    assert budget.TOP_K_CAP == 8
    assert budget.TOP_K_DEFAULT == 5


def test_budget_counts_the_heading_in_the_chunk_cost() -> None:
    """W-09: the heading crosses the wire and its chars enter the chunk cost.

    Before, the heading paid only the flat `25`: two chunks with kilometric
    headings summed >3200 estimated tokens without truncating — the payload
    lied about the bound (criterion 4).
    """
    heavy = _chunk(0.9, text="cuerpo", heading="H" * 6000)  # ~25 + 6000//4 = 1526
    light = _chunk(0.5)  # "x"*400 → 125 tokens: 1526 + 125 > 1600 ⇒ cuts
    kept, truncated = budget.apply_budget([heavy, light])

    assert kept == [heavy], "the highest score is kept (same as before)"
    assert truncated is True, "cuts: the heading already pays its size"


@pytest.mark.parametrize(("requested", "effective"), [(1, 1), (5, 5), (8, 8), (9, 8), (20, 8)])
def test_effective_top_k_clamps_to_the_hard_cap_of_eight(requested: int, effective: int) -> None:
    """`min(requested, 8)`: the hard cap avoids out-of-budget payloads (plan §5)."""
    assert budget.effective_top_k(requested) == effective


@pytest.mark.parametrize("invalid", [0, -1, 21, 100])
def test_effective_top_k_rejects_values_outside_the_contract_range(invalid: int) -> None:
    """Outside [1,20] → `ValueError`; the handler maps it to `VALIDATION_ERROR`."""
    with pytest.raises(ValueError, match="top_k"):
        budget.effective_top_k(invalid)


def test_budget_keeps_everything_under_the_ceiling_without_truncating() -> None:
    """Three cheap chunks fit comfortably: nothing is cut and `truncated` is False."""
    chunks = [_chunk(0.9), _chunk(0.8), _chunk(0.7)]

    kept, truncated = budget.apply_budget(chunks)

    assert kept == chunks
    assert truncated is False


def test_budget_cuts_lowest_scores_and_flags_truncated() -> None:
    """Exceeding 1600 ⇒ the LOWEST scores are discarded and `truncated` is True."""
    # 5 chunks of 400 chars: 5 * (100 + 25) = 625... does not reach: use big chunks.
    big = [_chunk(score, "x" * 1500) for score in (0.9, 0.8, 0.7, 0.6)]
    # cost each = 375 + 25 = 400; 4 * 400 = 1600 == ceiling => no cut.
    kept, truncated = budget.apply_budget(big)
    assert len(kept) == 4 and truncated is False

    overflow = [*big, _chunk(0.5, "x" * 1500)]  # 5 * 400 = 2000 > 1600
    kept, truncated = budget.apply_budget(overflow)

    assert truncated is True
    assert len(kept) == 4, "the 1600 ceiling admits exactly 4 chunks of 400 tokens"
    assert kept[0].score == 0.9, "the highest score is NEVER discarded"
    assert [chunk.score for chunk in kept] == [0.9, 0.8, 0.7, 0.6]


def test_budget_sorts_by_score_descending_before_accumulating() -> None:
    """The cut is by descending score even if the reader delivers unordered."""
    # cost each = 875 + 25 = 900: only the first of the three fits.
    unsorted = [_chunk(0.2, "x" * 3500), _chunk(0.95, "x" * 3500), _chunk(0.1, "x" * 3500)]

    kept, truncated = budget.apply_budget(unsorted)

    assert truncated is True
    assert [chunk.score for chunk in kept] == [0.95], "only the highest score fits"


def test_budget_total_never_exceeds_the_ceiling() -> None:
    """The sum of kept costs ≤ 1600 (criterion 4: the bound is hard)."""
    chunks = [_chunk(score, "x" * 1536) for score in (1.0, 0.9, 0.8, 0.7, 0.6, 0.5)]

    kept, _truncated = budget.apply_budget(chunks)

    total = sum(budget.estimate_tokens(chunk.text) for chunk in kept)
    assert total <= budget.PAYLOAD_TOKEN_CEILING
    assert len(kept) < len(chunks), "6 chunks of 409 tokens exceed 1600: it must cut"


def test_budget_of_empty_results_is_not_truncated() -> None:
    """Index with no matches: empty list, no cut (nor flag)."""
    assert budget.apply_budget([]) == ([], False)


def test_a_single_oversized_chunk_is_still_returned_not_dropped() -> None:
    """Edge: a single chunk exceeding the ceiling alone is still returned, not dropped.

    Dropping it would leave the agent WITHOUT context (an empty payload with a truncation
    flag would be worse than a moderate excess); `truncated` stays False
    because NO result was dropped — the flag documents the CUT,
    not the excess. Real chunks are ≤1536 bytes, so this case does not
    occur with Phase 1's flow — the semantics stay pinned here.
    """
    huge = [_chunk(0.99, "x" * 8000)]

    kept, truncated = budget.apply_budget(huge)

    assert kept == huge
    assert truncated is False, "nothing was dropped: there is no cut to report"


# --- `TEPOCHCALLI_TOP_K`: the `search` default is declared in the environment -------------


def test_top_k_from_env_reads_a_positive_integer() -> None:
    """`TEPOCHCALLI_TOP_K=7` ⇒ default 7 (read at import; never from the toml)."""
    assert budget._top_k_from_env("7") == 7


def test_top_k_from_env_falls_back_without_a_value() -> None:
    """With no value (or empty/whitespace-only) ⇒ `DEFAULT_TOP_K`."""
    assert budget._top_k_from_env(None) == 5
    assert budget._top_k_from_env("") == 5
    assert budget._top_k_from_env("   ") == 5


@pytest.mark.parametrize("bad", ["0", "-3", "siete"])
def test_top_k_from_env_ignores_values_outside_the_useful_range(bad: str) -> None:
    """Non-integer or ≤ 0 ⇒ default: the server import never falls over a bad env."""
    assert budget._top_k_from_env(bad) == 5


def test_top_k_from_env_falls_back_above_the_contract_range() -> None:
    """`TEPOCHCALLI_TOP_K=21` ⇒ 5: the default cannot exceed the contract [1,20].

    Regression (gap #4): an integer > 0 outside the range was accepted as
    default; `search`'s schema inherited 21 and `effective_top_k(21)` raised
    `ValueError` — EVERY `search` with no explicit `top_k` returned
    `VALIDATION_ERROR` with no diagnosis whatsoever.
    """
    assert budget._top_k_from_env("21") == 5
