"""Token accounting of ONE e2e query with a REAL tokenizer (T6, criterion 4).

Source of truth: docs/BACKLOG.md §1 / C4 — «el consumo de tokens
por consulta es inferior a 2000 tokens (incluyendo contexto)».

What one query counts (and what it does not)
---------------------------------------------
`total = query + payload + answer`. Each piece is measured separately so
the published figure has a breakdown and an origin:

* **query** — the text the user writes, exactly as it travels to the model.
* **payload** — `content[0].text` of the server: serialized with
`tepochcalli_mcp.tools.json_result`, the SAME production packager
(`ensure_ascii=False`, contract key order). Not rebuilt by
hand: if the wire changes, the figure changes.
* **answer** — the MINIMAL SKELETON the payload requires: one claim
per returned result, anchored in the format the prompts prescribe
(`source_path » heading (chars x–y)`; specs/spec-payload-agents.md §RULES and
specs/spec-payload-commands.md). With a null `heading` (PDF, TD-27/D54) the
anchor rests only on `source_path` + offsets and writes `(sin heading)`
— the agent cannot invent a heading that `search` did not return.
It is a **lower bound**: the agent's additional prose is not counted here.

Reference tokenizer (stated, not assumed)
------------------------------------------
`tiktoken`'s `cl100k_base` (version in each `TokenBudget`). The payload harness
runs OpenCode Zen gateway models (`opencode/big-pickle`,
`minimax-m3.1-flash-free`, `glm-5.3-flash-free`…) whose tokenizers are not
in the repo nor distributed under a stable name ⇒ a documented REFERENCE one is used
and stated (T6 AC). The more EXPENSIVE of OpenAI's two public BPEs is chosen
measured over this corpus (ES 0.27 vs 0.24 tok/char, CJK
1.04 vs 0.81, `o200k_base`): a bound met with it is met with the
other, so the guard does not depend on the choice. `o200k_base` —the encoding
of the gpt-4o/gpt-5 family, tiktoken `MODEL_TO_ENCODING`,
https://github.com/openai/tiktoken— is published alongside in the evidence.

Vocabulary cache: `tiktoken` downloads the BPE the first time and caches it
in `$TMPDIR/data-gym-cache` (or `TIKTOKEN_CACHE_DIR`); first use needs
network once, like the embedding model.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from functools import cache
from typing import Final

import tiktoken
from tepochcalli_mcp.tools import json_result

QUERY_TOKEN_CEILING: Final = 2000
"""Bound of docs/BACKLOG.md criterion 4: “below 2000” ⇒ the assertion is `< 2000`."""

TOKENIZER_ENCODING: Final = "cl100k_base"
"""REFERENCE tokenizer of the guard: the more expensive of the two public BPEs (see module)."""

CROSS_CHECK_ENCODING: Final = "o200k_base"
"""Encoding of the gpt-4o/gpt-5 family — published to audit the choice."""

TOKENIZER_VERSION: Final = getattr(tiktoken, "__version__", "desconocida")
"""Version of `tiktoken` producing the figure (that of the pinned venv)."""

CLAIM: Final = (
    "El fragmento recuperado respalda la afirmación con el vocabulario del propio documento."
)
"""One-sentence claim (~13 words, ES) the skeleton anchors per result."""


@cache
def _encoder(encoding: str) -> tiktoken.Encoding:
    """Return the encoding memoized by name (the BPE is downloaded once)."""
    return tiktoken.get_encoding(encoding)


def count_tokens(text: str, encoding: str = TOKENIZER_ENCODING) -> int:
    """Tokens of `text`.

    `disallowed_special=()`: user material may contain literals
    like `<|endoftext|>`; counting them must be text, not an exception.
    """
    return len(_encoder(encoding).encode(text, disallowed_special=()))


def wire_text(payload: dict[str, object]) -> str:
    """`content[0].text` of the payload — the server's REAL packager."""
    return json_result(payload).content[0].text  # type: ignore[union-attr]


def citation_anchor(result: dict[str, object]) -> str:
    """Anchor in the prescribed format: `source_path » heading (chars x–y)`."""
    heading = result.get("heading") or "(sin heading)"
    return (
        f"`{result['source_path']} » {heading} (chars {result['char_start']}–{result['char_end']})`"
    )


def answer_skeleton(payload: dict[str, object], *, claims_per_result: int = 1) -> str:
    """Minimal answer with ALL results anchored (1 citable sentence each).

    `claims_per_result` is only used by the non-vacuity test: it measures how much prose
    margin remains before breaching the bound. With empty `results` (error payload)
    it returns just the header: still counted, never omitted.
    """
    results = payload.get("results") or []
    lines = ["Respuesta con citas del corpus indexado:"]
    for index, result in enumerate(results, start=1):
        assert isinstance(result, dict)  # wire contract
        lines.append(
            f"- Evidencia {index}: "
            + " ".join([CLAIM] * claims_per_result)
            + f" {citation_anchor(result)}"
        )
    return "\n".join(lines)


@dataclass(frozen=True)
class TokenBudget:
    """Measured breakdown of one query: query + payload + answer, and its total."""

    case: str
    results: int
    truncated: bool
    error: str | None
    query_tokens: int
    payload_tokens: int
    answer_tokens: int
    totals_by_encoding: dict[str, int] = field(default_factory=dict)

    @property
    def total_tokens(self) -> int:
        """Guard total: that of the reference tokenizer."""
        return self.totals_by_encoding[TOKENIZER_ENCODING]

    def headroom(self) -> int:
        """Tokens left until the bound (the prose the agent can still spend)."""
        return QUERY_TOKEN_CEILING - self.total_tokens

    def line(self) -> str:
        """One row of the publishable breakdown (failures and evidence)."""
        return (
            f"{self.case}: query={self.query_tokens} payload={self.payload_tokens} "
            f"respuesta={self.answer_tokens} total={self.total_tokens} "
            f"(n={self.results}, truncated={self.truncated}, error={self.error}, "
            f"margen={self.headroom()})"
        )

    def as_dict(self) -> dict[str, object]:
        """Serializable shape of the breakdown (evidence JSON)."""
        return {
            "case": self.case,
            "results": self.results,
            "truncated": self.truncated,
            "error": self.error,
            "query_tokens": self.query_tokens,
            "payload_tokens": self.payload_tokens,
            "answer_tokens": self.answer_tokens,
            "total_tokens": self.total_tokens,
            "headroom_tokens": self.headroom(),
            "tokenizer": TOKENIZER_ENCODING,
            "tiktoken_version": TOKENIZER_VERSION,
            "totals_by_encoding": dict(self.totals_by_encoding),
        }


def measure(
    case: str,
    query: str,
    payload: dict[str, object],
    *,
    claims_per_result: int = 1,
) -> TokenBudget:
    """Measures the full query: user query + server wire + cited answer."""
    text = wire_text(payload)
    answer = answer_skeleton(payload, claims_per_result=claims_per_result)
    error = payload.get("error")
    totals = {
        encoding: count_tokens(query, encoding)
        + count_tokens(text, encoding)
        + count_tokens(answer, encoding)
        for encoding in (TOKENIZER_ENCODING, CROSS_CHECK_ENCODING)
    }
    return TokenBudget(
        case=case,
        results=len(payload.get("results") or []),  # type: ignore[arg-type]
        truncated=bool(payload.get("truncated", False)),
        error=str(error.get("code")) if isinstance(error, dict) else None,  # type: ignore[union-attr]
        query_tokens=count_tokens(query),
        payload_tokens=count_tokens(text),
        answer_tokens=count_tokens(answer),
        totals_by_encoding=totals,
    )
