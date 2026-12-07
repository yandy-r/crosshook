#!/usr/bin/env python3
import sys,subprocess,collections,re
run,start,ms=sys.argv[1],int(sys.argv[2]),float(sys.argv[3]); pid=open(run+'/app.pid').read().strip()
end=start+int(ms*1e6)
out=subprocess.run(['perf','script','-i',run+'/samples.data','--tid',pid,'-F','time,ip,sym','--ns','--time',f'{start/1e9:.9f},{end/1e9:.9f}'],capture_output=True,text=True).stdout
inc=collections.Counter(); n=0
for b in out.strip().split('\n\n'):
    l=b.strip().split('\n')
    if len(l)<2: continue
    n+=1; seen=set()
    for x in l[1:]:
        k=re.sub(r'::h[0-9a-f]{16}','',x.strip().split(' ',1)[-1])[:120]
        if k not in seen: seen.add(k); inc[k]+=1
print("samples",n)
for k,c in inc.most_common(300):
    if ('crosshook' in k or 'InputState' in k or 'shape_text' in k or 'paint_line' in k or 'rasterize' in k or 'Input' in k) : print(f"{100*c/n:5.1f}% {k}")
