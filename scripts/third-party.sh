#!/usr/bin/env bash
# Genera THIRD-PARTY.md desde el grafo del binario (licencias del Cargo.lock).
# Se regenera al subir de versión; el fichero va commiteado.
# Uso: `just third-party [target_dir]`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${1:-/tmp/opencode/cargo-target}"
rows="$(cd "${repo_root}/crates/tepochcalli" && CARGO_TARGET_DIR="${target_dir}" cargo tree -e normal --format '{p}|{l}' --prefix none | sort -u)"
{
    echo '# Third-party licenses — wizard `tepochcalli`'
    echo
    echo 'El binario distribuido enlaza estáticamente las crates listadas abajo (generado'
    echo 'con `just third-party` desde el grafo de `Cargo.lock`). Todas son permisivas'
    echo '(MIT/Apache-2.0/BSD/ISC/Zlib/Unicode/MPL) y los textos completos de sus'
    echo 'licencias viajan con cada crate en crates.io; el `LICENSE` de la raíz es MIT.'
    echo
    echo "${rows}"
} > "${repo_root}/THIRD-PARTY.md"
