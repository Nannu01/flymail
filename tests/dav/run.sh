#!/usr/bin/env bash
# Calendars and contacts against a real CalDAV/CardDAV server: Radicale, in a Python
# environment under target/, on 127.0.0.1 only, with its data in a temporary folder.
set -euo pipefail
cd "$(dirname "$0")/../../src-tauri"
env=target/radicale
[ -x "$env/bin/radicale" ] || {
  python3 -m venv "$env"
  "$env/bin/pip" install --quiet --disable-pip-version-check 'radicale==3.*'
}
port=5233
data=$(mktemp -d)
"$env/bin/python" -m radicale --server-hosts "127.0.0.1:$port" --auth-type none \
  --storage-filesystem-folder "$data" --logging-level warning &
server=$!
trap 'kill "$server"; rm -rf "$data"' EXIT
for _ in $(seq 50); do
  curl -s -o /dev/null "http://127.0.0.1:$port/" && break
  sleep 0.2
done
FLYMAIL_DAV="http://127.0.0.1:$port/" \
  cargo test -p flymail-contacts --test radicale -- --ignored "$@"
