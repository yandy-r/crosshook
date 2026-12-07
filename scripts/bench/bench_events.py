"""Live reader for the app's `BENCH_*` stderr markers (bench mode only).

Wire contract, one integer-only line per marker:
  BENCH_BEGIN <ns> <scenario>
  BENCH_MARK <ns> <scenario> <seq> <phase> <t_perf_us>
  BENCH_CLOCK <ns> <seq> <t_perf_us>
  BENCH_REPLAY <ns> start|done <lines>
  BENCH_CLOCK_FLOOR <ns> <floor_us>
  BENCH_CONSOLE <ns> <win_w> <win_h> <x> <y> <w> <h>
  BENCH_ERROR: <text>
Every other line is discarded. A malformed `BENCH_*` line is recorded, never guessed at.

`BENCH_CLOCK_FLOOR` and `BENCH_CONSOLE` describe the app rather than a trial, so an app may send
them before READY (`bench_capture.ready` keeps those lines for the reader):
  - `BENCH_CLOCK_FLOOR`: the resolution of the app's `t_perf_us` clock. Classic sends none and
    gets the 1 ms `performance.now()` floor; a native app on CLOCK_MONOTONIC sends 1.
  - `BENCH_CONSOLE`: the console log's bounds in window-local logical pixels at the given window
    size, sent again whenever they change. The first one must come before READY (READY follows
    painted frames, so the layout exists): the runner decides once, right after READY, whether
    the app reports its console. Such an app is aimed at its console's centre; Classic sends
    none and keeps the runner's fixed console cursor.
"""
from __future__ import annotations

import re
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass

from bench_capture import CaptureError

LINE_CAP = 65536
G5_SCENARIOS = frozenset({"search", "toggle_favorite", "toggle_optimization", "dpad", "route_switch",
                          "health_table", "library_search", "library_gamepad"})
# G4 scenarios whose app reports readiness with BENCH_BEGIN (the native Library ones send only that).
G4_BEGIN_SCENARIOS = frozenset({"health_scroll", "library_grid", "library_list"})
# Native-only scenarios only the headless gate (bench_headless.py) drives: no hardware driver and no
# Classic probe. `console_throughput` feeds the production console through a SessionFeed (YAN-2718).
HEADLESS_SCENARIOS = frozenset({"console_throughput"})
SCENARIOS = G5_SCENARIOS | {"replay_scroll"} | G4_BEGIN_SCENARIOS | HEADLESS_SCENARIOS
REPLAY_PHASES = frozenset({"console_hidden", "follow_on", "follow_off"})
HEALTH_PHASES = frozenset({"health_ready", "health_rows_too_few"})
STATUS_PHASES = REPLAY_PHASES | HEALTH_PHASES
PHASES = frozenset({"armed", "render", "focus_lost"}) | STATUS_PHASES
# Mirror `healthTable.ts`: the live table must show this many rows within this many seconds.
HEALTH_MIN_ROWS = 300
HEALTH_WAIT_S = 60
REPLAY_KINDS = ("start", "done")
REPLAY_MAX_LINES = 50000
CLOCK_FLOOR_MAX_US = 1000  # coarser than performance.now() cannot support a frame-level mapping
WINDOW_MAX_PX = 16384
MARKER_FIELDS = {"BENCH_BEGIN": 3, "BENCH_MARK": 6, "BENCH_CLOCK": 4, "BENCH_REPLAY": 4,
                 "BENCH_CLOCK_FLOOR": 3, "BENCH_CONSOLE": 8}
_INT = re.compile(r"-?[0-9]+")


@dataclass(frozen=True)
class Begin:
    ns: int
    scenario: str


@dataclass(frozen=True)
class Mark:
    ns: int
    scenario: str
    seq: int
    phase: str
    t_perf_us: int


@dataclass(frozen=True)
class ClockSample:
    ns: int
    seq: int
    t_perf_us: int


@dataclass(frozen=True)
class ReplayEvent:
    """A `BENCH_REPLAY` marker: when the replay `start`ed or was `done`, and its line count."""
    ns: int
    lines: int


@dataclass(frozen=True)
class ClockFloor:
    """A `BENCH_CLOCK_FLOOR` marker: the app's `t_perf_us` resolution."""
    ns: int
    floor_us: int


@dataclass(frozen=True)
class ConsoleBounds:
    """A `BENCH_CONSOLE` marker: the console log's window-local bounds at a window size."""
    ns: int
    win_w: int
    win_h: int
    x: int
    y: int
    w: int
    h: int

    def centre(self) -> tuple[int, int]:
        return self.x + self.w // 2, self.y + self.h // 2


@dataclass(frozen=True)
class _Replay:
    kind: str
    event: ReplayEvent


class EventReader:
    """Reads `stream` on a daemon thread and exposes the parsed markers.

    `initial` carries bytes the caller already read past READY so none are lost.
    """

    def __init__(self, stream, launch_ns: int, clock: Callable[[], int] = time.monotonic_ns,
                 initial: bytes = b""):
        self._stream = stream
        self._launch_ns = launch_ns
        self._clock = clock
        self._cond = threading.Condition()
        self._begin: Begin | None = None
        self._marks: dict[tuple[str, int, str], Mark] = {}
        self._focus_lost: list[Mark] = []  # every blur is kept: a later one must not hide behind an earlier one
        self._status_marks: list[Mark] = []
        self._replay: dict[str, ReplayEvent] = {}
        self._clocks: list[ClockSample] = []
        self._floor: ClockFloor | None = None
        self._consoles: list[ConsoleBounds] = []
        self._errors: list[str] = []
        self._eof = False
        self._closed = False
        # Complete lines the caller already read (READY's chunk and the app markers before it)
        # are parsed now, so a marker sent before READY is visible as soon as launch returns.
        head, sep, initial = initial.rpartition(b"\n")
        for line in head.split(b"\n") if sep else ():
            if len(line) > LINE_CAP:
                self._record("UNBOUNDED_STDERR_LINE")
            else:
                self._handle(line.decode("utf-8", errors="replace").rstrip("\r"))
        self._thread = threading.Thread(target=self._run, args=(initial,), daemon=True)
        self._thread.start()

    # -- reader thread --------------------------------------------------------------------------
    def _run(self, pending: bytes) -> None:
        discarding = False  # inside an over-cap line: drop bytes up to its newline
        read = getattr(self._stream, "read1", self._stream.read)
        try:
            while not self._closed:
                while b"\n" in pending:
                    line, pending = pending.split(b"\n", 1)
                    if discarding:
                        discarding = False
                    elif len(line) > LINE_CAP:
                        self._record("UNBOUNDED_STDERR_LINE")
                    else:
                        self._handle(line.decode("utf-8", errors="replace").rstrip("\r"))
                if discarding:
                    pending = b""
                elif len(pending) > LINE_CAP:
                    self._record("UNBOUNDED_STDERR_LINE")
                    pending, discarding = b"", True
                chunk = read(LINE_CAP)
                if not chunk:
                    break
                pending += chunk
            if pending and not discarding and not self._closed:
                self._handle(pending.decode("utf-8", errors="replace").rstrip("\r"))
        except (OSError, ValueError):
            pass
        finally:
            with self._cond:
                self._eof = True
                self._cond.notify_all()

    def _record(self, error: str) -> None:
        with self._cond:
            self._errors.append(error)
            self._cond.notify_all()

    def _handle(self, text: str) -> None:
        if text.startswith("BENCH_ERROR:"):
            self._record(text)
            return
        fields = text.split()
        kind = fields[0] if fields else ""
        if kind not in MARKER_FIELDS:
            return
        try:
            record = self._parse(kind, fields)
        except ValueError:
            self._record("BENCH_EVENT_MALFORMED: " + text[:80])
            return
        with self._cond:
            if isinstance(record, _Replay):
                problem = self._replay_problem(record)
                if problem:
                    self._errors.append(f"BENCH_EVENT_MALFORMED: {problem}: {text[:80]}")
                else:
                    self._replay[record.kind] = record.event
            elif isinstance(record, Begin):
                self._begin = self._begin or record
            elif isinstance(record, ClockFloor):
                if self._floor is not None and self._floor.floor_us != record.floor_us:
                    self._errors.append("BENCH_EVENT_MALFORMED: conflicting clock floor: " + text[:80])
                self._floor = self._floor or record
            elif isinstance(record, ConsoleBounds):
                self._consoles.append(record)
            elif isinstance(record, Mark) and record.phase in STATUS_PHASES:
                self._status_marks.append(record)
            elif isinstance(record, Mark) and record.phase == "focus_lost":
                self._focus_lost.append(record)
            elif isinstance(record, Mark):
                self._marks.setdefault((record.scenario, record.seq, record.phase), record)
            else:
                self._clocks.append(record)
            self._cond.notify_all()

    def _replay_problem(self, record: _Replay) -> str:
        """Why `record` breaks the once-each, start-before-done contract, or "" (caller holds the lock)."""
        if record.kind in self._replay:
            return f"duplicate replay {record.kind}"
        start = self._replay.get("start")
        if record.kind == "done" and (start is None or record.event.ns <= start.ns):
            return "replay done without an earlier start"
        return ""

    def _number(self, token: str, minimum: int = 0) -> int:
        if not _INT.fullmatch(token):
            raise ValueError(token)
        value = int(token)
        if value < minimum:
            raise ValueError(token)
        return value

    def _parse(self, kind: str, fields: list[str]):
        if len(fields) != MARKER_FIELDS[kind]:
            raise ValueError("field count")
        ns = self._number(fields[1])
        if not self._launch_ns <= ns <= self._clock():
            raise ValueError("ns outside the launch window")
        if kind == "BENCH_CLOCK_FLOOR":
            floor_us = self._number(fields[2], minimum=1)
            if floor_us > CLOCK_FLOOR_MAX_US:
                raise ValueError("clock floor")
            return ClockFloor(ns, floor_us)
        if kind == "BENCH_CONSOLE":
            return self._console(ns, [self._number(token) for token in fields[2:]])
        if kind == "BENCH_REPLAY":
            if fields[2] not in REPLAY_KINDS:
                raise ValueError("replay kind")
            lines = self._number(fields[3])
            if lines > REPLAY_MAX_LINES:
                raise ValueError("replay lines")
            return _Replay(fields[2], ReplayEvent(ns, lines))
        if kind == "BENCH_CLOCK":
            return ClockSample(ns, self._number(fields[2]), self._number(fields[3]))
        if fields[2] not in SCENARIOS:
            raise ValueError("scenario")
        if kind == "BENCH_BEGIN":
            return Begin(ns, fields[2])
        if fields[4] not in PHASES:
            raise ValueError("phase")
        return Mark(ns, fields[2], self._number(fields[3]), fields[4], self._number(fields[5]))

    @staticmethod
    def _console(ns: int, values: list[int]) -> ConsoleBounds:
        bounds = ConsoleBounds(ns, *values)
        if not (0 < bounds.win_w <= WINDOW_MAX_PX and 0 < bounds.win_h <= WINDOW_MAX_PX):
            raise ValueError("console window size")
        if bounds.w < 1 or bounds.h < 1 or bounds.x + bounds.w > bounds.win_w or bounds.y + bounds.h > bounds.win_h:
            raise ValueError("console bounds outside the window")
        return bounds

    # -- runner API -----------------------------------------------------------------------------
    def _wait(self, found: Callable[[], object | None], timeout_s: float, code: str, detail: str = ""):
        suffix = f": {detail}" if detail else ""
        deadline = time.monotonic() + timeout_s
        with self._cond:
            while True:
                if self._errors:
                    raise CaptureError(self._errors[0])
                result = found()
                if result is not None:
                    return result
                if self._eof or self._closed:
                    raise CaptureError("EVENT_STREAM_ENDED: " + code + suffix)
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise CaptureError(code + suffix)
                self._cond.wait(remaining)

    def wait_begin(self, timeout_s: float) -> Begin:
        return self._wait(lambda: self._begin, timeout_s, "BEGIN_TIMEOUT")

    def wait_mark(self, scenario: str, seq: int, phase: str, timeout_s: float) -> Mark:
        """The first `armed`/`render` mark of the trial; `focus_lost` marks are read with `focus_lost`."""
        return self._wait(lambda: self._marks.get((scenario, seq, phase)), timeout_s,
                          "MARK_TIMEOUT", f"{scenario} seq {seq} {phase}")

    def wait_replay(self, kind: str, timeout_s: float) -> ReplayEvent:
        """The app's `BENCH_REPLAY` `start` or `done` marker (each is accepted once, `done` after `start`)."""
        if kind not in REPLAY_KINDS:
            raise ValueError(f"replay kind must be one of {REPLAY_KINDS}: {kind!r}")
        code = "REPLAY_NOT_STARTED" if kind == "start" else "REPLAY_NOT_DONE"
        return self._wait(lambda: self._replay.get(kind), timeout_s, code)

    def status_mark(self, scenario: str) -> Mark | None:
        """The earliest status mark of `scenario` (a replay or health phase), if one arrived."""
        with self._cond:
            marks = [mark for mark in self._status_marks if mark.scenario == scenario]
        return min(marks, key=lambda mark: mark.ns) if marks else None

    def focus_lost(self, scenario: str, since_ns: int) -> Mark | None:
        """The first `focus_lost` mark of `scenario` stamped at or after `since_ns`, if any arrived.

        A blur before the runner had placed the window (`since_ns`) says nothing about the trials.
        """
        with self._cond:
            lost = [mark for mark in self._focus_lost if mark.scenario == scenario and mark.ns >= since_ns]
        return min(lost, key=lambda mark: mark.ns) if lost else None

    def clock_floor_ns(self, default_ns: int) -> int:
        """The app's declared `t_perf_us` resolution in ns, or `default_ns` when it sent none."""
        with self._cond:
            return self._floor.floor_us * 1000 if self._floor else default_ns

    def reports_console(self) -> bool:
        """Whether the app sent any `BENCH_CONSOLE` marker (Classic sends none)."""
        with self._cond:
            return bool(self._consoles)

    def wait_console(self, win_w: int, win_h: int, timeout_s: float) -> ConsoleBounds:
        """The newest console bounds the app reported at window size `win_w` x `win_h`."""
        def found() -> ConsoleBounds | None:
            matching = [bounds for bounds in self._consoles if (bounds.win_w, bounds.win_h) == (win_w, win_h)]
            return max(matching, key=lambda bounds: bounds.ns) if matching else None
        return self._wait(found, timeout_s, "CONSOLE_BOUNDS_MISSING", f"no console bounds at {win_w}x{win_h}")

    def clock_samples(self) -> list[ClockSample]:
        with self._cond:
            return list(self._clocks)

    def check(self) -> None:
        with self._cond:
            if self._errors:
                raise CaptureError(self._errors[0])

    def close(self) -> None:
        """Stop reading and wake waiters. The stream stays the caller's to close."""
        with self._cond:
            self._closed = True
            self._cond.notify_all()
        self._thread.join(timeout=.5)


def require_probe_ok(events: EventReader, scenario: str) -> None:
    """Fail when the app reported that the live health table had too few rows for `scenario`."""
    mark = events.status_mark(scenario)
    if mark is not None and mark.phase == "health_rows_too_few":
        raise CaptureError(f"HEALTH_ROWS_TOO_FEW: the live health table showed fewer than {HEALTH_MIN_ROWS} "
                           f"rows (or none) within {HEALTH_WAIT_S} s; generate the 500-profile fixtures")
