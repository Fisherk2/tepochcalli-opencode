"""`search` token budget — deterministic estimator and truncation (plan §5).

Pure server domain: no `mcp` nor infrastructure — only the frozen port
`tepochcalli_flow.ports.CitedChunk` and the flow defaults (no
duplicated literals: `TOP_K_DEFAULT` comes from `config.DEFAULT_TOP_K`).

Sources of truth:

* tasks/plan.md §5 “Token budget” — base `len(text)//4`, ceiling
  **1600**, cut by descending score, `truncated: true` when cut,
  `top_k` ∈ [1,20] with effective `min(requested, 8)`.
* specs/spec-mcp-server.md §Token budget — the estimator approximates
  ES/EN at 4 chars/token; Phase 2 review (axis 9): CJK/emoji weighs 1
  token PER CHARACTER — the ≥400-token margin leaves the agent's question and answer
  within the 2000 bound of UH.md (criterion 4) in the four scripts.

**`top_k` default (`TEPOCHCALLI_TOP_K`):** `TOP_K_DEFAULT` is derived from the
environment at IMPORT (`opencode.json` → `environment`), never from the toml: at import
the vault is unknown. USEFUL range 1–8 — `effective_top_k` trims to
`TOP_K_CAP = 8` everything above it (the schema `default` reflects it,
but the cut is hard); non-integer values or outside [1,20] fall back to
`DEFAULT_TOP_K` — a default outside the contract would break EVERY `search` without
explicit `top_k` (gap #4).
"""

from __future__ import annotations

import os
from collections.abc import Sequence
from typing import Final

from tepochcalli_flow.config import DEFAULT_TOP_K, TOP_K_ENV
from tepochcalli_flow.ports import CitedChunk

CITATION_OVERHEAD_TOKENS: Final = 25
"""Citation overhead per result: path + heading + compact offsets (§budget)."""

PAYLOAD_TOKEN_CEILING: Final = 1600
"""Hard ceiling of the `search` payload — the 2000 bound of UH.md minus the agent margin."""

RAG_STATUS_TOKEN_CEILING: Final = 250
"""Ceiling of the `rag_status` payload — cheap by design (D7.3), not free.

200 sufficed with 4 keys in `config`; `config.model_dir` (ADR-023 §4.3, short
relative form) added ~9 tokens —raised 200→220 by ADR-025— and
`config.extraction` (effective values, ADR-030) adds **26 measured tokens**
in every canonical state. Measurement 2026-12-17 with this estimator and real `Problem`
entries in the diagnostic state (healthy 192 · none 203 · mismatch 215 ·
3 roots 217 · diagnostic 240): raised 220→250 by
[ADR-030](../../../../docs/adr/adr-030-techo-rag-status-extraction.md)
(Accepted 2026-12-17): `search` (1600) and criterion 4 (≤2000) intact.
"""

TOP_K_MIN: Final = 1
"""Contract minimum: below it, `VALIDATION_ERROR` (plan §5)."""

TOP_K_MAX: Final = 20
"""Contract maximum: above it, `VALIDATION_ERROR` (plan §5)."""

TOP_K_CAP: Final = 8
"""Hard cap of the effective `top_k`: `min(requested, 8)` (plan §5)."""


def _top_k_from_env(raw: str | None) -> int:
    """Raw `TEPOCHCALLI_TOP_K` → integer in `[TOP_K_MIN, TOP_K_MAX]`; otherwise ⇒ `DEFAULT_TOP_K`.

    Pure: the module import calls it with `os.environ.get(TOP_K_ENV)`. Environment
    only — at import there is no vault to read the toml from, and a badly set env
    (not an integer, ≤ 0 or outside the contract like `21`) cannot take down
    server startup nor break `search` with an invalid default.
    """
    try:
        value = int((raw or "").strip())
    except ValueError:
        return DEFAULT_TOP_K
    return value if TOP_K_MIN <= value <= TOP_K_MAX else DEFAULT_TOP_K


TOP_K_DEFAULT: Final = _top_k_from_env(os.environ.get(TOP_K_ENV))
"""By default, `TEPOCHCALLI_TOP_K` (declared in `opencode.json`) or 5.

It is the `search` schema `default`; `effective_top_k` keeps trimming to
`TOP_K_CAP` (useful range 1–8).
"""


def _is_cjk(char: str) -> bool:
    """Check whether the character weighs 1 token (CJK/hanzi/hangul, symbols, emoji).

    Review axis 9 + W-07: syllabic hangul (AC00–D7AF), dingbats/symbols
    (2600–27BF) and flags (1F1E6–1F1FF, regional indicators) also weigh;
    general punctuation (2000–206F) stays in the LIGHT band — it does not betray
    script and the tokenizer fragments it far from 1 token per character.
    """
    codepoint = ord(char)
    return (
        0x3000 <= codepoint <= 0x9FFF  # CJK punctuation + hiragana/katakana + ideographs
        or 0xF900 <= codepoint <= 0xFAFF  # compatibility ideographs
        or 0x1100 <= codepoint <= 0x11FF  # hangul jamo
        or 0xAC00 <= codepoint <= 0xD7AF  # W-07: hangul syllables
        or 0x2600 <= codepoint <= 0x27BF  # W-07: dingbats/symbols (✂ ✈ …)
        or 0x1F1E6 <= codepoint <= 0x1F1FF  # W-07: regional indicators (flags 🇲🇽)
        or 0x1F300 <= codepoint <= 0x1FAFF  # emoji (simple band)
    )


def estimate_tokens(text: str) -> int:
    """Cost of a result: per-character weight + citation overhead.

    Phase 2 review (axis 9): the old `len(text)//4` assumed ES/EN; in
    Chinese/Japanese the real tokenizer consumes ~1 token PER CHARACTER — a
    chars/4 bound with CJK falsified criterion 4 (a “1600” payload could be
    >6000 real tokens). Now: CJK/emoji ⇒ 1 token per character, rest ⇒
    0.25 (`latin//4`, same valid ES/EN approximation). The 2000 bound of
    UH.md is REAL now in the four scripts.
    """
    heavy = sum(1 for char in text if _is_cjk(char))
    light = len(text) - heavy
    return light // 4 + heavy + CITATION_OVERHEAD_TOKENS


def effective_top_k(top_k: int) -> int:
    """Validate `top_k` ∈ [1,20] and returns the effective `min(requested, 8)`.

    Out of range → `ValueError`, which the handler maps to `VALIDATION_ERROR`.
    Example: `search(query, top_k=20)` ⇒ the reader receives 8 (plan §5).
    """
    if not TOP_K_MIN <= top_k <= TOP_K_MAX:
        raise ValueError(f"top_k debe estar en [{TOP_K_MIN},{TOP_K_MAX}]; recibido: {top_k}")
    return min(top_k, TOP_K_CAP)


def apply_budget(chunks: Sequence[CitedChunk]) -> tuple[list[CitedChunk], bool]:
    """Trims to the 1600 ceiling by descending score: `(kept, truncated)`.

    Accumulates the cost of each result while the total ≤ `PAYLOAD_TOKEN_CEILING`;
    when cutting it discards those with the LOWEST score — the highest score is NEVER discarded
    (ties keep stable order) — and the caller marks
    `truncated: true`. W-09 seats: the HEADING counts — it crosses the wire together
    with `text` and is paid at the same light rate (`len(heading)//4`; the flat `25`
    keeps covering path+offsets). Documented edge: if a SINGLE chunk
    exceeds the ceiling by itself it is delivered anyway —a partial citation is worth more
    than an empty payload— with `truncated: false` (none was discarded:
    `kept == ordered`); with the Phase 1 flow it does not happen (chunks ≤1536 bytes,
    headings ≤200 by W-09).
    """
    ordered = sorted(chunks, key=lambda chunk: chunk.score, reverse=True)
    kept: list[CitedChunk] = []
    used = 0
    for chunk in ordered:
        # W-09: the heading crosses the wire together with text — its chars pay tokens
        # (light band //4); the flat `25` keeps covering path + offsets.
        cost = estimate_tokens(chunk.text) + (len(chunk.heading or "") // 4)
        if kept and used + cost > PAYLOAD_TOKEN_CEILING:
            break
        kept.append(chunk)
        used += cost
    return kept, len(kept) < len(ordered)
