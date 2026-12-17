#!/usr/bin/env bash
# Cobertura real con subprocesos (refresh/verify corren en hijos): gate >=95 %.
# Uso: `just python-coverage` (corrida LOCAL de cierre de fase, nunca en CI).
set -euo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}/obsidian-workspace/.tepochcalli"
uv run --extra cpu python -m coverage erase
PYTHONPATH=../../tests/support/covhook \
    COVERAGE_PROCESS_START=pyproject.toml \
    uv run --extra cpu python -m pytest -m "not slow" -q
uv run --extra cpu python -m coverage combine
uv run --extra cpu python -m coverage report -m
