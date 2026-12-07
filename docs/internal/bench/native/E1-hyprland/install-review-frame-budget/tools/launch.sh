#!/bin/bash
# launch.sh FLOW  -> starts crosshook-ui in the flow's isolated root with the presentation shim,
# the G6 stall log and MangoHud frame logging; prints the app PID. Never run under build.lock -s.
set -euo pipefail
FLOW=$1
BASE=$HOME/.cache/crosshook-orch/yan-3237
ROOT=$BASE/crosshook-bench-$FLOW
OUT=$BASE/runs/$FLOW-$(date +%H%M%S)
mkdir -p "$OUT/present" "$OUT/mangohud"; chmod 700 "$OUT" "$OUT/present"
BIN=${BIN:-$BASE/target-sym/release/crosshook-ui}
sha256sum "$BIN" > "$OUT/binary.sha256"
echo "$OUT" > $BASE/current-out
env -u LD_LIBRARY_PATH -u WAYLAND_DEBUG \
  HOME=$ROOT/home XDG_CONFIG_HOME=$ROOT/config XDG_DATA_HOME=$ROOT/data XDG_CACHE_HOME=$ROOT/cache XDG_STATE_HOME=$ROOT/state \
  CROSSHOOK_BENCH=1 CROSSHOOK_BENCH_NATIVE_IDLE=1 CROSSHOOK_BENCH_ROOT=$ROOT \
  CROSSHOOK_BENCH_STALL_LOG=$OUT/stalls.log CROSSHOOK_BENCH_PRESENT_DIR=$OUT/present \
  LD_PRELOAD=$BASE/shim/libwlpresent.so \
  MANGOHUD=1 MANGOHUD_CONFIG="output_folder=$OUT/mangohud,log_interval=0,autostart_log=1,log_duration=600,alpha=0,background_alpha=0" \
  systemd-run --user --scope --quiet --slice=app.slice --unit=crosshook-bench-$(date +%s%N) setsid "$BIN" > "$OUT/stdout.log" 2> "$OUT/stderr.log" < /dev/null &
echo $! | tee "$OUT/app.pid"
