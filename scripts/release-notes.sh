#!/usr/bin/env bash
# Prints what CHANGELOG.md says of a version; fails if it says nothing.
#   scripts/release-notes.sh 0.10.0
set -euo pipefail
cd "$(dirname "$0")/.."
notes="$(awk -v v="$1" '
  /^## / { on = ($2 == v); next }
  on { print }
' CHANGELOG.md | sed -e '/./,$!d')"
grep -q '^- ' <<< "$notes" || { echo "✗ in CHANGELOG.md non c'è la versione $1" >&2; exit 1; }
printf '%s\n' "$notes"
