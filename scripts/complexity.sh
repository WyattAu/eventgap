#!/usr/bin/env bash
# complexity.sh (WORK-PROGRAM #113): crude but honest complexity gate —
# flag source files whose largest run of code lines exceeds the budget.
# Line-count proxy for cyclomatic complexity; the real gate is review.
set -euo pipefail
cd "$(dirname "$0")/.."

BUDGET="${COMPLEXITY_BUDGET:-700}"   # lines per file (incl. tests)
fail=0
while read -r file; do
  lines=$(wc -l < "$file")
  if (( lines > BUDGET )); then
    echo "FAIL: $file has $lines lines (budget $BUDGET)"
    fail=1
  fi
done < <(find crates -name '*.rs' -not -path '*/target/*')

[ "$fail" -eq 0 ] && echo "complexity: OK"
exit "$fail"
