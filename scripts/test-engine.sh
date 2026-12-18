#!/usr/bin/env bash
# Engine suite: the RAG engine (walk, indexing, Δ, reading, verify and
# relevance). Runs ONLY these tests and REPORTS their time (600 s
# development limit, no failing gate).
# Usage: `just test-engine`.
set -uo pipefail
export UV_PROJECT_ENVIRONMENT="${UV_PROJECT_ENVIRONMENT:-venv}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
just --quiet logs-prune
trap 'just --quiet logs-prune' EXIT
start="$(date +%s)"
status=0
cd "${repo_root}/obsidian-workspace/.tepochcalli" && uv run --extra cpu python -m pytest -c pyproject.toml \
    ../../tests/integration/test_app_wiring.py \
    ../../tests/integration/test_change_detection.py \
    ../../tests/integration/test_delta.py \
    ../../tests/integration/test_documents.py \
    ../../tests/integration/test_model_snapshot.py \
    ../../tests/integration/test_multi_root_e2e.py \
    ../../tests/integration/test_pdf.py \
    ../../tests/integration/test_pipeline_integration.py \
    ../../tests/integration/test_read_port.py \
    ../../tests/integration/test_search_relevance.py \
    ../../tests/integration/test_verify_spot_check.py || status=$?
echo "test-engine: $(( $(date +%s) - start ))s (límite de desarrollo 600s)"
exit "${status}"
