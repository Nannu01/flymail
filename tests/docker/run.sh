#!/usr/bin/env bash
# Runs the TLS and IMAP scenarios against real servers (docs/SECURITY.md §3.5): needs Docker.
# Ports are on 127.0.0.1 only and the container is removed at the end.
set -euo pipefail
cd "$(dirname "$0")"
name=flymail-test-mail
docker build -q -t "$name" . > /dev/null
docker rm -f "$name" > /dev/null 2>&1 || true
trap 'docker rm -f "$name" > /dev/null' EXIT
ports=()
for p in 9931 9932 9933 9934 1433 4651 4652; do ports+=(-p "127.0.0.1:$p:$p"); done
docker run -d --name "$name" "${ports[@]}" "$name" > /dev/null
for _ in $(seq 60); do
  docker logs "$name" 2>&1 | grep -q '^READY' && break
  sleep 1
done
cd ../../src-tauri
if ! cargo test -p flymail-mail --test docker -- --ignored --test-threads=1 "$@"; then
  docker logs "$name" 2>&1 | tail -40
  exit 1
fi
