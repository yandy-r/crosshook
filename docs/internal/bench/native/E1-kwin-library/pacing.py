"""Per-iteration scroll pacing from the wlpresent shim logs of a G4 run (YAN-2692 analysis).

The runner pools each scenario's iterations into one G4.csv row and keeps the discard rate only as
an abort check (DISCARD_RATE above 5 %). This prints, per iteration, the frame intervals of the
scroll span, how many exceed 1.5 refresh periods (a missed vblank), the span's p95 and the share
of toplevel commits the compositor discarded. The span is the longest run of presented frames
with no gap above 100 ms: the 3 s timed scroll plus its tail and the priming notch's frame, so it
can hold one interval more than the runner's window.

Usage: python3 -I pacing.py <run output dir> [<refresh Hz>]  (the dir holding raw/<run_id>/present)
"""
import csv
import glob
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[5] / "scripts/bench"))
from bench_present import discard_rate, parse_dir, toplevel_frames  # noqa: E402

GAP_NS = 100_000_000


def span(frames):
    best, start = (0, 0), 0
    for i in range(1, len(frames)):
        if frames[i].presented_ns - frames[i - 1].presented_ns > GAP_NS:
            start = i
        if i - start > best[1] - best[0]:
            best = (start, i)
    return best


def main(run_dir: str, refresh_hz: float) -> None:
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(["scenario", "iteration", "intervals", "over_1_5x", "over_percent", "p95_ms", "discard_percent"])
    for path in sorted(glob.glob(f"{run_dir}/raw/*/present/G4/*/iter-*")):
        logs = parse_dir(Path(path))
        frames = toplevel_frames(logs)
        first, last = span(frames)
        intervals = sorted((frames[i].presented_ns - frames[i - 1].presented_ns) / 1e6
                           for i in range(first + 1, last + 1))
        over = sum(value > 1.5 * 1000 / refresh_hz for value in intervals)
        discard = discard_rate(logs, frames[first].presented_ns - 10_000_000, frames[last].presented_ns)
        out.writerow([Path(path).parent.name, Path(path).name.removeprefix("iter-"), len(intervals), over,
                      f"{100 * over / len(intervals):.2f}", f"{intervals[int(0.95 * len(intervals))]:.2f}",
                      f"{100 * discard:.2f}"])


if __name__ == "__main__":
    main(sys.argv[1], float(sys.argv[2]) if len(sys.argv) > 2 else 180.06)
