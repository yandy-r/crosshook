"""G4 (scroll) and G9 (resize) input drivers: uinput wheel/keys and compositor window control.

Input is only sent while the wlpresent shim proves the app window holds the matching focus:
keys need the keyboard `K` enter on the toplevel, wheel notches need the pointer `M` enter.
The caller owns the InputDevice and the KWinScripts; nothing here closes them. Bounds are
CLOCK_MONOTONIC ns, the same clock as the shim and `InputDevice.wheel`.

Witnesses run before every input event: the app exit check, and keyboard or pointer focus read
from the shim log by `FocusTail`, which parses only what the shim appended since the last read.
The pointer witness is only trusted while the log keeps growing (LOG_STALL_S), and the priming
notch is sent only after the compositor confirms the window is active under the cursor
(`arm_under_cursor`). The compositor is KWin or Hyprland (bench_compositor); the `kwin` parameters
take either backend's window control.
`session_locked()` spawns processes, so it runs at most every LOCK_CHECK_S of wall time.
"""
from __future__ import annotations

import math
import os
import stat
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import bench_guard
from bench_capture import CaptureError, process_tree
from bench_input import KEY_ENTER, KEY_K, KEY_LEFTCTRL, InputDevice
import bench_compositor
from bench_kwin import KWinScripts
from bench_present import LOG_GLOB, FocusTail, PresentLog, distinct_sizes, parse_log, toplevel_frames
from bench_provenance import write_private
from bench_lockgate import BackgroundLockGate
from bench_session import locked_error, session_locked

NOTICE = "BENCH_NOTICE: injecting input into the bench window; do not touch the keyboard or mouse"
SCENARIOS = ("library", "console", "settings", "health", "library_grid", "library_list", "console_fast",
             "health_fast")
# Native only: the production Library (bench_cli.NATIVE_SCENARIOS); the app reports readiness with
# BENCH_BEGIN, see bench_drivers_library.
LIBRARY_SCENARIOS = ("library_grid", "library_list")
# The console scenario at the native Library's wheel cadence (FAST_PLAN), native only: the gpui console
# also moves by a whole notch per event, so only a faster-than-refresh cadence times its renderer.
CONSOLE_SCENARIOS = ("console", "console_fast")
# The health scenario at the same cadence, native only: gpui's health table also moves a whole notch per
# event. Both ask the app for `health_scroll`; only the wheel cadence differs.
HEALTH_SCENARIOS = ("health", "health_fast")
# The scenarios that scroll at FAST_PLAN; every other one (all the Classic and Flatpak baselines) keeps
# DEFAULT_PLAN, so their results stay comparable with earlier captures.
FAST_SCENARIOS = (*LIBRARY_SCENARIOS, "console_fast", "health_fast")
WINDOW_W, WINDOW_H = 1280, 900
# The console log renders only in the wide layout (>= 1440 px wide); at 1280 px the shell shows a
# status bar instead, so console scenarios (G4 console, G8) use a wider window.
CONSOLE_WINDOW_W, CONSOLE_WINDOW_H = 1600, 1000
CONSOLE_CURSOR = (800, 860)       # over Classic's console drawer of the wide layout; see aim_console
CONSOLE_BOUNDS_TIMEOUT_S = 5.0    # an app that reports its console re-reports it after the resize
CURSOR_OFFSET = {"library": (640, 450), "settings": (640, 450), "health": (640, 450),
                 "health_fast": (640, 450), "console": CONSOLE_CURSOR, "console_fast": CONSOLE_CURSOR,
                 "library_grid": (640, 450), "library_list": (640, 450)}
WINDOW_SIZE = {"library": (WINDOW_W, WINDOW_H), "settings": (WINDOW_W, WINDOW_H),
               "health": (WINDOW_W, WINDOW_H), "health_fast": (WINDOW_W, WINDOW_H),
               "console": (CONSOLE_WINDOW_W, CONSOLE_WINDOW_H),
               "console_fast": (CONSOLE_WINDOW_W, CONSOLE_WINDOW_H),
               "library_grid": (WINDOW_W, WINDOW_H), "library_list": (WINDOW_W, WINDOW_H)}
SCROLL_NOTCHES = 90          # per direction; 90 notches at 33 ms is about 3 s
IDLE_S = 1.0                 # console: no presented frame for this long means the replay is done
IDLE_TIMEOUT_S = 25.0        # 50k lines at the 5000 lines/s cap take about 10 s
SCROLL_LEG = 10              # alternate 10 down / 10 up so short pages never hit their end and go idle
NOTCH_S = 0.033
TAIL_NS = 300_000_000
FOCUS_TIMEOUT_S = 1.0
FOCUS_POLL_S = 0.05
MARK_SLICE_S = 0.25          # a mark wait is sliced so a lost focus or dead app is noticed early
HEALTH_SCENARIO = "health_scroll"  # the app scenario that opens and reports the health page
# The native Library scenarios scroll faster than any refresh rate (a notch every 4 ms, 250/s), so
# the app always has scroll input pending at each vblank: a renderer that moves content by a whole
# notch per event (no smooth-scroll animation) presents once per notch, and at the 33 ms cadence its
# frame intervals would only echo the input. 75-notch legs keep the scroll inside the 500-card page.
FAST_NOTCH_S = 0.004
FAST_SCROLL_LEG = 75
FAST_SCROLL_NOTCHES = 375    # per direction: 750 notches, about 3 s
LOG_STALL_S = 2.0            # a scrolling app commits far more often than this
LOCK_CHECK_S = 0.3
DEVICE_SETTLE_S = 1.5
DEVICE_POLL_S = 0.1
PALETTE_S, TYPED_S, ENTER_S = 0.3, 0.2, 1.0
RESIZE_S = 5.0
RESIZE_HZ = 30
# Both stay strictly inside the 1100 px and 1440 px width breakpoints and above the 720 px height one.
RESIZE_W = (1120, 1400)
RESIZE_H = (780, 880)
MIN_DISTINCT_SIZES = 10
CONSOLE_SETTINGS = "console_drawer_collapsed_default = false\n"
CONSOLE_LOG_RATE = "5000"
LOG_ENV = ("CROSSHOOK_BENCH_LOG", "CROSSHOOK_BENCH_LOG_RATE")

_noticed = False


@dataclass(frozen=True)
class DriveResult:
    start_ns: int
    end_ns: int
    injected: int  # wheel notches or resize steps sent inside the window
    driven_ns: int = 0  # first to last injected event, tail excluded


def _notice() -> None:
    global _noticed
    if not _noticed:
        _noticed = True
        print(NOTICE, file=sys.stderr, flush=True)


def app_dir(env: dict[str, str], flatpak: bool, kind: str) -> Path:
    """The isolated app's `crosshook` directory under its `config` or `data` home (Flatpak sandbox or
    native XDG); only the variable that `kind` needs must be set."""
    try:
        if flatpak:
            return Path(env["HOME"]) / ".var/app" / bench_guard.FLATPAK_APP_ID / kind / "crosshook"
        return Path(env[f"XDG_{kind.upper()}_HOME"]) / "crosshook"
    except KeyError as error:
        raise CaptureError(f"BENCH_ENV_INCOMPLETE: {error.args[0]} is not set") from error


def _settings_path(env: dict[str, str], flatpak: bool) -> Path:
    return app_dir(env, flatpak, "config") / "settings.toml"


def _bench_root(env: dict[str, str]) -> Path:
    """The `crosshook-bench-*` directory that holds CROSSHOOK_BENCH_ROOT (the native root or, for
    Flatpak, the sandbox dir inside it): the only tree this module may delete from."""
    try:
        target = Path(env["CROSSHOOK_BENCH_ROOT"])
    except KeyError as error:
        raise CaptureError("BENCH_ENV_INCOMPLETE: CROSSHOOK_BENCH_ROOT is not set") from error
    for candidate in (target, *target.parents):
        if candidate.name.startswith("crosshook-bench-"):
            return candidate.resolve()
    raise CaptureError("SETTINGS_UNSAFE: CROSSHOOK_BENCH_ROOT is not inside a crosshook-bench-* directory")


def _contained_settings_path(env: dict[str, str], flatpak: bool) -> Path:
    """The scenario settings path, refused unless its real location is inside the bench root.

    The directory is resolved, not the file, so a symlinked `config` or `crosshook` directory
    that leaves the root is caught here and a symlinked file is left to `_remove_settings`.
    """
    path = _settings_path(env, flatpak)
    root = _bench_root(env)
    resolved = path.parent.resolve() / path.name
    if not resolved.is_relative_to(root):
        raise CaptureError(f"SETTINGS_UNSAFE: {path.name} resolves outside the bench root; "
                           "refusing to touch it")
    return resolved


def _remove_settings(path: Path) -> None:
    """Delete a previous scenario's settings file; refuse anything that is not a regular file."""
    try:
        mode = os.lstat(path).st_mode
    except FileNotFoundError:
        return
    if not stat.S_ISREG(mode):
        raise CaptureError(f"SETTINGS_UNSAFE: {path.name} is not a regular file; remove it before the run")
    path.unlink()


def remove_scenario_settings(env: dict[str, str], flatpak: bool) -> None:
    """Delete the isolated root's `settings.toml` (a console run's), inside the bench root only."""
    _remove_settings(_contained_settings_path(env, flatpak))


def prepare_scenario(scenario: str, env: dict[str, str], flatpak: bool) -> dict[str, str]:
    """Return `env` adjusted for `scenario`.

    Every scenario shares one isolated root, so each starts from no `settings.toml`; `console`
    then writes the one setting it needs, `health` and `health_fast` ask the app to open the health
    page (`health_scroll`) instead, and the native `library_grid`/`library_list` pass their own name.
    """
    if scenario not in SCENARIOS:
        raise CaptureError(f"UNKNOWN_SCENARIO: {scenario[:40]!r}")
    updated = {key: value for key, value in env.items() if key not in LOG_ENV}
    path = _contained_settings_path(env, flatpak)
    _remove_settings(path)  # a console iteration's file must not leak into the next scenario
    if scenario in HEALTH_SCENARIOS:
        updated[bench_guard.ENV_SCENARIO] = HEALTH_SCENARIO
        return updated
    if scenario in LIBRARY_SCENARIOS:
        updated[bench_guard.ENV_SCENARIO] = scenario  # the native app's own scenario token
        return updated
    if scenario not in CONSOLE_SCENARIOS:
        return updated
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    write_private(path, CONSOLE_SETTINGS)
    updated["CROSSHOOK_BENCH_LOG"] = str(Path(env["CROSSHOOK_BENCH_ROOT"]) / "logs/launch-50k.log")
    updated["CROSSHOOK_BENCH_LOG_RATE"] = CONSOLE_LOG_RATE
    return updated


def find_window(pids: set[int]):
    """The one window of `pids`, from the selected compositor."""
    return bench_compositor.active().find_window(pids)


def input_device_listed(dev: InputDevice) -> bool:
    return bench_compositor.active().device_listed(dev)


def settle_device(dev: InputDevice, clock: Callable[[], int] = time.monotonic_ns,
                  sleep: Callable[[float], None] = time.sleep) -> None:
    """Wait until the compositor lists the new device; it drops events sent before it has opened it."""
    deadline = clock() + int(DEVICE_SETTLE_S * 1e9)
    while not input_device_listed(dev):
        if clock() >= deadline:
            raise CaptureError("INPUT_NOT_DELIVERED: the compositor did not register the bench input device")
        sleep(DEVICE_POLL_S)


def _live_logs(log_dir: Path) -> list[PresentLog]:
    return [parse_log(path) for path in sorted(Path(log_dir).glob(LOG_GLOB))]


class _LockGate:
    """`session_locked()` spawns processes: ask at most once per LOCK_CHECK_S of the injected clock."""

    def __init__(self, clock: Callable[[], int]):
        self._clock = clock
        self._last: int | None = None

    def check(self, context: str) -> None:
        now = self._clock()
        if self._last is not None and now - self._last < int(LOCK_CHECK_S * 1e9):
            return
        self._last = now
        _require_unlocked(context)


def _require_running(proc, context: str) -> None:
    code = proc.poll()
    if code is not None:
        raise CaptureError(f"APP_EXIT: the app exited with status {code} {context}")


def _require_unlocked(context: str) -> None:
    if session_locked():
        raise CaptureError(locked_error(context))


def _lost(device: str, context: str) -> CaptureError:
    return CaptureError(f"FOCUS_LOST: {device} focus is not on the app window {context}")


def _wait_focus(tail: FocusTail, device: str, clock, sleep, error: Callable[[], CaptureError]) -> None:
    deadline = clock() + int(FOCUS_TIMEOUT_S * 1e9)
    while True:
        if tail.focused(device):
            return
        if clock() >= deadline:
            raise error()
        sleep(FOCUS_POLL_S)


class _GrowthWatch:
    """The pointer witness is only trusted while the shim log grows: a scroll commits frames, so a
    log silent for LOG_STALL_S means the shim stopped recording and the witness went blind.

    Only the timed scroll is watched; the idle waits before it legitimately produce no commits.
    """

    def __init__(self, tail: FocusTail, clock: Callable[[], int], stall_s: float = LOG_STALL_S):
        self._tail, self._clock, self._stall_ns = tail, clock, int(stall_s * 1e9)
        self._size, self._since = tail.size, clock()

    def check(self) -> None:
        """Call right after a `tail.focused()` read, which is what refreshes `tail.size`."""
        size, now = self._tail.size, self._clock()
        if size != self._size:
            self._size, self._since = size, now
        elif now - self._since > self._stall_ns:
            raise CaptureError("FOCUS_LOST: presentation log stopped growing")


def _finish(end_ns: int, clock: Callable[[], int], sleep: Callable[[float], None]) -> None:
    """Sleep out the tail so its frames reach the log before the app is stopped."""
    remaining = end_ns - clock()
    if remaining > 0:
        sleep(remaining / 1e9)


def _window(proc, kwin: KWinScripts, dx: int, dy: int, width: int = WINDOW_W, height: int = WINDOW_H):
    win = find_window(process_tree(proc.pid) | {proc.pid})
    return kwin.place(win, width, height, dx, dy)


def aim_console(proc, kwin: KWinScripts, win, events, gate: _LockGate,
                width: int = CONSOLE_WINDOW_W, height: int = CONSOLE_WINDOW_H):
    """Put the cursor over the centre of the console the app reports at `width` x `height`.

    Only an app that sends `BENCH_CONSOLE` is re-aimed; Classic sends none and keeps
    `CONSOLE_CURSOR`, where `_window` already put the cursor. Returns the (re-)placed window.
    """
    if events is None:
        return win
    events.check()  # a malformed BENCH_CONSOLE must not pass for an app that sent none
    if not events.reports_console():
        return win
    bounds = wait_sliced(proc, gate, lambda slice_s: events.wait_console(width, height, slice_s),
                         "CONSOLE_BOUNDS_MISSING", CONSOLE_BOUNDS_TIMEOUT_S,
                         f"after sizing the window to {width}x{height}")
    target = bounds.centre()
    return win if target == CONSOLE_CURSOR else kwin.place(win, width, height, *target)


def _key_check(proc, tail: FocusTail, gate: _LockGate, context: str) -> Callable[[], None]:
    """The witness run before every key: app alive, session unlocked, keyboard enter on the toplevel."""
    def check() -> None:
        _require_running(proc, context)
        gate.check(context)
        if not tail.focused("keyboard"):
            raise _lost("keyboard", context)
    return check


def _open_settings(proc, tail: FocusTail, gate: _LockGate, dev: InputDevice, sleep) -> None:
    check = _key_check(proc, tail, gate, "while opening settings")
    check()
    dev.chord(KEY_LEFTCTRL, KEY_K)
    sleep(PALETTE_S)
    dev.type_text("settings", before_each=check)
    sleep(TYPED_S)
    check()
    dev.key(KEY_ENTER)
    sleep(ENTER_S)


def _pace(clock, sleep, due_ns: int, period_ns: int) -> int:
    """Sleep until `due_ns`; return the next due time without catching up after a late step."""
    now = clock()
    if due_ns > now:
        sleep((due_ns - now) / 1e9)
    return max(due_ns + period_ns, clock())


def _last_frame_ns(log_dir: Path) -> int:
    """Presentation time of the newest toplevel frame, or 0 before the app has presented one.

    Only "no toplevel frame yet" is expected while the app starts; a malformed, oversized or
    unreadable log is evidence trouble and propagates.
    """
    try:
        frames = toplevel_frames(_live_logs(log_dir))
    except CaptureError as error:
        if str(error).startswith("NO_TOPLEVEL_COMMITS"):
            return 0
        raise
    return frames[-1].presented_ns


def wait_sliced(proc, gate: _LockGate, wait: Callable[[float], object], code: str, timeout_s: float,
                context: str, probe: Callable[[], None] = lambda: None):
    """Call `wait(slice)` until it answers or `timeout_s` of slices pass, checking the app between them.

    A stream that ended is reported as the app's exit when the process confirms it.
    """
    for _ in range(max(1, math.ceil(timeout_s / MARK_SLICE_S))):
        try:
            return wait(MARK_SLICE_S)
        except CaptureError as error:
            text = str(error)
            if text.startswith("EVENT_STREAM_ENDED"):
                _require_running(proc, context)
                raise
            if not text.startswith(code):
                raise
        _require_running(proc, context)
        gate.check(context)
        probe()
    raise CaptureError(f"{code}: not seen within {timeout_s:g} s {context}")


def _wait_idle(proc, log_dir: Path, clock, sleep, timeout_s: float = IDLE_TIMEOUT_S,
               code: str = "REPLAY_NOT_SETTLED", idle_s: float = IDLE_S, what: str = "console") -> int:
    """Wait until the app stops presenting (console replay finished, health page rendered) so G4
    times scrolling only.

    The window is idle once its last presented frame is `idle_s` old. Returns the presentation time of
    that frame, which is when the window went idle. `what` names the page in the errors.
    """
    context = f"while waiting for the {what} " + ("replay" if what == "console" else "to settle")
    deadline = clock() + int(timeout_s * 1e9)
    while clock() < deadline:
        _require_running(proc, context)
        last = _last_frame_ns(log_dir)
        if last and clock() - last >= int(idle_s * 1e9):
            return last
        sleep(0.2)
    raise CaptureError(f"{code}: the {what} kept presenting for {timeout_s:.0f} s")


@dataclass(frozen=True)
class ScrollPlan:
    notch_s: float
    leg: int
    notches: int  # per direction


DEFAULT_PLAN = ScrollPlan(NOTCH_S, SCROLL_LEG, SCROLL_NOTCHES)
FAST_PLAN = ScrollPlan(FAST_NOTCH_S, FAST_SCROLL_LEG, FAST_SCROLL_NOTCHES)


def scroll_plan(scenario: str) -> ScrollPlan:
    """The wheel cadence of a G4 scenario: the faster-than-refresh one for the native-only
    FAST_SCENARIOS (the native Library, `console_fast` and `health_fast`)."""
    return FAST_PLAN if scenario in FAST_SCENARIOS else DEFAULT_PLAN


def _scroll_pattern(plan: ScrollPlan = DEFAULT_PLAN) -> list[int]:
    leg = [-1] * plan.leg + [1] * plan.leg
    return leg * (plan.notches // plan.leg)


def drive_g4(proc, scenario: str, log_dir: Path, kwin: KWinScripts, dev: InputDevice,
             clock: Callable[[], int] = time.monotonic_ns,
             sleep: Callable[[float], None] = time.sleep,
             before_prime: Callable[[], None] | None = None, events=None) -> DriveResult:
    """Scroll the app window down then up and return the window of the timed notches.

    `before_prime` runs after placement and the scenario's own setup, before the priming notch: the
    health scenario waits there for its page to render and settle. `events` (the app's marker
    stream, when it was launched with one) lets the console scenario aim at the reported console.
    """
    if scenario not in SCENARIOS:
        raise CaptureError(f"UNKNOWN_SCENARIO: {scenario[:40]!r}")
    _notice()
    win = _window(proc, kwin, *CURSOR_OFFSET[scenario], *WINDOW_SIZE[scenario])
    tail, gate = FocusTail(log_dir), _LockGate(clock)
    if scenario == "settings":
        _wait_focus(tail, "keyboard", clock, sleep, lambda: _lost("keyboard", "after placing it"))
        _open_settings(proc, tail, gate, dev, sleep)
    if scenario in CONSOLE_SCENARIOS:
        win = aim_console(proc, kwin, win, events, gate)
        _wait_idle(proc, log_dir, clock, sleep)
    if before_prime is not None:
        before_prime()
    # KWin sends no pointer enter when it moves a window under a still cursor, so one untimed
    # notch (up: a no-op at the top of the page) makes the compositor deliver it. The notch goes
    # to whatever is under the cursor, so KWin must first confirm the bench window is active and
    # under it (arming also keeps other windows from covering it for the run).
    _require_running(proc, "before the priming notch")
    _require_unlocked("before the priming notch")
    kwin.arm_under_cursor(win)
    sign = kwin.wheel_sign()  # -1 when the compositor inverts the wheel (natural scrolling)
    dev.wheel(sign)
    _wait_focus(tail, "pointer", clock, sleep, lambda: CaptureError(
        "POINTER_NOT_OVER_WINDOW: no pointer enter on the app window after placing it"))
    plan = scroll_plan(scenario)
    period_ns = int(plan.notch_s * 1e9)
    growth = _GrowthWatch(tail, clock)
    scroll_gate = BackgroundLockGate(LOCK_CHECK_S, session_locked) if plan is FAST_PLAN else gate
    due_ns = clock()
    start_ns = last_ns = 0
    try:
        for direction in _scroll_pattern(plan):
            due_ns = _pace(clock, sleep, due_ns, period_ns)
            _require_running(proc, "during the scroll")
            scroll_gate.check("during the scroll")
            if not tail.focused("pointer"):
                raise _lost("pointer", "during the scroll")
            growth.check()
            last_ns = dev.wheel(direction * sign)
            start_ns = start_ns or last_ns
    finally:
        if scroll_gate is not gate:
            scroll_gate.close()
    end_ns = last_ns + TAIL_NS
    _finish(end_ns, clock, sleep)
    if events is not None:
        events.check()  # a malformed marker line or BENCH_ERROR no wait reached
    return DriveResult(start_ns, end_ns, 2 * plan.notches, last_ns - start_ns)


def _triangle(step: int, period: int, low: int, high: int) -> int:
    phase = (step % period) / period
    return low + round((high - low) * (1 - abs(2 * phase - 1)))


def drive_g9(proc, log_dir: Path, kwin: KWinScripts,
             clock: Callable[[], int] = time.monotonic_ns,
             sleep: Callable[[float], None] = time.sleep) -> DriveResult:
    """Resize the window continuously for RESIZE_S and require the shim to see the sizes."""
    _notice()
    win = _window(proc, kwin, WINDOW_W // 2, WINDOW_H // 2)
    period_ns = int(1e9 / RESIZE_HZ)
    gate = _LockGate(clock)
    due_ns = start_ns = last_ns = clock()
    deadline_ns = start_ns + int(RESIZE_S * 1e9)  # wall time bounds the run; the step rate is only a target
    steps = 0
    while True:
        _require_running(proc, "during the resize")
        gate.check("during the resize")
        due_ns = _pace(clock, sleep, due_ns, period_ns)
        if clock() >= deadline_ns:
            break
        # Unverified per step (a getWindowInfo round trip would not fit in 33 ms); the shim's
        # configure records are the witness, checked below.
        kwin.resize_unverified(win, _triangle(steps, 30, *RESIZE_W), _triangle(steps, 20, *RESIZE_H))
        steps += 1
        last_ns = clock()
    end_ns = last_ns + TAIL_NS
    _finish(end_ns, clock, sleep)
    seen = distinct_sizes(_live_logs(log_dir), start_ns, end_ns)
    if seen < MIN_DISTINCT_SIZES:
        raise CaptureError(f"RESIZE_NOT_OBSERVED: the shim saw {seen} distinct toplevel sizes, "
                           f"need {MIN_DISTINCT_SIZES}")
    return DriveResult(start_ns, end_ns, steps, last_ns - start_ns)
