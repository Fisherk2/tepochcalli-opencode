"""Name similarity for `details.suggestions` (D64) — pure domain, stdlib only.

`Documents` ⇒ proposes `documents`: the comparison normalizes to casefold but
always returns the **real** vault name — the agent retries with a
path that exists, not with its own normalization. `difflib` (stdlib) covers the
typo without a new dependency (R1/ADR-011).
"""

from __future__ import annotations

import difflib
from collections.abc import Iterable
from typing import Final

SUGGESTION_LIMIT: Final = 3
"""Maximum proposed names: the agent corrects on a retry, it does not choose from a menu."""

SUGGESTION_CUTOFF: Final = 0.6
"""`difflib` threshold: below it they are different names, not a typo."""


def suggest_names(requested: str, candidates: Iterable[str]) -> list[str]:
    """Names of `candidates` similar to `requested` (case-insensitive).

    Returns the names as they exist on disk (the `casefold` is only the
    comparison key); empty list if none is similar.
    """
    real_by_folded = {name.casefold(): name for name in candidates}
    matches = difflib.get_close_matches(
        requested.casefold(), list(real_by_folded), n=SUGGESTION_LIMIT, cutoff=SUGGESTION_CUTOFF
    )
    return [real_by_folded[match] for match in matches]
