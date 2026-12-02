#!/usr/bin/env bash
# Runs inside the bare KWin DRM session on tty8 (exit-with-session): Classic G8 with the
# pre-YAN-2442 harness (4409bb6a) and the post-PR harness (bc78b9c5), alternating, same binary.
set -uo pipefail
export PATH=~/.cargo/bin:/usr/local/bin:/usr/bin:/bin
export HOME="${HOME:?}"
Z=$HOME/.cache/crosshook-orch/yan2667
BIN=$HOME/.cache/crosshook-orch/yan788/bin/crosshook-native
exec >>"$Z/session.log" 2>&1
echo "session start $(date -Is) WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-}"
sleep 8
kscreen-doctor -o 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$Z/outputs.txt"
HZ=${YAN2667_HZ:-180.06}
for round in 1 2; do
  for h in pre post; do
    W=$HOME/.claude-worktrees/crosshook-yan2667-$h
    export CARGO_TARGET_DIR=$HOME/.cache/crosshook/build/cargo-target-yan2667-$h
    echo "== round $round harness $h $(date -Is)"
    for attempt in 1 2; do
      (cd "$W" && env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
        scripts/bench/run.sh --variant B --env E1 --refresh-hz "$HZ" --output "$Z/out-$h-r$round" \
        --metric G8 --collect presentation --iterations 2 --binary "$BIN" --fixtures "$Z/fixtures-$h") 2>&1 | tee "$Z/run-$h-r$round-a$attempt.log"
      rc=${PIPESTATUS[0]}; echo "exit=$rc $(date -Is)"
      if [ "$rc" = 40 ] && grep -q REFRESH_MISMATCH "$Z/run-$h-r$round-a$attempt.log"; then
        HZ=$([ "$HZ" = 180.06 ] && echo 60 || echo 180.06); echo "retry with refresh $HZ"; rm -rf "$Z/out-$h-r$round"; continue; fi
      break
    done
  done
done
echo "session end $(date -Is)"
