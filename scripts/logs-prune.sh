#!/usr/bin/env bash
# Poda best-effort de logs del state dir del wizard (GNU/Linux, bash 4+):
# conserva los 100 ficheros `.log` regulares de primer nivel más recientes por
# mtime y borra el resto con `rm -f`. Sin directorio, no-op; si no se puede
# listar, aviso en stderr y exit 0 igualmente: la poda nunca rompe una receta.
# Uso: `just logs-prune`.
set -uo pipefail
if [[ -n "${XDG_STATE_HOME:-}" ]]; then
    state_dir="${XDG_STATE_HOME}/tepochcalli"
elif [[ -n "${HOME:-}" ]]; then
    state_dir="${HOME}/.local/state/tepochcalli"
else
    state_dir="${TMPDIR:-/tmp}/tepochcalli-$$"
fi
[[ -d "${state_dir}" ]] || exit 0
listing="$(mktemp)" || exit 0
trap 'rm -f -- "${listing}"' EXIT
if ! find "${state_dir}" -maxdepth 1 -type f -name '*.log' \
    -printf '%T@\t%p\0' > "${listing}" 2>/dev/null; then
    echo "tepochcalli logs: no se pudo listar ${state_dir}" >&2
    exit 0
fi
keep=100
mapfile -d '' -t entries < "${listing}"
total="${#entries[@]}"
(( total > keep )) || exit 0
mapfile -d '' -t sorted < <(printf '%s\0' "${entries[@]}" | LC_ALL=C sort -z -rn)
pruned=0
for (( i = keep; i < total; i++ )); do
    path="${sorted[i]#*$'\t'}"
    if rm -f -- "${path}"; then
        pruned=$(( pruned + 1 ))
    else
        echo "tepochcalli logs: no se pudo borrar ${path}" >&2
    fi
done
if (( pruned > 0 )); then
    printf 'tepochcalli logs: %d podados, %d conservados en %s\n' "${pruned}" "${keep}" "${state_dir}"
fi
exit 0
