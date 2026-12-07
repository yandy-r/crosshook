#!/usr/bin/env python3
"""Real-display memory driver for crosshook-ui on E1 (YAN-2795).

Launches the production shell against an isolated seed-42 tree (500 profiles; portrait rows copied
as cover rows, see YAN-2798), places its window on HDMI-A-1 at 2688x1620, then runs phases and
samples PSS per phase with a per-mapping breakdown. Run under `flock -x` on the bench lock with the
screen claimed.

  memrun.py --repo R --binary B --generator G --out DIR [--vk auto|nvidia|radv|lvp]
            [--phases start,routes,scroll,trim,kill] [--env K=V]... [--settle 20] [--wrap CMD]

Phases: start (idle after launch), routes (click the eight other sidebar routes 3 s apart, back to
Library), scroll (700 wheel notches down at 40 ms, then 700 up; `--scroll-cycles N` repeats it and
samples after each), trim (`malloc_trim(0)` through
`sudo -n gdb`, with `malloc_info` before and after), kill (SIGKILL, for a heaptrack live-heap
snapshot). Each phase settles, then writes a samples.jsonl row, a full smaps copy and a screenshot.
`--wrap "heaptrack --record-only -o F"` runs the app under a wrapper. Window coordinates in
nav.json are for the 2688x1620 window at scale 1.
"""
import argparse, json, os, signal, sqlite3, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ap = argparse.ArgumentParser()
ap.add_argument("--repo", type=Path, required=True)
ap.add_argument("--binary", type=Path, required=True)
ap.add_argument("--generator", type=Path, required=True)
ap.add_argument("--out", type=Path, required=True)
ap.add_argument("--vk", choices=("nvidia", "radv", "lvp", "auto"), default="nvidia")
ap.add_argument("--lvp-icd", default=os.environ.get("LVP_ICD", ""))
ap.add_argument("--phases", default="start,routes,scroll,trim")
ap.add_argument("--env", action="append", default=[])
ap.add_argument("--settle", type=float, default=20)
ap.add_argument("--scroll-cycles", type=int, default=1,
                help="full scrolls down and up; each is sampled (scroll, scroll2, ...) (YAN-2850)")
ap.add_argument("--fixture", choices=("seed42", "empty"), default="seed42")
ap.add_argument("--nav", default=str(HERE / "nav.json"))
ap.add_argument("--args", default="")
ap.add_argument("--wrap", default="")
a = ap.parse_args()
sys.path.insert(0, str(a.repo / "scripts/bench"))
import bench_guard
sys.path.insert(0, str(HERE))
from smaps_breakdown import breakdown

def hypr(expr):
    subprocess.run(["hyprctl", "dispatch", expr], check=True, capture_output=True)

def client(pid):
    for c in json.loads(subprocess.run(["hyprctl", "clients", "-j"], capture_output=True, text=True).stdout):
        if c.get("pid") == pid:
            return c
    return None

def uin(*args, env=None):
    subprocess.run([sys.executable, str(a.repo / "docs/internal/bench/B/E1-hyprland/scroll-check/uin.py"), *map(str, args)],
                   check=True, env={**os.environ, "UIN_WAIT": "0.6", "UIN_POST": "0.2", **(env or {})})

def nvidia_fb(pid):
    try:
        out2 = subprocess.run(["nvidia-smi", "pmon", "-c", "1", "-s", "m"], capture_output=True, text=True, timeout=10).stdout
        for line in out2.splitlines():
            parts = line.split()
            if len(parts) > 3 and parts[1] == str(pid):
                return int(parts[3]) if parts[3].isdigit() else None
    except Exception:
        return None
    return None

def sample(pid, label, log):
    import shutil
    shutil.copy(f"/proc/{pid}/smaps", a.out / f"smaps-{label}.txt")
    bd = breakdown(pid)
    total = sum(v["Pss"] for v in bd.values()) / 1024
    row = {"phase": label, "t": time.time(), "pss_mb": round(total, 1), "nv_fb_mb": nvidia_fb(pid),
           "threads": len(os.listdir(f"/proc/{pid}/task")),
           "classes": {k: {"pss_mb": round(v["Pss"] / 1024, 1), "rss_mb": round(v["Rss"] / 1024, 1),
                           "maps": v["maps"]} for k, v in bd.items()}}
    log.write(json.dumps(row) + "\n"); log.flush()
    top = sorted(row["classes"].items(), key=lambda kv: -kv[1]["pss_mb"])[:6]
    print(f"[{label}] PSS {row['pss_mb']} MB fb {row['nv_fb_mb']} thr {row['threads']} | " +
          ", ".join(f"{k}={v['pss_mb']}" for k, v in top), flush=True)
    return row

def gdb(pid, cmds):
    args = ["sudo", "-n", "gdb", "-p", str(pid), "-batch", "-nx"]
    for c in cmds:
        args += ["-ex", c]
    r = subprocess.run(args, capture_output=True, text=True, timeout=120)
    (a.out / "gdb.txt").open("a").write(r.stdout[-4000:] + r.stderr[-4000:])

def idle(pid, label, log, seconds):
    time.sleep(seconds)
    return sample(pid, label, log)

a.out.mkdir(parents=True, exist_ok=False)
nav = json.loads(Path(a.nav).read_text()) if Path(a.nav).exists() else None
with tempfile.TemporaryDirectory(prefix="crosshook-mem-") as d:
    work = Path(d)
    fixture, root = work / "fixture", work / "root"
    gen = [str(a.generator), "--seed", "42", "--out", str(fixture)] + (["--empty"] if a.fixture == "empty" else [])
    subprocess.run(gen, check=True, capture_output=True)
    subprocess.run([str(a.generator), "materialize", "--from", str(fixture), "--root", str(root)], check=True,
                   capture_output=True)
    db = root / "data/crosshook/metadata.db"
    with sqlite3.connect(db) as c:
        c.execute("insert or ignore into game_image_cache select 'cover-'||cache_id, steam_app_id, 'cover', source,"
                  " file_path, file_size, content_hash, mime_type, width, height, source_url, preferred_source,"
                  " expires_at, fetched_at, created_at, updated_at from game_image_cache where image_type='portrait'")
    import bench_headless as bh
    shim = bh.builder(work)
    present = work / "present"; present.mkdir()
    bench_guard.require_no_instance()
    env = bench_guard.build_env(root)
    bench_guard.make_dirs(root, env)
    env.update(CROSSHOOK_BENCH_ROOT=str(root), CROSSHOOK_BENCH_HEADLESS="1", CROSSHOOK_BENCH_PRESENT_DIR=str(present),
               LD_PRELOAD=str(shim), CROSSHOOK_BENCH_NATIVE_IDLE="1")
    if a.vk == "nvidia":
        env["VK_LOADER_DRIVERS_SELECT"] = "nvidia*"
    elif a.vk == "radv":
        env["VK_LOADER_DRIVERS_SELECT"] = "radeon*"
    elif a.vk == "lvp":
        env["VK_DRIVER_FILES"] = a.lvp_icd
    for kv in a.env:
        k, _, v = kv.partition("=")
        env[k] = v
    log = (a.out / "samples.jsonl").open("w")
    applog = (a.out / "app.log").open("wb")
    proc = subprocess.Popen([*a.wrap.split(), str(a.binary), *a.args.split()], env=env, stdout=applog, stderr=applog,
                            stdin=subprocess.DEVNULL)
    launcher = proc
    def app_pid():
        want = os.path.realpath(a.binary)
        for d in os.listdir("/proc"):
            if d.isdigit():
                try:
                    if os.readlink(f"/proc/{d}/exe") == want:
                        return int(d)
                except OSError:
                    pass
        return None
    class P: pass
    proc = P()
    for _ in range(200):
        proc.pid = app_pid()
        if proc.pid: break
        time.sleep(0.05)
    proc.wait = launcher.wait; proc.send_signal = launcher.send_signal; proc.kill = launcher.kill
    try:
        for _ in range(1200):
            c = client(proc.pid)
            if c:
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("no window")
        w = f'"pid:{proc.pid}"'
        mons = json.loads(subprocess.run(["hyprctl", "monitors", "-j"], capture_output=True, text=True).stdout)
        ws = next(m["activeWorkspace"]["name"] for m in mons if m["name"] == "HDMI-A-1")
        hypr(f'hl.dsp.window.move({{ workspace = "{ws}", follow = false, window = {w} }})')
        hypr(f'hl.dsp.window.float({{ action = "on", window = {w} }})')
        hypr(f'hl.dsp.window.resize({{ x = 2688, y = 1620, window = {w} }})')
        hypr(f'hl.dsp.window.move({{ x = -3840 + 576, y = 270, window = {w} }})')
        time.sleep(1)
        c = client(proc.pid)
        (a.out / "window.json").write_text(json.dumps({k: c[k] for k in ("at", "size", "monitor", "workspace", "floating")}))
        print("window", c["at"], c["size"], c["monitor"], flush=True)
        ox, oy = c["at"]
        def click(x, y):
            hypr(f"hl.dsp.cursor.move({{ x = {ox + x}, y = {oy + y} }})")
            time.sleep(0.1)
            uin("click")
        rows = [idle(proc.pid, "start", log, a.settle)]
        def shot(name):
            subprocess.run(["grim", "-g", f"{ox},{oy} {c['size'][0]}x{c['size'][1]}", str(a.out / f"{name}.png")])
        shot("start")
        phases = a.phases.split(",")
        if "routes" in phases:
            for name, (x, y) in nav["routes"]:
                click(x, y); time.sleep(3)
            x, y = nav["library"]; click(x, y)
            rows.append(idle(proc.pid, "routes", log, a.settle))
            shot("routes")
        if "scroll" in phases:
            x, y = nav["grid"]
            for cycle in range(1, a.scroll_cycles + 1):
                label = "scroll" if cycle == 1 else f"scroll{cycle}"
                hypr(f"hl.dsp.cursor.move({{ x = {ox + x}, y = {oy + y} }})")
                scroll_start = time.monotonic_ns()
                uin("wheel", "1", "700", "40")
                uin("wheel", "-1", "700", "40")
                scroll_end = time.monotonic_ns()
                try:
                    frames = sorted(f.presented_ns for f in bh.toplevel_frames(bh.parse_dir(present))
                                    if scroll_start <= f.presented_ns <= scroll_end)
                    gaps = sorted((b - a) / 1e6 for a, b in zip(frames, frames[1:]))
                    if gaps:
                        pct = lambda q: gaps[min(len(gaps) - 1, int(q * len(gaps)))]
                        stats = {"frames": len(frames), "p50_ms": round(pct(0.5), 2), "p95_ms": round(pct(0.95), 2),
                                 "p99_ms": round(pct(0.99), 2), "max_ms": round(gaps[-1], 2)}
                        (a.out / f"{label}-frames.json").write_text(json.dumps(stats))
                        print(label, "frames", stats, flush=True)
                except Exception as error:  # the frame log is optional evidence
                    print("scroll frames unavailable:", error, flush=True)
                rows.append(idle(proc.pid, label, log, a.settle))
                shot(label)
        if "trim" in phases:
            gdb(proc.pid, [f'call (int)malloc_info(0, (void*)fopen("{a.out}/malloc-info-before.xml", "w"))',
                           'call (int)fflush(0)', 'call (int)malloc_trim(0)',
                           f'call (int)malloc_info(0, (void*)fopen("{a.out}/malloc-info-after.xml", "w"))',
                           'call (int)fflush(0)'])
            time.sleep(2)
            rows.append(sample(proc.pid, "trimmed", log))
        hypr("hl.dsp.cursor.move({ x = 1920, y = 1080 })")
        if "kill" in phases:
            os.kill(proc.pid, signal.SIGKILL)
            launcher.wait(timeout=600)
    finally:
        try:
            hypr(f'hl.dsp.window.close({{ window = "pid:{proc.pid}" }})')
            proc.wait(timeout=60)
        except Exception:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        log.close(); applog.close()
        import shutil
        for f in root.rglob("crosshook.log"):
            shutil.copy(f, a.out / "crosshook.log")
print("MEMRUN_DONE")
