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
echo "wheel: ${wheel} (version ${version})"
case "$(basename "${wheel}")" in
    *"tepochcalli-${core}"*) ;;
    *) echo "FAIL: the wheel name does not carry version ${core}" >&2; exit 1 ;;
esac
# 20 MiB ceiling: beta.10 measured 6,6 MB and beta.11 (with the LaTeX skill) measures
# 13,3 MiB of wheel. A jump above the ceiling means staging
# went without exclusions and drags in venv/models/caches (~4,4 GB on disk).
# NEVER publish with such a wheel.
max_wheel_bytes=20971520
wheel_bytes="$(stat -c %s "${wheel}")"
if [ "${wheel_bytes}" -gt "${max_wheel_bytes}" ]; then
    echo "FAIL: wheel of ${wheel_bytes} bytes exceeds the ${max_wheel_bytes}-byte ceiling (staging without exclusions?)" >&2
    exit 1
fi
echo "size OK: ${wheel_bytes} bytes (ceiling ${max_wheel_bytes} bytes)"
python3 -m zipfile -l "${wheel}"
names="$(python3 -m zipfile -l "${wheel}" | awk '{ print $1 }')"
if printf '%s\n' "${names}" | grep -qE '(\.data/scripts|\.scripts)/tepochcalli$'; then
    echo "content OK: binary present in the wheel"
else
    echo "FAIL: the wheel does not contain the tepochcalli binary" >&2; exit 1
fi
# The payload goes in `.data/data/obsidian-workspace/`: without AGENTS.md there is no
# prefix to start from and the wizard would have nothing to merge in F3.
prefix="$(printf '%s\n' "${names}" \
    | grep -E '\.data/data/obsidian-workspace/AGENTS\.md$' | head -1 \
    | sed 's#/AGENTS\.md$##')"
test -n "${prefix}" || { echo "FAIL: the wheel does not carry the embedded payload" >&2; exit 1; }
for required in AGENTS.md opencode.json .tepochcalli/uv.lock \
                .tepochcalli/flow/ .tepochcalli/mcp/; do
    printf '%s\n' "${names}" | grep -qF "${prefix}/${required}" \
        || { echo "FAIL: missing ${required} in the wheel payload" >&2; exit 1; }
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
            echo "FAIL: ${forbidden} must not be in the wheel payload" >&2; exit 1
        fi
    elif printf '%s\n' "${names}" | grep -qF "${prefix}/${forbidden}"; then
        echo "FAIL: ${forbidden} must not be in the wheel payload" >&2; exit 1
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
    echo "FAIL: extra files in the wheel payload (untracked):" >&2
    echo "${extra}" >&2
    exit 1
fi
missing="$(LC_ALL=C comm -13 "${tmp}/wheel.txt" "${tmp}/tracked.txt")"
if [ -n "${missing}" ]; then
    echo "FAIL: tracked files missing from the wheel payload:" >&2
    echo "${missing}" >&2
    exit 1
fi
echo "content OK: payload embedded in ${prefix} ($(wc -l < "${tmp}/tracked.txt") files, equal to git ls-files)"
out="$(uvx --from "${wheel}" tepochcalli --version)"
test "${out}" = "tepochcalli ${version}" \
    || { echo "FAIL: '${out}' != 'tepochcalli ${version}'" >&2; exit 1; }
echo "uvx OK: ${out}"
