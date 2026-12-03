#!/usr/bin/env python3
"""Summarize memrun.py runs: PSS, USS and the private anonymous part per phase, from the smaps copies.

  summarize.py <run-dir>...
"""
import re, sys
from pathlib import Path

HEADER = re.compile(r"^[0-9a-f]+-[0-9a-f]+ \S{4} \S+ \S+ \S+\s*(.*)$")

def totals(path):
    pss = uss = anon = 0
    name = None
    for line in path.read_text().splitlines():
        m = HEADER.match(line)
        if m:
            name = m.group(1).strip()
            continue
        key, _, rest = line.partition(":")
        if key == "Pss":
            pss += int(rest.split()[0])
        elif key in ("Private_Clean", "Private_Dirty"):
            kb = int(rest.split()[0])
            uss += kb
            if name in ("", "[heap]"):
                anon += kb
    return pss / 1024, uss / 1024, anon / 1024

print("| run | phase | PSS MB | USS MB | private anon MB |")
print("| --- | ----- | ------ | ------ | --------------- |")
for run in map(Path, sys.argv[1:]):
    for phase in ("start", "routes", "scroll", "trimmed"):
        f = run / f"smaps-{phase}.txt"
        if f.exists():
            p, u, a = totals(f)
            print(f"| {run.name} | {phase} | {p:.1f} | {u:.1f} | {a:.1f} |")
