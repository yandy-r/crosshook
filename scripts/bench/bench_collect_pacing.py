"""`--frame-pacing` for the G4 scroll: MangoHud in the app and a gpu-screen-recorder capture around it.

One `PacingCapture` per G4 iteration. Before launch it adds MangoHud's logging env; after the window
is placed (`start`) it records the window's region; after the scroll (`finish`, the app still
running) it stops the recorder and waits for MangoHud to finish its log; `summary` turns both into
one observation row (bench_pacing).
"""
from __future__ import annotations

import time
from pathlib import Path

import bench_compositor
import bench_hyprland
import bench_pacing
from bench_capture import CaptureError, process_tree
from bench_drivers import _require_running, _require_unlocked
from bench_input import InputDevice
from bench_present import FocusTail

MANGOHUD_AUTOSTART_S = 1
# MangoHud's log runs this long from the app's start and must outlast the scroll: launch, the
# page wait (a console's replay can idle-wait up to 25 s), placement, the recorder's start and the scroll.
MANGOHUD_DURATION_S = 40
MANGOHUD_CONSOLE_DURATION_S = 75
LOG_SETTLE_S = 1.0           # the log is complete once it has not grown for this long
LOG_POLL_S = 0.05            # short, so few frames can follow the log's last one before it is seen
LOG_WAIT_S = 20.0            # after the duration, for MangoHud to write the file
POKE_EVERY_S = 2.0


class PacingCapture:
    def __init__(self, present_dir: Path, refresh_hz: float, find_window, scale_at,
                 clock=time.monotonic, sleep=time.sleep, clock_ns=time.monotonic_ns,
                 duration_s: int = MANGOHUD_DURATION_S):
        self.dir = present_dir / "pacing"
        self.dir.mkdir(mode=0o700)
        (self.dir / "mangohud").mkdir(mode=0o700)
        self.refresh_hz = refresh_hz
        self._find_window, self._scale_at, self._clock, self._sleep = find_window, scale_at, clock, sleep
        self._clock_ns = clock_ns
        self._recorder: bench_pacing.Recorder | None = None
        self.duration_s = duration_s
        self.env = bench_pacing.mangohud_env(self.dir / "mangohud", MANGOHUD_AUTOSTART_S, duration_s)
        self._started = clock()
        self.log_seen_ns: int | None = None

    def start(self, proc) -> None:
        """Record the placed window's region at the refresh rate (call after placement, before the scroll)."""
        win = self._find_window(process_tree(proc.pid) | {proc.pid})
        if self._scale_at(round(win.x), round(win.y)) != 1:
            raise CaptureError("FRAME_PACING_SETUP: the recording region is in output pixels; put the window "
                               "on a monitor at scale 1")
        region = bench_pacing.Region(round(win.x), round(win.y), round(win.width), round(win.height))
        self._recorder = bench_pacing.Recorder(region, round(self.refresh_hz), self.dir / "screen.mkv",
                                               self.dir / "recorder.log")
        self._sleep(bench_pacing.RECORD_START_S)
        if not self._recorder.running():
            raise CaptureError("RECORDER_FAILED: gpu-screen-recorder exited before the scroll")

    def finish(self, poke) -> None:
        """Stop the recording and wait for MangoHud's log to be complete (the app must still run).

        MangoHud checks its log duration, and writes the log, only when the app presents a frame, and
        gpui presents nothing while idle. So once the duration has passed the runner calls `poke()`,
        which must make the app present (a wheel notch each way); it pokes again every POKE_EVERY_S
        until the log appears, because the duration counts from the app's own start, which this side
        only knows to within its startup time. The app can also present on its own and write the log
        first. Either way the log ends with the frame presented last before it appeared, so the
        CLOCK_MONOTONIC time it was first seen (`log_seen_ns`) anchors it (`summary`).
        """
        if self._recorder is not None:
            self._recorder.stop()
        expires = self._started + MANGOHUD_AUTOSTART_S + self.duration_s + 1
        if self._clock() < expires:
            self._sleep(expires - self._clock())
        deadline = self._clock() + LOG_WAIT_S
        next_poke = self._clock()
        last_size, stable_since = -1, self._clock()
        while self._clock() < deadline:
            logs = [p for p in (self.dir / "mangohud").glob("*.csv") if not p.name.endswith("_summary.csv")]
            size = sum(p.stat().st_size for p in logs)
            if logs and self.log_seen_ns is None:
                self.log_seen_ns = self._clock_ns()
            if not logs and self._clock() >= next_poke:
                poke()
                next_poke = self._clock() + POKE_EVERY_S
            if size != last_size:
                last_size, stable_since = size, self._clock()
            elif logs and size > 0 and self._clock() - stable_since >= LOG_SETTLE_S:
                return
            self._sleep(LOG_POLL_S)
        raise CaptureError("MANGOHUD_LOG_MISSING: MangoHud wrote no complete frame log; is the layer installed?")

    def close(self) -> None:
        """Stop a recorder that `finish` never reached (a failed iteration); errors are not raised."""
        if self._recorder is not None and self._recorder.running():
            try:
                self._recorder.stop()
            except CaptureError:
                pass

    def summary(self, scenario: str, iteration: int, presented, start_ns: int, end_ns: int) -> dict:
        """The iteration's row; `presented` are the shim's toplevel frames, `start_ns`..`end_ns` the scroll."""
        if self.log_seen_ns is None:
            raise CaptureError("MANGOHUD_LOG_MISSING: the frame log was never seen")
        video = bench_pacing.decode_grey(self.dir / "screen.mkv")
        anchor_ns = bench_pacing.log_anchor_ns(presented, self.log_seen_ns)
        if anchor_ns < end_ns:
            raise CaptureError(f"MANGOHUD_LOG_SHORT: MangoHud's {self.duration_s} s log ended before the scroll did")
        mango = bench_pacing.scroll_frames(bench_pacing.read_mangohud(self.dir / "mangohud"), anchor_ns,
                                           start_ns, end_ns)
        bench_pacing.require_aligned(len(mango), presented, start_ns, end_ns)
        return {"scenario": scenario, "iteration": iteration,
                **bench_pacing.pacing_summary(mango, self.refresh_hz),
                **bench_pacing.repeated_refreshes(presented, start_ns, end_ns),
                **bench_pacing.video_duplicates(video)}


def pacing_scale_at(x: int, y: int) -> float:
    """The recorder captures output pixels: only Hyprland reports the monitor scale to check it."""
    if bench_compositor.active().name != "hyprland":
        raise CaptureError("FRAME_PACING_SETUP: --frame-pacing needs a Hyprland session (the monitor scale "
                           "of the recording region is checked through hyprctl)")
    return bench_hyprland.scale_at(x, y)


def poke(proc, present_dir: Path, dev: InputDevice) -> None:
    """One wheel notch each way, behind the drivers' witnesses (app alive, session unlocked, pointer
    on the window), so MangoHud sees a present."""
    _require_running(proc, "before the MangoHud poke")
    _require_unlocked("before the MangoHud poke")
    if not FocusTail(present_dir).focused("pointer"):
        raise CaptureError("FOCUS_LOST: pointer left the app window before the MangoHud poke")
    dev.wheel(-1)
    dev.wheel(1)
