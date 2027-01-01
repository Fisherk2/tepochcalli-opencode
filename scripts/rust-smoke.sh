#!/usr/bin/env bash
# Local smoke of the installer in an ephemeral vault (path 5: `--skip-model`, without
# downloading models; the network is only used for `uv` and `uv sync`).
# Usage: `just rust-smoke [target_dir]`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
just --quiet logs-prune
trap 'just --quiet logs-prune; [[ -z "${work:-}" ]] || rm -rf -- "${work}"' EXIT
target_dir="${1:-/tmp/opencode/cargo-target}"
export CARGO_TARGET_DIR="${target_dir}"
work="$(mktemp -d)"
payload="${work}/payload/.tepochcalli"
vault="${work}/vault"
mkdir -p "${payload}"
cp obsidian-workspace/.tepochcalli/pyproject.toml \
    obsidian-workspace/.tepochcalli/uv.lock \
    "${payload}/"
cp -r obsidian-workspace/.tepochcalli/flow \
    obsidian-workspace/.tepochcalli/mcp \
    "${payload}/"
cargo run --locked --manifest-path crates/tepochcalli/Cargo.toml -- install \
    --non-interactive --skip-model \
    --vault "${vault}" \
    --payload "${work}/payload"
test -f "${vault}/00-resources/ejemplo.md"
test -f "${vault}/00-resources/ejemplo.pdf"
grep -q '"tepochcalli-rag"' "${vault}/opencode.json"
echo "wizard-smoke OK: path-5 installed and verified (ephemeral vault already removed)"
