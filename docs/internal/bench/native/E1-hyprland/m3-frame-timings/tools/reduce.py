#!/usr/bin/env python3
"""reduce.py RUN_DIR [START_NS END_NS]: per-frame CSV + summary from one flow run.

frames.csv  presented toplevel frames: presented_ns, interval_ms (to the previous presented frame),
            msc_gap (refreshes since the previous presented frame), commit_to_present_ms.
stalls.csv  the app's G6 stall log (foreground updates over 16 ms).
summary.json p50/p95/p99/max of intervals inside the flow window, counts over 16 ms, stalls.
The flow window comes from marks.txt (lines "<label> <CLOCK_MONOTONIC ns>") written while driving.
"""
import json, statistics, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[7] / "scripts/bench"))
import bench_present, bench_stalls

run = Path(sys.argv[1])
logs = bench_present.parse_dir(run / "present")
bench_present.require_clock(logs)
marks = {}
if (run / "marks.txt").exists():
    for line in (run / "marks.txt").read_text().split("\n"):
        if line.strip():
            k, v = line.split()
            marks[k] = int(v)
start = int(sys.argv[2]) if len(sys.argv) > 2 else marks.get("flow_start")
end = int(sys.argv[3]) if len(sys.argv) > 3 else marks.get("flow_end")
commits = {}
for i, log in enumerate(logs):
    for c in log.commits.values():
        commits[(i, c.seq)] = c.commit_ns
frames = []
for i, log in enumerate(logs):
    for p in log.presented.values():
        if bench_present._is_toplevel_frame(log, p.seq):
            frames.append((p, commits.get((i, p.seq))))
frames.sort(key=lambda f: f[0].presented_ns)
rows, prev = [], None
for p, commit in frames:
    interval = (p.presented_ns - prev.presented_ns) / 1e6 if prev else ""
    gap = p.msc - prev.msc if prev else ""
    c2p = (p.presented_ns - commit) / 1e6 if commit else ""
    lag = (commit - prev.presented_ns) / 1e6 if (commit and prev) else ""
    inwin = (start is None or p.presented_ns >= start) and (end is None or p.presented_ns <= end)
    rows.append((p.presented_ns, interval, gap, c2p, int(inwin), lag))
    prev = p
with open(run / "frames.csv", "w") as fh:
    fh.write("presented_ns,interval_ms,msc_gap,commit_to_present_ms,in_flow,commit_after_prev_present_ms\n")
    for r in rows:
        fh.write(",".join("" if v == "" else (f"{v:.3f}" if isinstance(v, float) else str(v)) for v in r) + "\n")
stall_log = bench_stalls.read(run / "stalls.log")
with open(run / "stalls.csv", "w") as fh:
    fh.write("end_ns,elapsed_ms,label,in_flow\n")
    for s in stall_log.stalls:
        inwin = (start is None or s.end_ns >= start) and (end is None or s.end_ns <= end)
        fh.write(f"{s.end_ns},{s.elapsed_us/1000:.3f},{s.label},{int(inwin)}\n")
iv = [rows[i][1] for i in range(1, len(rows)) if rows[i][4] and rows[i - 1][4]]
def pct(xs, q):
    if not xs: return None
    xs = sorted(xs); k = (len(xs) - 1) * q; f = int(k); c = min(f + 1, len(xs) - 1)
    return round(xs[f] + (xs[c] - xs[f]) * (k - f), 3)
refresh = statistics.median([p.refresh_ns for p, _ in frames if p.refresh_ns > 0]) / 1e6 if frames else None
inflow_stalls = [s for s in stall_log.stalls if (start is None or s.end_ns >= start) and (end is None or s.end_ns <= end)]
summary = {
    "frames_total": len(rows), "frames_in_flow": sum(r[4] for r in rows),
    "flow_window_s": round((end - start) / 1e9, 3) if start and end else None,
    "refresh_ms": round(refresh, 3) if refresh else None,
    "interval_p50_ms": pct(iv, .5), "interval_p95_ms": pct(iv, .95), "interval_p99_ms": pct(iv, .99),
    "interval_max_ms": round(max(iv), 3) if iv else None,
    "intervals_over_16ms": sum(1 for x in iv if x > 16.0),
    "back_to_back_frames": sum(1 for i in range(1, len(rows)) if rows[i][4] and rows[i-1][4] and rows[i][5] != "" and rows[i][5] <= 16.0),
    "back_to_back_interval_max_ms": round(max((rows[i][1] for i in range(1, len(rows)) if rows[i][4] and rows[i-1][4] and rows[i][5] != "" and rows[i][5] <= 16.0), default=0), 3),
    "back_to_back_over_16ms": sum(1 for i in range(1, len(rows)) if rows[i][4] and rows[i-1][4] and rows[i][5] != "" and rows[i][5] <= 16.0 and rows[i][1] > 16.0),
    "commit_to_present_max_ms": round(max((r[3] for r in rows if r[4] and r[3] != ""), default=0), 3),
    "stalls_over_16ms_in_flow": len(inflow_stalls),
    "stalls_over_16ms_total": len(stall_log.stalls),
    "stall_max_ms": round(max((s.elapsed_us for s in stall_log.stalls), default=0) / 1000, 3),
    "stall_log_capped": stall_log.capped,
    "marks": marks,
}
(run / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
