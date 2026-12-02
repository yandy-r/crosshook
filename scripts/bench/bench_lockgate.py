"""Background session-lock gate for drivers whose input cadence cannot wait on the lock probe."""
from __future__ import annotations

import threading
from collections.abc import Callable

from bench_capture import CaptureError
from bench_session import locked_error, session_locked


class BackgroundLockGate:
    """A session-lock gate whose probe never blocks the caller.

    `session_locked()` spawns processes and would stall a fast input cadence, so a daemon thread
    asks every `period_s` and `check` only reads its last answer (at most `period_s` plus one probe
    stale). The first answer is taken before the constructor returns. A lock seen once stays seen.
    """

    def __init__(self, period_s: float, probe: Callable[[], bool] = session_locked):
        self._probe, self._period_s = probe, period_s
        self._locked = probe()
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, name="bench-lock-gate", daemon=True)
        self._thread.start()

    def _run(self) -> None:
        while not self._stop.wait(self._period_s):
            if self._probe():
                self._locked = True
                return

    def check(self, context: str) -> None:
        if self._locked:
            raise CaptureError(locked_error(context))

    def close(self) -> None:
        self._stop.set()
        self._thread.join(timeout=self._period_s + 2.5)
