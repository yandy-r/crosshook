#!/bin/bash
OUT=$(cat $HOME/.cache/crosshook-orch/yan-3039/current-out); PID=$(cat $OUT/app.pid)
hyprctl dispatch "hl.dsp.window.close({ window = \"pid:$PID\" })" >/dev/null; sleep 3
ps -p $PID >/dev/null && { kill -TERM $PID; sleep 2; }; ps -p $PID >/dev/null && echo "STILL RUNNING $PID" || echo "closed $PID"
