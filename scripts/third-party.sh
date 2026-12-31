#!/usr/bin/env bash
# Generates THIRD-PARTY.md from the binary graph (licenses in Cargo.lock).
# Regenerated on version bump; the file is committed.
# Usage: `just third-party [target_dir]`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${1:-/tmp/opencode/cargo-target}"
# The local crate path is rewritten to a repo-relative form so the committed
# file never leaks the build host's absolute path.
rows="$(cd "${repo_root}/crates/tepochcalli" && CARGO_TARGET_DIR="${target_dir}" cargo tree -e normal --format '{p}|{l}' --prefix none | sort -u \
    | sed -E 's#^(tepochcalli v[^ ]+) \([^)]*\)#\1 (crates/tepochcalli)#')"
{
    echo '# Third-party licenses — wizard `tepochcalli`'
    echo
    echo 'The distributed binary statically links the crates listed below (generated'
    echo 'with `just third-party` from the `Cargo.lock` graph). All are permissive'
    echo '(MIT/Apache-2.0/BSD/ISC/Zlib/Unicode/MPL) and the full texts of their'
    echo 'licenses ship with each crate on crates.io; the root `LICENSE` is MIT.'
    echo
    echo "${rows}"
} > "${repo_root}/THIRD-PARTY.md"
