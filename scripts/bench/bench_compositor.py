"""Which compositor drives the presentation drivers: KWin over D-Bus or Hyprland through hyprctl.

KWin wins when it owns its D-Bus name (a KWin session, also one started from a Hyprland desktop on
another VT); otherwise a reachable Hyprland instance is used. Both backends expose the same surface
(`find_window`, `device_listed` and `windows(tools_dir, run_tag)` with `place`, `resize_to`,
`resize_unverified`, `arm_under_cursor` and `wheel_sign`), so the drivers never branch on it.
The choice is made once per process (`select`) and recorded in the provenance (`name`).
"""
from __future__ import annotations

import shutil
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import bench_hyprland
import bench_kwin
from bench_capture import CaptureError
from bench_session import name_has_owner

UNSUPPORTED = ("UNSUPPORTED_COMPOSITOR: the input drivers need KWin on the session bus or a running "
               "Hyprland instance")


@dataclass(frozen=True)
class Backend:
    name: str
    require: Callable[[], None]
    find_window: Callable[..., object]
    device_listed: Callable[[object], bool]
    windows: Callable[[Path, str], object]


def _kwin_device_listed(dev) -> bool:
    return f"'{dev.event_node()}'" in bench_kwin.input_device_sysnames()


KWIN = Backend("kwin", bench_kwin.require_kwin, bench_kwin.find_window, _kwin_device_listed,
               bench_kwin.KWinScripts)
HYPRLAND = Backend("hyprland", bench_hyprland.require, bench_hyprland.find_window,
                   bench_hyprland.device_listed, bench_hyprland.Windows)

_selected: Backend | None = None


def detect() -> Backend:
    """KWin when it owns its bus name, else Hyprland when an instance is reachable."""
    if shutil.which("gdbus") is not None and name_has_owner(bench_kwin.DEST) is True:
        return KWIN
    if bench_hyprland.available():
        return HYPRLAND
    raise CaptureError(UNSUPPORTED)


def planned_name() -> str:
    """The backend `select` would choose, without checking it: "kwin" when neither answers, because
    the collector then refuses with UNSUPPORTED_COMPOSITOR before any input."""
    if _selected is not None:
        return _selected.name
    try:
        return detect().name
    except CaptureError:
        return KWIN.name


def select() -> Backend:
    """Detect, check and remember the backend for this process; later calls return the same one."""
    global _selected
    if _selected is None:
        backend = detect()
        backend.require()
        _selected = backend
    return _selected


def active() -> Backend:
    """The backend `select` chose; selecting it first if no driver has asked yet."""
    return _selected or select()


def reset() -> None:
    """Forget the choice (tests)."""
    global _selected
    _selected = None
