#!/bin/bash
# perfrec.sh start|stop : record the probes.sh uprobes on the current run's app, with
# CLOCK_MONOTONIC timestamps (the clock of the shim log, the stall log and marks.txt).
# The log files are written by this user's shell on purpose; only perf itself runs as root.
set -uo pipefail
BASE=$HOME/.cache/crosshook-orch/yan-3039
OUT=$(cat "$BASE/current-out")
PID=$(cat "$OUT/app.pid")
case $1 in
start)
  # shellcheck disable=SC2024 # the log stays owned by the invoking user
  sudo -n perf record -q -k mono -e 'ch3039:*' -p "$PID" -o "$OUT/draws.data" > "$OUT/perf.log" 2>&1 &
  echo $! > "$OUT/perf.pid"
  sleep 1
  ;;
stop)
  wrapper=$(cat "$OUT/perf.pid")
  recorder=$(pgrep -P "$wrapper" perf || echo "$wrapper")
  sudo -n kill -INT "$recorder" 2>/dev/null
  sleep 2
  sudo -n chown "$USER" "$OUT/draws.data"
  perf script -i "$OUT/draws.data" -F time,event --ns > "$OUT/draws.txt" 2>/dev/null
  wc -l "$OUT/draws.txt"
  ;;
esac
