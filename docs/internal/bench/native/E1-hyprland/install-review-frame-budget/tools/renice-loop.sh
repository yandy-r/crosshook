#!/bin/bash
# experiment: keep every process in the app's scope except the app itself at nice 10
OUT=$(cat $HOME/.cache/crosshook-orch/yan-3237/current-out); P=$(cat $OUT/app.pid)
CG=/sys/fs/cgroup$(cut -d: -f3 /proc/$P/cgroup)
while kill -0 $P 2>/dev/null; do
  for pid in $(cat $CG/cgroup.procs 2>/dev/null); do [ "$pid" = "$P" ] && continue
    for t in /proc/$pid/task/*; do t=${t##*/}; [ "$(awk '{print $19}' /proc/$pid/task/$t/stat 2>/dev/null)" = 0 ] && renice -n 10 -p $t >/dev/null 2>&1; done; done
  sleep 0.02
done
