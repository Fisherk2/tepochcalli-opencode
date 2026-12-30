#!/usr/bin/env bash
# Real coverage with subprocesses (refresh/verify run in children): gate >=95 %.
# Usage: `just python-coverage` (LOCAL phase-close run, never in CI).
set -euo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}/obsidian-workspace/.tepochcalli"
# Absolute paths: refresh children spawn with cwd=<vault>, so a relative
# PYTHONPATH/COVERAGE_PROCESS_START/COVERAGE_FILE would lose their fragments.
export PYTHONPATH="${repo_root}/tests/support/covhook"
export COVERAGE_PROCESS_START="${repo_root}/obsidian-workspace/.tepochcalli/pyproject.toml"
export COVERAGE_FILE="${repo_root}/obsidian-workspace/.tepochcalli/.coverage"
uv run --extra cpu python -m coverage erase
uv run --extra cpu python -m pytest -m "not slow" -q
uv run --extra cpu python -m coverage combine
uv run --extra cpu python -m coverage report -m
