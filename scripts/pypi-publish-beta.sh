#!/usr/bin/env bash
# Publishes the beta to PyPI (NOT a gate, never in ci/quality). ONLY with
# explicit authorization from the author. IRREVERSIBLE: PyPI does not reuse filenames.
# The token comes from `.env` (gitignored), never from argv (`--token` shows in ps).
# Usage: `just pypi-publish-beta [version]` (the version travels via argv: $1).
set -euo pipefail; set +x
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
crate_dir="${repo_root}/crates/tepochcalli"
: "${1:?FALLO: falta la versión (argumento 1)}"
version="$1"
cargo_version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "${crate_dir}/Cargo.toml" | head -1)"
[[ "$version" == "$cargo_version" ]] || { echo "FALLO: ${version} != Cargo.toml ${cargo_version}" >&2; exit 1; }
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-(alpha|beta|rc)\.[0-9]+$ ]] \
    || { echo "FALLO: ${version} no es prerelease" >&2; exit 1; }
grep -qF "## [${version}]" CHANGELOG.md || { echo "FALLO: CHANGELOG sin ## [${version}]" >&2; exit 1; }
git diff --quiet && git diff --cached --quiet \
    || { echo "FALLO: cambios rastreados/staged en el árbol" >&2; exit 1; }
test -f .env || { echo "FALLO: falta .env con UV_PUBLISH_TOKEN" >&2; exit 1; }
set -a; source .env; set +a
: "${UV_PUBLISH_TOKEN:?FALLO: token vacío en .env}"
[[ "$UV_PUBLISH_TOKEN" != *PEGAR_AQUI* ]] || { echo "FALLO: token placeholder en .env" >&2; exit 1; }
for tool in uv curl jq; do command -v "$tool" >/dev/null || { echo "FALLO: falta ${tool}" >&2; exit 1; }; done
shopt -s nullglob; pep440="${version/-beta./b}"
wheels=( "${crate_dir}"/dist/*"tepochcalli-${pep440}"*.whl ); shopt -u nullglob
[[ ${#wheels[@]} -gt 0 ]] || { echo "FALLO: sin ruedas ${pep440} en dist/" >&2; exit 1; }
uv publish --dry-run --no-attestations "${wheels[@]}"
echo "IRREVERSIBLE: PyPI no reutiliza filenames; ${pep440} no se puede deshacer."
printf 'Escribe exactamente %s para publicar: ' "$version" >&2
read -r answer || { echo "ABORTADO: sin entrada (exit 2)" >&2; exit 2; }
[[ "$answer" == "$version" ]] || { echo "ABORTADO: confirmación distinta (exit 2)" >&2; exit 2; }
UV_PUBLISH_TOKEN="${UV_PUBLISH_TOKEN}" uv publish --no-attestations "${wheels[@]}"
# info.version only reports: prefer the stable one; the success criterion is .urls.
probe() {
    local latest urls
    latest="$(curl -fsS https://pypi.org/pypi/tepochcalli/json | jq -r '.info.version' 2>/dev/null || true)"
    echo "última versión publicada: ${latest:-desconocida}" >&2
    urls="$(curl -fsS -H 'Cache-Control: no-cache' \
        "https://pypi.org/pypi/tepochcalli/${pep440}/json?cb=$(date +%s)" \
        | jq -r '.urls | length' 2>/dev/null || true)"
    echo "${urls:-0}"
}
found=0
for attempt in {1..6}; do
    n="$(probe)"
    if [[ "$n" =~ ^[0-9]+$ ]] && (( n > 0 )); then found="$n"; break; fi
    echo "intento ${attempt}/6: sin rastro de ${pep440}; 15 s" >&2; sleep 15
done
if (( found == 0 )); then
    for attempt in {1..4}; do
        n="$(probe)"
        if [[ "$n" =~ ^[0-9]+$ ]] && (( n > 0 )); then found="$n"; break; fi
        echo "intento ${attempt}/4 (2ª fase): sin rastro; 30 s" >&2; sleep 30
    done
fi
status=0
if (( found > 0 )); then
    echo "CONFIRMADO: ${pep440} con ${found} fichero(s)"
    echo "URL: https://pypi.org/project/tepochcalli/${pep440}/"
else
    echo "NO CONFIRMADO tras ~3,5 min: no hay SLA; la CDN puede tardar ~15 min." >&2
    printf 'Reintento: curl -fsS -H "Cache-Control: no-cache" https://pypi.org/pypi/tepochcalli/%s/json | jq ".urls | length"\n' "$pep440" >&2
    status=1
fi
printf 'RECORDATORIO: uvx cachea; usa uvx --refresh tepochcalli@%s\n  o: uvx --refresh --from '\''tepochcalli==%s'\'' tepochcalli --version\n' "$pep440" "$pep440" >&2
exit "${status}"
