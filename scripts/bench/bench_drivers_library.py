"""G4 native Library readiness: wait until the production Library is loaded and idle, before the
priming notch.

`library_grid` and `library_list` run against crosshook-ui's production shell. Its probe
(`crosshook-ui/src/bench/library.rs`) waits until the 500 profiles are loaded and visible (the list
scenario first switches the page to the list) and then sends `BENCH_BEGIN` on the next frame. Cover
art keeps decoding after that, so the runner also waits for the presentation to go idle; only then
may the scroll start. `await_library_page` is the `before_prime` hook of `drive_g4`. The caller owns
the EventReader.
"""
from __future__ import annotations

import time
from collections.abc import Callable
from pathlib import Path

from bench_drivers import IDLE_S, IDLE_TIMEOUT_S, _LockGate, _wait_idle, wait_sliced
from bench_events import EventReader

BEGIN_EXTRA_S = 30.0   # the 500-profile load, the first presentation and, for the list, the view switch


def await_library_page(proc, events: EventReader, log_dir: Path, mark_timeout: float,
                       clock: Callable[[], int] = time.monotonic_ns,
                       sleep: Callable[[float], None] = time.sleep) -> None:
    """Block until the Library is loaded, drawn and idle, or raise a `CaptureError`.

    `BEGIN_TIMEOUT` (no `BENCH_BEGIN`: a Classic build, a shell without the Library, or an empty
    fixture) or `LIBRARY_NOT_SETTLED` (the page kept presenting for IDLE_TIMEOUT_S).
    """
    gate = _LockGate(clock)
    wait_sliced(proc, gate, events.wait_begin, "BEGIN_TIMEOUT", mark_timeout + BEGIN_EXTRA_S,
                "while waiting for the Library")
    _wait_idle(proc, log_dir, clock, sleep, IDLE_TIMEOUT_S, "LIBRARY_NOT_SETTLED", IDLE_S, "Library")
