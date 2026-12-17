#!/usr/bin/env bash
# Suite converter: markitdown en proceso — las 3 tools del conversor + su
# contract e2e. Corre SOLO estos tests e INFORMA su tiempo (límite de
# desarrollo 600 s, sin gate que falle).
# Uso: `just test-converter`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/integration/test_mcp_convert_base64.py \
    ../../tests/integration/test_mcp_convert_document.py \
    ../../tests/integration/test_mcp_list_formats.py \
    ../../tests/e2e/test_mcp_conversor_contract.py || status=$?
echo "test-converter: $(( $(date +%s) - start ))s (límite de desarrollo 600s)"
exit "${status}"
