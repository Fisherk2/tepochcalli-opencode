#!/usr/bin/env bash
# Construye la rueda PyPI del wizard (maturin, `bindings = "bin"`). NO publica.
# El payload se stagea en `wheel-data/data/` (exclusiones idénticas a las de
# `release.yml`): maturin lo coloca en `<rueda>.data/data/` y `uvx` lo deja en
# `<venv>/obsidian-workspace/`, de donde lo lee el wizard por defecto.
# Uso: `just rust-wheel [target_dir]`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
crate_dir="${repo_root}/crates/tepochcalli"
target_dir="${1:-/tmp/opencode/cargo-target}"
stage="${crate_dir}/wheel-data/data/obsidian-workspace"
rm -rf "${crate_dir}/wheel-data"
mkdir -p "${stage}"
# Git-aware: SOLO ficheros rastreados entran, aunque estén en disco los
# ~4,4 GB de runtime/cachés gitignored. Las exclusiones siguen como
# cinturón y tirantes (un tracked bajo `.obsidian/` tampoco debe viajar).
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
# shortcut: maturin parchea ese ELF in-place (hardlink dentro del target) y
# una 2ª corrida no sabe reparar una rueda ya parcheada; borrar sus dos
# copias staged hace la receta idempotente (maturin 1.16). Quitar al subir
# de versión si el fallo «Cannot repair wheel» ya no aparece.
rm -f "${target_dir}/maturin/tepochcalli" "${target_dir}"/release/build/tepochcalli/*/out/tepochcalli
CARGO_TARGET_DIR="${target_dir}" uvx --from 'maturin[patchelf]==1.16.0' maturin build --release --out dist
