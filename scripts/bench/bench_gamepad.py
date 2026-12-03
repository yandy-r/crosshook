"""Allowlisted virtual gamepad over /dev/uinput for the gamepad-to-focus collector (stdlib only).

The device advertises a standard pad (face buttons, bumpers, Select/Start/Mode, stick clicks, the
four D-pad buttons and a left stick), so udev tags it `ID_INPUT_JOYSTICK` and grants the seat user
read access (`uaccess`), which is what the native UI's gilrs reader enumerates. It can only emit the
D-pad left and right buttons; every press is paired with its release, and closing the device
releases anything still held (InputDevice's contract).
"""
from __future__ import annotations

import os
import struct
import time
from collections.abc import Callable
from pathlib import Path

from bench_capture import CaptureError
from bench_drivers import _contained_settings_path, _remove_settings
from bench_provenance import write_private
import bench_input
from bench_input import BUS_VIRTUAL, EV_KEY, UI_DEV_SETUP, UI_SET_EVBIT, UI_SET_KEYBIT, _SETUP, InputDevice

EV_ABS = 3
UI_SET_ABSBIT = 0x40045567
UI_ABS_SETUP = 0x401C5504  # _IOW('U', 4, struct uinput_abs_setup), 28 bytes
ABS_X, ABS_Y = 0, 1
BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST = 0x130, 0x131, 0x133, 0x134
BTN_TL, BTN_TR, BTN_SELECT, BTN_START, BTN_MODE, BTN_THUMBL, BTN_THUMBR = (
    0x136, 0x137, 0x13A, 0x13B, 0x13C, 0x13D, 0x13E)
BTN_DPAD_UP, BTN_DPAD_DOWN, BTN_DPAD_LEFT, BTN_DPAD_RIGHT = 0x220, 0x221, 0x222, 0x223
PAD_BUTTONS = (BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_SELECT, BTN_START, BTN_MODE,
               BTN_THUMBL, BTN_THUMBR, BTN_DPAD_UP, BTN_DPAD_DOWN, BTN_DPAD_LEFT, BTN_DPAD_RIGHT)
PAD_NAME = b"crosshook-bench-pad"
# pid.codes test PID (0x1209:0x0001); no SDL mapping names it, so gilrs uses the evdev button codes.
PAD_VENDOR, PAD_PRODUCT = 0x1209, 0x0001
_ABS_SETUP = struct.Struct("HHiiiiii")  # code, pad, value, minimum, maximum, fuzz, flat, resolution
STICK_RANGE = (-32768, 32767)
READABLE_TIMEOUT_S = 3.0
READABLE_POLL_S = 0.05
DEV_INPUT = Path("/dev/input")


class GamepadDevice(InputDevice):
    """A virtual pad that can only press D-pad left and right."""

    ALLOWED = frozenset({BTN_DPAD_LEFT, BTN_DPAD_RIGHT})

    def _declare(self, fd: int) -> None:
        _ioctl = bench_input._ioctl  # looked up per call: the tests' seam
        _ioctl(fd, UI_SET_EVBIT, EV_KEY)
        _ioctl(fd, UI_SET_EVBIT, EV_ABS)
        for code in PAD_BUTTONS:
            _ioctl(fd, UI_SET_KEYBIT, code)
        for axis in (ABS_X, ABS_Y):
            _ioctl(fd, UI_SET_ABSBIT, axis)
            _ioctl(fd, UI_ABS_SETUP, _ABS_SETUP.pack(axis, 0, 0, *STICK_RANGE, 16, 128, 0))
        _ioctl(fd, UI_DEV_SETUP, _SETUP.pack(BUS_VIRTUAL, PAD_VENDOR, PAD_PRODUCT, 1, PAD_NAME, 0))

    def wheel(self, notches: int) -> int:
        raise ValueError("the bench gamepad has no wheel")


CONTROLLER_SETTINGS = '[ui]\ncontroller_mode = "on"\n'


def prepare_settings(scenario: str, env: dict[str, str], flatpak: bool, gamepad: bool) -> None:
    """Start every G5 launch from no isolated `settings.toml`; a gamepad scenario then turns controller
    mode on, which is what starts the app's gilrs reader. Only a path inside the bench root is touched."""
    path = _contained_settings_path(env, flatpak)
    _remove_settings(path)
    if gamepad:
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        write_private(path, CONTROLLER_SETTINGS)


def settle_gamepad(pad: GamepadDevice, clock: Callable[[], float] = time.monotonic,
                   sleep: Callable[[float], None] = time.sleep,
                   readable: Callable[[str], bool] = lambda path: os.access(path, os.R_OK)) -> None:
    """Wait until this user can read the pad's event node: udev applies the seat ACL (uaccess)
    after the node appears, and a reader that enumerates before it skips the device."""
    node = DEV_INPUT / pad.event_node()
    deadline = clock() + READABLE_TIMEOUT_S
    while not readable(str(node)):
        if clock() >= deadline:
            raise CaptureError(f"INPUT_DEVICE_DENIED: {node.name} of the bench gamepad is not readable; "
                               "udev did not tag it as a joystick for this seat (uaccess)")
        sleep(READABLE_POLL_S)
