"""Hyprland control for the presentation drivers: find, place, resize and arm the app window.

The Hyprland counterpart of bench_kwin, with the same surface (`find_window`, `device_listed` and
a `Windows` class with `place`, `resize_to`, `resize_unverified` and `arm_under_cursor`), so the
G4/G5/G8/G9 drivers run unchanged on a non-KWin Wayland session. Windows are matched by host pid,
never by title. Every dispatch is a Lua dispatcher (Hyprland 0.55+) sent through `hyprctl dispatch`
with integer-only arguments and a validated window address; its effect is verified by reading
`hyprctl -j clients` back, never assumed from the `ok` reply.

Placement differs from KWin in one way: KWin moves the window under the cursor, while this moves
the floating window to the centre of the monitor under the cursor and then warps the cursor to the
wanted point inside it, so the whole window is on screen whatever the cursor position was.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import time
from pathlib import Path

from bench_capture import CaptureError
from bench_kwin import WindowInfo

CALL_TIMEOUT_S = 5
WINDOW_TIMEOUT_S = 10
GEOMETRY_TIMEOUT_S = 3
REAPPLY_S = 0.5
ARM_TIMEOUT_S = 1.0
POLL_S = 0.1
GEOMETRY_TOLERANCE_PX = 2
UNSUPPORTED = "UNSUPPORTED_COMPOSITOR: no KWin on the session bus and no running Hyprland instance"
# Hyprland lists keyboards and mice by a normalized name: lower case, spaces as dashes, and a
# numeric suffix when two devices share a name.
DEVICE_NAME = "crosshook-bench"
_DEVICE = re.compile(re.escape(DEVICE_NAME) + r"(?:-[0-9]+)?")
_ADDRESS = re.compile(r"0x[0-9a-f]{1,16}")

_clock, _sleep = time.monotonic, time.sleep  # test seams


def _run(argv: list[str], timeout: float) -> subprocess.CompletedProcess:
    return subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                          timeout=timeout, check=False)


def _hyprctl(*args: str) -> str:
    try:
        result = _run(["hyprctl", *args], CALL_TIMEOUT_S)
    except (OSError, subprocess.SubprocessError) as error:
        raise CaptureError(f"HYPRLAND_CALL_FAILED: {args[0]}: {error}") from error
    if result.returncode != 0:
        raise CaptureError(f"HYPRLAND_CALL_FAILED: {args[0]}: {result.stderr.strip()[:200]}")
    return result.stdout.strip()


def _query(*what: str):
    text = _hyprctl("-j", *what)
    try:
        return json.loads(text)
    except ValueError as error:
        raise CaptureError(f"HYPRLAND_PROTOCOL: {' '.join(what)} reply is not JSON") from error


def _dispatch(lua: str) -> None:
    reply = _hyprctl("dispatch", lua)
    if reply != "ok":
        raise CaptureError(f"HYPRLAND_CALL_FAILED: dispatch: {reply[:200]}")


def available() -> bool:
    """A Hyprland instance this process can talk to: its signature is set and hyprctl exists."""
    return bool(os.environ.get("HYPRLAND_INSTANCE_SIGNATURE")) and shutil.which("hyprctl") is not None


def require() -> None:
    if shutil.which("hyprctl") is None:
        raise CaptureError("MISSING_TOOL: hyprctl")
    if not os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
        raise CaptureError(UNSUPPORTED)
    version = _query("version")
    if not isinstance(version, dict) or "tag" not in version:
        raise CaptureError("HYPRLAND_PROTOCOL: version reply lacks a tag")


def _int(value, field: str) -> int:
    if type(value) is not int:
        raise CaptureError(f"HYPRLAND_PROTOCOL: client field {field} is not an integer")
    return value


def _pair(value, field: str) -> tuple[int, int]:
    if not (isinstance(value, list) and len(value) == 2):
        raise CaptureError(f"HYPRLAND_PROTOCOL: client field {field} is not a pair")
    return _int(value[0], field), _int(value[1], field)


def parse_client(client: dict) -> WindowInfo:
    """One `hyprctl -j clients` entry as a WindowInfo (`keep_above` stays None: Hyprland has no such flag)."""
    if not isinstance(client, dict):
        raise CaptureError("HYPRLAND_PROTOCOL: client entry is not an object")
    address = client.get("address")
    if not isinstance(address, str) or not _ADDRESS.fullmatch(address):
        raise CaptureError("HYPRLAND_PROTOCOL: client address is not a hex address")
    x, y = _pair(client.get("at"), "at")
    width, height = _pair(client.get("size"), "size")
    hidden = client.get("hidden")
    if not isinstance(hidden, bool):
        raise CaptureError("HYPRLAND_PROTOCOL: client field hidden is not a bool")
    return WindowInfo(address, _int(client.get("pid"), "pid"), x, y, width, height, hidden)


def _clients() -> list[dict]:
    clients = _query("clients")
    if not isinstance(clients, list):
        raise CaptureError("HYPRLAND_PROTOCOL: clients reply is not a list")
    return [client for client in clients if isinstance(client, dict) and client.get("mapped") is True]


def window_info(address: str) -> WindowInfo:
    for client in _clients():
        if client.get("address") == address:
            return parse_client(client)
    raise CaptureError(f"WINDOW_NOT_FOUND: the Hyprland window {address} is gone")


def find_window(pids: set[int], timeout_s: float = WINDOW_TIMEOUT_S) -> WindowInfo:
    deadline = _clock() + timeout_s
    while True:
        matches = [info for info in map(parse_client, _clients()) if info.pid in pids]
        if len(matches) > 1:
            raise CaptureError(f"WINDOW_AMBIGUOUS: {len(matches)} Hyprland windows belong to pids {sorted(pids)}")
        if matches:
            return matches[0]
        if _clock() >= deadline:
            raise CaptureError(f"WINDOW_NOT_FOUND: no Hyprland window for pids {sorted(pids)} within {timeout_s}s")
        _sleep(POLL_S)


def device_listed(_dev) -> bool:
    """Whether Hyprland lists the bench device as a keyboard or pointer.

    Hyprland's device list carries names, not event nodes, so this matches the bench device's name;
    the exclusive bench lock keeps a second bench device from existing at the same time.
    """
    devices = _query("devices")
    if not isinstance(devices, dict):
        raise CaptureError("HYPRLAND_PROTOCOL: devices reply is not an object")
    names = [entry.get("name") for kind in ("keyboards", "mice")
             for entry in devices.get(kind) or [] if isinstance(entry, dict)]
    return any(isinstance(name, str) and _DEVICE.fullmatch(name) for name in names)


def wheel_sign() -> int:
    """-1 when Hyprland inverts wheel input (`input:natural_scroll`), else 1.

    The drivers scroll down first and prime with a no-op notch up at the top of the page; with
    natural scrolling the device must send the opposite detent for the same content movement.
    Per-device overrides are not consulted: the bench device has a name no config can know.
    """
    option = _query("getoption", "input:natural_scroll")
    if not isinstance(option, dict) or not isinstance(option.get("bool"), bool):
        raise CaptureError("HYPRLAND_PROTOCOL: input:natural_scroll is not a bool option")
    return -1 if option["bool"] else 1


def _ints(**values: int) -> None:
    for name, value in values.items():
        if type(value) is not int:
            raise TypeError(f"{name} must be int")


def _target(win: WindowInfo) -> str:
    if not _ADDRESS.fullmatch(win.uuid):
        raise CaptureError(f"HYPRLAND_PROTOCOL: window address {win.uuid[:40]!r} is not a hex address")
    return f'window = "address:{win.uuid}"'


def cursor_pos() -> tuple[int, int]:
    pos = _query("cursorpos")
    if not isinstance(pos, dict):
        raise CaptureError("HYPRLAND_PROTOCOL: cursorpos reply is not an object")
    return _int(pos.get("x"), "x"), _int(pos.get("y"), "y")


def scale_at(x: int, y: int) -> float:
    """The scale of the monitor that holds the logical point (else the focused one)."""
    return _monitor_info(x, y)[1]


def _monitor_at(x: int, y: int) -> tuple[int, int, int, int]:
    """Logical (x, y, width, height) of the monitor that holds the point, else the focused one."""
    return _monitor_info(x, y)[0]


def _monitor_info(x: int, y: int) -> tuple[tuple[int, int, int, int], float]:
    monitors = _query("monitors")
    if not isinstance(monitors, list) or not monitors:
        raise CaptureError("HYPRLAND_PROTOCOL: monitors reply is not a non-empty list")
    boxes = []
    for monitor in monitors:
        try:
            scale = float(monitor["scale"])
            transposed = int(monitor.get("transform", 0)) % 2 == 1
            width, height = int(monitor["width"]), int(monitor["height"])
            if transposed:
                width, height = height, width
            box = (int(monitor["x"]), int(monitor["y"]), round(width / scale), round(height / scale))
        except (KeyError, TypeError, ValueError, ZeroDivisionError) as error:
            raise CaptureError("HYPRLAND_PROTOCOL: malformed monitor entry") from error
        if box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]:
            return box, scale
        boxes.append((bool(monitor.get("focused")), (box, scale)))
    return next((info for focused, info in boxes if focused), boxes[0][1])


class Windows:
    """Window control through hyprctl. `tools_dir` and `run_tag` match KWinScripts' signature."""

    def __init__(self, tools_dir: Path | None = None, run_tag: str = ""):
        self.tools_dir, self.run_tag = tools_dir, run_tag

    @staticmethod
    def wheel_sign() -> int:
        return wheel_sign()

    def place(self, win: WindowInfo, width: int, height: int, cursor_dx: int, cursor_dy: int) -> WindowInfo:
        """Float and size the window, centre it on the cursor's monitor, focus it, and put the
        cursor at (cursor_dx, cursor_dy) inside it.

        A window that has only just mapped can still be in its tiling layout's open animation and
        miss a dispatch, so the (idempotent) sequence is re-sent every REAPPLY_S until it holds.
        """
        _ints(width=width, height=height, cursor_dx=cursor_dx, cursor_dy=cursor_dy)
        target = _target(win)
        mx, my, mw, mh = _monitor_at(*cursor_pos())
        x, y = mx + max(0, (mw - width) // 2), my + max(0, (mh - height) // 2)

        def apply() -> None:
            _dispatch(f'hl.dsp.window.float({{ action = "set", {target} }})')
            _dispatch(f"hl.dsp.window.resize({{ x = {width}, y = {height}, {target} }})")
            _dispatch(f"hl.dsp.window.move({{ x = {x}, y = {y}, {target} }})")
            _dispatch(f"hl.dsp.focus({{ {target} }})")
            _dispatch(f"hl.dsp.cursor.move({{ x = {x + cursor_dx}, y = {y + cursor_dy} }})")
        apply()
        return self._await_geometry(win, width, height, (x, y), apply)

    def resize_to(self, win: WindowInfo, width: int, height: int) -> WindowInfo:
        """Resize in place (the origin is kept, the window is not focused) and verify the geometry."""
        self.resize_unverified(win, width, height)
        return self._await_geometry(win, width, height)

    def resize_unverified(self, win: WindowInfo, width: int, height: int) -> None:
        """`resize_to` without the geometry poll, for callers that must keep a tight cadence."""
        _ints(width=width, height=height)
        _dispatch(f"hl.dsp.window.resize({{ x = {width}, y = {height}, {_target(win)} }})")

    def arm_under_cursor(self, win: WindowInfo) -> WindowInfo:
        """Prove the window is the active one, not hidden and under the cursor, and raise it.

        Hyprland reports the active window and the cursor separately, so both are read back each
        poll; the window is brought to the top of the floating layer once they agree, so another
        floating window cannot cover it for the rest of the run.
        """
        target = _target(win)
        deadline = _clock() + ARM_TIMEOUT_S
        while True:
            active = _query("activewindow")
            info = window_info(win.uuid)
            cx, cy = cursor_pos()
            if (isinstance(active, dict) and active.get("address") == win.uuid and not info.minimized
                    and info.x <= cx < info.x + info.width and info.y <= cy < info.y + info.height):
                _dispatch(f'hl.dsp.window.alter_zorder({{ mode = "top", {target} }})')
                return info
            if _clock() >= deadline:
                raise CaptureError("POINTER_NOT_OVER_WINDOW: the bench window is not active under the cursor")
            _sleep(POLL_S)

    def _await_geometry(self, win: WindowInfo, width: int, height: int,
                        origin: tuple[int, int] | None = None, reapply=None) -> WindowInfo:
        deadline = _clock() + GEOMETRY_TIMEOUT_S
        next_apply = _clock() + REAPPLY_S
        while True:
            info = window_info(win.uuid)
            sized = (abs(round(info.width) - width) <= GEOMETRY_TOLERANCE_PX
                     and abs(round(info.height) - height) <= GEOMETRY_TOLERANCE_PX)
            placed = origin is None or (abs(round(info.x) - origin[0]) <= GEOMETRY_TOLERANCE_PX
                                        and abs(round(info.y) - origin[1]) <= GEOMETRY_TOLERANCE_PX)
            if sized and placed:
                return info
            if reapply is not None and _clock() >= next_apply:
                reapply()
                next_apply = _clock() + REAPPLY_S
            if _clock() >= deadline:
                raise CaptureError(f"HYPRLAND_GEOMETRY_NOT_APPLIED: wanted {width}x{height}"
                                   f"{'' if origin is None else f' at {origin[0]},{origin[1]}'}, window is "
                                   f"{round(info.width)}x{round(info.height)} at {round(info.x)},{round(info.y)}")
            _sleep(POLL_S)
