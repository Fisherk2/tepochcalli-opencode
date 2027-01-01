# Close diagnosis — Field observations on beta.21 (beta.22 cycle)

> Close of the `0.1.0-beta.22` cycle locally on branch `release/v0.1.0`.
> Closed series: `d862c2e` (Fix 1, dependency delta), `2021df6` (Fix 2,
> TOML migration, ADR-031), `95bf4d3` (Fix 3, `rag_status` extraction, ADR-030),
> `ae2a0cd` (Justfile → `scripts/`), `0a940c2` (maturin pin) and `c80cbcb`
> (comment pruning). Prose in English; technical terms in English.
> This document contains no credential values: of the field vault's real TOML
> it speaks only as «api_key literal».

## 1. Field observations on beta.21

Four observations gathered in the field after publishing `0.1.0-beta.21` only on
PyPI (hotfix of the `PdfLimits` limits of `markitdown`, see
[fix11-beta20-pdf-limits.md](fix11-beta20-pdf-limits.md)):

1. **Screen of 144 dependencies on Update with no pin change.** On an
   Update beta.20→beta.21, with no Python pin changed, V-19 listed the
   144 pinned lock dependencies and U5 likewise re-ran `uv sync`.
2. **`rag_status` without `[extraction]`.** The RAG status (`tepochcalli-rag`)
   did not expose the effective `[extraction]` limits: the agent could not
   diagnose them without reading the `tepochcalli.toml` by hand.
3. **Real beta.20 TOML unmigrated after Update.** After the Update, the
   vault's real `tepochcalli.toml` remained beta.20's: with no `[extraction]` block
   and with the dead `api_key_env` key (no alias in the
   loader after the beta.21 rename to `env_name_api_key`), keeping its
   value —a literal api_key in the local file—. Only the new `.example` file arrived
   and the UI gave no warning.
4. **Correct indexing of books with the TOML intact.** The 952- and
   1313-page books indexed correctly with the TOML untouched, by the
   engine defaults (`[extraction]` 100 MiB / 20M glyphs / 10M output
   characters): 6354 rows, no errors. This observation asked for no change;
   it confirms that beta.21's defaults already resolved the field blockage.

## 2. Root cause and fix per observation

### Obs. 1 — V-19 listed the whole lock → `d862c2e`

- **Root cause:** the shown list was the complete lock filtered only by
  fork: it included stray dev-tools and `torch` duplicated by extras. U4 ran
  unconditionally and U5 decided the sync by byte-diffs of the lock, which
  trigger on the root's own version alone (beta.20→beta.21) even when no
  pin changes.
- **Fix:** new pure-function module `deps_delta` that compares the lock
  captured before publishing with the new one by PEP 503 name; V-19 shows
  only the delta (NEW/UPDATE/DELETE by name). Update skips screen and sync
  only with the five joint conditions: empty delta, matching explicit
  extra, venv's `torch` at the destination, I4+I5 done and
  `verify_installation` green (and without recreating the venv). On any
  doubt, conservative sync with delta screen.

### Obs. 2 — `rag_status` did not expose `[extraction]` → `95bf4d3` (ADR-030)

- **Root cause:** the handler did not read `config.extraction`, although the loader
  already delivers the sanitised, effective limits. The previous diagnostic pin
  additionally measured an `INTERNAL` of 57 tokens because it passed `str` where the
  contract expects `Problem` (blocking `AttributeError`): measured, corrected
  and declared in the commit itself; the honest figure is the corrected one.
- **Fix:** effective `config.extraction` always present, as the last key
  of `rag_status` (TOML names, post-sanitisation; loader warnings
  stay log-only and `problems[]` is not touched). Measurement with
  `budget.estimate_tokens` and real `Problem` entries: the fragment adds +26 exact tokens
  in the five states (healthy base 166, none 177, mismatch 189,
  3 roots 191, diagnostic 214 → corrected 240). `rag_status` ceiling
  220→250 measured (ADR-030); `search` (1600) and criterion 4 (≤2000) intact.

### Obs. 3 — The real TOML was not migrated on Update → `2021df6` (ADR-031)

- **Root cause:** double lock. The payload does not carry the real TOML (it is
  gitignored, only the `.example` arrives) and U3 excluded it via
  `UPDATE_EXCLUDES`; U2 only merged `opencode.json`. Result: after
  Update, the live file stayed frozen at beta.20 with no UI warning.
- **Fix (ADR-031):** new textual-migration module, with no new
  dependency, that in U2 applies two transformations to the live TOML: rename
  of the exact token `api_key_env`→`env_name_api_key` in `[embedding]`
  keeping the value, and a commented `[extraction]` block added at EOF.
  Conservative negatives (if the pattern does not match: intact, notice and Update
  continues), log notices without values, atomic `600` write only if
  it changed, prior copy in U1 (`.tepochcalli-backup-<UTC>/`) and rollback to
  those bytes if the write fails. C3/D3 preserve `[extraction]` verbatim.

### Obs. 4 — Correct book indexing → no change

No code change: it confirms beta.21's defaults. The 952/1313-page
books indexed with the TOML intact (6354 rows, no errors)
because the loader applies the engine defaults when the file does not declare
`[extraction]`.

## 3. Cross-cutting refactors of the series

- **`ae2a0cd` — Justfile 880→520 lines.** The 14 complex bash recipes
  moved out to `scripts/*.sh` (rust-wheel-verify, pypi-publish-beta, rust-wheel,
  logs-prune, comment-density, rust-smoke, test-engine, test-mcp-tools,
  test-mcp-wire, test-converter, third-party, test-acceptance,
  python-coverage, mermaid-check); each body reduces to
  `bash scripts/<x>.sh …` and «`just --list`» stayed byte-identical (same
  sha256 before/after). Correction included: `third-party` wrote to
  `../../THIRD-PARTY.md` (outside the repo); now `scripts/third-party.sh`
  writes the repo-root `THIRD-PARTY.md` (verified by execution:
  regenerated identical, no diff, in that commit).
- **`0a940c2` — maturin pin re-pointed.** After the extraction, the pin
  `maturin[patchelf]==1.16.0` lived in `scripts/rust-wheel.sh` and the test
  stayed anchored to the Justfile (deterministic red). Now it reads the pin from
  `scripts/rust-wheel.sh`, keeps aligning it with
  `crates/tepochcalli/pyproject.toml` and `wheels.yml`, and asserts that no
  second copy remains in the Justfile (single site). Verified standalone in its commit:
  `just python-test-file maturin_pin` = 1 passed.
- **`c80cbcb` — conservative comment pruning (−82 net lines).**
  GLOBAL 96984→96902 (matches diffstat +1/−83): only label-banners with no
  trace nor why (24 in Python tests, 6 in Rust) and an obsolete docstring
  reduced to one line with its trace. Every comment/docstring with a why,
  invariant, measured number or ADR/D-xx trace is preserved —including the
  MCP tools' and benchmarks' protocol docstrings— and machine
  directives (`# type: ignore`, `# noqa`, `#[…]`). The payload
  `obsidian-workspace/.opencode/` stays out by blueprint (not touched without
  an Approved blueprint); zero behaviour or signature changes.

## 4. Verification (real figures)

### Gates of this close (post-bump `0.1.0-beta.22`, tree of `c82e4af`)

Run in the foreground via `just` recipes, one per call; all EXIT 0:

| Gate | Literal result |
| --- | --- |
| `just rust-lock-refresh` | EXIT 0; `Cargo.lock` with a one-line diff (crate version) |
| `just payload-lock` | EXIT 0; 213 packages, `tepochcalli-flow` v0.1.0b21 → v0.1.0b22 |
| `just third-party` | EXIT 0; `THIRD-PARTY.md` with a one-line diff (v0.1.0-beta.22) |
| `just md-lint` | 0 issues in 95 files |
| `just mermaid-check` | blocks and labels OK |
| `just quality` | **1037 passed** at the first attempt, no re-run: the known flake `test_breaker_trips…` **did not appear** in this run (it was not necessary to run it standalone via `just python-test-file breaker_trips`) |
| `just test-acceptance` | 10 passed |
| `just bench-smoke` | Δ 3095 ms PASS (1 run, generous threshold <10000 ms) |
| `just rust-wheel-verify` | **local** wheel `tepochcalli-0.1.0b22-…whl` (14.950.286 B, under the 20 MiB ceiling), payload 956 files = `git ls-files`, `uvx` probe OK (`tepochcalli 0.1.0-beta.22`) |

`just pypi-publish-beta` was not executed at any moment of this mission (nor
any other publication command): the verified wheel is local.

### Figures of the series (quoted from their commits; not re-run in this close)

- `2021df6`: `rust-ci` 835 passed (822+13), `md-lint` 0 issues.
- `95bf4d3`: `quality` 1037, `test-mcp-tools` 82, `test-mcp-wire` 33,
  `md-lint` 0 issues (0/95 in Fix 3).
- `c80cbcb`: full green `quality` at the first attempt (1037) and green `rust-ci`;
  the flake `test_breaker_trips…` passes standalone (2 passed) and fails under parallel
  load (already reproduced).

### Not run in this close (declared)

- Full `just ci`: **not** run (decision of this mission: only the Step 2
  gates; `just ci` remains as a pre-real-publication requirement).
- `just coverage`: **not** run.
- `test-mcp-tools` / `test-mcp-wire` / `test-engine` / `test-converter` as
  separate recipes: **not** re-run in this close (their 82/33 figures are
  from the series, above); `test-acceptance` was run (10).
- `just rust-ci` as a recipe: **not** re-run in this close (the 835 figure
  is from the series); `quality` does include clippy with `-D warnings` and
  `rust-wheel-verify` compiled the wheel in release.

## 5. Honest residuals

- **Re-Install rewrites the TOML from the plan.** I3 keeps regenerating the
  `tepochcalli.toml` from the wizard-chosen configuration: a hand-edited
  `[extraction]` would be lost on a re-Install. Pre-existing debt,
  candidate for a TD; **not recorded in this mission** by express
  instruction.
- **File sizes.** `embedder_config.rs` stays at 735 lines (701–1000 band,
  justified in `2021df6`: the design mandates there the extraction-defaults block,
  `section_slice` and `preserve_extraction_section`;
  verified with `wc -l` in this close). `installer_venv.rs` remains at 1226
  pre-existing lines and did not grow in Fix 1 (`d862c2e` created `deps_delta`
  new instead; verified with `wc -l`).
- **`rag_status` ceiling margin = 10 tokens.** Corrected diagnostic
  240 versus 250 ceiling (ADR-030): the next additive field will demand another
  ADR; declared trigger ≥245 (if the measured diagnostic reaches 245, the
  margin of 10 no longer covers without a new ADR).
- **Flake `test_breaker_trips…`.** Still open under parallel load
  (fails in a parallel suite, passes standalone); in this close it did not appear in
  `just quality` (1037 at the first attempt, §4). Neither hide it nor declare it closed.
- **Very old or degraded vault.** It will pay a conservative sync on its first
  Update to beta.22: with no valid captured lock, matching extra or verifiable
  venv, Fix 1's skip does not apply and the safe route governs (delta
  screen + sync), even if the pins do not change.
- **10M-output-character window.** With `[extraction]` defaults, the
  `PdfLimits.max_output_chars` limit keeps applying
  per document: a PDF whose extracted text exceeds the window will keep
  failing with the effective limit declared in `files[]`, until the
  user raises the value in their TOML (after Fix 2 they can already do so without fear of
  losing it on Update; on re-Install, see the first residual).

## 6. Cycle state

- **Bump:** commit `c82e4af` («chore: prepara la versión 0.1.0-beta.22»),
  exact mirror of `44aaa97`'s one-version set (beta.21): the same
  16 files, with locks regenerated only via `just`
  (`rust-lock-refresh`, `payload-lock`, `third-party`) and the
  `## [0.1.0-beta.22] - 2026-12-17` section in `CHANGELOG.md`.
- **Published only on PyPI (express owner order in the publication turn):** no tag, no GitHub Release and no push, via
  `just pypi-publish-beta`. Wheel
  `tepochcalli-0.1.0b22-py3-none-manylinux_2_39_x86_64.whl`
  (14.950.285 B, `upload_time` 2026-12-17T09:04:18.709955Z, sha256
  `5528a2a8272bee8fc24a8bb41cb0f15cb80c5cd15a17549d749dfd829294c11d`);
  probe `uvx --refresh --from tepochcalli==0.1.0b22 tepochcalli --version`
  OK on the 2nd attempt after 20 s (the 1st failed due to index propagation)
  → `tepochcalli 0.1.0-beta.22`. Full `just ci` and `just coverage`
  omitted by express owner decision (same path as beta.20/beta.21);
  the quick gates of §4 are those of the pre-publication preparation.
- **Pre-publication evidence (moment before publishing):** `curl -s
  https://pypi.org/pypi/tepochcalli/0.1.0b22/json` responded
  `{"message": "Not Found"}` (HTTP **404**): version `0.1.0b22` did not
  exist on PyPI before this publication.
- **Rollback:** the `0.1.0b22` filename is immutable on PyPI; a correction
  demands a new version (never reuse `0.1.0b22`), with no tag/Release/push
  in this cycle.
