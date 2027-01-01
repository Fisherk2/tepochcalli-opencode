# Close diagnosis — Field observations on beta.22 (beta.23 cycle)

> Field cycle over `0.1.0-beta.22`: an API-model indexing run that
> worked, a model swap that failed opaquely, a CLI remedy that could
> not be invoked, and the owner's clarification that "documentation"
> includes the codebase. This document records the observations, the
> root cause and fix per observation, the verification figures and
> the honest residuals; the cycle state is §5.

## 1. Field observations on beta.22

### Obs. 1 — Five-PDF index with an API model: correct

The owner indexed five PDFs with `text-embedding-3-small` via
litellm/API (host `opencode.ai` according to the field `rag_status`)
in two `index_refresh` runs. Per-file times recorded in the field
(also published in `README.md` §Performance by `08c8aa7`):

| PDF | Pages | Per-file time (ms) |
| --- | ---: | ---: |
| `16-pages.pdf` | 16 | 17,381 |
| `335-pages.pdf` | 335 | 164,926 |
| `444-pages.pdf` | 444 | 197,300 |
| `952-pages.pdf` | 952 | 436,373 |
| `1313-pages.pdf` | 1,313 | 464,662 |
| **Total** | **3,060** | **1,280,642** |

The per-file sum (1,280,642 ms) is **not** the wall clock: the two
runs elapsed 284,185 ms and 470,990 ms of wall time because files
are processed with internal parallelism. The sum of per-file times
must never be compared against run elapsed times. No change was
required for this observation; the figures only needed recording.

### Obs. 2 — Swap to a local model: opaque `INTERNAL` failure

After changing the embedder from the API model to a local model,
the next indexing attempt failed with an opaque `INTERNAL` error
carrying `E_MODEL_MISMATCH` underneath: the warm MCP process kept
the previous embedder lifespan (a long-lived process never
re-provisions its lifespan after a swap), so the stored rows and
the new model disagreed and the failure surfaced without a remedy
the user could execute. The natural remedy suggested at the time —
running the wizard's `reindex` — did not exist as an installed
command: after installation the only executable on the host is
`uvx tepochcalli`, so a bare `tepochcalli reindex` was never
reachable (see Obs. 3).

### Obs. 3 — Log evidence: `cuda*` device over a CPU torch build

The field log (`tepochcalli-rag.log`, never committed) showed the
second, compounding cause: the TOML configured a `cuda*` device
while the installed torch was the CPU build. The device precheck
failed **silently** and degraded into an opaque
`AssertionError`/`INTERNAL` instead of a typed, actionable error.
Two different failures (model mismatch after a swap, CUDA device
with no CUDA build) collapsed into one unreadable `INTERNAL`.

### Obs. 4 — Owner clarification: "documentation" includes the codebase

Asked whether the English-documentation cycle (ADR-032) covered
only the `.md` documents, the owner clarified that documentation
includes the codebase: comments, docstrings, MCP wire texts, logs,
CLI help and wizard/TOML template comments are also in scope
(ADR-033). Arbitrary comments a user writes in their own
`tepochcalli.toml` are not translated (see §4).

## 2. Root cause and fix per observation

### Obs. 1 — Benchmarks recorded → `08c8aa7`

No code changed. The field table above was published in
`README.md` §Performance (`08c8aa7`, "docs: registra benchmarks de
campo beta.22 en README"), including the honest note that the
per-file sum differs from the wall-clock elapsed times of the two
runs (284,185 ms / 470,990 ms) due to internal parallelism.

### Obs. 2 + Obs. 3 — Rebuild via fresh subprocess and typed precheck → `4d17c57`

Root causes: (a) a warm MCP process cannot re-provision its
lifespan after an embedder swap, so `index_refresh` compared rows
embedded with the old model against the new one and failed
opaquely; (b) a `cuda*` device configured over a CPU torch build
tripped a silent precheck that degraded into `INTERNAL`.

Fix (`4d17c57`): on model mismatch, `index_refresh` rebuilds the
index in a **fresh subprocess** of the flow (a process that starts
with the new configuration); if the rebuild cannot complete it
answers with the typed `E_MODEL_MISMATCH`. The device precheck is
now **typed** in the gate and the flow (a `cuda*` device without a
CUDA build is rejected before any write) and translated at the MCP
boundary. `fix_hints` are MCP-first: the primary remedy is
`index_refresh()`, secondary `uvx tepochcalli config embedder` —
no bare CLI that cannot exist on the user's host.

### Obs. 3 (CLI half) — Unreachable `reindex`/aliases removed → `dad5aeb`

`reindex` existed in the wizard parser but was unreachable as
installed: the only executable a user has is `uvx tepochcalli`.
`dad5aeb` removes the `reindex` subcommand and the
`uninstall`/`desinstall` bare aliases from the parser (now unknown
arguments, exit 2), leaving exactly four operations —
`install`/`update`/`config embedder`/`remove` via
`uvx tepochcalli` — and every user-visible text points to the
executable form or to `index_refresh()` (which, after `4d17c57`,
already rebuilds on mismatch).

### Obs. 4 — Documentation batches (`.md`) and codebase batches → ADR-032/033

The `.md` documentation was translated in batches
`175eed8..4596a4a` (ADR-032: every document in English except
`docs/BACKLOG.md`, the requirements source). The owner's
clarification then extended the scope to the codebase (ADR-033,
born in `4315ba8`), landed in batches: `0748d88` (first codebase
batch), `7eab462` + `dadf08f` (Rust production and short comments),
`1b6fac3`, `27afb94` (Rust test comments), `a8a7d2d` (scripts and
Justfile comments), `b7782c2` (TOML template comments in English
plus the Update migration of the wizard's exact comment lines —
values intact), `380f2fa` (MCP wire texts and logs in English) and
`2404458` (residual strings in scripts and benchmarks).

## 3. Verification (real figures)

### Gates of this close (post-bump `0.1.0-beta.23`, tree of `15eb3a9`)

Run in the foreground via `just` recipes only, on branch
`release/v0.1.0` starting from the clean `2404458` tree:

| Gate | Result |
| --- | --- |
| `just quality` | EXIT 0 — **1042 passed** (pytest 111.18 s; ruff, fmt-check, clippy `-D warnings`, strict mypy 46 files all green) |
| `just rust-ci` | EXIT 0 on both runs — **819 passed / 0 failed / 4 ignored** counted on the rerun (first run EXIT 0, count not captured) |
| `just md-lint` | EXIT 0 — **0 issues / 98 files** |
| `just mermaid-check` | EXIT 0 — blocks and labels OK |
| `just test-acceptance` | EXIT 0 — **10 passed** (25.21 s of pytest; recipe 81 s) |
| `just bench-smoke` | EXIT 0 — **Δ 2381 ms < 10000 ms** PASS (1 run, smoke) |
| `just python-test-file breaker_trips` | EXIT 0 — **2 passed in 665.13 s** (solo rerun; see §4) |
| `just rust-wheel-verify` | EXIT 0 on rerun — local wheel `tepochcalli-0.1.0b23-py3-none-manylinux_2_39_x86_64.whl` (14,945,049 B, under the 20 MiB ceiling), payload **956 files = `git ls-files`**, local `uvx` probe → `tepochcalli 0.1.0-beta.23`. The first attempt FAILED with a false `missing .tepochcalli/flow/` (the script's `grep -q` under `pipefail` raced SIGPIPE): the wheel was inspected directly and contained the 22 `flow/` files, and the rerun was green end to end |

### Figures of the series (quoted from their fronts; not re-run in this close)

- `quality` **1042** unit tests green in the series fronts (the
  post-bump run above independently reproduces 1042).
- `rust-ci` **817/819** in the series fronts (the post-bump reruns
  above count 819 passed / 0 failed / 4 ignored, EXIT 0).
- `test-mcp-wire` **33** passed (front figure, not re-run here).
- `test-mcp-tools` **82** passed (front figure, not re-run here).
- `md-lint` **0** issues in the series fronts (the post-bump run
  above independently reports 0/98).

### Not run in this close (declared)

- Full `just ci` — **omitted by express owner decision** for this
  PyPI-only beta (same path as beta.20/beta.21/beta.22); the
  module suites beyond the fast gates above were not re-run.
- `just coverage` — **omitted by express owner decision** (it runs
  once at phase close, never per release).

## 4. Honest residuals

- **Full suite omitted:** `just ci` and `just coverage` were
  skipped by express owner decision (§3); `test-mcp-tools` (82),
  `test-mcp-wire` (33) and `test-engine` figures quoted in §3 come
  from the series fronts, not from this close.
- **Known flake `test_breaker_trips`:** it passed inside
  `just quality` in this close (part of the 1042) and again solo
  via `just python-test-file breaker_trips` — **2 passed in
  665.13 s**, EXIT 0. It remains a known flake under full-suite
  parallel load and is declared, not hidden.
- **Verifier race (new, declared):** the first
  `just rust-wheel-verify` attempt failed with a false
  `missing .tepochcalli/flow/` — `grep -q` under `pipefail` in
  `scripts/rust-wheel-verify.sh` can lose the race against SIGPIPE
  on the ~961-line listing. The wheel itself was sound (22 `flow/`
  files inspected directly) and the rerun was green; the race is
  in the verification script, not in the artifact.
- **Deliberate Spanish literals remain:** data and fixtures, test
  names, the internal marker at `installer.rs:58`, and arbitrary
  comments a user writes in their own `tepochcalli.toml` are not
  translated. The wizard's TOML template changed comments only —
  the user still fills in their own gitignored
  `.tepochcalli/tepochcalli.toml` as always (warned again in the
  CHANGELOG closure).
- **Migration allowlist is maintained surface:** the Update
  migration of TOML comment lines (`b7782c2`) only rewrites the
  exact comment lines the wizard itself emitted, from an explicit
  allowlist; keeping that list current is a continuing obligation
  whenever the template comments change.
- **`add_source` with a failed rebuild:** if the subprocess
  rebuild after a model swap cannot complete, `add_source` leaves
  the written `.md` file in `00-resources/` on disk (the write
  already happened) while reporting the typed failure; a later
  successful `index_refresh()` indexes it.
- **Subprocess rebuild bound:** the fresh-subprocess rebuild can
  take up to ~900 s on a large vault; there is no faster path
  after a model swap, by design (a full re-embed is unavoidable).
- **External scripts:** anything invoking bare `tepochcalli
  reindex` (or the `uninstall`/`desinstall` aliases) now receives
  exit 2 (unknown argument); the remedy is `index_refresh()` via
  MCP or `uvx tepochcalli …` for the four remaining operations.
- **Mirror leftover `deps_delta.rs:347`:** the exact-set mirror of
  `c82e4af` does not include
  `crates/tepochcalli/src/application/deps_delta.rs`, whose test
  fixture `wizard: "0.1.0-beta.22"` therefore still names beta.22.
  It is an arbitrary test fixture (no assertion compares it to
  `CARGO_PKG_VERSION`) and the bump followed the owner's
  exact-set instruction; declared here rather than silently
  deviating from the mirror set.

## 5. Cycle state

- **Bump:** commit `15eb3a9` («chore: prepara la versión
  0.1.0-beta.23»), exact one-version mirror of `c82e4af`
  (beta.22): the same 16 files, with locks regenerated only via
  `just` (`rust-lock-refresh`, `payload-lock`, `third-party` —
  `scripts/third-party.sh` verified to emit the English intro) and
  the `## [0.1.0-beta.23] - 2026-12-17` section in `CHANGELOG.md`
  declaring the version PREPARED LOCALLY and NOT published at bump
  time.
- **Pre-publication evidence (moment before publishing):** `curl -s
  https://pypi.org/pypi/tepochcalli/0.1.0b23/json` responded
  `{"message": "Not Found"}` (HTTP **404**): version `0.1.0b23` did
  not exist on PyPI before this publication.
- **Published only on PyPI (single attempt, EXIT 0):** via
  `just pypi-publish-beta`, no tag, no GitHub Release and no push.
  Wheel `tepochcalli-0.1.0b23-py3-none-manylinux_2_39_x86_64.whl`
  (14,945,046 B, `upload_time` 2026-12-18T05:17:01.066832Z, sha256
  `936bdcb1201ddcf359719f28a64f29da13783903a09bffa5bac01cbc36e58dbb`);
  probe `uvx --refresh --from tepochcalli==0.1.0b23 tepochcalli
  --version` OK on the 2nd attempt after 20 s (the 1st failed due
  to index propagation) → `tepochcalli 0.1.0-beta.23`. Full
  `just ci` and `just coverage` omitted by express owner decision
  (same path as beta.20/beta.21/beta.22); the quick gates of §3 are
  those of the pre-publication preparation.
- **Rollback:** the `0.1.0b23` filename, once published, is
  immutable on PyPI; a correction demands a new version (never
  reuse `0.1.0b23`), with no tag, GitHub Release or push in this
  cycle.
