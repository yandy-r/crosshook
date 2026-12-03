"""G6: UI-thread stalls from the native UI's bench-only update-timing log (stdlib only).

With `CROSSHOOK_BENCH=1` and `CROSSHOOK_BENCH_STALL_LOG=<absolute path>`, crosshook-ui times every
view-model update on gpui's foreground thread (`bridge::stall::time_update`, release builds too) and
appends one line per update slower than 16 ms. The file starts with a header written when the
producer arms, so a missing or headerless file means the producer never ran, never zero stalls:

    # crosshook-bench-stalls/1 threshold_us=16000
    <end CLOCK_MONOTONIC ns> <elapsed µs> <update label>
    # cap                      (after 10,000 stall lines; nothing follows)

G6 counts stalls over 16 ms and over 50 ms in every launch of its scripted session and records each
stall in `observations/G6-stalls.csv`.
"""
from __future__ import annotations

import csv
import io
import os
import re
import stat
from dataclasses import dataclass
from pathlib import Path

from bench_capture import CaptureError
from bench_provenance import write_observation

ENV = "CROSSHOOK_BENCH_STALL_LOG"
INJECT_ENV = "CROSSHOOK_BENCH_INJECT_STALL_MS"
LOG_NAME = "stalls.log"
HEADER = "# crosshook-bench-stalls/1 threshold_us=16000"
CAP = "# cap"
THRESHOLD_US = 16_000
SEVERE_US = 50_000
MAX_BYTES = 4 << 20  # 10,000 lines of at most ~230 bytes, with room
_LINE = re.compile(r"(\d{1,20}) (\d{1,12}) ([A-Za-z0-9_:<>,]{1,200})")
OBSERVATION_COLUMNS = ("scenario", "iteration", "end_ns", "elapsed_ms", "label")


@dataclass(frozen=True)
class Stall:
    end_ns: int
    elapsed_us: int
    label: str


@dataclass(frozen=True)
class StallLog:
    stalls: tuple[Stall, ...]
    capped: bool


def parse(text: str, source: str = LOG_NAME) -> StallLog:
    """Strict parse: the header first, then stall lines above the threshold, then at most a cap line."""
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()  # the final newline
    else:
        raise CaptureError(f"STALL_LOG_INCOMPLETE: {source} does not end with a newline")
    if not lines or lines[0] != HEADER:
        raise CaptureError(f"STALL_LOG_MALFORMED: {source} does not start with the stall-log header")
    stalls, capped = [], False
    for number, line in enumerate(lines[1:], start=2):
        if capped:
            raise CaptureError(f"STALL_LOG_MALFORMED: {source} line {number} follows the cap")
        if line == CAP:
            capped = True
            continue
        match = _LINE.fullmatch(line)
        if match is None:
            raise CaptureError(f"STALL_LOG_MALFORMED: {source} line {number} is not `<ns> <us> <label>`")
        stall = Stall(int(match.group(1)), int(match.group(2)), match.group(3))
        if stall.elapsed_us <= THRESHOLD_US:
            raise CaptureError(f"STALL_LOG_MALFORMED: {source} line {number} is not above 16 ms")
        stalls.append(stall)
    return StallLog(tuple(stalls), capped)


def read(path: Path) -> StallLog:
    """Read one launch's log; a missing, oversized or non-regular file is an error, never zero stalls."""
    try:
        with open(path, "rb", opener=lambda p, flags: os.open(p, flags | os.O_NOFOLLOW | os.O_NONBLOCK)) as handle:
            if not stat.S_ISREG(os.fstat(handle.fileno()).st_mode):
                raise CaptureError(f"STALL_LOG_UNREADABLE: {path.name} is not a regular file")
            data = handle.read(MAX_BYTES + 1)
    except FileNotFoundError:
        raise CaptureError(f"STALL_LOG_MISSING: {path.parent.name}/{path.name} was not written; the binary "
                           "lacks the G6 producer or it did not arm") from None
    except OSError as error:
        raise CaptureError(f"STALL_LOG_UNREADABLE: {path.name}: {error.strerror}") from error
    if len(data) > MAX_BYTES:
        raise CaptureError(f"STALL_LOG_TOO_LARGE: {path.name} is over {MAX_BYTES} bytes")
    return parse(data.decode("ascii", "replace"), path.name)


@dataclass(frozen=True)
class LaunchStalls:
    scenario: str
    iteration: int
    log: StallLog
    duration_s: float  # launch to stop, wall time


def summarize(launches: list[LaunchStalls]) -> dict:
    """The G6 row: stalls over 16 ms and over 50 ms in every launch, and the observed wall time.

    A capped log means stalls went uncounted, so the row is `partial`, never `captured`.
    """
    stalls = [stall for launch in launches for stall in launch.log.stalls]
    return {"stalls_over_16ms": len(stalls),
            "stalls_over_50ms": sum(stall.elapsed_us > SEVERE_US for stall in stalls),
            "duration_s": round(sum(launch.duration_s for launch in launches), 3),
            "status": "partial" if any(launch.log.capped for launch in launches) else "captured"}


def observation_text(launches: list[LaunchStalls]) -> str:
    out = io.StringIO()
    writer = csv.DictWriter(out, fieldnames=OBSERVATION_COLUMNS, lineterminator="\n")
    writer.writeheader()
    for launch in launches:
        for stall in launch.log.stalls:
            writer.writerow({"scenario": launch.scenario, "iteration": launch.iteration, "end_ns": stall.end_ns,
                             "elapsed_ms": f"{stall.elapsed_us / 1000:.3f}", "label": stall.label})
    return out.getvalue()


def write_observations(env: dict[str, str], launches: list[LaunchStalls]) -> Path:
    """Write `observations/G6-stalls.csv` beside the shim logs; `finalize_raw` seals it."""
    return write_observation(env, "G6-stalls.csv", observation_text(launches))
