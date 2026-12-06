#!/bin/bash
# probes.sh add|remove BINARY : uprobes on gpui's per-frame work in a crosshook-ui built with
# CARGO_PROFILE_RELEASE_STRIP=false. scene = gpui::window::Window::draw (layout, prepaint,
# paint); submit = <WaylandWindow as PlatformWindow>::draw (wgpu encode, submit, commit).
# uprobe offsets are file offsets: symbol address minus the text segment's (vaddr - offset).
set -euo pipefail
ACTION=$1; BIN=$(readlink -f "$2"); EV=/sys/kernel/tracing/uprobe_events
if [ "$ACTION" = remove ]; then
  for p in scene scene_ret submit submit_ret; do echo "-:ch3039/$p" | sudo tee -a $EV >/dev/null; done; exit 0
fi
# Each awk keeps its first match but reads all input, so the producer never gets SIGPIPE
# (pipefail would turn that into a failed assignment).
read -r VADDR OFF < <(readelf -lW "$BIN" | awk '$1=="LOAD" && / R E / && !found {print $3, $2; found=1}')
delta=$(( VADDR - OFF ))
sym() { nm "$BIN" | awk -v re="$1" '$0 ~ re && !found {print $1; found=1}'; }
SCENE=$(sym '_ZN4gpui6window6Window4draw17h')
SUBMIT=$(sym 'WaylandWindow.*PlatformWindow.*4draw17h')
[ -n "$SCENE" ] && [ -n "$SUBMIT" ] || { echo "symbols missing: build with CARGO_PROFILE_RELEASE_STRIP=false" >&2; exit 1; }
s=$(printf '0x%x' $(( 0x$SCENE - delta ))); w=$(printf '0x%x' $(( 0x$SUBMIT - delta )))
{ echo "p:ch3039/scene $BIN:$s"; echo "r:ch3039/scene_ret $BIN:$s"
  echo "p:ch3039/submit $BIN:$w"; echo "r:ch3039/submit_ret $BIN:$w"; } | sudo tee -a $EV >/dev/null
sudo perf probe -l 2>/dev/null | grep ch3039
