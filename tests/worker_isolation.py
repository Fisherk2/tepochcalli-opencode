"""Worker-state isolation helpers shared by conftest and the M3 zero-LLM canaries.

TD-97 pre-warms `litellm` during single-threaded collection, so full-suite xdist
workers start with that client in `sys.modules`. The zero-LLM seal checks that
indexing/search imports NO ADDITIONAL LLM client module beyond that pre-warm.
"""

from __future__ import annotations

import sys

_LLM_CLIENT_MODULES = ("litellm", "openai", "anthropic")
_LLM_COLLECTION_BASELINE: frozenset[str] = frozenset()
_BASELINE_TAKEN: bool = False
"""A suite that never imports an LLM module has an EMPTY baseline: track the call."""


def llm_modules() -> dict[str, object]:
    """All LLM client modules currently loaded in this worker."""
    return {
        name: module
        for name, module in sys.modules.items()
        if name.split(".")[0] in _LLM_CLIENT_MODULES
    }


def snapshot_collection_baseline() -> None:
    """Record the LLM modules loaded by collection, before any test runs."""
    global _LLM_COLLECTION_BASELINE, _BASELINE_TAKEN
    _LLM_COLLECTION_BASELINE = frozenset(llm_modules())
    _BASELINE_TAKEN = True


def baseline_taken() -> bool:
    """Report whether `pytest_collection_finish` snapshotted this worker."""
    return _BASELINE_TAKEN


def llm_modules_since_collection() -> list[str]:
    """Sorted LLM modules imported AFTER collection (the M3 zero-LLM seal)."""
    return sorted(set(llm_modules()) - _LLM_COLLECTION_BASELINE)
