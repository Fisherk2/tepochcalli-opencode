#!/usr/bin/env bash
# Acceptance suite: the tests that belong to no module (criterion 6
# guard and T14 verifier). Runs ONLY these tests and REPORTS their
# time (600 s development limit, no failing gate).
# Usage: `just test-acceptance`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/support/test_corpus_manifest.py \
    ../../tests/e2e/test_methodology_evidence.py || status=$?
echo "test-acceptance: $(( $(date +%s) - start ))s (límite de desarrollo 600s)"
exit "${status}"
