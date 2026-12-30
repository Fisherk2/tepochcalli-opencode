#!/usr/bin/env bash
# mcp-wire suite: the 5 e2e that exercise the contract over stdio (contract,
# device cause wire, journey, transversal, format matrix). Runs ONLY these and REPORTS
# their time (600 s development limit, no failing gate).
# Usage: `just test-mcp-wire`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/e2e/test_mcp_contract.py \
    ../../tests/e2e/test_mcp_device_cause_wire.py \
    ../../tests/e2e/test_mcp_journey.py \
    ../../tests/e2e/test_mcp_transversal.py \
    ../../tests/e2e/test_format_matrix.py || status=$?
echo "test-mcp-wire: $(( $(date +%s) - start ))s (600s development limit)"
exit "${status}"
