#!/usr/bin/env bash
# Measures the comment density of the WHOLE versioned codebase (.rs/.py),
# uncompacted. Excludes by construction the gitignored and the frozen
# `.opencode/` payload; it does not count Python docstrings or /* */ blocks.
# Usage: `just comment-density`.
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"
declare -a names=("Rust src" "Rust tests" "Python flow" "Python mcp" "Python tests" "Other")
declare -a nf=(0 0 0 0 0 0) nl=(0 0 0 0 0 0) nc=(0 0 0 0 0 0)
while IFS= read -r -d '' f; do
    [[ "$f" == */.opencode/* ]] && continue
    case "$f" in
        crates/*/src/*) i=0 ;;
        crates/*/tests/*) i=1 ;;
        */flow/*) i=2 ;;
        */mcp/*) i=3 ;;
        tests/*|*/tests/*) i=4 ;;
        *) i=5 ;;
    esac
    nf[$i]=$(( ${nf[$i]} + 1 ))
    nl[$i]=$(( ${nl[$i]} + $(wc -l < "$f") ))
    if [[ "$f" == *.rs ]]; then
        nc[$i]=$(( ${nc[$i]} + $(awk '/(^|[[:space:]])\/\//{n++}END{print n+0}' "$f") ))
    else
        nc[$i]=$(( ${nc[$i]} + $(awk '/(^|[[:space:]])#/{n++}END{print n+0}' "$f") ))
    fi
done < <(git ls-files -z '*.rs' '*.py')
printf '%-12s %7s %9s %10s %9s\n' AREA FILES LINES COMMENTS DENSITY
for i in "${!names[@]}"; do
    [[ ${nf[$i]} -gt 0 ]] || continue
    d=$(awk -v c="${nc[$i]}" -v l="${nl[$i]}" 'BEGIN { if (l) printf "%.2f%%", 100*c/l; else printf "n/a" }')
    printf '%-12s %7d %9d %10d %9s\n' "${names[$i]}" "${nf[$i]}" "${nl[$i]}" "${nc[$i]}" "$d"
done
tf=0; tl=0; tc=0
for i in "${!names[@]}"; do tf=$((tf+${nf[$i]})); tl=$((tl+${nl[$i]})); tc=$((tc+${nc[$i]})); done
d=$(awk -v c="$tc" -v l="$tl" 'BEGIN { if (l) printf "%.2f%%", 100*c/l; else printf "n/a" }')
printf '%-12s %7d %9d %10d %9s\n' GLOBAL "$tf" "$tl" "$tc" "$d"
awk -v c="${nc[0]}" -v l="${nl[0]}" 'BEGIN { if (l && 100*c/l > 15) printf "WATCH: Rust src >15%% (%.2f%%) — do not compact\n", 100*c/l }'
printf 'Note: does not count Python docstrings or /* */ blocks; variable count with ///, //! and #[…].\n'
