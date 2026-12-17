#!/usr/bin/env bash
# Suite de aceptación: los tests que no pertenecen a ningún módulo (guarda
# del criterio 6 y verificador T14). Corre SOLO estos tests e INFORMA su
# tiempo (límite de desarrollo 600 s, sin gate que falle).
# Uso: `just test-acceptance`.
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
