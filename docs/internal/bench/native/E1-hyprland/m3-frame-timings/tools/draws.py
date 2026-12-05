#!/usr/bin/env python3
"""draws.py RUN_DIR [START END]: per-frame CPU time from the uprobe trace.
scene = gpui Window::draw (layout, prepaint, paint), submit = WaylandWindow::draw (wgpu encode,
submit, surface commit). frame_ms = scene + the submit that follows it."""
import json, sys
from pathlib import Path
run = Path(sys.argv[1])
marks = {}
if (run / "marks.txt").exists():
    for l in (run / "marks.txt").read_text().split("\n"):
        if l.strip(): k, v = l.split(); marks[k] = int(v)
start = int(sys.argv[2]) if len(sys.argv) > 2 else marks.get("flow_start")
end = int(sys.argv[3]) if len(sys.argv) > 3 else marks.get("flow_end")
ev = []
for line in (run / "draws.txt").read_text().split("\n"):
    parts = line.split()
    if len(parts) < 2: continue
    t = int(round(float(parts[0].rstrip(":")) * 1e9)); name = parts[1].rstrip(":").split(":")[-1]
    ev.append((t, name))
frames, cur, open_ = [], None, {}
for t, n in ev:
    if n in ("scene", "submit"): open_[n] = t
    elif n == "scene_ret" and "scene" in open_:
        cur = {"start": open_.pop("scene"), "scene": (t - 0)}; cur["scene"] = (t - cur["start"]) / 1e6; cur["submit"] = 0.0; frames.append(cur)
    elif n == "submit_ret" and "submit" in open_:
        s = open_.pop("submit")
        if frames and frames[-1]["start"] <= s: frames[-1]["submit"] = (t - s) / 1e6; frames[-1]["end"] = t
inw = lambda f: (start is None or f["start"] >= start) and (end is None or f["start"] <= end)
with open(run / "draws.csv", "w") as fh:
    fh.write("start_ns,scene_ms,submit_ms,frame_ms,in_flow\n")
    for f in frames:
        fh.write(f'{f["start"]},{f["scene"]:.3f},{f["submit"]:.3f},{f["scene"]+f["submit"]:.3f},{int(inw(f))}\n')
xs = sorted(f["scene"] + f["submit"] for f in frames if inw(f))
def pct(q):
    if not xs: return None
    k = (len(xs) - 1) * q; i = int(k); j = min(i + 1, len(xs) - 1); return round(xs[i] + (xs[j] - xs[i]) * (k - i), 3)
s = {"draws_total": len(frames), "draws_in_flow": len(xs), "frame_p50_ms": pct(.5), "frame_p95_ms": pct(.95),
     "frame_p99_ms": pct(.99), "frame_max_ms": round(xs[-1], 3) if xs else None,
     "frames_over_16ms": sum(1 for x in xs if x > 16.0), "frames_over_8ms": sum(1 for x in xs if x > 8.0),
     "scene_max_ms": round(max((f["scene"] for f in frames if inw(f)), default=0), 3),
     "submit_max_ms": round(max((f["submit"] for f in frames if inw(f)), default=0), 3)}
(run / "draws-summary.json").write_text(json.dumps(s, indent=2) + "\n"); print(json.dumps(s, indent=2))
