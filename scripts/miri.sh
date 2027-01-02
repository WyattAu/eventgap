#!/usr/bin/env bash
# miri.sh — Tier-A carve-out (WORK-PROGRAM #44): miri runs on hosting01
# via offload-build.sh. The workstation rule keeps miri/lean jobs off
# this box; this script is the only supported entry point.
set -euo pipefail
cd "$(dirname "$0")/.."
REPO_ROOT="$(pwd)"
OFFLOAD="${OFFLOAD_BUILD:-$HOME/.local/bin/offload-build.sh}"
if [[ ! -x "$OFFLOAD" ]]; then
  echo "miri: offload-build.sh not found at $OFFLOAD — run on hosting01" >&2
  exit 2
fi
exec "$OFFLOAD" "$REPO_ROOT" cargo +nightly miri test --workspace --all-features
