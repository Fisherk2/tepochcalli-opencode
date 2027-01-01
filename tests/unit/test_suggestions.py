"""Bounds of `suggestions` (D64): `SUGGESTION_LIMIT` and `SUGGESTION_CUTOFF` pinned.

The B′ boundary proposes names in `details.suggestions` with `difflib` (stdlib,
R1/ADR-011). Until now only the happy path ran with ONE candidate
(`test_paths_frontier.py::test_missing_path_reports_exists_false…`); here the
two thresholds the module declares are frozen:

* `SUGGESTION_LIMIT = 3` — the agent corrects in one retry, it does not choose from a
menu: with more candidates exactly 3 are returned, best to worst;
* `SUGGESTION_CUTOFF = 0.6` — below it they are different names, not a typo, and
the cut is INCLUSIVE (`difflib.get_close_matches` uses `ratio >= cutoff`).
"""

from __future__ import annotations

from tepochcalli_mcp import suggestions


def test_more_candidates_than_the_limit_return_exactly_the_limit_best_first() -> None:
    """4 candidates over the cut ⇒ exactly `SUGGESTION_LIMIT`, best to worst.

    The ratios (same criterion as `difflib`, verified): documentoss 0.952,
    documento 0.947, documentas 0.900, documental 0.800 — the first three
    get in; the fourth is cut by the cap, not by the cutoff.
    """
    result = suggestions.suggest_names(
        "documentos", ["documental", "documentas", "documento", "documentoss"]
    )

    assert len(result) == suggestions.SUGGESTION_LIMIT == 3
    assert result == ["documentoss", "documento", "documentas"], "sorted by descending score"


def test_candidates_below_the_cutoff_are_discarded() -> None:
    """Barely similar names (ratio < 0.6) are discarded: empty list, no noise.

    materiales 0.300, notas 0.400, fotos 0.533 — none is a typo of
    `documentos`, and proposing it would make the agent retry with a path that
    also does not exist.
    """
    assert suggestions.suggest_names("documentos", ["materiales", "notas", "fotos"]) == []


def test_a_ratio_exactly_at_the_cutoff_is_kept_and_just_below_is_dropped() -> None:
    """The cut is INCLUSIVE: `ratio == 0.6` is proposed, `0.5` is not (`>=`, not `>`).

    Exact-arithmetic pairs over `SequenceMatcher`:
    `("abcde","abcxy")` = 2·3/10 = 0.6 (common block `abc`) — right at
    `SUGGESTION_CUTOFF` ⇒ returned; `("abcd","abxy")` = 2·2/8 = 0.5 ⇒ not.
    If the cut became strict (`>`) the first assert would fail.
    """
    assert suggestions.SUGGESTION_CUTOFF == 0.6

    assert suggestions.suggest_names("abcde", ["abcxy"]) == ["abcxy"]
    assert suggestions.suggest_names("abcd", ["abxy"]) == []
