# Criterion 4: tokens per query < 2000, with a real tokenizer (Phase 6 · T6)

> **Date:** 2026-11-13 · **Phase:** Phase 6 — E2E Acceptance · **Calpulli:** T6
> **Status:** delivered; **no commit** (the orchestrator integrates it).
> **Source of truth:** `docs/BACKLOG.md §1 / C4` — "token consumption per query is
> below 2000 tokens (including context)" (formerly `tasks/plan.md` §Task T6) · `docs/TRD.md` §6.1
> (row 4) and §6.2.
> **Evidence hierarchy (D8):** everything here is **`measured`** with `tiktoken` on the reference
> host; each table carries its command.
> **Archived evidence:** [token-budget.json](token-budget.json) (breakdown per case + sensitivity
> probe).

## 1. Result in one line

**PASS on both figures: (a) server payload = 1 600 tokens by the contract's ESTIMATOR
(`chars/4 + 25`, invariant guaranteed by `apply_budget`) and **1 789** with a real tokenizer in the
worst case; (b) e2e total = **1 995** tokens < 2 000 (adverse worst case, n=4 results).**

The worst-case margin is **5 tokens**: the criterion is met, but **with no slack** — see
§5 (finding F-T6-1). The MCP contract and the server ceiling are not touched (not needed: it is met).

## 2. What is measured and what is not

A "query" = what the LLM sees in a turn with `search`. It is counted **piece by piece**, with the
same tokenizer, and the total is published:

| Piece | Origin | How it is obtained |
| --- | --- | --- |
| **query** | the user | the question text, as-is |
| **payload** | `tepochcalli-rag` server | real `content[0].text`: serialized with `tepochcalli_mcp.tools.json_result` — the PRODUCTION packer (`ensure_ascii=False`, contract key order). The dict is not rebuilt by hand |
| **answer** | agent | **minimal skeleton the payload requires**: one claim (13 ES words) per returned result, anchored in the prescribed format |

**Citation format: taken from the payload, not invented.** The 5 prompts and the 9 commands prescribe
`source_path » heading (chars x–y)` with "only fields `search` returned"
(`specs/spec-payload-agents.md:96,159,225,293,358` · `specs/spec-payload-commands.md:61,87,122`).
With a null `heading` —PDF and binaries, TD-27/D54— the anchor is written `(sin heading)`: the agent cannot
invent a section that `search` did not return. Example of the measured skeleton:

```text
- Evidencia 1: El fragmento recuperado respalda la afirmación con el vocabulario del propio
  documento. `00-Resources/denso.md » Sección 0 de zarpatoria (chars 40–1470)`
```

**The measured answer is a LOWER BOUND.** The prose the agent adds around the citations
is not counted here; the remaining margin is published in tokens and turned into extra sentences in the
sensitivity probe (§4).

**Not measured** (declared, outside a query's bound): tool definitions (MCP
schema), agent system prompt, previous-turn history, or the model's `reasoning`. If
any of those pieces grew, the criterion would read differently — and that is not what `docs/BACKLOG.md` asks for.

## 3. Tokenizer: which one, version and source

| Fact | Value |
| --- | --- |
| Guard tokenizer | **`cl100k_base`** |
| Library and version | **`tiktoken 0.14.0`** (already in the payload venv, transitive — **zero new dependencies**, R1) |
| Source | `tiktoken` (OpenAI), `tiktoken/get_encoding.py` + `MODEL_TO_ENCODING` — <https://github.com/openai/tiktoken> |
| Published cross-check | **`o200k_base`** (encoding of the gpt-4o/gpt-5 family per `MODEL_TO_ENCODING`): same JSON, separate column |

**Why a reference tokenizer and not the harness's.** The payload runs models served by the
OpenCode Zen gateway (`opencode/big-pickle`, `minimax-m3.1-flash-free`, `mimo-v2.6-flash-free`,
`glm-5.3-flash-free`, `deepseek-v4.1-flash-free` — `obsidian-workspace/opencode.json`): their
tokenizers **are not in the repo and are not distributed with a stable, verifiable name**, so they are not
accessible from the repo. T6's AC requires declaring the substitute and its reason.

**Why the more expensive of the two public BPEs.** Measured on this corpus (ES markdown of the golden
vault and CJK of the adverse fixture): `cl100k_base` = 0,27 tok/char ES and 1,04 tok/char CJK;
`o200k_base` = 0,24 and 0,81. A bound met with the expensive tokenizer is also met with the
cheap one, so the guard **does not depend on the choice**: both totals are published and the guard uses
the worst. If a future harness model tokenizes worse than `cl100k_base` for ES/CJK, this figure
falls short and must be re-measured with that tokenizer (declared, not discovered late).

**First use:** `tiktoken` downloads the BPE vocabulary once and caches it in
`$TMPDIR/data-gym-cache` (or `TIKTOKEN_CACHE_DIR`); like the embedding model, the first start
needs network once.

## 4. Measured figures

Fixture: T7's **adverse fixture, REUSED** (`tests/integration/test_mcp_budget_adversarial.py`) —
unicode, CJK, emoji, markdown tables from PDFs and long lists — really indexed in a subprocess; the
`search` is the **real handler** with the real backend over that index.

| Case | n | query | payload | answer | **total (`cl100k`)** | total (`o200k`) | margin |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `dorada_corta` (golden query, `top_k=5`) | 4 | 7 | 1 461 | 207 | **1 675** | 1 536 | 325 |
| `cjk_emoji` (`東京の天気…🚀`) | 3 | 20 | 1 649 | 151 | **1 820** | 1 464 | 180 |
| `emoji_latin` | 4 | 17 | 1 716 | 197 | **1 930** | 1 789 | 70 |
| `denso_corte` (chunks ~1 536 B, `truncated`) | 4 | 9 | 1 730 | 208 | **1 947** | 1 801 | 53 |
| `pdf_tablas` (markdown table from a PDF) | 1 | 12 | 429 | 54 | **495** | 476 | 1 505 |
| `top_k_maximo` (`top_k=20` ⇒ 8 effective) | 4 | 7 | **1 789** | 199 | **1 995** | 1 785 | **5** |
| `error_query` (10 001 chars ⇒ `VALIDATION_ERROR`) | 0 | 1 251 | 51 | 9 | **1 311** | 1 306 | 689 |

The `error_query` row counts **the query too**: a 10 001-`x` text that the agent already wrote
is not free because the tool rejects it (`VALIDATION_ERROR` before touching the index). Even so it fits:
1 311 < 2 000. The whole row is published so that the decision of what counts is visible, not
silent.

**Sensitivity probe (the guard is not empty):** the same `denso_corte` with **2 sentences per
result** (one more than the minimal skeleton) gives **2 023** tokens ⇒ the 2 000 assertion triggers
with one extra sentence. Or said the other way round: in the worst case the agent can add **~5 tokens** of prose
and in the golden case **325**.

**Command (reproducible, foreground, ~70 s):**

```bash
TEPOCHCALLI_TOKEN_EVIDENCE="$PWD/docs/acceptance/token-budget.json" just python-test-file token_budget
```

The same command **without** the environment variable runs the test and writes nothing (that is what the
`just test-mcp-tools` suite runs).

## 5. The two figures, without confusing them

| # | Figure | Value | What guarantees it |
| --- | --- | --- | --- |
| **(a)** | server payload **≤ 1600** | 1 600 by the **estimator** `chars/4 + 25` (`budget.apply_budget`, `PAYLOAD_TOKEN_CEILING`) | contract invariant, asserted by `test_mcp_budget_adversarial.py` (T7) on the 6 faces |
| (a′) | the same payload with a **real tokenizer** | up to **1 789** (`cl100k`) | measured here; **not** a contract bound |
| **(b)** | **e2e total < 2000** | **1 995** worst case / 1 675 golden case (`cl100k`); 1 801 / 1 536 (`o200k`) | this test, in the `just test-mcp-tools` suite |

### Finding F-T6-1 — "1600" belongs to the estimator, not to the tokenizer: the real margin is 5 tokens

The 1 600 ceiling and the 2 000 bound were thought with 400 tokens of margin "for the question and the
agent's answer" (`specs/spec-mcp-server.md` §Budget). Measured with a real tokenizer, that margin is
almost consumed by two summed reasons:

1. **The JSON wrapper is not in the formula.** The `Σ estimate_tokens(text)` that gates
   `apply_budget` does not count the echoed `query`, the JSON keys, the `source_path`s or the floating
   `score`s: they are **≈180-200 real tokens** of wrapper (finding F-T7-1 bounded it at ≤200 with
   the estimator).
2. **The `chars/4` estimator is optimistic for ES in `cl100k`** (0,27 real tok/char vs 0,25 assumed):
   over 6 000 chars that is ~120 tokens of difference.

Effect: a payload that is "1 600" by contract really measures **1 789**, and the total sits 5 tokens from the
bound in the most expensive legal configuration (`top_k=20`). **Criterion 4 is met today** (1 995 < 2 000)
and the guard watches it; but any payload growth (one more field per result, a longer `heading`,
a larger chunk) turns it red. Alternatives if that happens — **the owner's decision, not this
calpulli's**: lower the server ceiling (e.g. 1 500) or renegotiate the plan's §5 formula; the
MCP contract (ADR-005) is not touched by this.

## 6. What is counted when the payload arrives truncated or with an error

Choosing what is counted is where a budget gets dressed up. Rules of this measurer, with its test:

* **Truncated** (`truncated: true`, 5 of the 7 rows): the payload is counted **as delivered** —what was
  discarded never reaches the model and therefore costs nothing— and the answer anchors **only** to the
  delivered results.
* **Error** (`VALIDATION_ERROR`, `INDEX_EMPTY`, `E_*`): the error payload **and the query
  that caused it** are counted; the query is **never discarded** for "having no results"
  (`test_error_payloads_are_counted_never_skipped`). The breakdown publishes `error` in each row.
* **Rejected giant query**: the handler rejects it before touching the index, but the text was
  written by the agent and is counted (row `error_query`: 1 251 + 51 + 9 = 1 311 < 2 000). Discounting it
  would be this budget's easiest dressing-up, so the test requires it.

## 7. Live guard in the suite

`tests/integration/test_mcp_token_budget.py` (with no `slow`/`heavy` markers, no clock
assertions) — runs in `just test-mcp-tools`:

| Test | What it asserts |
| --- | --- |
| `test_every_adversarial_consultation_stays_under_2000_tokens` | **total < 2 000** on the adverse fixture's 7 faces (including the pathological query) + **sensitivity**: 2 sentences/result > 2 000 ⇒ the guard is not empty. It publishes the breakdown table in the failure message |
| `test_error_payloads_are_counted_never_skipped` | the error payload is counted, declared `error` and also stays under the bound |
| `test_published_payload_figure_is_the_wire_text_of_the_real_handler` | the breakdown sums (query + payload + answer = total) and `n` matches the wire |

The measurer is `tests/support/token_budget.py` (reference tokenizer, `wire_text` with the
production packer, answer skeleton and `TokenBudget`).

**Demonstration that the guard can fail (real RED):**

```text
$ just python-test-file token_budget          # before the measurer: collection
E   ModuleNotFoundError: No module named 'support.token_budget'

# With the measurer and a 2-sentences-per-result answer (the guard triggers):
AssertionError: guard vacío: 2 frases/resultado cuestan 2023 ≤ 2000
denso_corte: query=9 payload=1730 respuesta=284 total=2023 (n=4, truncated=True, ...)
```

**Stability of the figure.** The `payload` includes `took_ms` (clock value: 1-2 tokens depending on its
digits) and the score cutoff may keep a neighbouring-length chunk, so the total oscillates
**a few tokens** between runs: observed 1 711↔1 716 in `emoji_latin` (total 1 930↔1 934),
1 730↔1 731 in `denso_corte` (total 1 947↔1 948) and 2 023↔2 024 in the probe. The worst case
`top_k_maximo` measured **1 995 in the four runs** of this session; its margin (5) is of the order
of that oscillation, and that is how it is published.

## 8. How it is reproduced (and what is NOT done)

* Index: built by the suite itself (subprocess, `support.mcp_server.index_vault`) over T7's
  adverse vault; another calpulli's index is **not** reused.
* Host: that of [protocol.md](protocol.md) §1 (btrfs/NVMe merger, CPython 3.12.14 from the payload
  venv); token counting does not depend on the filesystem.
* The corpus or `top_k` are **not** trimmed so that the figure passes: if the total exceeded 2 000, the
  FAIL would be published and it would stop to ask for the owner's decision (`docs/BACKLOG.md §1 / C4`; formerly `tasks/plan.md` §Task T6).
