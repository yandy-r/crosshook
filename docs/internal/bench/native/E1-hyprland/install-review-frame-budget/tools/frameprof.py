#!/usr/bin/env python3
"""frameprof.py RUN MIN_FRAME_MS: inclusive symbol counts of main-thread LBR samples inside slow frames."""
import sys,csv,subprocess,collections,re
run=sys.argv[1]; mn=float(sys.argv[2]); pid=open(run+'/app.pid').read().strip()
fr=[(int(r['start_ns']),int(r['start_ns'])+int(float(r['scene_ms'])*1e6)) for r in csv.DictReader(open(run+'/draws.csv')) if float(r['frame_ms'])>mn and r['in_flow']=='1']
out=subprocess.run(['perf','script','-i',run+'/samples.data','--tid',pid,'-F','time,ip,sym','--ns'],capture_output=True,text=True).stdout
inc=collections.Counter(); n=0
for b in out.strip().split('\n\n'):
    l=b.strip().split('\n'); t=int(round(float(l[0].strip().rstrip(':'))*1e9))
    if not any(s<=t<=e for s,e in fr): continue
    n+=1; seen=set()
    for x in l[1:]:
        k=re.sub(r'::h[0-9a-f]{16}','',x.strip().split(' ',1)[-1])[:130]
        if k not in seen: seen.add(k); inc[k]+=1
print("frames",len(fr),"samples",n)
for k,c in inc.most_common(400):
    if 'crosshook' in k or 'TextLayout::layout' in k or 'shape' in k or 'paint_line' in k or 'request_layout_view' in k or 'InputState' in k or 'Input' in k:
        print(f"{100*c/max(n,1):5.1f}% {k}")
