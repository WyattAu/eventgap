#!/usr/bin/env bash
# miri.sh — Tier-A carve-out (WORK-PROGRAM #44): miri runs on hosting01
# via offload-build.sh. The workstation rule keeps miri off this box.
# Carve-out: the pure-logic crates (eventgap-core, eventgap-rank) — lib
# tests only, isolation disabled for tempfile-backed tests. The
# network/transport crates are covered by hermetic MockFetcher tests.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO_ROOT="$(pwd)"
OFFLOAD="${OFFLOAD_BUILD:-$HOME/.local/bin/offload-build.sh}"
if [[ ! -x "$OFFLOAD" ]]; then
  echo "miri: offload-build.sh not found at $OFFLOAD — run on hosting01" >&2
  exit 2
fi
exec "$OFFLOAD" "$REPO_ROOT" \
  "MIRIFLAGS=-Zmiri-disable-isolation cargo +nightly miri test --lib -p eventgap-core -p eventgap-rank --all-features"
