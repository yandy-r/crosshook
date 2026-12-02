#!/usr/bin/env bash
# Runs inside the bare KWin DRM session on tty8 (exit-with-session): the native Library scenarios
# (G5 library_search, G4 library_grid and library_list) against one release crosshook-ui binary.
set -uo pipefail
export PATH=~/.cargo/bin:/usr/local/bin:/usr/bin:/bin
export HOME="${HOME:?}"
Z=$HOME/.cache/crosshook-orch/yan-2692
W=~/.t3/worktrees/crosshook/test-yan-2692-library-i-c7b21745bae2bec1
BIN=$Z/bin/crosshook-ui
exec >>"$Z/session.log" 2>&1
echo "session start $(date -Is) WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-}"
sleep 8
kscreen-doctor -o 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$Z/outputs.txt"
HZ=${YAN2692_HZ:-180.06}
run() {  # run <name> <args...>
  local name=$1; shift
  for attempt in 1 2; do
    (cd "$W" && env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
      scripts/bench/run.sh --variant C-gpui --env E1 --refresh-hz "$HZ" --output "$Z/out-$name" \
      --collect presentation --binary "$BIN" --fixtures "$Z/fixtures" "$@") 2>&1 | tee "$Z/run-$name-a$attempt.log"
    rc=${PIPESTATUS[0]}; echo "$name exit=$rc $(date -Is)"
    if [ "$rc" = 40 ] && grep -q REFRESH_MISMATCH "$Z/run-$name-a$attempt.log"; then
      HZ=$([ "$HZ" = 180.06 ] && echo 60 || echo 180.06); echo "retry with refresh $HZ"; rm -rf "$Z/out-$name"; continue; fi
    break
  done
}
case "${YAN2692_PLAN:-full}" in
  full)
    run g5 --metric G5 --scenario library_search --trials 20 --iterations 2
    run g4 --metric G4 --scenario library_grid,library_list --iterations 3 ;;
  scroll-gpus)  # default adapter (NVIDIA), then RADV forced through the Vulkan loader
    run g4 --metric G4 --scenario library_grid,library_list --iterations 3
    VK_DRIVER_FILES=/usr/share/vulkan/icd.d/radeon_icd.json run g4-radv --metric G4 \
      --scenario library_grid,library_list --iterations 3 --keep ;;
esac
echo "session end $(date -Is)"
