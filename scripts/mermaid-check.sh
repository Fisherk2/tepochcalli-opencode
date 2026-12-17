#!/usr/bin/env bash
# Chequeo estático de bloques Mermaid, sin CLI ni dependencias nuevas:
# cercas balanceadas y etiquetas de flowchart con paréntesis/<br/> sin comillas.
set -euo pipefail

if (( $# == 0 )); then
    # Sin argumentos: el conjunto por defecto del repo (docs/*.md, specs/*.md
    # y los tres .md de la raíz), anclado en la raíz del repo.
    repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
    cd "${repo_root}"
    shopt -s nullglob
    set -- docs/*.md specs/*.md AGENTS.md SPEC.md README.md
fi

status=0
for file in "$@"; do
    if [[ ! -f "${file}" ]]; then
        echo "FALLO: no existe ${file}" >&2
        status=1
        continue
    fi
    if ! awk -v file="${file}" '
        function check_label(line,    clean) {
            if (line ~ /^[[:space:]]*%%/) return
            clean = line
            gsub(/"[^"]*"/, "", clean)
            # Las formas [(", ")] y ([, ]) son formas del nodo, no texto.
            gsub(/\[\(/, "[", clean); gsub(/\)\]/, "]", clean)
            gsub(/\(\[/, "[", clean); gsub(/\]\)/, "]", clean)
            if (clean ~ /\[[^]]*[()][^]]*\]/ ||
                clean ~ /\{[^}]*[()][^}]*\}/ ||
                clean ~ /\|[^|]*[()][^|]*\|/ ||
                clean ~ /\([^)]*[()][^)]*\)/) {
                printf "FALLO: %s:%d etiqueta sin comillas con paréntesis/<br/>: %s\n", file, FNR, line > "/dev/stderr"
                bad = 1
            }
        }
        BEGIN { open = 0; mermaid = 0; flow = 0; bad = 0 }
        /^[[:space:]]*```/ {
            if (!open) {
                open = 1
                mermaid = ($0 ~ /^[[:space:]]*```mermaid([[:space:]]|$)/)
                start = FNR
                flow = 0
            } else {
                open = 0
                mermaid = 0
                flow = 0
            }
            next
        }
        open && mermaid && /^[[:space:]]*(flowchart|graph)([[:space:]]|$)/ { flow = 1; next }
        open && mermaid && flow { check_label($0) }
        END {
            if (open) {
                printf "FALLO: %s:%d bloque mermaid sin cerrar\n", file, start > "/dev/stderr"
                bad = 1
            }
            exit bad
        }
    ' "${file}"; then
        status=1
    fi
done

if (( status != 0 )); then
    echo "mermaid-check: errores de sintaxis estática" >&2
    exit 1
fi
echo "mermaid-check: bloques y etiquetas OK"
