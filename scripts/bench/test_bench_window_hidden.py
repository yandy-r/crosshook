"""The app's `BENCH_WAITING:` presentation notices and the WINDOW_HIDDEN failure (YAN-2052)."""
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench
import bench_capture
from bench_capture import CaptureError, ready
from bench_guard import Originals
from bench_session import WINDOW_NOT_PRESENTED, WINDOW_PRESENTED, presentation_notice


def _app(*lines: str, ready_line: bool = False, sleep: float = 30) -> list[str]:
    """A fake app that writes `lines` on stderr, optionally READY, then sleeps."""
    code = ["import sys,time"]
    code += [f"print({line!r},file=sys.stderr,flush=True)" for line in lines]
    if ready_line:
        code.append("print('READY',time.clock_gettime_ns(time.CLOCK_MONOTONIC),file=sys.stderr,flush=True)")
    code.append(f"time.sleep({sleep})")
    return [sys.executable, "-c", ";".join(code)]


class PresentationNoticeTests(unittest.TestCase):
    def test_exact_lines_only(self):
        self.assertIs(presentation_notice(WINDOW_NOT_PRESENTED), True)
        self.assertIs(presentation_notice(WINDOW_PRESENTED), False)
        for other in ("", "BENCH_WAITING:", "BENCH_WAITING: window not presented ",
                      " BENCH_WAITING: window not presented", "BENCH_WAITING: something else",
                      "READY 1", "BENCH_ERROR: window not presented"):
            self.assertIsNone(presentation_notice(other), other)

    def test_line_texts_match_the_app_contract(self):
        # crosshook-app writes these exact lines (bench/presentation.rs); keep both sides in step.
        self.assertEqual(WINDOW_NOT_PRESENTED, "BENCH_WAITING: window not presented")
        self.assertEqual(WINDOW_PRESENTED, "BENCH_WAITING: window presented again")


class WindowHiddenCaptureTests(unittest.TestCase):
    def setUp(self):
        unlocked = patch.object(bench_capture, "session_locked", return_value=False)
        unlocked.start()
        self.addCleanup(unlocked.stop)

    def test_hidden_notice_turns_timeout_into_window_hidden(self):
        with self.assertRaisesRegex(CaptureError, "^WINDOW_HIDDEN: no READY within 2 s and the app reported "
                                                  "its window not presented; .*minimize.*Last stderr: booted \\| "
                                                  "BENCH_WAITING: window not presented$"):
            ready(_app("booted", WINDOW_NOT_PRESENTED), dict(os.environ), 2, True)

    def test_presented_again_restores_ready_timeout(self):
        with self.assertRaisesRegex(CaptureError, "^READY_TIMEOUT: "):
            ready(_app(WINDOW_NOT_PRESENTED, WINDOW_PRESENTED), dict(os.environ), 2, True)

    def test_last_notice_wins(self):
        with self.assertRaisesRegex(CaptureError, "^WINDOW_HIDDEN: "):
            ready(_app(WINDOW_NOT_PRESENTED, WINDOW_PRESENTED, WINDOW_NOT_PRESENTED), dict(os.environ), 2, True)

    def test_ready_after_hidden_notice_still_succeeds(self):
        proc, ready_ms = ready(_app(WINDOW_NOT_PRESENTED, ready_line=True, sleep=0), dict(os.environ), 10, True)
        self.assertEqual(proc.returncode, 0)
        self.assertGreaterEqual(ready_ms, 0)

    def test_lookalike_line_is_not_a_notice(self):
        with self.assertRaisesRegex(CaptureError, "^READY_TIMEOUT: "):
            ready(_app("BENCH_WAITING: window not presented yet"), dict(os.environ), 2, True)

    def test_locked_session_wins_over_hidden_notice(self):
        states = iter([False])
        with patch.object(bench_capture, "session_locked", side_effect=lambda: next(states, True)), \
                self.assertRaisesRegex(CaptureError, "^SESSION_LOCKED: the session is locked after waiting for READY"):
            ready(_app(WINDOW_NOT_PRESENTED), dict(os.environ), 2, True)

    def test_window_hidden_exits_one(self):
        original = Originals("/nonexistent-home", "/nonexistent-home", {}, None)
        with tempfile.TemporaryDirectory() as temp, \
                patch.object(bench.Originals, "capture", return_value=original), \
                patch.object(bench, "capture", side_effect=CaptureError("WINDOW_HIDDEN: x")), \
                patch.object(bench, "launch_command", return_value=["app"]), \
                patch.object(bench, "make_dirs"):
            self.assertEqual(bench.main(["--variant", "A", "--env", "E1", "--metric", "G2", "--binary", sys.executable,
                                         "--output", f"{temp}/out", "--tmp-root", f"{temp}/runs"]), 1)


if __name__ == "__main__":
    unittest.main()
