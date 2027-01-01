# Diagnosis beta.20 — PDF extraction limits

> Close of the post-beta.20 field hotfix: large valid PDFs that indexed
> before beta.20 stopped indexing in beta.20. This document records the
> symptom, the root cause, the base fix, the combined front that accompanies it,
> the verification performed and the honest residuals. Prose in English;
> exact technical names per the contract (`index_refresh`, `PdfLimits`,
> `tepochcalli.toml`, `markitdown`).

## 1. beta.20 field symptom

In the field with beta.20, `index_refresh` indexes the 16-, 335- and 444-page PDFs,
but deterministically fails on the 952- and 1313-page ones. The reported error
is `PDF total character limit exceeded`, wrapped as «documento
corrupto, cifrado o no soportado» (`app_chunks.py:451`, per the 60-line field log).
The failure is repeatable, not transient: the same files
always fail and the others always index.

## 2. Root cause

The `markitdown` pin 0.1.9→0.1.10 (commit `e1e0631`, [ADR-029](../adr/adr-029-refresco-pins-beta20.md))
added `PdfLimits` with a default `max_total_chars=2_000_000`. That counter
counts glyphs in two passes (pdfplumber per page + pdfminer per document;
`markitdown/_pdf_limits.py` and `markitdown/_pdf_converter.py`), so the
default effectively equals ~1M output characters. Our
`parsers.py` did not pass `pdf_limits=` and inherited the default unknowingly.

It was neither corruption nor OCR: they were valid PDFs that indexed without trouble before
beta.20. The message «documento corrupto, cifrado o no soportado» was the
generic translation of a limit exception, not a diagnosis of the file.

## 3. Base fix `a1c74c2`

Commit `a1c74c2` applies the minimal fix:

- `PdfLimits(max_total_chars=20_000_000)` in `parsers.py` and at the 3 sites in
  `convert.py`; the rest of `PdfLimits` defaults stay intact.
- `ResourceLimitExceeded` with an honest message in `parsers.py`: the error names
  the reached limit instead of insinuating document corruption.
- Version anchors updated from 0.1.9 to 0.1.10.
- Tests: kwargs at the 4 sites in unit tests and a dense synthetic PDF of more
  than 1M glyphs exercised through the real extraction route.

With 20M glyphs in two passes, the effective output ceiling rises to ~10M
characters: the field PDFs of 952 and 1313 pages (2.278.941 and 3.344.734
characters; see §4) stay below the limit.

## 4. Combined front `887fa0f`

On top of the base fix, commit `887fa0f` (46 files, +1241/−165) turns
those limits into user configuration, sanitises them, makes the
feedback honest and corrects the configuration example. No new ADR: it is
additive configuration in the style of `[chunking]`, not an architecture
decision. The updated specs all stay below 500 lines
(465, 489, 463 and 200).

### 4.1 Configurable, sanitised `[extraction]`

The `[extraction]` section of `tepochcalli.toml` exposes the three per-document
limits, with engine defaults and acceptance ranges:

| Limit | Engine default | Accepted range |
| --- | --- | --- |
| Weight in bytes | 100 MiB | [1048576, 1073741824] |
| Glyphs (`max_total_chars`) | 20M | [1000000, 200000000] |
| Output in characters | 10M | [1000000, 100000000] |

`PdfLimits.max_input_bytes` follows the configured value: a single number governs
both the weight cut and the limit passed to markitdown.

### 4.2 Bounded `[chunking]`

`[chunking]` is bounded: size in [256, 32768] and overlap in [0, 32767],
with the pair `overlap < size`. If the pair does not meet that condition, both
values return to their defaults instead of accepting impossible chunking.

### 4.3 Sanitised `[embedding]` and environment-key rename

`[embedding]` is sanitised on load:

- `device` only admits `cpu`, `cuda`, `cuda:N`, `mps` or `auto`; any other
  value produces a warning and falls back to `cpu`.
- The API-key environment variable name only admits the pattern
  `^[A-Za-z_][A-Za-z0-9_]*$`; if it does not match, warning and default value.
- `api_key`: the type is validated and `strip` is applied; it is never logged.

The key is renamed from `api_key_env` to `env_name_api_key`, with no compatibility
alias: 0 functional mentions after the rename; 2 historical lines remain
in ADR-015/020 intact on purpose, and `crates/` had no
mentions.

### 4.4 Honest feedback in `files[]` and in the converter

`index_refresh` now returns the effective limit that failed, inside
`files[]`:

- `oversized` case (weight): `size_bytes` and `limit_bytes` of the size and the
  effective limit.
- PDF limit (characters): `limit_kind` and `limit_chars`.

No invented N of attempted characters: markitdown does not expose its
counter, so the feedback gives the limit's type and value, not a
consumption we cannot measure (§5).

In the converter, exceeding the limit is returned as `VALIDATION_ERROR` with
`details`, instead of the generic `SOURCE_UNREACHABLE` that suggested an
inaccessible file.

### 4.5 Deduplicated example and README

The configuration example is deduplicated: a single `provider` and a single
`model` on one line (`HF|proveedor`), with the admissible ranges in minimal comments
next to each key.

The README gains the «Per-document extraction limits» section: it documents the
configurable `[extraction]` defaults and the field equivalences —
952 pages = 2.278.941 characters and 1313 pages = 3.344.734 characters, i.e.
~4.000 pages at ~2.500 characters/page; the full range is
~2.500–6.600 pages depending on text density, and on image-PDFs the 100 MB
cap is reached before the character cap.

## 5. Detection: weight before, characters during

The two limits are detected at different ingestion moments:

| Limit | Detection moment | Reported signal |
| --- | --- | --- |
| Weight (100 MiB by default) | Before extracting: `source.py` walk (F5) with `stat` | `size_bytes` / `limit_bytes` |
| Characters | During extraction: markitdown's internal counter | `limit_kind` / `limit_chars` |

Weight is known in advance and the file never even enters extraction.
Characters are only known upon reaching them during extraction, and the exact
attempted N is not exposed because markitdown does not return it: the feedback
gives the limit type and its effective value, which is what is verifiable.

## 6. Verification

Figures from the `887fa0f` commit report:

| Check | Result | Scope / note |
| --- | --- | --- |
| `ruff format --check` + `ruff check` + `mypy --strict` | ✔ | fmt/lint/typecheck strict green |
| Unit tests | ✔ 1034 | Includes the `PdfLimits` kwargs at the 4 sites |
| Wire tests | ✔ 33 | Post-rename of `env_name_api_key` |
| Engine tests | ✔ 86 | Includes the dense synthetic PDF (>1M glyphs) via the real route |
| `md-lint` | ✔ 0 issues / 92 files | `887fa0f` report |
| Converter tests (12) and mcp-tools (82) | ✔ POST-rename | Re-run in the orchestrator's final verification on HEAD `887fa0f`: `just test-converter` 12 passed (131 s wall) and `just test-mcp-tools` 82 passed (979 s wall), EXIT 0, zero secrets |
| `rust-ci` | Not run | The front did not touch Rust: `crates/` unchanged in FU4 |

## 7. Honest residuals

- A document with more than 10M output characters still fails on
  `max_output_chars`. The effective limit is now configurable in
  `[extraction]` and the message is honest, but the ceiling exists.
- Extracting a large book takes minutes, and the character cap is only
  known upon reaching it during extraction: no early rejection is
  possible for that limit (§5).
- A real `tepochcalli.toml` with the old customised `api_key_env` key
  does not migrate by itself: with no alias existing, loading emits a warning and uses the
  default. The key must be renamed by hand to `env_name_api_key`.
- `verify.py` (development CLI, read-only) uses the engine defaults,
  not the vault's `[extraction]` values.
- If the installed pin's exception message is not recognised as a limit
  error, `convert` falls back to the previous `SOURCE_UNREACHABLE`.
- The `test-engine` suite (86 tests, 36 min) exceeds the 600 s informative
  limit of the module suites: already-known TD-38 debt, not introduced
  by this hotfix.

## 8. Status

Published only on PyPI as `0.1.0-beta.21` (by express owner order,
`just pypi-publish-beta` channel; bump `44aaa97` on `78395d3`):

- Wheel `tepochcalli-0.1.0b21-py3-none-manylinux_2_39_x86_64.whl`
  (14.930.820 B, `upload_time` 2026-12-17T03:57:05Z,
  sha256 `cc5db8b57bff7df2402ae57035adc207b5792e7d9990012d6b5e24c130086cfc`).
- Independent probe `uvx --refresh --from tepochcalli==0.1.0b21
  tepochcalli --version` → `tepochcalli 0.1.0-beta.21` (1st attempt
  failed due to index propagation; 2nd OK after 20 s).
- No tag, no GitHub Release and no push; pre-publication gates green
  (`quality` 1034, `md-lint` 0/93, `mermaid-check`, `test-acceptance` 10,
  `bench-smoke` Δ 2078 ms, `rust-wheel-verify` with payload 956 =
  `git ls-files`). Full `just ci` and `just coverage` omitted by
  express owner decision, as in beta.20 (suite evidence of the
  series in §6).

### References

- beta.20 field log: file at the repo root, not versioned
  (60 lines; origin of the §1 symptom and of `app_chunks.py:451`).
- [fix10-beta19-field-report.md](fix10-beta19-field-report.md) §9 (previous diagnosis).
- [ADR-029](../adr/adr-029-refresco-pins-beta20.md) (beta.20 pin refresh
  that introduced markitdown's new limit).
- Specs updated by `887fa0f` (§4: 465/489/463/200 lines, all <500).
