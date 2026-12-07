#!/bin/bash
# run.sh NAME BIN : one full YAN-3039-style install run (noisy-setup.exe, fresh prefix, Proton Experimental)
# in the isolated install root, with draw uprobes from the Install confirm until 30 s after the installer finished.
set -u
B=$HOME/.cache/crosshook-orch/yan-3237; T=$B/tools; NAME=$1; export BIN=$2
mono(){ python3 -c 'import time;print(time.clock_gettime_ns(time.CLOCK_MONOTONIC))'; }
ty(){ YDOTOOL_SOCKET=/run/user/$(id -u)/y3237.sock ydotool type --key-delay 2 "$1" >/dev/null 2>&1; }
$T/launch.sh install >/dev/null; $T/place.sh >/dev/null
OUT=$(cat $B/current-out); echo "$NAME $BIN" > $OUT/run.txt
until grep -q READY $OUT/stderr.log; do sleep 0.5; done; sleep 2
$T/wc.sh 76 164; sleep 1
$T/wc.sh 700 490; ty "$NAME"; sleep 0.3
$T/wc.sh 392 348; sleep 0.8; $T/wc.sh 1000 539; ty "$HOME/.local/share/Steam/steamapps/common/Proton - Experimental/proton"
$T/wc.sh 307 348; sleep 0.8; $T/wc.sh 700 576; ty "Review Bench"
$T/wc.sh 597 348; sleep 0.8; $T/wc.sh 1000 521; ty "$B/crosshook-bench-install/home/installer/noisy-setup.exe"; sleep 0.5
$T/shot.sh $NAME-form
$T/wc.sh 436 1024; sleep 1.2; $T/shot.sh $NAME-confirm
$T/perfrec.sh start
if [ "${RENICE:-0}" = 1 ]; then $T/renice-loop.sh & fi
if [ "${SCHED:-0}" = 1 ]; then sudo -n perf record -q -k mono -e sched:sched_switch -a -o $OUT/sched.data >/dev/null 2>&1 & sleep 1; fi
if [ "${MAJ:-0}" = 1 ]; then sudo -n perf record -q -k mono -d -e major-faults -c 1 --call-graph dwarf,8192 -p $(cat $OUT/app.pid) -o $OUT/faults.txt >/dev/null 2>&1 & sleep 1; fi
if [ "${STRACE:-0}" = 1 ]; then sudo -n strace -f -tt -e trace=openat,openat2,stat,statx,newfstatat,access -p $(cat $OUT/app.pid) -o $OUT/strace.txt 2>/dev/null & echo $! > $OUT/strace.pid; sleep 1; fi
if [ "${SAMPLE:-0}" = 1 ]; then sudo -n perf record -q -k mono -F 20000 --call-graph lbr -p $(cat $OUT/app.pid) -o $OUT/samples.data >/dev/null 2>&1 & sleep 1; fi
before=$(ls /run/user/$(id -u)/crosshook/logs/ | wc -l)
echo "flow_start $(mono)" > $OUT/marks.txt
$T/wc.sh 1115 665
for i in $(seq 1 400); do n=$(ls /run/user/$(id -u)/crosshook/logs/ | wc -l); L=$(ls -t /run/user/$(id -u)/crosshook/logs/install-$NAME-* 2>/dev/null | head -1)
  [ -n "$L" ] && grep -q "Setup completed" "$L" && break; sleep 0.5; done
echo "installer_done $(mono)" >> $OUT/marks.txt
sleep 3; $T/shot.sh $NAME-review; sleep 27
echo "flow_end $(mono)" >> $OUT/marks.txt
$T/perfrec.sh stop >/dev/null
if [ "${SCHED:-0}" = 1 ]; then sudo -n pkill -INT -f "o $OUT/sche[d].data"; sleep 4; sudo -n chown $USER $OUT/sched.data; fi
if [ "${MAJ:-0}" = 1 ]; then sudo -n pkill -INT -f "o $OUT/fault[s].txt"; sleep 2; sudo -n chown $USER $OUT/faults.txt; fi
if [ "${STRACE:-0}" = 1 ]; then sudo -n pkill -INT -x strace; sleep 1; sudo -n chown $USER $OUT/strace.txt; fi
if [ "${SAMPLE:-0}" = 1 ]; then sudo -n pkill -INT -f "o $OUT/sample[s].data"; sleep 3; sudo -n chown $USER $OUT/samples.data; fi
python3 $T/draws.py $OUT > /dev/null
python3 - $OUT <<'PY'
import sys,csv,json
O=sys.argv[1]; m=dict(l.split() for l in open(O+'/marks.txt')); d=int(m['installer_done'])
rows=[r for r in csv.DictReader(open(O+'/draws.csv')) if r['in_flow']=='1']
fl=sorted(float(r['frame_ms']) for r in rows)
op=[float(r['frame_ms']) for r in rows if d-1_500_000_000<=int(r['start_ns'])<=d+8_000_000_000]
q=lambda xs,p: sorted(xs)[min(len(xs)-1,int(round(p*(len(xs)-1))))]
s={"frames":len(fl),"p50":q(fl,.5),"p95":q(fl,.95),"max":fl[-1],"over16":sum(x>16 for x in fl),
   "open_frames":len(op),"open_max":max(op) if op else None,"open_over16":sum(x>16 for x in op)}
json.dump(s,open(O+'/run-summary.json','w'),indent=1); print(O, json.dumps(s))
PY
[ "${KEEP:-0}" = 1 ] || $T/close.sh >/dev/null
