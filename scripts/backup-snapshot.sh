#!/usr/bin/env bash
# backup-snapshot.sh — state snapshots to the restic staging path
# (WORK-PROGRAM #104). State is re-derivable in principle; snapshots
# are cheap insurance and keep provenance when retention archives.
set -euo pipefail

STATE_DIR="${EVENTGAP_STATE_DIR:-$HOME/.local/share/eventgap}"
STAGING="${EVENTGAP_BACKUP_DIR:-/fast/backup-staging/eventgap}"
STAMP=$(date +%Y%m%d-%H%M%S)

mkdir -p "$STAGING"
tar -czf "$STAGING/eventgap-state-$STAMP.tar.gz" -C "$(dirname "$STATE_DIR")" "$(basename "$STATE_DIR")"
# Retain the last 14 snapshots; older ones age out.
ls -1t "$STAGING"/eventgap-state-*.tar.gz 2>/dev/null | tail -n +15 | xargs -r rm -f
echo "backup: $STAGING/eventgap-state-$STAMP.tar.gz"
