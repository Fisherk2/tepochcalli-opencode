#!/usr/bin/env bash
# mcp-tools suite: the 8 tools/handlers integration suites. Runs ONLY
# these tests and REPORTS their time (600 s development limit, no failing
# gate: the exit code propagates even if the suite goes red).
# Usage: `just test-mcp-tools`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/integration/test_mcp_add_source.py \
    ../../tests/integration/test_mcp_budget_adversarial.py \
    ../../tests/integration/test_mcp_rag_status.py \
    ../../tests/integration/test_mcp_refresh.py \
    ../../tests/integration/test_mcp_refresh_progress.py \
    ../../tests/integration/test_mcp_search.py \
    ../../tests/integration/test_mcp_server.py \
    ../../tests/integration/test_mcp_token_budget.py || status=$?
echo "test-mcp-tools: $(( $(date +%s) - start ))s (límite de desarrollo 600s)"
exit "${status}"
