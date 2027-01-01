# Justfile — canonical entry point for Tepochcalli commands.
#
# Bare `just` runs `quality`: the local correctness gate
# (lint + formatting + types + fast tests). `just ci` is the integration gate:
# it adds `sync`, the Δ smoke and `rust-ci`.
#
# Coverage is NOT in `ci` (owner decision 2026-11-12): `just coverage`
# is a LOCAL development run, the most expensive in the repo, done at phase
# close. Neither `quality` nor `ci` runs it, so both fit the day-to-day
# and match `.github/workflows/` (which does not run it either). GitHub
# Actions has never run in this repo (M6).
#
# OWNER RULES (scheme 2026-11-17; replaces the 2026-11-16 one):
#   1. Per-module DEVELOPMENT suites (`test-mcp-tools`/`test-mcp-wire`/
#      `test-engine`/`test-converter`/`test-acceptance`)
#      ≤ 10 min (600 s): they only REPORT their time, with no failing gate.
#   2. The FULL suite only runs at phase close, via `just coverage`.
#   3. `just coverage` takes < 30 min.
# Measured 2026-11-16 with pytest-xdist -n 3: full suite 20:58 (914 tests),
# coverage 50m46s / 97 % ⇒ rule 3 still does NOT hold (no dressing up).
# The `suite-budget` gate (5 min rule) was retired: its rule was replaced.
#
# UV_PROJECT_ENVIRONMENT=venv is exported because uv 0.13.16 (and 0.12.9) ignores the
# `[tool.uv] project-environment` key in pyproject.toml ("unknown setting"
# measured with the 0.13.16 binary): the only way for uv to reuse
# obsidian-workspace/.tepochcalli/venv (instead of creating `.venv`) is the env
# variable. Exporting it here avoids everyone having to remember it and guarantees
# local ↔ CI parity, where the workflow pins it exactly the same.
#
# Naming contract: `python-*` touches ONLY Python (vault venv), `rust-*`
# touches ONLY the Rust wizard, and UNPREFIXED recipes are the language-agnostic
# entry point worth calling (they fan out to both languages). Rust has no
# `slow`/coverage/bench split (`cargo tarpaulin` is not installed): `test-unit`,
# `test-slow`, `test-file`, `coverage`, `bench`, `bench-smoke` and `bench-search`
# are Python-only, and their unprefixed namesakes delegate only to Python.
#
# Usage: `just --list` (recipes + description), `just --dry-run <recipe>`.

# Fails loudly on the first error: no silent pipes and no empty variables.
set shell := ["bash", "-euo", "pipefail", "-c"]

# uv 0.13.16 quirk (see header): the project venv is ONLY honoured via env var.
export UV_PROJECT_ENVIRONMENT := "venv"

# Root of the Python project (pyproject.toml + uv.lock + venv).
flow_dir := "obsidian-workspace/.tepochcalli"
# Ruff pinned to the same version as CI; runs from the root to use .ruff.toml.
ruff := "uvx ruff@0.17.7"

# Full local gate by default: equivalent to `just quality`.
default: quality

# --- Python: flow + MCP (everything `python-*` is exclusive to this language) ---

# Syncs the exact uv.lock dependencies into the project venv.
# `--extra cpu` (ADR-026): torch lives in conflicting extras and the dev
# venv carries the CPU variant. Every `uv run` in
# this file carries it too: without it, default resolution installs the
# cu130 variant over the CPU one (measured: 20 CUDA packages and ~4 min of copying on NTFS).
python-sync:
    cd {{flow_dir}} && uv sync --frozen --extra cpu

# Adds a dependency to the dev group of the vault venv. R1 (AGENTS.md):
# before running, check with `grep` in uv.lock/pyproject.toml that no
# transitive dep already provides the capability (no duplicated deps).
# E.g.: `just python-add-dep pytest-xdist`.
python-add-dep name:
    cd {{flow_dir}} && uv add --group dev {{name}}

# ruff check from the repo root (applies the unified .ruff.toml).
python-lint:
    {{ruff}} check .

# ruff check with autofix; non-mechanical issues are reviewed by hand.
python-lint-fix:
    {{ruff}} check --fix .

# ruff format: rewrites the files in place.
python-fmt:
    {{ruff}} format .

# ruff format --check: verifies without writing (CI mode).
python-fmt-check:
    {{ruff}} format --check .

# With no arguments: mypy uses `files = ["flow", "mcp"]` from the pyproject — the
# typed surface that docs/CODE_STYLE.md announces since the creation of the
# `tepochcalli_mcp` package (Phase 2 T1). `python -m mypy` and not bare `mypy` on
# purpose: on this NTFS mount the venv/bin/mypy entrypoint loses the exec bit
# and `uv run mypy` falls back to a GLOBAL mypy with another Python, which cannot see the
# venv's third-party types (7 phantom errors).
# Python type gate: strict mypy over flow + mcp (same shape as CI).
python-typecheck:
    cd {{flow_dir}} && uv run --extra cpu python -m mypy

# --- Per-module suites (owner scheme 2026-11-17) ---
# Each recipe runs ONLY its module's tests and REPORTS its time: the rule is
# ≤ 10 min (600 s) per development suite, with no failing gate. The FULL suite
# only runs at phase close, via `just coverage`.
# `-c pyproject.toml` is MANDATORY: with positional args pytest does not read the
# vault pyproject and `-n 3` and `-m "not slow"` would be lost (measured 2026-11-16).
# EXPLICIT lists, not globs: `test_mcp_*.py` would drag in the converter
# tests, which belong to another module.
# UNIQUE test names across the files of one recipe: with loose
# args pytest truncates the nodeid filename (`::test_name`) and two
# namesakes collide — xdist runs only one (measured 2026-11-23: 82
# collected, 81 executed in test-mcp-tools).
# Without `set -e`: time is reported even if the suite goes red, and the exit
# code still propagates.

# mcp is split in TWO since 2026-11-17 (TD-38): with all 12 files together it
# measured **23:17**, well above the 10 min cap — `--dist loadfile` balances
# poorly when there are few heavy files (index `setup`s cost 100-155 s).
# Each half prints ITS time. The unit handlers stay in `python-test-unit`.

# mcp-tools: the 8 tools/handlers integration suites (add_source, budget
# adversarial + token, rag_status, refresh + progress, search, server).
test-mcp-tools:
    bash scripts/test-mcp-tools.sh

# mcp-wire: the 4 e2e that exercise the contract over stdio — contract, journey,
# transversal and the format matrix of criterion 7.
test-mcp-wire:
    bash scripts/test-mcp-wire.sh

# Alias for the TWO halves (≈24 min). To iterate, run ONE of the two.
test-mcp: test-mcp-tools test-mcp-wire

# engine: the RAG engine — walk, indexing, Δ, reading, verify and relevance.
test-engine:
    bash scripts/test-engine.sh

# converter: in-process markitdown — the 3 converter tools + its contract e2e.
test-converter:
    bash scripts/test-converter.sh

# Acceptance: the tests that belong to NO module — the criterion 6
# guard (`support/test_corpus_manifest.py`, 5 tests) and the T14 verifier
# (`e2e/test_methodology_evidence.py`, 5 tests). Without this recipe `ci` would go
# green without those two guards: gap found when measuring the modules (2026-11-17).
# Outside `ci` only the 3 tests marked `slow` remain (`python-test-slow`).
test-acceptance:
    bash scripts/test-acceptance.sh

# Unit tests only: fast iteration without integration or e2e.
# `-c pyproject.toml` because with a POSITIONAL arg (`../../tests/unit`) pytest
# looks for the config in the common ancestor (repo root, no config) and does NOT read the
# vault pyproject: without `-c`, unit would lose `-n 3` (measured 2026-11-16:
# session with no `configfile:` line and no gw* workers).
python-test-unit: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -c pyproject.toml ../../tests/unit
    @just --quiet logs-prune

# Tests marked `slow` (latency measurements): they do not belong to CI.
python-test-slow: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -m slow
    @just --quiet logs-prune

# Tests matching a -k pattern: `just python-test-file delta`.
python-test-file name: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -k "{{name}}"
    @just --quiet logs-prune

# Pytest on explicit paths relative to flow_dir (chunks long TD-38 suites).
test-pytest-paths *paths: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -c pyproject.toml {{paths}}
    @just --quiet logs-prune

# Top-40 durations of the FULL suite (`--durations=40 -q`): slowness
# audit for the owner's "module suites ≤10 min" rule (2026-11-17).
# Runs the WHOLE repo ⇒ it is a PHASE-CLOSE measurement, not day-to-day
# (for day-to-day there are `test-mcp-tools`/`test-mcp-wire`/`test-engine`/
# `test-converter`).
# It is NOT in `ci` or `quality`.
python-test-durations *args:
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -m "not slow" --durations=40 -q {{args}}

# Real coverage with subprocesses (refresh/verify run in children): gate >=95 %.
# Measured 2026-11-16: 50m46s, 97 % (owner rule 2: <30 min — still not met).
python-coverage:
    bash scripts/python-coverage.sh

# Full Δ benchmark with p95: local measurement, never in CI.
python-bench:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_delta.py

# 1-run Δ smoke with a generous threshold: the same bench CI runs.
python-bench-smoke:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_delta.py --smoke

# `just python-bench-search --smoke` = CI variant with a generous threshold (no
# percentile); the real p95 NEVER runs in CI (same discipline as bench, see
# bench_search.py).
# Search bench p95 <500 ms (criterion 3) + per-stage budget: LOCAL measurement.
python-bench-search *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_search.py {{args}}

# Criterion 3 SCALE bench (10k md + 1k pdf, n=100) + ES/EN FTS drift
# (Phase 6 T4): LOCAL measurement, in PHASES in the foreground — cold indexing
# takes ~10 min and does not fit in one call. `--phase prepare|index|queries|stages|
# legs|probe|report` (or `all`); see bench_search_scale.py.
python-bench-search-scale *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_search_scale.py {{args}}

# GPU VRAM smoke (beta.26 T10): real-card measurements (preflight numbers,
# hot-session swap, wire refusal, log scan). LOCAL measurement on the field
# machine (GTX CC<7.5 -> cu126 extra, ADR-027); field snapshots read-only.
python-bench-vram *args:
    cd {{flow_dir}} && uv run --extra cu126 python ../../tests/benchmarks/bench_vram_beta26.py {{args}}

# Criterion-2 child-seam bench (beta.26 review): one-file delta through the real
# local-write child. LOCAL measurement on the field machine (cu126 extra, ADR-027);
# field snapshots read-only; vault under /tmp/opencode.
python-bench-child-seam *args:
    cd {{flow_dir}} && uv run --extra cu126 python ../../tests/benchmarks/bench_child_seam_beta26.py {{args}}

# Item-5 evaluation arms (beta.26 T11): granite precision, MPNet fp16,
# max_seq_length truncation quality, expandable_segments, GPU-subprocess
# runner. LOCAL measurement on the field machine (cu126 extra, ADR-027);
# field snapshots read-only; NO production adoption (measurements only).
python-bench-item5 *args:
    cd {{flow_dir}} && uv run --extra cu126 python ../../tests/benchmarks/bench_item5_beta26.py {{args}}

# Document extraction/indexing bench with markitdown (TD-2): LOCAL measurement.
python-bench-documents *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_documents.py {{args}}

# D54 impact (Phase 6 T10, TD-27): headings that markitdown DOES deliver on real
# PDFs vs those the policy discards, and citation fields of a query whose only
# material is a PDF. LOCAL measurement, in phases: `--phase extract|corpus-sample|
# query|report`; see bench_pdf_heading.py.
python-bench-pdf-heading *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_pdf_heading.py {{args}}

# Criterion 1 (Phase 6 T9): non-interference on a vault INSTALLED by the
# wizard — `.obsidian/` byte-identical, 0 new ports, 0 hidden junk and
# valid vault after `index_refresh`+`search`. LOCAL measurement.
# `--fault obsidian|port` proves the guard fails; `--evidence` archives.
python-no-interference *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/e2e/verify_no_interference.py {{args}}

# Criterion 6 scale bench (Phase 6 T5): 10 % vs 100 % arms (Δ p95 n=20 +
# search p95 n=100) and btrfs vs fuseblk/NTFS-3G contrast. LOCAL measurement, in CHUNKS
# in the foreground: `--phase prepare|index10|search|walk|delta|ntfs|report`
# with `--arm b100|b10|ntfs --start N --cycles 5`; see bench_scale_ratio.py.
python-bench-scale-ratio *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_scale_ratio.py {{args}}

# --- Rust wizard (Phase 3, T18): no raw `cargo` outside these recipes ---
# `crate_dir` + `cd ... &&`: same pattern as `flow_dir` above (one line
# per recipe, because `just` does not keep `cd` between lines).
crate_dir := "crates/tepochcalli"

# CARGO_TARGET_DIR (owner decision 2026-11-16): on this mount the repo
# lives on fuseblk/NTFS-3G, which does not support the exec bit, so `cargo`
# dies compiling dependencies with `Permission denied (os error 13)` when launching
# the `libc` build-script (verified 2026-11-12; see AGENTS.md).
# The directory you pass MUST be on a filesystem that supports execution
# (ext4, btrfs, tmpfs…): NEVER on NTFS or any fuseblk mount. `sudo` does not
# fix it — it is a filesystem limit, not permissions — and would only leave
# root artifacts that nobody can clean up afterwards.
# Syntax: recipe first and positional arguments after,
# `just rust-test <directory>`.
# OWNER RULE (2026-11-16): in THIS environment the external directory must ALWAYS be
# under `/tmp/opencode/` — the only approved directory for external use.
# The agent must NOT create directories on any other system path; if
# you need another build directory, use `/tmp/opencode/<name>`. The
# default below already complies. Outside this environment, any path that
# supports execution works, except NTFS/fuseblk.
# The argument is OPTIONAL (default below): without it we use this directory, and so
# `just`, `just quality` and `just ci` —which chain to these recipes without forwarding
# arguments— keep working. `rust-fmt` does not need it (`cargo fmt` does not
# compile); only the recipes that invoke `cargo build/test/clippy/
# run/publish` need it.
cargo_target := "/tmp/opencode/cargo-target"

# rustfmt in place: same command as `rust-fmt`, but writing.
rust-fmt-fix:
    cd {{crate_dir}} && cargo fmt

# Builds the wizard (debug) for the acceptance scripts.
rust-build target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo build --locked

# Resolves Cargo.lock keeping the already-pinned versions (only adds the
# new deps); gate recipes stay on --locked.
rust-lock:
    cd {{crate_dir}} && cargo metadata --format-version 1 >/dev/null

# Refreshes `Cargo.lock` (not a gate; requires network). Use after changing deps.
rust-update name target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo update -p {{name}}

# Rewrites the crate's own entry in `Cargo.lock` after changing `version`
# (not a gate; `--locked` does not detect it alone). It is exactly `rust-lock`.
rust-lock-refresh: rust-lock

# Regenerates the payload uv.lock after changing its version (not a gate).
payload-lock:
    cd {{flow_dir}} && uv lock

# Verifies that the payload uv.lock is up to date (not a gate).
payload-lock-check:
    cd {{flow_dir}} && uv lock --check

# Wizard formatting (fails if anything would need rewriting). It does not compile, so
# it does not need the target directory.
rust-fmt:
    cd {{crate_dir}} && cargo fmt --check

# Strict clippy over lib + bins + tests (fails on the first warning).
rust-lint target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo clippy --locked --all-targets -- -D warnings

# Deletes the Rust artifacts from the external target. Needed when two checkouts
# (e.g. a verification worktree) share CARGO_TARGET_DIR: fingerprints
# reuse an rlib with the same package name and the rebuilt binary
# may link against a stale API. Never run in gates.
rust-clean target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo clean

# Wizard suite (covers the 5 menu paths with fakes, no network).
rust-test target_dir=cargo_target: logs-prune
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked
    @just --quiet logs-prune

# Full suite WITHOUT fail-fast: walks all targets and lists every
# failure in a single run (audits: does the suite depend on real network?).
rust-test-nofail target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked --no-fail-fast

# Full suite with NO real network ("no network" gate of Phase 6.6; Linux): network
# namespace with loopback only + no CAP_DAC_OVERRIDE so that `chmod 000`
# fixtures behave as they would for a normal user. Requires `unshare`/`setpriv`
# (util-linux). Windows/macOS: declared debt, not measured.
rust-test-nonet: logs-prune
    unshare -rn sh -c 'ip link set lo up && exec setpriv --bounding-set -dac_override,-dac_read_search,-fowner just rust-test-nofail'
    @just --quiet logs-prune

# Rust tests filtered by name substring (iteration without re-running
# the whole suite): `just rust-test-filter f8_real_venv`. The directory, if you want to
# pass it, goes AFTER the name: `just rust-test-filter f8_real_venv /path/dir`.
rust-test-filter name target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked {{name}}

# NETWORK check on demand (OUTSIDE the gate): verifies that the default model
# download is not a broken link (HF API + pinned snapshot, with real network).
# The tests are `#[ignore]`d — without `--ignored` the default suite cannot see them,
# so `rust-test`/`rust-ci` still do not depend on the network.
rust-model-check target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked --test int_model_availability -- --ignored --nocapture

# Local Rust gate: fmt + clippy + tests. The `rust` job in `.github/workflows/ci.yml` invokes this same recipe.
# Forwards the directory to the two recipes that compile; `rust-fmt` does not use it.
rust-ci target_dir=cargo_target: rust-fmt (rust-lint target_dir) (rust-test target_dir)

# Verifies the package as crates.io will see it (metadata, .crate, verification
# build) WITHOUT uploading anything. Requires network for the crates.io index.
# `--allow-dirty` because the normal flow is to publish from a tree with the
# version change still uncommitted; it does not affect what is packaged.
rust-publish-dry-run target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo publish --dry-run --locked

# Publishes the current version to crates.io (requires `cargo login` first).
# NEVER in `ci`: publishing is not a gate.
rust-publish target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo publish --locked

# Detail: `maturin[patchelf]` via `uvx` because the host has no `patchelf` and the
# binary links system libraries (without it, maturin dies with `Failed to execute
# 'patchelf'`); the channel is verified with the local wheel, never by publishing.
# Builds the wizard's PyPI wheel (maturin, `bindings = "bin"`). Does NOT publish.
# The payload is staged in `wheel-data/data/` (exclusions identical to those in
# `release.yml`): maturin places it in `<wheel>.data/data/` and `uvx` leaves it in
# `<venv>/obsidian-workspace/`, where the wizard reads it by default.
rust-wheel target_dir=cargo_target:
    bash scripts/rust-wheel.sh "{{target_dir}}"

# Accepts both maturin shapes: direct ELF in `*.data/scripts/` or a Python
# stub + binary in `tepochcalli.scripts/` (what happens when the binary
# links external libraries). The version comes from `Cargo.toml` (one-version rule):
# maturin normalizes it to PEP 440 in the name (`0.1.0-beta.2` -> `0.1.0b1`).
rust-wheel-verify: rust-wheel
    bash scripts/rust-wheel-verify.sh

# --- Publishing to PyPI (betas): NOT a gate, never in ci/quality ---
# Run ONLY with explicit authorization from the project author. IRREVERSIBLE:
# PyPI does not reuse filenames. It skips the `release` environment in CONTRIBUTING.md.
# Token from `.env` (gitignored), never in argv (`--token` shows in `ps`).
# Usage: `just pypi-publish-beta <version>` — explicit version required, no
# default (the script is prerelease-only and fail-closed).
pypi-publish-beta version: rust-wheel-verify
    bash scripts/pypi-publish-beta.sh "{{version}}"

# Path 5: `--skip-model`, without downloading 470 MB models; the network is only used
# for `uv` and `uv sync`, with the local repo payload.
# Local smoke of the installer in an ephemeral vault.
rust-smoke target_dir=cargo_target:
    bash scripts/rust-smoke.sh "{{target_dir}}"

# Kept because `.github/workflows/release.yml`, CHANGELOG.md and task
# records cite the old name; remove after updating them.
# Deprecated alias of `rust-smoke`.
wizard-smoke: rust-smoke

# --- Language-agnostic entry point: fans out to Python and Rust (single-language
# ones stay below, documented as such) ---

# Exact dependencies of the Python venv.
sync: python-sync

# Lint for both languages: ruff + clippy.
lint: python-lint rust-lint

# Python autofix. Rust offers no autofix: `clippy --fix` rewrites code silently.
lint-fix: python-lint-fix

# Formats both languages: ruff format + rustfmt in place.
fmt: python-fmt rust-fmt-fix

# Verifies formatting without writing: ruff format --check + cargo fmt --check.
fmt-check: python-fmt-check rust-fmt

# Python type gate. The Rust one is `rust-lint`: clippy compiles everything with `-D warnings`.
typecheck: python-typecheck

# Fast tests for both languages: replaced by the per-module suites
# (`test-mcp-tools`/`test-mcp-wire`/`test-engine`/`test-converter`) +
# `python-test-unit` (2026-11-17).
# The `test` alias disappeared with `python-test`: see the Justfile header.

# Python unit tests only: Rust has no unit/integration split at this level.
test-unit: python-test-unit

# Python `slow` tests only (latency): Rust has no equivalent marker.
test-slow: python-test-slow

# Python tests matching -k: `just test-file delta`.
test-file name: (python-test-file name)

# Python coverage with a 95 % threshold: Rust has no equivalent (cargo tarpaulin is missing).
coverage: python-coverage

# Full Python Δ benchmark (p95).
bench: python-bench

# 1-run Python Δ smoke (the one CI runs).
bench-smoke: python-bench-smoke

# Search bench entry from the root (`python-bench-search`).
# `args=` instead of `*args`: just 1.59 does not forward variadics to a dependency.
# `just bench-search --smoke` = CI variant of the search bench.
bench-search args="": (python-bench-search args)

# Criterion 3 scale bench (10k/1k, n=100) + ES/EN FTS drift — in phases.
bench-search-scale args="": (python-bench-search-scale args)

# Criterion 6 bench entry (10 % vs 100 % arms + fuseblk) from the root.
bench-scale-ratio args="": (python-bench-scale-ratio args)

# GPU VRAM smoke entry (beta.26 T10) from the root.
bench-vram args="": (python-bench-vram args)

# Criterion-2 child-seam bench entry (beta.26 review) from the root.
bench-child-seam args="": (python-bench-child-seam args)

# Item-5 arms entry (beta.26 T11) from the root.
bench-item5 args="": (python-bench-item5 args)

# Markdown lint of docs/specs/AGENTS.md/SPEC.md/README.md/CHANGELOG.md (markdownlint-cli2 via npx).
# Explicit *.md globs: a bare directory would also lint the PNGs in docs/img/.
md-lint:
    npx --yes markdownlint-cli2 "docs/**/*.md" "specs/**/*.md" "tasks/**/*.md" AGENTS.md SPEC.md README.md CHANGELOG.md

# Static check of the Mermaid blocks in docs/*.md, specs/*.md, AGENTS.md,
# SPEC.md and README.md: no new CLI, runs scripts/mermaid-check.sh (awk).
mermaid-check:
    bash scripts/mermaid-check.sh

# `git ls-files` excludes by construction the gitignored (venv/, db/, models/, target/) and
# the frozen `.opencode/` payload is also filtered out; the working tree is measured.
# Counts a line if it has `//` or `#` at the start OR preceded by a space (inline).
# Limitations: it does not count Python docstrings or `/* */` blocks; the count varies with
# `///`/`//!` and `#[…]`. Band 10–15 %; >15 % = watch (fix04 §Comment policy).
# Measures the comment density of the WHOLE versioned codebase (.rs/.py), uncompacted.
comment-density:
    bash scripts/comment-density.sh

# Generates THIRD-PARTY.md from the binary graph (licenses in `Cargo.lock`).
# Regenerated on version bump; the file is committed.
third-party target_dir=cargo_target:
    bash scripts/third-party.sh "{{target_dir}}"

# --- Git hooks and repo labels (CI/CD support) ---

# Installs the minimal commit hook (ruff check + format --check): the versioned
# script lives in `.githooks/pre-commit` and is enabled via core.hooksPath
# (zero extra dependencies). CAUTION: on this fuseblk/NTFS mount the exec bit cannot
# be set, so git skips it with a hint — filesystem limitation
# (see AGENTS.md); in any normal clone the hook does fire.
hooks-install:
    git config core.hooksPath .githooks

# Uninstalls the hook: git goes back to looking at `.git/hooks/`.
hooks-uninstall:
    git config --unset core.hooksPath || true

# Syncs the repo labels via gh (hotfix, release, ci, dependencies);
# idempotent with --force. Does NOT run in gates: it mutates the remote on demand.
labels-sync:
    bash scripts/create-labels.sh

# Local gate: lint → fmt-check → typecheck → unit (stops at the first failure).
# Covers both languages (Python + Rust wizard): there is no partial single-side gate.
# The integration/e2e suite does NOT enter here: it is 76 s of unit for iterating;
# the touched module runs separately (`just test-mcp-tools`, etc.) and the full
# suite, at phase close with `coverage` (owner rule 2026-11-17).
quality: lint fmt-check typecheck python-test-unit

# Local mirror of the integration gate: sync → quality (lint → fmt-check →
# typecheck → **unit**) → the 4 module suites (`test-mcp-tools`,
# `test-mcp-wire`, `test-engine`, `test-converter`) → `test-acceptance` →
# smoke → rust-ci.
# `quality` enters as a dependency and NOT as a loose list: so unit cannot be
# forgotten when changing the composition (a flaw this recipe had on
# 2026-11-17, caught by the docs review).
# COVERAGE does not enter (owner decision 2026-11-12): `just coverage` runs the
# same instrumented suite (50m46s and 97 % measured on 2026-11-16 with pytest-xdist
# -n 3 — still outside the owner's <30 min rule), subprocesses included; it is a
# local measurement done at phase close, not on every gate.
# Rust has no coverage: its side runs `rust-ci` (= fmt + clippy + test).
# The 4 module suites cover ALL of integration/e2e except acceptance (10
# tests); with `quality` unit and `test-acceptance` they sum the 914 tests of the
# full suite, without invoking it all at once.
ci: python-sync quality test-mcp-tools test-mcp-wire test-engine test-converter test-acceptance bench-smoke rust-ci

# Best-effort pruning of wizard state-dir logs (GNU/Linux, bash 4+). Keeps the 100
# most recent top-level regular `.log` files by mtime and deletes the
# rest with `rm -f`. Resolution mirrors `state_dir_from`: non-empty XDG_STATE_HOME →
# `<xdg>/tepochcalli`; else HOME → `$HOME/.local/state/tepochcalli`;
# else `${TMPDIR:-/tmp}/tepochcalli-$$`. On Windows the equivalent is
# `%LOCALAPPDATA%\tepochcalli` (this POSIX recipe does not apply). With no directory,
# no-op; if it cannot be listed, warning on stderr and exit 0 anyway: pruning
# never breaks a test recipe. The open log is the newest by mtime, so
# pruning does not reach it (heuristic: no guarantee if the clock jumps).
logs-prune:
    bash scripts/logs-prune.sh

# DESTRUCTIVE: deletes local caches, accidental `.venv` directories and the
# local project venv (the next `just` recipe re-syncs it). It never touches
# sources.
clean: logs-prune
    rm -r -f .pytest_cache .ruff_cache .mypy_cache {{flow_dir}}/venv
    find . -name .git -prune -o -type d -name __pycache__ -prune -exec rm -r -f {} +
