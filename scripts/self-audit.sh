#!/usr/bin/env bash
# self-audit.sh — the pipeline audits itself (WORK-PROGRAM #30).
# Reads run manifests from the state dir and reports per-lane drift:
# skip ratios, error counts, lane silence. Exit 1 on degraded lanes.
set -euo pipefail

STATE_DIR="${EVENTGAP_STATE_DIR:-$HOME/.local/share/eventgap}"
SKIP_RATIO_PAUSE="${EVENTGAP_SKIP_RATIO_PAUSE:-0.30}"  # WORK-PROGRAM #101

python3 - "$STATE_DIR/runs" "$SKIP_RATIO_PAUSE" <<'PY'
import json, sys, glob
from collections import defaultdict

runs_dir, pause = sys.argv[1], float(sys.argv[2])
files = sorted(glob.glob(f"{runs_dir}/*.manifest.json"))[-14:]  # last 14 runs
if not files:
    print("self-audit: no manifests found"); sys.exit(1)

lanes = defaultdict(lambda: {"items": 0, "skipped": 0, "errors": 0, "runs": 0})
for path in files:
    m = json.load(open(path))
    for src in m.get("sources", []):
        lane = lanes[src["source_id"]]
        lane["items"] += src.get("items", 0)
        lane["skipped"] += src.get("skipped", 0)
        lane["errors"] += 1 if src.get("error") else 0
        lane["runs"] += 1

degraded = []
for lane_id, l in sorted(lanes.items()):
    total = l["items"] + l["skipped"]
    ratio = (l["skipped"] / total) if total else 0.0
    silent = l["runs"] > 0 and l["items"] == 0 and l["errors"] == 0
    flag = []
    if ratio > pause:
        flag.append(f"SKIP-RATIO {ratio:.0%} > {pause:.0%} → pause candidate")
    if silent:
        flag.append("silent (0 items, no error)")
    if l["errors"]:
        flag.append(f"{l['errors']}/{l['runs']} runs errored")
    status = "DEGRADED" if flag else "ok"
    if flag:
        degraded.append(lane_id)
    print(f"{status:8} {lane_id:24} items={l['items']:5} skipped={l['skipped']:4} "
          f"errors={l['errors']}/{l['runs']} {'; '.join(flag)}")

sys.exit(1 if degraded else 0)
PY
