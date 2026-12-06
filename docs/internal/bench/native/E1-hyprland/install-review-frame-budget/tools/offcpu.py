#!/usr/bin/env python3
"""offcpu.py RUN MIN_SCENE_MS: main-thread switch-outs inside slow Window::draw scenes."""
import sys,csv,subprocess
run=sys.argv[1]; mn=float(sys.argv[2]); pid=open(run+'/app.pid').read().strip()
fr=[(int(r['start_ns']),float(r['scene_ms'])) for r in csv.DictReader(open(run+'/draws.csv')) if float(r['scene_ms'])>mn]
out=subprocess.run(['perf','script','-i',run+'/samples.data','--tid',pid,'-F','time,trace,ip,sym','--ns'],capture_output=True,text=True).stdout
ev=[]
for b in out.strip().split('\n\n'):
    l=b.strip().split('\n'); h=l[0].split(); t=int(round(float(h[0].rstrip(':'))*1e9))
    st=[x.strip() for x in l[1:] if not x.strip().split(' ',1)[-1].startswith(('[unknown]',)) and 'ffffffff' not in x.split()[0]]
    ev.append((t,h,st))
for s,ms in fr:
    e=s+int(ms*1e6); print(f"== scene {ms:.1f} ms at {s}")
    inside=[x for x in ev if s<=x[0]<=e]
    for i,(t,h,st) in enumerate(inside):
        nxt=[y[0] for y in ev if y[0]>t]
        print(f"  +{(t-s)/1e6:6.2f}ms {[w for w in h if w.startswith('prev_state')]} -> {' < '.join(x.split(' ',1)[1][:70] for x in st[:6])}")
