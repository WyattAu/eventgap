#!/usr/bin/env bash
# eventgap-watchdog — dead-man switch (WORK-PROGRAM #98).
# Exit 0 when the newest run manifest is fresh (<48h); exit 1 (→
# OnFailure alert) when stale, missing, or unreadable. Install next
# to the binary on services01.
set -euo pipefail

STATE_DIR="${EVENTGAP_STATE_DIR:-$HOME/.local/share/eventgap}"
MAX_AGE_H="${EVENTGAP_WATCHDOG_MAX_AGE_H:-48}"

newest=$(find "$STATE_DIR/runs" -name '*.manifest.json' -type f -printf '%T@\n' 2>/dev/null \
  | sort -rn | head -1 || true)

if [[ -z "$newest" ]]; then
  echo "watchdog: no run manifests under $STATE_DIR/runs" >&2
  exit 1
fi

now=$(date +%s)
age_hours=$(( (now - ${newest%%.*}) / 3600 ))
if (( age_hours > MAX_AGE_H )); then
  echo "watchdog: newest manifest is ${age_hours}h old (limit ${MAX_AGE_H}h)" >&2
  exit 1
fi
echo "watchdog: fresh (newest manifest ${age_hours}h old)"
