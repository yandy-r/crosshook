#!/bin/bash
# place.sh : float the current run's window at 2688x1620, centered (YAN-3039 geometry)
OUT=$(cat $HOME/.cache/crosshook-orch/yan-3237/current-out); PID=$(cat $OUT/app.pid)
for i in $(seq 1 40); do hyprctl clients -j | grep -q "\"pid\": $PID" && break; sleep 0.25; done
W="pid:$PID"
hyprctl dispatch "hl.dsp.window.float({ action = \"on\", window = \"$W\" })" >/dev/null
hyprctl dispatch "hl.dsp.window.resize({ x = 2688, y = 1620, relative = false, window = \"$W\" })" >/dev/null
hyprctl dispatch "hl.dsp.window.center({ window = \"$W\" })" >/dev/null
hyprctl clients -j | python3 -c "import json,sys;[print(c['at'],c['size'],c['floating'],c['workspace']['name']) for c in json.load(sys.stdin) if c['pid']==$PID]"
