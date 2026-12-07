"""The headless gate's go-started log replays: the frame window they share and the console throughput step.

`bench_headless` passes its app launcher in, so this module never imports it back.
"""
from __future__ import annotations

import time

from bench_collect import MIN_ITERATION_INTERVALS
from bench_present import frame_intervals_ms

REPLAY_START = r"BENCH_REPLAY (\d+) start 50000"
REPLAY_DONE = r"BENCH_REPLAY (\d+) done 50000"
# The frame the app tags once the view consumed the replay's last lines.
REPLAY_PRESENTED = r"BENCH_PRESENT 2 (\d+)"
CONSOLE_THROUGHPUT = "console_throughput"
# `BENCH_CONSOLE_RING <ns> <lines> <bytes> <appended>`: what the production console's ring kept
# after the replay, and every line it took (kept plus evicted).
CONSOLE_RING = r"BENCH_CONSOLE_RING (\d+) (\d+) (\d+) (\d+)"
REPLAY_LINES = 50_000
# The console's per-session bound (YAN-803): the newest 10,000 lines, `DEFAULT_MAX_LINES` in
# crosshook-widgets' `virtual/ring.rs`.
CONSOLE_MAX_LINES = 10_000
# 50,000 fixture lines at 5,000 lines/s: the 10 s log flood of the console acceptance (also the
# app's `MAX_RATE`, pinned here so the step never depends on that default).
CONSOLE_RATE = 5000
SETTLE_S = 3


def replay_window(run, scenario):
    """Frame intervals from the replay's first line to the frame that drew its last one."""
    (start,) = run.wait(REPLAY_START)
    (end,) = run.wait(REPLAY_DONE)
    (presented,) = run.wait(REPLAY_PRESENTED)
    if presented < end:
        raise RuntimeError(f"{scenario}: final console frame precedes replay completion")
    frames = frame_intervals_ms(run.frames(), start, presented)
    if len(frames) < MIN_ITERATION_INTERVALS:
        raise RuntimeError(
            f"CAPTURE_TOO_SHORT: {scenario}: {len(frames)} frame intervals, "
            f"need {MIN_ITERATION_INTERVALS}"
        )
    return frames


def console_ring(run):
    """The lines and MiB the console kept. A lost line or a ring past its line bound fails the capture."""
    _, lines, size, appended = run.wait(CONSOLE_RING)
    if appended != REPLAY_LINES:
        raise RuntimeError(f"{CONSOLE_THROUGHPUT}: the console took {appended} of {REPLAY_LINES} lines")
    if not 0 < lines <= CONSOLE_MAX_LINES:
        raise RuntimeError(f"{CONSOLE_THROUGHPUT}: the console kept {lines} lines, bound {CONSOLE_MAX_LINES}")
    return lines, size / (1024 * 1024)


def console_throughput(launch, args, root, shim, out):
    """G8 console throughput: the replay fed to the production console through a `SessionFeed`."""
    env = {"CROSSHOOK_BENCH_SCENARIO": CONSOLE_THROUGHPUT,
           "CROSSHOOK_BENCH_LOG": str(root / "logs/launch-50k.log"),
           "CROSSHOOK_BENCH_LOG_RATE": str(CONSOLE_RATE)}
    with launch(args.binary, root, shim, out, env) as run:
        run.ready()
        run.wait(rf"BENCH_BEGIN (\d+) {CONSOLE_THROUGHPUT}")
        time.sleep(SETTLE_S)
        run.send("GO")
        frames = replay_window(run, CONSOLE_THROUGHPUT)
        lines, size_mb = console_ring(run)
        return {"console_frame_ms": frames, "console_retained_mb": [size_mb],
                "console_retained_lines": [lines]}
