# Technical Diagnoses

This directory contains **only issue diagnoses** for the project: root-cause analysis
of bugs, incidents and technical problems, with a common format so they are traceable.

**Acceptance evidence** (E2E measurements for the 7 criteria in [BACKLOG.md](../BACKLOG.md)) **does not live
here**: it is published in [`docs/acceptance/`](../acceptance/README.md).

## Purpose

- Capture the root-cause analysis of bugs, incidents and technical problems
- Leave a searchable record of past diagnoses for future consultation
- Detect recurring patterns that deserve automation or a systemic fix

## Index

| File | Issue | Date | Severity |
| --- | --- | --- | --- |
| [fix01-conversor-satura-contexto-llm.md](fix01-conversor-satura-contexto-llm.md) | The converter saturates the LLM context | 2026-10-30 | — |
| [fix16-beta25-field-observations.md](fix16-beta25-field-observations.md) | Field observations on beta.25: large-PDF `embed_failed` and swap blocked by parent VRAM on a 2 GiB GPU | 2026-12-23 | high |
| [fix17-beta26-criterion2-bench.md](fix17-beta26-criterion2-bench.md) | Acceptance criterion 2 under child-owned writes: cold-inclusive p95 38 351 ms vs 30 000 ms limit; steady state passes | 2026-12-24 | medium |
| [fix18-beta26-field-observations.md](fix18-beta26-field-observations.md) | Field observations on beta.26: first-open MCP timeout, `E_MODEL_INVALID` on mismatch, Change Embedder menu gap, large-PDF OOM, permissions and CHANGELOG debt | 2026-12-29 | high |

<!-- Add entries here as diagnoses are created. Acceptance evidence
     (Phase 6: criteria 1-7) does not live here: it is published in `docs/acceptance/`. -->

## Workflow

1. An issue is identified (user report, automated alert, code review)
2. `/diagnosis` is run to analyse and document the root cause
3. `/plan` is run to create the execution plan for the fix
4. The diagnosis is updated if the fix reveals additional information

## Template

Use `diagnosis-template.md` as the starting point for new diagnoses.

## Naming convention

<!-- markdownlint-disable MD040 -->
```
fix<NNN>-<short-description>.md
```
<!-- markdownlint-enable MD040 -->

Where `<NNN>` is a sequential number (01, 02, ...) and `<short-description>` is a
kebab-case summary of the issue.
