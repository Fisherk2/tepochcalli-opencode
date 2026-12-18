#!/usr/bin/env bash
# Syncs the labels the CI flow needs in the repo.
# Usage: `just labels-sync`. Idempotent (`gh label create --force`): re-running
# is safe. It mutates the REMOTE, so it never runs in a gate — only on demand.
set -euo pipefail

readonly REPO="Fisherk2/tepochcalli-opencode"

log() { printf '[labels] %s\n' "$*"; }
die() { printf '[labels] ERROR: %s\n' "$*" >&2; exit 1; }

command -v gh >/dev/null 2>&1 || die "gh (GitHub CLI) is not installed"
gh auth status >/dev/null 2>&1 || die "gh is not authenticated (run: gh auth login)"

# name|color|description (color without '#').
readonly LABELS=(
  "hotfix|d73a4a|Urgent fix for production"
  "release|0e8a16|Release preparation and publishing"
  "ci|c2e0c6|Continuous integration and workflows"
  "dependencies|0366d6|Dependency updates"
)

for entry in "${LABELS[@]}"; do
  IFS='|' read -r name color description <<< "${entry}"
  gh label create "${name}" \
    --repo "${REPO}" \
    --color "${color}" \
    --description "${description}" \
    --force
  log "label '${name}' synced"
done

log "done: ${#LABELS[@]} labels in ${REPO}"
