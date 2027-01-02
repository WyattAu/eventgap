#!/usr/bin/env bash
# compile-budget.sh — compile-time budget gate (WORK-PROGRAM #53).
# Measures the workspace compile+lint wall time; over budget (>300s by
# default) means offload the full `make ci` to hosting01 via
# ~/.local/bin/offload-build.sh (32 threads).
set -euo pipefail
cd "$(dirname "$0")/.."
BUDGET="${COMPILE_BUDGET_SECS:-300}"
start=$(date +%s)
cargo clippy --workspace --all-features --locked -j4 -- -D warnings >/dev/null
elapsed=$(( $(date +%s) - start ))
echo "compile-budget: ${elapsed}s (budget ${BUDGET}s)"
if (( elapsed > BUDGET )); then
  echo "compile-budget: OVER BUDGET — offload with: ~/.local/bin/offload-build.sh \"$PWD\" make ci" >&2
  exit 1
fi
