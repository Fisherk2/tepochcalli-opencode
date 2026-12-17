#!/usr/bin/env bash
# Verifica la rueda construida por `rust-wheel`: nombre con la versión de
# Cargo.toml, techo de 20 MiB, binario presente y payload embebido idéntico a
# `git ls-files -- obsidian-workspace` (ni extra ni ausente).
# Uso: `just rust-wheel-verify`.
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
# Techo de 20 MiB: beta.10 midió 6,6 MB y beta.11 (con la skill LaTeX) mide
# 13,3 MiB de rueda. Un salto por encima del techo significa que el staging
# se fue sin exclusiones y arrastra venv/models/cachés (~4,4 GB en disco).
# NUNCA publicar con esa rueda.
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
# El payload va en `.data/data/obsidian-workspace/`: sin AGENTS.md no hay
# prefijo del que partir y el wizard no tendría nada que fusionar en F3.
prefix="$(printf '%s\n' "${names}" \
    | grep -E '\.data/data/obsidian-workspace/AGENTS\.md$' | head -1 \
    | sed 's#/AGENTS\.md$##')"
test -n "${prefix}" || { echo "FALLO: la rueda no trae el payload embebido" >&2; exit 1; }
for required in AGENTS.md opencode.json .tepochcalli/uv.lock \
                .tepochcalli/flow/ .tepochcalli/mcp/; do
    printf '%s\n' "${names}" | grep -qF "${prefix}/${required}" \
        || { echo "FALLO: falta ${required} en el payload de la rueda" >&2; exit 1; }
done
# Ningún artefacto de runtime ni ajustes de Obsidian pueden viajar: el
# merge de F3 nunca debe pisar `.obsidian/` del usuario ni arrastrar venv.
for forbidden in .obsidian/ .tepochcalli/venv/ .tepochcalli/db/ \
                 .tepochcalli/models/ .tepochcalli/bin/ \
                 .tepochcalli/tepochcalli.toml; do
    # El config es un fichero exacto: `-Fx` evita que `.toml.example` case
    # como substring del nombre en la lista de la rueda.
    if [ "${forbidden}" = ".tepochcalli/tepochcalli.toml" ]; then
        if printf '%s\n' "${names}" | grep -qFx "${prefix}/${forbidden}"; then
            echo "FALLO: ${forbidden} no debe estar en el payload de la rueda" >&2; exit 1
        fi
    elif printf '%s\n' "${names}" | grep -qF "${prefix}/${forbidden}"; then
        echo "FALLO: ${forbidden} no debe estar en el payload de la rueda" >&2; exit 1
    fi
done
# Igualdad de conjuntos contra `git ls-files`: ni un fichero no rastreado
# (p.ej. `*.egg-info`, cachés) ni un tracked que el staging haya perdido.
tmp="$(mktemp -d)"
trap 'rm -rf "${tmp}"' EXIT
printf '%s\n' "${names}" \
    | sed -n "s#^${prefix}/##p" \
    | grep -v '/$' \
    | LC_ALL=C sort -u > "${tmp}/wheel.txt"
# Verificación bidireccional también sobre el staging: ni un fichero copiado
# sin tracking ni un tracked descartado por `tar`. Se reutiliza tracked.txt;
# los dos `comm` de abajo hacen la comparación en ambos sentidos.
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
