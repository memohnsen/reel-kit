#!/usr/bin/env bash
# Render every demo spec in specs/ to out/demos/. Demos never touch the real
# ledger: each one renders against an empty scratch ledger with --no-ledger.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -q
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
status=0
for spec in specs/demo-*.json; do
  echo "== $spec"
  if ! ./target/release/reel render --spec "$spec" --ledger-dir "$scratch" --no-ledger 2>&1 | grep -E "^reel|ERROR|WARN|=>"; then
    status=1
  fi
done
exit $status
