#!/usr/bin/env python3
"""PSS breakdown of one process by mapping class, from /proc/<pid>/smaps.

  smaps_breakdown.py <pid | smaps-file> [--json]

Classes: heap ([heap] + anonymous rw mappings, i.e. malloc arenas/mmap chunks and thread stacks),
driver (/dev/nvidia*, /dev/dri/*, DRM/GEM memfds), the largest shared objects by name, memfd/shm,
other files. Prints MB of PSS, Private_Dirty and RSS per class.
"""
import json, re, sys
from collections import defaultdict

HEADER = re.compile(r"^([0-9a-f]+)-([0-9a-f]+) (\S{4}) \S+ \S+ \S+\s*(.*)$")

def classify(name, perms):
    if name == "[heap]":
        return "anon:[heap]"
    if name.startswith("[stack"):
        return "anon:stack"
    if name in ("[vdso]", "[vvar]", "[vsyscall]", "[vvar_vclock]"):
        return "kernel"
    if name == "":
        return "anon:rw" if "w" in perms else "anon:ro"
    if name.startswith("/dev/nvidia"):
        return "driver:/dev/nvidia*"
    if name.startswith("/dev/dri"):
        return "driver:/dev/dri"
    if "memfd:" in name or name.startswith("/memfd") or "/dev/shm" in name or "SYSV" in name:
        return f"memfd:{name.split('(')[0].strip()[:40]}"
    if name.startswith("anon_inode"):
        return f"anon_inode:{name[11:40]}"
    if ".so" in name:
        base = name.rsplit("/", 1)[-1]
        if "nvidia" in base or "libGLX_nvidia" in base:
            return "lib:nvidia"
        if any(k in base for k in ("vulkan_radeon", "libLLVM", "vulkan_lvp", "libdrm", "libvulkan")):
            return f"lib:{base.split('.so')[0]}"
        return "lib:other"
    if "crosshook" in name:
        return "binary"
    if name.endswith((".ttf", ".otf", ".ttc")) or "/fonts/" in name:
        return "file:fonts"
    return "file:other"

def breakdown(pid):
    totals = defaultdict(lambda: defaultdict(int))
    cls = None
    path = f"/proc/{pid}/smaps" if str(pid).isdigit() else pid
    with open(path) as f:
        for line in f:
            m = HEADER.match(line)
            if m:
                cls = classify(m.group(4).strip(), m.group(3))
                totals[cls]["maps"] += 1
                continue
            key, _, rest = line.partition(":")
            if key in ("Pss", "Rss", "Private_Dirty", "Swap"):
                totals[cls][key] += int(rest.split()[0])
    return totals

if __name__ == "__main__":
    t = breakdown(sys.argv[1])
    if "--json" in sys.argv:
        print(json.dumps({k: {kk: vv for kk, vv in v.items()} for k, v in t.items()}))
        sys.exit()
    print(f"{'class':40} {'maps':>5} {'PSS MB':>8} {'PrivD MB':>9} {'RSS MB':>8}")
    for k, v in sorted(t.items(), key=lambda kv: -kv[1]["Pss"]):
        print(f"{k:40} {v['maps']:5} {v['Pss']/1024:8.1f} {v['Private_Dirty']/1024:9.1f} {v['Rss']/1024:8.1f}")
    print(f"{'TOTAL':40} {'':5} {sum(v['Pss'] for v in t.values())/1024:8.1f}")
