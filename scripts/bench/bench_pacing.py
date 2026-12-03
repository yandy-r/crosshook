"""Frame pacing from MangoHud and duplicate frames from a gpu-screen-recorder capture (stdlib only).

Both run during the G4 scroll when `--frame-pacing` is passed (native only):

- **MangoHud** is loaded into the app as a Vulkan layer with logging on and a fully transparent HUD. Its CSV has one
  row per presented frame with the frame time measured at `vkQueuePresentKHR`, so it sees the app's
  own present cadence (not the compositor's). Only the frames presented inside the timed scroll count
  (`scroll_frames` maps MangoHud's clock onto the runner's through the closing poke).
- **The compositor's refresh counter** (the presentation shim's MSC per presented frame) gives the
  exact number of refreshes in the scroll that repeated the previous frame.
- **gpu-screen-recorder** records the window's region of the output at the refresh rate in constant
  frame-rate mode, so every refresh is one video frame. Inside the scroll (from the first to the last
  frame that differs from its predecessor) a frame equal to the one before is a refresh in which the
  window showed nothing new: a duplicate. ffmpeg decodes the capture to small grey frames for the
  comparison; lossy encoding makes "equal" a mean absolute difference below `SAME_MAD`.
"""
from __future__ import annotations

import csv
import io
import math
import os
import shutil
import signal
import subprocess
from dataclasses import dataclass
from pathlib import Path

from bench_capture import CaptureError, stats

MIN_SCROLL_FRAMES = 30
SAME_MAD = 0.5               # mean absolute grey difference (0-255) below which two frames are equal
DECODE_W, DECODE_H = 160, 90  # grey frames compared per refresh; small enough to decode fast
RECORD_START_S = 1.5         # gpu-screen-recorder's KMS capture needs this before the first frame
RECORD_STOP_S = 10.0
MANGOHUD_COLUMNS = ("fps", "frametime", "elapsed")
OBSERVATION_COLUMNS = ("scenario", "iteration", "mangohud_frames", "p50_ms", "p95_ms", "p99_ms",
                       "over_interval_percent", "mangohud_duplicates", "refreshes", "repeated_refreshes",
                       "repeated_percent", "video_frames", "video_duplicates", "duplicate_percent")


def mangohud_env(out_dir: Path, autostart_s: int, duration_s: int) -> dict[str, str]:
    """Env that loads MangoHud's Vulkan layer logging every frame, its HUD fully transparent.

    `no_display` would hide the HUD, but MangoHud 0.8 then never starts its log; a HUD drawn with zero
    alpha leaves the window's pixels (and so the recording) unchanged.
    """
    for name, value in (("autostart_s", autostart_s), ("duration_s", duration_s)):
        if type(value) is not int or value < 1:
            raise ValueError(f"{name} must be a positive int")
    text = str(out_dir)
    if not out_dir.is_absolute() or any(c in text for c in ",=\n"):
        raise CaptureError("FRAME_PACING_SETUP: the MangoHud output folder must be absolute without , or =")
    config = f"alpha=0,background_alpha=0,log_interval=0,autostart_log={autostart_s},log_duration={duration_s},output_folder={text}"
    return {"MANGOHUD": "1", "MANGOHUD_CONFIG": config}


@dataclass(frozen=True)
class MangoFrame:
    frame_ms: float  # time since the previous present
    elapsed_ns: int  # since MangoHud started its log


def parse_mangohud(text: str) -> list[MangoFrame]:
    """The frames of a MangoHud log, in order; the system-info lines before the header are skipped."""
    rows = list(csv.reader(io.StringIO(text)))
    for index, row in enumerate(rows):
        names = [cell.strip() for cell in row]
        if all(column in names for column in MANGOHUD_COLUMNS):
            frame_col, elapsed_col = names.index("frametime"), names.index("elapsed")
            break
    else:
        raise CaptureError("MANGOHUD_LOG_MALFORMED: no fps,frametime,...,elapsed header")
    frames = []
    for row in rows[index + 1:]:
        if not row:
            continue
        try:
            frame_ms, elapsed_ns = float(row[frame_col]), int(row[elapsed_col])
        except (IndexError, ValueError) as error:
            raise CaptureError("MANGOHUD_LOG_MALFORMED: a frame row has no numeric frametime or elapsed") from error
        if not math.isfinite(frame_ms) or frame_ms < 0 or elapsed_ns < 0:
            raise CaptureError("MANGOHUD_LOG_MALFORMED: a frame time or elapsed time is negative or not finite")
        if frames and elapsed_ns < frames[-1].elapsed_ns:
            raise CaptureError("MANGOHUD_LOG_MALFORMED: elapsed times go backwards")
        frames.append(MangoFrame(frame_ms, elapsed_ns))
    return frames


def read_mangohud(out_dir: Path) -> list[MangoFrame]:
    """The one frame log MangoHud wrote into `out_dir` (its `_summary.csv` is ignored)."""
    logs = sorted(path for path in out_dir.glob("*.csv") if not path.name.endswith("_summary.csv"))
    if len(logs) != 1:
        raise CaptureError(f"MANGOHUD_LOG_MISSING: expected one MangoHud log, found {len(logs)}")
    return parse_mangohud(logs[0].read_text(errors="replace"))


def log_anchor_ns(presented, seen_ns: int) -> int:
    """CLOCK_MONOTONIC time of the frame MangoHud logged last: the shim's last toplevel frame
    presented before the log was seen (MangoHud writes the log on the present that ends it)."""
    before = [frame.presented_ns for frame in presented if frame.presented_ns <= seen_ns]
    if not before:
        raise CaptureError("MANGOHUD_ALIGNMENT: no presented frame before the MangoHud log appeared")
    return max(before)


def scroll_frames(frames: list[MangoFrame], anchor_ns: int, start_ns: int, end_ns: int) -> list[float]:
    """Frame times of the frames presented inside the scroll window (CLOCK_MONOTONIC `start_ns`..`end_ns`).

    MangoHud's `elapsed` has its own origin. Its last frame was presented at `anchor_ns`
    (`log_anchor_ns`), so `anchor_ns - last.elapsed` maps elapsed onto CLOCK_MONOTONIC, late by
    the present-to-presentation latency (a frame or two against a 3 s window). A frame counts when
    its whole interval lies inside the window, so a hitch inside the scroll counts and the idle gap
    before the first notch (the first frame's interval) does not.
    """
    if not frames:
        raise CaptureError("MANGOHUD_LOG_MALFORMED: the log has no frames")
    offset = anchor_ns - frames[-1].elapsed_ns
    return [frame.frame_ms for frame in frames
            if start_ns <= frame.elapsed_ns + offset - frame.frame_ms * 1e6 and frame.elapsed_ns + offset <= end_ns]


ALIGN_TOLERANCE = 0.05  # MangoHud and the shim may differ by a few frames at the window's edges


def require_aligned(mango_frames: int, presented, start_ns: int, end_ns: int) -> None:
    """The mapped MangoHud window must hold about as many frames as the shim presented in it;
    otherwise the anchor was wrong and the frame times belong to another stretch of the run."""
    shim = sum(1 for frame in presented if start_ns <= frame.presented_ns <= end_ns)
    if abs(mango_frames - shim) > max(3, ALIGN_TOLERANCE * shim):
        raise CaptureError(f"MANGOHUD_ALIGNMENT: {mango_frames} MangoHud frames in the scroll against "
                           f"{shim} presented frames")


def duplicates_in(frame_times: list[float], refresh_hz: float) -> int:
    """Refreshes that repeated the previous frame: a frame time of n periods hides n - 1 of them."""
    period = 1000 / refresh_hz
    return sum(max(0, round(value / period) - 1) for value in frame_times)


def pacing_summary(frame_times: list[float], refresh_hz: float) -> dict:
    """MangoHud's view of the scroll (the frame times `scroll_frames` selected)."""
    if len(frame_times) < MIN_SCROLL_FRAMES:
        raise CaptureError(f"FRAME_PACING_TOO_SHORT: {len(frame_times)} MangoHud frames in the scroll, "
                           f"need {MIN_SCROLL_FRAMES}")
    limit = 1.5 * 1000 / refresh_hz
    summary = stats(frame_times)
    return {"mangohud_frames": len(frame_times), "p50_ms": summary["p50_ms"], "p95_ms": summary["p95_ms"],
            "p99_ms": summary["p99_ms"],
            "over_interval_percent": round(100 * sum(v > limit for v in frame_times) / len(frame_times), 3),
            "mangohud_duplicates": duplicates_in(frame_times, refresh_hz)}


@dataclass(frozen=True)
class Region:
    x: int
    y: int
    width: int
    height: int

    def spec(self) -> str:
        return f"{self.width}x{self.height}+{self.x}+{self.y}"


def record_command(region: Region, fps: int, out: Path) -> list[str]:
    """gpu-screen-recorder capturing `region` at `fps` in constant frame-rate mode, no audio or cursor."""
    for value in (region.x, region.y, region.width, region.height, fps):
        if type(value) is not int:
            raise TypeError("region and fps must be ints")
    if region.width < 2 or region.height < 2 or fps < 1:
        raise ValueError("region and fps must be positive")
    return ["gpu-screen-recorder", "-w", region.spec(), "-f", str(fps), "-fm", "cfr",
            "-k", "h264", "-q", "very_high", "-cursor", "no", "-c", "mkv", "-o", str(out)]


class Recorder:
    """One gpu-screen-recorder process; `stop()` sends SIGINT, which finishes the file."""

    def __init__(self, region: Region, fps: int, out: Path, log: Path):
        if shutil.which("gpu-screen-recorder") is None:
            raise CaptureError("MISSING_TOOL: gpu-screen-recorder")
        self.out = out
        with log.open("wb") as stream:
            self.proc = subprocess.Popen(record_command(region, fps, out), stdin=subprocess.DEVNULL,
                                         stdout=stream, stderr=stream, start_new_session=True)

    def running(self) -> bool:
        return self.proc.poll() is None

    def stop(self) -> None:
        if self.proc.poll() is None:
            self.proc.send_signal(signal.SIGINT)
            try:
                self.proc.wait(timeout=RECORD_STOP_S)
            except subprocess.TimeoutExpired:
                os.killpg(self.proc.pid, signal.SIGKILL)
                self.proc.wait()
                raise CaptureError("RECORDER_FAILED: gpu-screen-recorder did not finish its file") from None
        if self.proc.returncode not in (0, -signal.SIGINT) or not self.out.is_file():
            raise CaptureError(f"RECORDER_FAILED: gpu-screen-recorder exited {self.proc.returncode}")


def decode_grey(video: Path) -> list[bytes]:
    """Every video frame as DECODE_W x DECODE_H grey bytes, through ffmpeg."""
    if shutil.which("ffmpeg") is None:
        raise CaptureError("MISSING_TOOL: ffmpeg")
    command = ["ffmpeg", "-v", "error", "-nostdin", "-i", str(video), "-fps_mode", "passthrough",
               "-vf", f"scale={DECODE_W}:{DECODE_H}:flags=area,format=gray", "-f", "rawvideo", "-"]
    done = subprocess.run(command, capture_output=True, timeout=300, check=False)
    if done.returncode != 0:
        raise CaptureError(f"RECORDING_UNREADABLE: ffmpeg: {done.stderr.decode(errors='replace').strip()[:200]}")
    size = DECODE_W * DECODE_H
    data = done.stdout
    if len(data) % size:
        raise CaptureError("RECORDING_UNREADABLE: ffmpeg returned a partial frame")
    return [data[i:i + size] for i in range(0, len(data), size)]


def mean_abs_diff(a: bytes, b: bytes) -> float:
    return sum(abs(x - y) for x, y in zip(a, b)) / len(a)


def video_duplicates(frames: list[bytes], same: float = SAME_MAD) -> dict:
    """Duplicates between the first and the last frame that changed; frames outside are idle."""
    changed = [index for index in range(1, len(frames)) if mean_abs_diff(frames[index - 1], frames[index]) >= same]
    if len(changed) < 2:
        raise CaptureError("RECORDING_STATIC: the recording shows no scroll")
    first, last = changed[0], changed[-1]
    span = last - first + 1
    duplicates = span - sum(1 for index in changed if first <= index <= last)
    return {"video_frames": span, "video_duplicates": duplicates,
            "duplicate_percent": round(100 * duplicates / span, 3)}


def repeated_refreshes(frames, start_ns: int, end_ns: int) -> dict:
    """Refreshes in the scroll that showed no new frame, from the compositor's own refresh counter.

    Each presented frame carries the output's MSC (vblank count); a gap of n between two presented
    frames means n - 1 refreshes repeated the previous one. This is exact, where the recording's count
    also includes the recorder's own capture misses.
    """
    msc = [frame.msc for frame in frames if start_ns <= frame.presented_ns <= end_ns]
    if len(msc) < 2:
        raise CaptureError("FRAME_PACING_TOO_SHORT: fewer than two presented frames in the scroll")
    if any(later < earlier for earlier, later in zip(msc, msc[1:])):
        raise CaptureError("PRESENT_LOG_MALFORMED: the refresh counter goes backwards in the scroll "
                           "(the window changed outputs?)")
    total = msc[-1] - msc[0]
    if total <= 0:
        raise CaptureError("PRESENT_LOG_MALFORMED: the compositor reports no refresh counter (MSC) in the scroll")
    repeated = sum(max(0, later - earlier - 1) for earlier, later in zip(msc, msc[1:]))
    return {"refreshes": total, "repeated_refreshes": repeated,
            "repeated_percent": round(100 * repeated / total, 3)}


def observation_text(rows: list[dict]) -> str:
    out = io.StringIO()
    writer = csv.DictWriter(out, fieldnames=OBSERVATION_COLUMNS, lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return out.getvalue()
