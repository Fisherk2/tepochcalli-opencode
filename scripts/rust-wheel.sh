#!/usr/bin/env bash
# Builds the wizard's PyPI wheel (maturin, `bindings = "bin"`). Does NOT publish.
# The payload is staged in `wheel-data/data/` (exclusions identical to those in
# `release.yml`): maturin places it in `<wheel>.data/data/` and `uvx` leaves it in
# `<venv>/obsidian-workspace/`, where the wizard reads it by default.
# Usage: `just rust-wheel [target_dir]`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
crate_dir="${repo_root}/crates/tepochcalli"
target_dir="${1:-/tmp/opencode/cargo-target}"
stage="${crate_dir}/wheel-data/data/obsidian-workspace"
rm -rf "${crate_dir}/wheel-data"
mkdir -p "${stage}"
# Git-aware: ONLY tracked files enter, even though the ~4,4 GB of
# gitignored runtime/caches are on disk. The exclusions remain as
# belt and braces (a tracked file under `.obsidian/` must not travel either).
git ls-files -z -- obsidian-workspace \
  | tar \
    --exclude='obsidian-workspace/.obsidian' \
    --exclude='obsidian-workspace/.tepochcalli/venv' \
    --exclude='obsidian-workspace/.tepochcalli/db' \
    --exclude='obsidian-workspace/.tepochcalli/models' \
    --exclude='obsidian-workspace/.tepochcalli/bin' \
    --exclude='obsidian-workspace/.tepochcalli/tepochcalli.toml' \
    --exclude='obsidian-workspace/.tepochcalli/.venv' \
    --exclude='obsidian-workspace/.tepochcalli/.uv-stage' \
    --exclude='obsidian-workspace/.tepochcalli/.payload-stage' \
    --exclude='obsidian-workspace/.tepochcalli/.install-intent' \
    --exclude='obsidian-workspace/.tepochcalli/.coverage' \
    --exclude='obsidian-workspace/.tepochcalli/.mypy_cache' \
    --exclude='obsidian-workspace/.tepochcalli/.pytest_cache' \
    --exclude='obsidian-workspace/.tepochcalli/.ruff_cache' \
    --exclude='__pycache__' \
    --exclude='*.pyc' \
    --exclude='target' \
    --transform='s,^obsidian-workspace/,,' \
    --null --files-from=- -cf - \
  | tar -C "${stage}" -xf -
cd "${crate_dir}"
# shortcut: maturin patches that ELF in place (hardlink inside the target) and
# a 2nd run cannot repair an already-patched wheel; deleting its two
# staged copies makes the recipe idempotent (maturin 1.16). Remove when bumping
# the version if the "Cannot repair wheel" failure no longer appears.
rm -f "${target_dir}/maturin/tepochcalli" "${target_dir}"/release/build/tepochcalli/*/out/tepochcalli
CARGO_TARGET_DIR="${target_dir}" uvx --from 'maturin[patchelf]==1.16.0' maturin build --release --out dist
