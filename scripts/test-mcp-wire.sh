#!/usr/bin/env bash
# Suite mcp-wire: los 4 e2e que ejercen el contrato por stdio (contract,
# journey, transversal, matriz de formatos). Corre SOLO estos tests e INFORMA
# su tiempo (límite de desarrollo 600 s, sin gate que falle).
# Uso: `just test-mcp-wire`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/e2e/test_mcp_contract.py \
    ../../tests/e2e/test_mcp_journey.py \
    ../../tests/e2e/test_mcp_transversal.py \
    ../../tests/e2e/test_format_matrix.py || status=$?
echo "test-mcp-wire: $(( $(date +%s) - start ))s (límite de desarrollo 600s)"
exit "${status}"
