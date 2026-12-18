#!/usr/bin/env bash
# Best-effort pruning of wizard state-dir logs (GNU/Linux, bash 4+):
# keeps the 100 most recent top-level regular `.log` files by
# mtime and deletes the rest with `rm -f`. With no directory, no-op; if it cannot be
# listed, warning on stderr and exit 0 anyway: pruning never breaks a recipe.
# Usage: `just logs-prune`.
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
