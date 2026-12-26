#!/usr/bin/env bash
# Sets the app version everywhere it lives, then prints the commands to release it.
#   scripts/bump-version.sh 0.2.0
set -euo pipefail
version="${1:?usage: scripts/bump-version.sh X.Y.Z}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version must be X.Y.Z" >&2; exit 1; }
cd "$(dirname "$0")/.."

node -e '
  const fs = require("fs");
  for (const f of ["package.json", "src-tauri/tauri.conf.json"]) {
    const json = JSON.parse(fs.readFileSync(f, "utf8"));
    json.version = process.argv[1];
    fs.writeFileSync(f, JSON.stringify(json, null, 2) + "\n");
  }' "$version"
# The workspace version (first `version =` in [workspace.package]).
sed -i.bak -E "/^\[workspace\.package\]/,/^\[/ s/^version = \"[^\"]+\"/version = \"$version\"/" src-tauri/Cargo.toml
rm src-tauri/Cargo.toml.bak
(cd src-tauri && cargo update --workspace --quiet)

echo "Versione $version impostata. Per pubblicarla (Mac e Android compilati qui, Windows da GitHub):"
echo "  git commit -am \"chore: versione $version\" && scripts/release-mac.sh --push"
