"""Native software-rendered performance gate. Run through run-headless.sh."""
from __future__ import annotations

import argparse
import math
from contextlib import contextmanager, nullcontext
import json
import os
from pathlib import Path
import re
import signal
import shlex
import statistics
import subprocess
import sys
import tempfile
import time

import bench_guard
from bench_capture import process_tree
from bench_collect import MIN_ITERATION_INTERVALS
from bench_memory import read_proc_memory
from bench_present import frame_intervals_ms, parse_dir, require_clock, toplevel_frames
from bench_shim import build
from checkpoint_samplers import IdleSampler, parse_adapter_log, process_memory_breakdown_mb

SCENARIOS = ("search", "toggle_favorite", "toggle_optimization", "dpad", "route_switch")
READY = r"READY (\d+)"
REPLAY_START = r"BENCH_REPLAY (\d+) start 50000"
REPLAY_DONE = r"BENCH_REPLAY (\d+) done 50000"
ROOT = Path(__file__).resolve().parents[2]
DISPLAYS = ("headless", "host")
RENDERERS = ("auto", "vulkan", "gl", "lavapipe", "llvmpipe-gl")
# The app's renderer flag; `configure` sets it from --renderer before any launch.
APP_ARGS = ["--renderer", "lavapipe"]
TARGET = ROOT / "src/crosshook-native/target/release"
# idle_pss_mb: the hosted baseline (243.05 MB) plus the gate's original ~11 % headroom
# (240 / 215.83); raised from 240 when the Library grid began drawing cover art (YAN-3116).
BUDGETS = {
    "cold_ready_ms": 1000, "warm_ready_ms": 500, "idle_pss_mb": 270,
    "idle_cpu_percent": 0.4, "idle_wakeups_per_s": 4.0,
    "replay_frame_ms": 50, "replay_growth_mb": 30,
    **{f"{scenario}_ms": 100 if scenario == "route_switch" else 50 for scenario in SCENARIOS},
}


def markers(path, pattern, timeout=60, proc=None):
    deadline = time.monotonic() + timeout
    with path.open(errors="replace") as handle:
        while time.monotonic() < deadline:
            start = handle.tell()
            data = handle.read()
            complete = data.rpartition("\n")[0] if not data.endswith("\n") else data
            for line in complete.splitlines():
                if match := re.fullmatch(pattern, line):
                    return tuple(int(value) for value in match.groups())
                if line.startswith("BENCH_ERROR:"):
                    raise RuntimeError(line)
            # Advance past complete records but revisit the partial final write.
            if data and not data.endswith("\n"):
                handle.seek(start)
                handle.read(len(complete) + bool(complete))
            if proc is not None and proc.poll() is not None and not data:
                raise RuntimeError(f"{pattern} missing (exit {proc.returncode}); see {path}")
            time.sleep(0.025)
    raise RuntimeError(f"timed out waiting for {pattern}; see {path}")


def terminate(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=12)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


class Capture:
    def __init__(self, proc, started, stderr, present):
        self.proc, self.started, self.stderr, self.present = proc, started, stderr, present

    def wait(self, pattern):
        return markers(self.stderr, pattern, proc=self.proc)

    def send(self, command):
        self.proc.stdin.write(command.encode("ascii") + b"\n")
        self.proc.stdin.flush()

    def frames(self):
        logs = parse_dir(self.present)
        require_clock(logs)
        return toplevel_frames(logs)

    def ready(self):
        (stamp,) = self.wait(READY)
        if stamp <= self.started or not any(frame.presented_ns == stamp for frame in self.frames()):
            raise RuntimeError("READY does not match a post-launch compositor frame")
        return (stamp - self.started) / 1e6


@contextmanager
def app(binary, root, shim, out, extra):
    bench_guard.require_no_instance()
    env = bench_guard.build_env(root)
    bench_guard.make_dirs(root, env)
    out.mkdir()
    present = out / "present"
    present.mkdir()
    stderr = out / "app.log"
    wayland_lib = os.environ.get("CROSSHOOK_HEADLESS_WAYLAND_LIB")
    preload = f"{shim}:{Path(wayland_lib).resolve()}" if wayland_lib else str(shim)
    env.update(
        CROSSHOOK_BENCH_ROOT=str(root), CROSSHOOK_BENCH_HEADLESS="1",
        CROSSHOOK_BENCH_PRESENT_DIR=str(present), LD_PRELOAD=preload, **extra,
    )
    with stderr.open("wb") as log:
        started = time.monotonic_ns()
        proc = subprocess.Popen(
            [str(binary), *APP_ARGS], env=env, stdin=subprocess.PIPE,
            stdout=log, stderr=log,
        )
        try:
            yield Capture(proc, started, stderr, present)
        finally:
            terminate(proc)
            proc.stdin.close()


@contextmanager
def compositor(work, out):
    runtime = work / "runtime"
    runtime.mkdir(mode=0o700)
    old = os.environ.copy()
    os.environ.update(XDG_RUNTIME_DIR=str(runtime), WAYLAND_DISPLAY="wayland-0", LP_NUM_THREADS="2")
    os.environ.pop("DISPLAY", None)
    env = {**os.environ, "WLR_BACKENDS": "headless", "WLR_HEADLESS_OUTPUTS": "1",
           "WLR_RENDERER": "pixman"}
    try:
        with (out / "cage.log").open("wb") as log:
            proc = subprocess.Popen(["cage", "--", "sleep", "infinity"], env=env,
                                    stdout=log, stderr=log, start_new_session=True)
            try:
                for _ in range(200):
                    if (runtime / "wayland-0").is_socket():
                        break
                    if proc.poll() is not None:
                        raise RuntimeError("Cage failed to start")
                    time.sleep(0.05)
                else:
                    raise RuntimeError("Cage did not create its Wayland socket")
                yield
            finally:
                try:
                    os.killpg(proc.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                terminate(proc)
    finally:
        os.environ.clear()
        os.environ.update(old)


@contextmanager
def host_display():
    """Use the caller's Wayland session; nothing is started or torn down."""
    runtime, display = os.environ.get("XDG_RUNTIME_DIR"), os.environ.get("WAYLAND_DISPLAY")
    if not display:
        raise RuntimeError("--display host needs WAYLAND_DISPLAY (run inside a Wayland session)")
    socket = Path(display) if os.path.isabs(display) else Path(runtime or "") / display
    if not runtime and not os.path.isabs(display) or not socket.is_socket():
        raise RuntimeError(f"--display host: Wayland socket {socket} does not exist")
    yield


def display_context(args, work, out):
    return host_display() if args.display == "host" else compositor(work, out)


def configure(args):
    """Resolve the renderer default per display and set the app's renderer flag."""
    if args.renderer is None:
        args.renderer = "auto" if args.display == "host" else "lavapipe"
    APP_ARGS[:] = [] if args.renderer == "auto" else ["--renderer", args.renderer]


def materialize(generator, fixture, root):
    subprocess.run([str(generator), "materialize", "--from", str(fixture), "--root", str(root)],
                   check=True, timeout=30)


def child(args):
    results = args.out / "startup.jsonl"
    index = len(results.read_text().splitlines()) if results.exists() else 0
    root = args.root / ("warm" if args.warm else f"cold-{index}")
    env = {"CROSSHOOK_BENCH_EXIT": "1"}
    if args.inject_startup:
        env["CROSSHOOK_BENCH_INJECT_STARTUP"] = "1"
    with app(args.binary, root, args.shim, args.out / f"sample-{index}", env) as run:
        run.wait(r"BENCH_CLOCK_FLOOR (\d+) 1")
        sample = run.ready()
        if run.proc.wait(timeout=12) != 0:
            raise RuntimeError("native benchmark did not exit cleanly")
    with results.open("a") as handle:
        print(json.dumps(sample), file=handle)


def startup(args, roots, shim, out, warm, inject=False):
    out.mkdir()
    argv = [sys.executable, __file__, "--child", "--binary", str(args.binary), "--out", str(out),
            "--root", str(roots), "--shim", str(shim), "--display", args.display,
            "--renderer", args.renderer]
    if warm:
        argv += ["--warm"]
        with app(args.binary, roots / "warm", shim, out / "warmup", {"CROSSHOOK_BENCH_EXIT": "1"}) as run:
            run.ready()
            if run.proc.wait(timeout=12) != 0:
                raise RuntimeError("native warmup did not exit cleanly")
    if inject:
        argv += ["--inject-startup"]
    subprocess.run(["hyperfine", "--shell=none", "--show-output", "--runs", str(args.runs),
                    "--export-json", str(out / "hyperfine.json"), shlex.join(argv)],
                   check=True, timeout=90 * args.runs)
    samples = [json.loads(line) for line in (out / "startup.jsonl").read_text().splitlines()]
    if len(samples) != args.runs:
        raise RuntimeError("missing startup samples")
    return samples


def pss_mb(pids):
    return sum(read_proc_memory(pid).pss_kb for pid in pids) / 1024


def idle_memory_sample(pid):
    pids = process_tree(pid)
    pss = pss_mb(pids)
    try:
        breakdown = process_memory_breakdown_mb(pids)
    except (OSError, ValueError):
        # A missing mapping breakdown must not change the smaps_rollup PSS gate.
        breakdown = None
    return pss, breakdown


def idle(args, root, shim, out, inject=False):
    env = {"CROSSHOOK_BENCH_NATIVE_IDLE": "1"}
    log_filter = os.environ.get("RUST_LOG")
    if log_filter is not None:
        env["RUST_LOG"] = ",".join(filter(None, (log_filter, "crosshook_ui::app=info")))
    if inject:
        env["CROSSHOOK_BENCH_INJECT_IDLE"] = "1"
    with app(args.binary, root, shim, out, env) as run:
        run.ready()
        # The production logger writes to the isolated store. Read the startup
        # record before a verbose log can rotate during the idle window.
        adapter = parse_adapter_log(root / "data/crosshook/logs/crosshook.log")
        time.sleep(20)
        pid = run.proc.pid
        start_ns = time.monotonic_ns()
        procs = process_tree(pid)
        pss_start, memory_start = idle_memory_sample(pid)
        buckets = []
        seconds = args.idle_seconds
        # On the host the idle window also samples GPU wake and battery discharge.
        sampler = IdleSampler() if args.display == "host" else None
        with (sampler or nullcontext()), (out / "pidstat.txt").open("w") as log:
            cpu = subprocess.Popen(["pidstat", "-u", "-p", ",".join(map(str, sorted(procs))),
                                    str(seconds), "1"], stdout=log, env={**os.environ, "LC_ALL": "C"})
            try:
                wakeups = None
                if not args.skip_wakeups:
                    # Match the original G7 process-tree filter so the absolute
                    # wakeup budget uses the same accounting as the spike.
                    expression = " || ".join(f"pid == {pid}" for pid in sorted(procs))
                    command = ["perf", "stat", "-I", "1000", "-x,", "-a", "-e", "sched:sched_wakeup",
                               "--filter", expression, "--", "sleep", str(seconds)]
                    if args.perf_sudo:
                        command[:0] = ["sudo", "-n"]
                    measured = subprocess.run(command, capture_output=True, text=True, timeout=seconds + 15)
                    (out / "perf-stat.txt").write_text(measured.stderr)
                    measured.check_returncode()
                    buckets = parse_wakeups(measured.stderr, seconds)
                    wakeups = sum(buckets) / seconds
                if cpu.wait(timeout=seconds + 10) != 0:
                    raise RuntimeError("pidstat failed")
            finally:
                terminate(cpu)
        if run.proc.poll() is not None:
            raise RuntimeError("app exited during the idle sample")
        total_cpu = parse_cpu((out / "pidstat.txt").read_text(), procs)
        end_ns = start_ns + seconds * 1_000_000_000
        stamps = [f.presented_ns for f in run.frames() if start_ns <= f.presented_ns <= end_ns]
        pss_end, memory_end = idle_memory_sample(pid)
        extra = {"idle_host": sampler.result()} if sampler else {}
        samples = {
            **extra,
            "idle_pss_mb": [pss_start, pss_end],
            "idle_memory_mb": [memory_start, memory_end],
            "idle_cpu_percent": [total_cpu],
            "idle_wakeups_per_s": [] if wakeups is None else [wakeups],
            "idle_wakeup_buckets": buckets,
            "idle_periodic_present": periodic(stamps, start_ns, end_ns),
            "idle_sustained_wakeups": len(buckets) >= 10
            and sum(count > 0 for count in buckets) >= len(buckets) * 0.9,
        }
        return samples, adapter


def parse_wakeups(output, seconds):
    rows = [line.split(",") for line in output.splitlines() if ",sched:sched_wakeup," in line]
    timed_counts = [(float(row[0]), int(row[1])) for row in rows]
    if len(timed_counts) < seconds or timed_counts[-1][0] < seconds * 0.95:
        raise RuntimeError("perf did not cover the idle sample")
    return [count for _, count in timed_counts]


def parse_cpu(output, pids):
    lines = [line.split() for line in output.splitlines()]
    rows = [row for row in lines if row and row[0] == "Average:"]
    heading = next((row[row.index("PID") - 1:] for row in lines if "PID" in row and "%CPU" in row), [])
    # Drop any time-of-day columns while retaining the positional relationship
    # to the summary row, which starts with Average: and UID.
    if heading and heading[0] == "UID":
        heading.insert(0, "Average:")
    if "PID" not in heading or "%CPU" not in heading:
        raise RuntimeError("pidstat output lacks CPU columns")
    pid_col, cpu_col = heading.index("PID"), heading.index("%CPU")
    observed = {int(row[pid_col]): float(row[cpu_col]) for row in rows
                if len(row) > cpu_col and row[pid_col].isdigit()}
    if not pids <= observed.keys():
        raise RuntimeError("pidstat output is missing idle processes")
    return sum(observed[pid] for pid in pids)


def periodic(stamps, start_ns, end_ns):
    """Detect a sustained cadence in idle presentations; transient frames are allowed."""
    intervals = [(b - a) / 1e6 for a, b in zip(stamps, stamps[1:])]
    if len(intervals) < 8:
        return False
    median = statistics.median(intervals)
    regular = [value for value in intervals if abs(value - median) <= max(2.0, median * 0.08)]
    return len(regular) >= len(intervals) * 0.75 and sum(regular) >= (end_ns - start_ns) / 2e6


def interactions(args, root, shim, out):
    with app(args.binary, root, shim, out, {"CROSSHOOK_BENCH_CONTROL": "1"}) as run:
        run.ready()
        # READY intentionally precedes cover decoding. Let the initial grid
        # settle before timing input, as the hardware driver does.
        time.sleep(3)
        values = {}
        tag = 2
        for scenario in SCENARIOS:
            events = []
            for _ in range(args.runs):
                run.send(scenario)
                (start,) = run.wait(rf"BENCH_INPUT {tag} (\d+)")
                (end,) = run.wait(rf"BENCH_PRESENT {tag} (\d+)")
                if end <= start:
                    raise RuntimeError(f"presentation precedes input for {scenario}")
                events.append((end - start) / 1e6)
                tag += 1
            values[f"{scenario}_ms"] = events
        return values


def replay(args, root, shim, out):
    env = {"CROSSHOOK_BENCH_SCENARIO": "replay_scroll",
           "CROSSHOOK_BENCH_LOG": str(root / "logs/launch-50k.log")}
    with app(args.binary, root, shim, out, env) as run:
        run.ready()
        run.wait(r"BENCH_BEGIN (\d+) replay_scroll")
        time.sleep(3)
        before = memory_median(run.proc.pid)
        run.send("GO")
        (start,) = run.wait(REPLAY_START)
        (end,) = run.wait(REPLAY_DONE)
        (presented,) = run.wait(r"BENCH_PRESENT 2 (\d+)")
        if presented < end:
            raise RuntimeError("final console frame precedes replay completion")
        frames = frame_intervals_ms(run.frames(), start, presented)
        if len(frames) < MIN_ITERATION_INTERVALS:
            raise RuntimeError(
                f"CAPTURE_TOO_SHORT: replay_scroll: {len(frames)} frame intervals, "
                f"need {MIN_ITERATION_INTERVALS}"
            )
        after = memory_median(run.proc.pid)
        return {"replay_frame_ms": frames, "replay_growth_mb": [max(0, after - before)]}


def memory_median(pid):
    samples = []
    for _ in range(5):
        samples.append(pss_mb(process_tree(pid)))
        time.sleep(0.1)
    return statistics.median(samples)


def compare(samples, baseline):
    failures = []
    for signal_name in ("idle_periodic_present", "idle_sustained_wakeups"):
        if samples[signal_name]:
            failures.append(signal_name)
    medians = {}
    for metric, budget in BUDGETS.items():
        values = samples[metric]
        if not values:
            if metric == "idle_wakeups_per_s":
                continue
            raise RuntimeError(f"no samples for {metric}")
        median = statistics.median(values)
        medians[metric] = median
        absolute = sorted(values)[math.ceil(len(values) * 0.95) - 1] if metric.endswith("_ms") else median
        reference = baseline.get(metric)
        if absolute > budget or (reference and median > reference * 1.10):
            failures.append(metric)
    return medians, failures


def attempt(args, work, out, shim, fixture, baseline):
    work.mkdir()
    out.mkdir()
    for key in ("warm", "idle", "interactions", "replay", *(f"cold-{i}" for i in range(args.runs))):
        materialize(args.generator, fixture, work / key)
    # The G2 warm-up also initializes the shared compositor and session services.
    # G1 still launches against a fresh app cache on every sample.
    warm = startup(args, work, shim, out / "warm", True)
    cold = startup(args, work, shim, out / "cold", False)
    idle_samples, adapter = idle(args, work / "idle", shim, out / "idle")
    values = {
        "cold_ready_ms": cold,
        "warm_ready_ms": warm,
        **idle_samples,
        **interactions(args, work / "interactions", shim, out / "interactions"),
        **replay(args, work / "replay", shim, out / "replay"),
    }
    medians, failures = compare(values, baseline)
    return {"samples": values, "medians": medians, "failures": failures, "adapter": adapter}


def write(path, data):
    path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")


def main(args):
    args.out.mkdir(parents=True, exist_ok=False)
    baseline = json.loads(args.baseline.read_text())["medians"] if args.baseline else {}
    if args.baseline and (
        baseline.keys() != BUDGETS.keys()
        or any(type(value) not in (int, float) or not math.isfinite(value) or value < 0
               for value in baseline.values())
    ):
        raise ValueError("runner baseline must specify one nonnegative median for each gate metric")
    report = {
        "budgets": BUDGETS, "baseline": baseline, "attempts": [], "status": "failed",
        "display": args.display, "renderer": args.renderer,
        "compositor": (os.environ.get("XDG_CURRENT_DESKTOP") or "unknown") if args.display == "host"
        else "cage-headless-pixman",
        "kernel": os.uname().release, "architecture": os.uname().machine,
        "startup_runs": args.runs, "idle_seconds": args.idle_seconds,
    }
    try:
        with tempfile.TemporaryDirectory(prefix="crosshook-bench-headless-") as directory:
            work = Path(directory)
            fixture = work / "fixture"
            subprocess.run([str(args.generator), "--seed", "42", "--out", str(fixture)],
                           check=True, timeout=60)
            shim = builder(work)
            with display_context(args, work, args.out):
                for index in range(1, 3):
                    try:
                        result = attempt(args, work / f"attempt-{index}", args.out / f"attempt-{index}",
                                         shim, fixture, baseline)
                    except (RuntimeError, OSError, ValueError, subprocess.SubprocessError) as error:
                        result = {"error": str(error), "failures": ["capture"]}
                    report["attempts"].append(result)
                    if not result["failures"]:
                        report["status"] = "partial" if args.skip_wakeups else "passed"
                        break
                if args.verify_regressions and report["status"] == "passed":
                    verify_regressions(args, work, shim, report, result["medians"])
    except Exception as error:
        report["status"] = "failed"
        report["error"] = str(error)
        raise
    finally:
        write(args.out / "results.json", report)
    return int(report["status"] == "failed")


def builder(work):
    build_dir = work / "shim"
    build_dir.mkdir()
    return build(build_dir, "native").path


def verify_regressions(args, work, shim, report, normal):
    reference = report["attempts"][-1]["samples"]
    roots = work / f"attempt-{len(report['attempts'])}"
    injected_start = startup(args, roots, shim, args.out / "injected-startup", True, inject=True)
    injected_idle, _ = idle(args, roots / "idle", shim, args.out / "injected-idle", inject=True)
    _, starts = compare({**reference, "warm_ready_ms": injected_start}, normal)
    _, idles = compare({**reference, **injected_idle}, normal)
    report["negative_controls"] = {"startup": starts, "idle": idles}
    if "warm_ready_ms" not in starts or "idle_periodic_present" not in idles:
        raise RuntimeError("performance gate did not reject both injected regressions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=lambda path: Path(path).resolve(), required=True)
    parser.add_argument("--binary", type=Path, default=TARGET / "crosshook-ui")
    parser.add_argument("--generator", type=Path, default=TARGET / "examples/bench_fixtures")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--runs", type=int, default=10, choices=range(2, 21, 2))
    parser.add_argument("--idle-seconds", type=int, default=60, choices=range(1, 61))
    parser.add_argument("--display", choices=DISPLAYS, default="headless",
                        help="headless: private Cage with pixman; host: the current Wayland session")
    parser.add_argument("--renderer", choices=RENDERERS,
                        help="app renderer (default lavapipe headless, auto on the host)")
    parser.add_argument("--perf-sudo", action="store_true")
    parser.add_argument("--skip-wakeups", action="store_true")
    parser.add_argument("--verify-regressions", action="store_true")
    parser.add_argument("--child", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--root", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--shim", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--warm", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--inject-startup", action="store_true", help=argparse.SUPPRESS)
    options = parser.parse_args()
    configure(options)
    if options.child:
        child(options)
    else:
        sys.exit(main(options))
