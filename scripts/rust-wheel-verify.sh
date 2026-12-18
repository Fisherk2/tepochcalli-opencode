#!/usr/bin/env bash
# Verifies the wheel built by `rust-wheel`: name with the Cargo.toml
# version, 20 MiB ceiling, binary present and embedded payload identical to
# `git ls-files -- obsidian-workspace` (nothing extra, nothing missing).
# Usage: `just rust-wheel-verify`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
crate_dir="${repo_root}/crates/tepochcalli"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "${crate_dir}/Cargo.toml" | head -1)"
core="${version%%-*}"
wheel="$(ls -t "${crate_dir}"/dist/*.whl | head -1)"
echo "rueda: ${wheel} (versión ${version})"
case "$(basename "${wheel}")" in
    *"tepochcalli-${core}"*) ;;
    *) echo "FALLO: el nombre de la rueda no lleva la versión ${core}" >&2; exit 1 ;;
esac
# 20 MiB ceiling: beta.10 measured 6,6 MB and beta.11 (with the LaTeX skill) measures
# 13,3 MiB of wheel. A jump above the ceiling means staging
# went without exclusions and drags in venv/models/caches (~4,4 GB on disk).
# NEVER publish with such a wheel.
max_wheel_bytes=20971520
wheel_bytes="$(stat -c %s "${wheel}")"
if [ "${wheel_bytes}" -gt "${max_wheel_bytes}" ]; then
    echo "FALLO: rueda de ${wheel_bytes} bytes supera el techo de ${max_wheel_bytes} bytes (¿staging sin exclusiones?)" >&2
    exit 1
fi
echo "tamaño OK: ${wheel_bytes} bytes (techo ${max_wheel_bytes} bytes)"
python3 -m zipfile -l "${wheel}"
names="$(python3 -m zipfile -l "${wheel}" | awk '{ print $1 }')"
if printf '%s\n' "${names}" | grep -qE '(\.data/scripts|\.scripts)/tepochcalli$'; then
    echo "contenido OK: binario presente en la rueda"
else
    echo "FALLO: la rueda no contiene el binario tepochcalli" >&2; exit 1
fi
# The payload goes in `.data/data/obsidian-workspace/`: without AGENTS.md there is no
# prefix to start from and the wizard would have nothing to merge in F3.
prefix="$(printf '%s\n' "${names}" \
    | grep -E '\.data/data/obsidian-workspace/AGENTS\.md$' | head -1 \
    | sed 's#/AGENTS\.md$##')"
test -n "${prefix}" || { echo "FALLO: la rueda no trae el payload embebido" >&2; exit 1; }
for required in AGENTS.md opencode.json .tepochcalli/uv.lock \
                .tepochcalli/flow/ .tepochcalli/mcp/; do
    printf '%s\n' "${names}" | grep -qF "${prefix}/${required}" \
        || { echo "FALLO: falta ${required} en el payload de la rueda" >&2; exit 1; }
done
# No runtime artifact or Obsidian settings may travel: the
# F3 merge must never overwrite the user's `.obsidian/` nor drag in the venv.
for forbidden in .obsidian/ .tepochcalli/venv/ .tepochcalli/db/ \
                 .tepochcalli/models/ .tepochcalli/bin/ \
                 .tepochcalli/tepochcalli.toml; do
    # The config is an exact file: `-Fx` prevents `.toml.example` from matching
    # as a substring of the name in the wheel listing.
    if [ "${forbidden}" = ".tepochcalli/tepochcalli.toml" ]; then
        if printf '%s\n' "${names}" | grep -qFx "${prefix}/${forbidden}"; then
            echo "FALLO: ${forbidden} no debe estar en el payload de la rueda" >&2; exit 1
        fi
    elif printf '%s\n' "${names}" | grep -qF "${prefix}/${forbidden}"; then
        echo "FALLO: ${forbidden} no debe estar en el payload de la rueda" >&2; exit 1
    fi
done
# Set equality against `git ls-files`: neither an untracked file
# (e.g. `*.egg-info`, caches) nor a tracked file lost by staging.
tmp="$(mktemp -d)"
trap 'rm -rf "${tmp}"' EXIT
printf '%s\n' "${names}" \
    | sed -n "s#^${prefix}/##p" \
    | grep -v '/$' \
    | LC_ALL=C sort -u > "${tmp}/wheel.txt"
# Bidirectional check over staging as well: neither a copied untracked
# file nor a tracked file discarded by `tar`. tracked.txt is reused;
# the two `comm` calls below compare in both directions.
find "${crate_dir}/wheel-data/data/obsidian-workspace" -type f -printf '%P\n' \
    >> "${tmp}/wheel.txt"
LC_ALL=C sort -u -o "${tmp}/wheel.txt" "${tmp}/wheel.txt"
git ls-files -- obsidian-workspace \
    | sed 's#^obsidian-workspace/##' \
    | LC_ALL=C sort -u > "${tmp}/tracked.txt"
extra="$(LC_ALL=C comm -23 "${tmp}/wheel.txt" "${tmp}/tracked.txt")"
if [ -n "${extra}" ]; then
    echo "FALLO: ficheros extra en el payload de la rueda (no rastreados):" >&2
    echo "${extra}" >&2
    exit 1
fi
missing="$(LC_ALL=C comm -13 "${tmp}/wheel.txt" "${tmp}/tracked.txt")"
if [ -n "${missing}" ]; then
    echo "FALLO: ficheros rastreados ausentes en el payload de la rueda:" >&2
    echo "${missing}" >&2
    exit 1
fi
echo "contenido OK: payload embebido en ${prefix} ($(wc -l < "${tmp}/tracked.txt") ficheros, igual a git ls-files)"
out="$(uvx --from "${wheel}" tepochcalli --version)"
test "${out}" = "tepochcalli ${version}" \
    || { echo "FALLO: '${out}' != 'tepochcalli ${version}'" >&2; exit 1; }
echo "uvx OK: ${out}"
