#!/usr/bin/env python3
"""Summarize memrun.py runs for the cover-atlas work (YAN-2850, YAN-3131).

  summarize_atlas.py <run-dir>...

Per run and phase, from samples.jsonl: whole-process PSS, the app's anonymous memory (malloc heap and
anonymous read-write mappings), lavapipe's `memfd: allocation fd` (atlas pages and swapchain in system
memory) and the NVIDIA per-process framebuffer. Then the median of each column per build, renderer and
phase, where a run directory is named <build>-<renderer>-r<N>.
"""
import json, statistics, sys
from collections import defaultdict
from pathlib import Path

COLUMNS = ("pss", "anon", "lvp_alloc", "nv_fb")

def values(row):
    classes = row["classes"]
    pss = lambda name: classes.get(name, {}).get("pss_mb", 0.0)
    return {"pss": row["pss_mb"], "anon": round(pss("anon:rw") + pss("anon:[heap]"), 1),
            "lvp_alloc": pss("memfd:/memfd:allocation fd"), "nv_fb": row.get("nv_fb_mb")}

groups = defaultdict(lambda: defaultdict(list))
print("| run | phase | PSS MB | anon MB | lvp memfd MB | NVIDIA fb MB |")
print("| --- | ----- | ------ | ------- | ------------ | ------------ |")
for run in map(Path, sys.argv[1:]):
    group = run.name.rsplit("-r", 1)[0]
    for line in (run / "samples.jsonl").read_text().splitlines():
        row = json.loads(line)
        v = values(row)
        print(f"| {run.name} | {row['phase']} | " + " | ".join(str(v[c]) for c in COLUMNS) + " |")
        groups[group][row["phase"]].append(v)
print()
print("| build-renderer | phase | runs | median PSS MB | median anon MB | median lvp memfd MB | median NVIDIA fb MB |")
print("| -------------- | ----- | ---- | ------------- | -------------- | ------------------- | ------------------- |")
for group, phases in groups.items():
    for phase, rows in phases.items():
        med = []
        for c in COLUMNS:
            xs = [r[c] for r in rows if r[c] is not None]
            med.append(f"{statistics.median(xs):.1f}" if xs else "-")
        print(f"| {group} | {phase} | {len(rows)} | " + " | ".join(med) + " |")
