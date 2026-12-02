#!/usr/bin/env python3
"""Summarize ab_driver.py results: warm READY p50/p95, idle PSS/USS/RSS per process, perf stat, pidstat, wakeups."""
import json, math, re, statistics as st, sys
from pathlib import Path

def pct(v, q):
    v = sorted(v); return v[max(0, math.ceil(len(v) * q) - 1)]

def perf_stat(path):
    out = {}
    for line in Path(path).read_text().splitlines():
        parts = line.split(",")
        if len(parts) > 3 and parts[2] in ("context-switches", "cpu-clock", "task-clock") or (len(parts) > 3 and parts[2].endswith(("context-switches", "cpu-clock", "task-clock"))):
            try: out[parts[2].split(":")[0]] = float(parts[0])
            except ValueError: out[parts[2]] = parts[0]
    return out

def wakeups(path):
    for line in Path(path).read_text().splitlines():
        if "sched:sched_wakeup" in line:
            try: return int(line.split(",")[0])
            except ValueError: return None
    return None

def pidstat(path):
    cpu = cs = nvcs = 0.0
    rows = [l.split() for l in Path(path).read_text().splitlines() if l.startswith("Average:")]
    hdr_cpu = hdr_w = None
    for r in rows:
        if "%CPU" in r: hdr_cpu = r; continue
        if "cswch/s" in r: hdr_w = r; continue
        if hdr_w and len(r) == len(hdr_w) and r[hdr_w.index("TID")] == "-":
            cs += float(r[hdr_w.index("cswch/s")]); nvcs += float(r[hdr_w.index("nvcswch/s")])
        elif hdr_cpu and len(r) == len(hdr_cpu) and r[hdr_cpu.index("TID")] == "-":
            cpu += float(r[hdr_cpu.index("%CPU")])
    return {"cpu_percent": round(cpu, 2), "cswch_per_s": round(cs, 2), "nvcswch_per_s": round(nvcs, 2)}

root = Path(sys.argv[1]); res = json.loads((root / "results.json").read_text())
for row in res["rounds"]:
    tag = f"r{row['round']}-{row['variant']}"; line = {"run": tag}
    if "warm_ready_ms" in row:
        w = row["warm_ready_ms"]; line["g2_p50"] = round(st.median(w), 1); line["g2_p95"] = round(pct(w, .95), 1)
    if "idle" in row:
        i = row["idle"]; d = root / tag / "idle"
        tot = lambda k, s: round(sum(p[k] for p in i[s]) / 1024, 1)
        line.update(pss_start=tot("pss_kb", "processes_start"), pss_end=tot("pss_kb", "processes_end"),
                    uss_end=tot("uss_kb", "processes_end"),
                    rss=[(p["comm"], round(p["rss_kb"] / 1024, 1)) for p in i["processes_end"]],
                    perf=perf_stat(d / "perf-stat.txt"), wakeups_60s=wakeups(d / "perf-wakeups.txt"),
                    pidstat=pidstat(d / "pidstat.txt"))
    print(json.dumps(line))
