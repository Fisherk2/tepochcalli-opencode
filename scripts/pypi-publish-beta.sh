#!/usr/bin/env bash
# Publishes the beta to PyPI (NOT a gate, never in ci/quality). ONLY with
# explicit authorization from the author. IRREVERSIBLE: PyPI does not reuse filenames.
# The token comes from `.env` (gitignored), never from argv (`--token` shows in ps).
# Usage: `just pypi-publish-beta [version]` (the version travels via argv: $1).
set -euo pipefail; set +x
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
crate_dir="${repo_root}/crates/tepochcalli"
: "${1:?FAIL: missing version (argument 1)}"
version="$1"
cargo_version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "${crate_dir}/Cargo.toml" | head -1)"
[[ "$version" == "$cargo_version" ]] || { echo "FAIL: ${version} != Cargo.toml ${cargo_version}" >&2; exit 1; }
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-(alpha|beta|rc)\.[0-9]+$ ]] \
    || { echo "FAIL: ${version} is not a prerelease" >&2; exit 1; }
grep -qF "## [${version}]" CHANGELOG.md || { echo "FAIL: CHANGELOG missing ## [${version}]" >&2; exit 1; }
git diff --quiet && git diff --cached --quiet \
    || { echo "FAIL: tracked/staged changes in the tree" >&2; exit 1; }
test -f .env || { echo "FAIL: missing .env with UV_PUBLISH_TOKEN" >&2; exit 1; }
set -a; source .env; set +a
: "${UV_PUBLISH_TOKEN:?FAIL: empty token in .env}"
[[ "$UV_PUBLISH_TOKEN" != *PEGAR_AQUI* ]] || { echo "FAIL: placeholder token in .env" >&2; exit 1; }
for tool in uv curl jq; do command -v "$tool" >/dev/null || { echo "FAIL: missing ${tool}" >&2; exit 1; }; done
shopt -s nullglob; pep440="${version/-beta./b}"
wheels=( "${crate_dir}"/dist/*"tepochcalli-${pep440}"*.whl ); shopt -u nullglob
[[ ${#wheels[@]} -gt 0 ]] || { echo "FAIL: no wheels ${pep440} in dist/" >&2; exit 1; }
uv publish --dry-run --no-attestations "${wheels[@]}"
echo "IRREVERSIBLE: PyPI does not reuse filenames; ${pep440} cannot be undone."
printf 'Type exactly %s to publish: ' "$version" >&2
read -r answer || { echo "ABORTED: no input (exit 2)" >&2; exit 2; }
[[ "$answer" == "$version" ]] || { echo "ABORTED: different confirmation (exit 2)" >&2; exit 2; }
UV_PUBLISH_TOKEN="${UV_PUBLISH_TOKEN}" uv publish --no-attestations "${wheels[@]}"
# info.version only reports: prefer the stable one; the success criterion is .urls.
probe() {
    local latest urls
    latest="$(curl -fsS https://pypi.org/pypi/tepochcalli/json | jq -r '.info.version' 2>/dev/null || true)"
    echo "latest published version: ${latest:-unknown}" >&2
    urls="$(curl -fsS -H 'Cache-Control: no-cache' \
        "https://pypi.org/pypi/tepochcalli/${pep440}/json?cb=$(date +%s)" \
        | jq -r '.urls | length' 2>/dev/null || true)"
    echo "${urls:-0}"
}
found=0
for attempt in {1..6}; do
    n="$(probe)"
    if [[ "$n" =~ ^[0-9]+$ ]] && (( n > 0 )); then found="$n"; break; fi
    echo "attempt ${attempt}/6: no sign of ${pep440}; 15 s" >&2; sleep 15
done
if (( found == 0 )); then
    for attempt in {1..4}; do
        n="$(probe)"
        if [[ "$n" =~ ^[0-9]+$ ]] && (( n > 0 )); then found="$n"; break; fi
        echo "attempt ${attempt}/4 (phase 2): no sign; 30 s" >&2; sleep 30
    done
fi
status=0
if (( found > 0 )); then
    echo "CONFIRMED: ${pep440} with ${found} file(s)"
    echo "URL: https://pypi.org/project/tepochcalli/${pep440}/"
else
    echo "NOT CONFIRMED after ~3.5 min: there is no SLA; the CDN may take ~15 min." >&2
    printf 'Retry: curl -fsS -H "Cache-Control: no-cache" https://pypi.org/pypi/tepochcalli/%s/json | jq ".urls | length"\n' "$pep440" >&2
    status=1
fi
printf 'REMINDER: uvx caches; use uvx --refresh tepochcalli@%s\n  or: uvx --refresh --from '\''tepochcalli==%s'\'' tepochcalli --version\n' "$pep440" "$pep440" >&2
exit "${status}"
