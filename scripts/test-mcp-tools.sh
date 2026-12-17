#!/usr/bin/env bash
# Suite mcp-tools: las 8 suites de integración de tools/handlers. Corre SOLO
# estos tests e INFORMA su tiempo (límite de desarrollo 600 s, sin gate que
# falle: el exit code se propaga aunque la suite salga en rojo).
# Uso: `just test-mcp-tools`.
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
