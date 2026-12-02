#!/usr/bin/env python3
"""Real-display A/B driver for crosshook-ui (YAN-2673 fonts, YAN-2679 bridge wakeups).

Reuses scripts/bench/bench_headless.py (display=host): warm G2 READY via hyperfine and an idle
probe of the production shell (CROSSHOOK_BENCH_NATIVE_IDLE=1). Run under dbus-run-session:

  dbus-run-session -- python3 ab_driver.py --repo <repo> --out <dir> --generator <bench_fixtures>
      --variant base=<bin> --variant control=<bin> [--fixture empty|seed42] [--g2] [--idle]
      [--idle-seconds 60] [--rounds 2]
"""
import argparse, json, os, subprocess, sys, tempfile, time
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("--repo", type=Path, required=True)
ap.add_argument("--out", type=Path, required=True)
ap.add_argument("--generator", type=Path, required=True)
ap.add_argument("--variant", action="append", required=True)
ap.add_argument("--fixture", choices=("empty", "seed42"), default="empty")
ap.add_argument("--g2", action="store_true")
ap.add_argument("--idle", action="store_true")
ap.add_argument("--idle-seconds", type=int, default=60)
ap.add_argument("--rounds", type=int, default=2)
ap.add_argument("--runs", type=int, default=10)
a = ap.parse_args()
sys.path.insert(0, str(a.repo / "scripts/bench"))
import bench_headless as bh
from bench_capture import process_tree
from bench_memory import read_proc_memory

variants = [v.split("=", 1) for v in a.variant]
a.out.mkdir(parents=True, exist_ok=False)
opts = argparse.Namespace(display="host", renderer=None, runs=a.runs, idle_seconds=a.idle_seconds,
                          perf_sudo=False, skip_wakeups=False, binary=None)
bh.configure(opts)

def rss_kb(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    return 0

def comm(pid):
    return Path(f"/proc/{pid}/comm").read_text().strip()

def idle(binary, root, shim, out):
    with bh.app(binary, root, shim, out, {"CROSSHOOK_BENCH_NATIVE_IDLE": "1"}) as run:
        run.ready()
        time.sleep(20)
        pid = run.proc.pid
        procs = sorted(process_tree(pid))
        mem = []
        for p in procs:
            m = read_proc_memory(p)
            mem.append({"pid": p, "comm": comm(p), "pss_kb": m.pss_kb, "uss_kb": m.uss_kb, "rss_kb": rss_kb(p)})
        s = a.idle_seconds
        plist = ",".join(map(str, procs))
        pid_log = (out / "pidstat.txt").open("w")
        pidstat = subprocess.Popen(["pidstat", "-u", "-w", "-t", "-p", plist, str(s), "1"],
                                   stdout=pid_log, env={**os.environ, "LC_ALL": "C"})
        filt = " || ".join(f"pid == {p}" for p in procs)
        wake = subprocess.Popen(["perf", "stat", "-x,", "-a", "-e", "sched:sched_wakeup", "--filter", filt,
                                 "--", "sleep", str(s)], stderr=subprocess.PIPE, text=True)
        stat = subprocess.run(["perf", "stat", "-x,", "-e", "context-switches,cpu-clock,task-clock",
                               "-p", plist, "--", "sleep", str(s)], capture_output=True, text=True)
        wake_err = wake.communicate(timeout=s + 20)[1]
        pidstat.wait(timeout=s + 20); pid_log.close()
        (out / "perf-stat.txt").write_text(stat.stderr)
        (out / "perf-wakeups.txt").write_text(wake_err)
        if run.proc.poll() is not None:
            raise RuntimeError("app exited during idle")
        tail = []
        for p in procs:
            try:
                m = read_proc_memory(p)
                tail.append({"pid": p, "comm": comm(p), "pss_kb": m.pss_kb, "uss_kb": m.uss_kb, "rss_kb": rss_kb(p)})
            except OSError:
                pass
        stamps = [f.presented_ns for f in run.frames()]
        return {"processes_start": mem, "processes_end": tail, "presentations_total": len(stamps)}

results = {"display": "host", "compositor": os.environ.get("XDG_CURRENT_DESKTOP"), "fixture": a.fixture,
           "kernel": os.uname().release, "rounds": []}
with tempfile.TemporaryDirectory(prefix="crosshook-bench-ab-") as d:
    work = Path(d)
    fixture = work / "fixture"
    cmd = [str(a.generator), "--seed", "42", "--out", str(fixture)] + (["--empty"] if a.fixture == "empty" else [])
    subprocess.run(cmd, check=True)
    shim = bh.builder(work)
    for r in range(1, a.rounds + 1):
        for name, binary in variants:
            tag = f"r{r}-{name}"
            out = a.out / tag; out.mkdir()
            roots = work / tag; roots.mkdir()
            row = {"round": r, "variant": name, "binary": binary}
            opts.binary = Path(binary)
            if a.g2:
                bh.materialize(a.generator, fixture, roots / "warm")
                row["warm_ready_ms"] = bh.startup(opts, roots, shim, out / "g2", True)
            if a.idle:
                bh.materialize(a.generator, fixture, roots / "idle")
                row["idle"] = idle(Path(binary), roots / "idle", shim, out / "idle")
            results["rounds"].append(row)
            print(json.dumps({k: v for k, v in row.items() if k != "idle"}), flush=True)
(a.out / "results.json").write_text(json.dumps(results, indent=1))
print("AB_DONE")
