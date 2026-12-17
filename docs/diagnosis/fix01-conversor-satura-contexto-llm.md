# Diagnosis: The converter returns the full document to the LLM and saturates the context window

**Issue:** local (owner report, 2026-10-30) — no remote issue
**Date:** 2026-10-30
**Severity:** high
**Status:** diagnosed

---

## Summary

When converting a large document with the `convert_to_markdown` tool of the standalone MCP
`markitdown` (registered and **enabled** in the payload `opencode.json:111-116` for testing,
commit `31cfe34`), the full content of the document travels over the wire as the text of the
tool response and ends up in the agent's context window; with small documents the
agent re-writes it by hand without visible harm, but with large documents (e.g. 1000 pages)
the context saturates and the session degenerates. The converter is a **tool**: it must read the
document, convert it and write it to disk itself, returning to the LLM only a summary
of the operation — never the converted content. The rule is already codified as a goal in
stories H1/H2 of [docs/BACKLOG.md](../BACKLOG.md) (annex 2026-10-30) and in the `add_source` design
(D-b), which today is the only path that complies with it.

## Symptoms

- 1-page document: conversion works; the agent writes the output by hand — costly but invisible.
- Large document (owner report: «si le paso un documento de 1000 páginas se satura»): the LLM context window fills with the full markdown returned by the tool; the agent tries to re-write it in parts or the session degrades.
- There is no error or stack trace: the failure is one of budget, not of exception — it directly violates criterion 4 of docs/BACKLOG.md (≤2000 tokens/query) and the token-budget discipline of [spec-mcp-server](../../specs/spec-mcp-server.md).
- State contradiction in the repo: [spec-markitdown.md:58](../../specs/spec-markitdown.md) declares the standalone «retirado» (2026-10-27), but the payload has it `disabled: false` (`31cfe34`, live testing authorised by the owner, revert-vs-consolidate decision explicitly pending).

## Root Cause

The contract of the standalone tool returns the complete artifact as response content:
`convert_to_markdown(uri) -> markdown completo` via `content[0].text`. The agent, with no other
planned path, is in charge of materialising the file to disk — so the content crosses the
wire twice (LLM→context, LLM→writing) and scales O(document size) in tokens.

> Why doesn't the contract MVC prevent it? → The same class of defect was fixed in Phase 2
> for `search` (1600-token budget, truncated) and for `add_source` (D-b conversion
> **in-process**: the server converts and writes, and only `{written_to, indexed}` crosses the wire —
> spec-markitdown §65-74). The standalone survived as «testing» without that discipline, and nothing
> on the wire or in the vault's AGENTS.md **prohibits** a tool from returning complete artifacts:
> the rule «the converter never returns content, only the summary» was in design (H2,
> summary-only) but without enforcement or contract wording as of the target converter H1.

## Impact

| Dimension | Assessment |
| ----------- | ------------ |
| Users affected | all (any large-document conversion) |
| Functionality | degraded (session saturates; it does not crash) |
| Data integrity | at risk (writing of the .md in the LLM's hands: silent hallucination/truncation of the content) |
| Reproducibility | always (deterministic by document size) |

UH criteria touched: **4** (tokens/query) degraded on large conversions; **7** (multi-format) works but without a budget.

## Environment

- **Platform:** payload `obsidian-workspace/`, OpenCode V2 harness
- **Version:** commit `31cfe34` (2026-10-30) — standalone `markitdown` entry enabled for testing
- **Configuration:** `opencode.json:111-116` — `command: [python -m markitdown_mcp]`, `disabled: false`; `anydoc` present but `disabled: true`

## Proposed Solution

(Fix paths — implementation belongs to the **Phase 3.5** plan; outputs in action `/plan`.)

1. **Close the revert-vs-consolidate dispute** (open in `31cfe34`): remove (or `disabled: true`) the standalone `markitdown` entry from the payload — the single-consumer conversion path is via the target converter H1 / `add_source` (D-b); the standalone is attack surface with no client and no budget (analogous to the reason for its original removal, spec-markitdown.md:58) + inconsistent `MANAGED_KEYS` test.
2. **Land H1+H2 as the project converter** (target of the annexed stories): tools `convert_document(path[, output_path, format])`, `convert_base64`, `list_formats` with the semantics of the `local-doc-to-markdown` skill; the MCP writes to disk via `output_path` (bulk included) and the wire only carries a summary `{written_to, source_uri, bytes/chars, preview ≤500, truncated}` (~200 tokens) — **golden rule: no converter tool ever returns the converted artifact to the LLM**.
3. **Enforce the rule in contract and tests:** the converter's response shape (summary-only) is fixed in spec (extension of spec-markitdown + contract tests in the style of `test_mcp_contract.py`; any partial or full markdown over the wire ⇒ red test), and the anydoc fallback (Rust engine, for when the project converter does not cover the format) stays evaluated under the SAME return discipline.
4. **Extend the `tepochcalli-mcp` skill (H4)** with the agent's decision workflow: when the user asks «convierte X», the agent invokes the MCP tool (which writes to disk) and confirms with the path — it never interprets/re-emits the content; single-catalogue tool table described in H4.
5. **Also address the content-in-context side by a third route:** documents added to the vault as indexable sources go through `add_source` (already summary-only); no new conversion path must reopen the wire.

## Workarounds

> ⚠️ **WORKAROUND** (until Phase 3.5)
> For material intended for indexing use `add_source` from the `tepochcalli-rag` server (in-process conversion, writes to disk, summary on the wire).
> For conversions whose destination is not `00-resources/`: avoid passing large documents through the standalone `markitdown` testing entry; use the `local-doc-to-markdown` skill outside the agent session (local conversion, content never enters the context).

## Recurrences

| Date | Similar Issue | Variation |
| --- | --- | --- |
| 2026-10-30 | This diagnosis (standalone `markitdown` testing) | Saturation from returning the complete artifact |
| 2026-10-27 | Removal of the standalone markitdown (Phase 2 review, spec-markitdown.md:58) | Same root (surface with no client) detected by review, not by symptom |

_Pattern 2/3: if the anydoc-fallback skill is integrated without summary return, it closes the trio — suggest a cross-cutting contract test of the «no tool returns artifact >N bytes» type._

## References

- Annex H1–H4 (converter + skill + summary-only): [docs/BACKLOG.md](../BACKLOG.md) §Historias de conversión
- In-process conversion contract (D-b, the path that already complies with the rule): [specs/spec-markitdown.md](../../specs/spec-markitdown.md) §Conversión en proceso
- Original removal of the standalone + payload config: [spec-markitdown.md:58](../../specs/spec-markitdown.md)
- Payload entry enabled for testing (contradiction with the spec): `obsidian-workspace/opencode.json:111-116`, commit `31cfe34`
- Token budget and wire disciplines: [specs/spec-mcp-server.md](../../specs/spec-mcp-server.md)
- Venv weight cleanup (related, the weight is surplus if the standalone is removed): TD-12 in [docs/TECH_DEBT.md](../TECH_DEBT.md)

---

_Diagnosis created by `/diagnosis`. Update this file if the fix reveals additional insights._
