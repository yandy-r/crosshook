"""G6 presentation: the scripted native session with the stall log armed, one row for the session."""
from __future__ import annotations

import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_collect
import bench_stalls
from bench_capture import CaptureError
import test_bench_collect as tbc  # a module reference, so its own tests are not collected here again

HEADER = bench_stalls.HEADER + "\n"


class StallReady(tbc.FakeDrivenReady):
    """Also writes the stall log the native app would write when the launch armed it."""

    def __init__(self, logs: list[str] | None):
        super().__init__()
        self.logs = logs  # one log text per launch, in launch order; None writes no log at all

    def __call__(self, command, env, timeout, exit_after, events=False):
        result = super().__call__(command, env, timeout, exit_after, events)
        if self.logs is not None and bench_stalls.ENV in env:
            Path(env[bench_stalls.ENV]).write_text(self.logs.pop(0))
        return result


class G6Tests(unittest.TestCase):
    check_instance, count_kwin, rows = tbc.DrivenTests.check_instance, tbc.DrivenTests.count_kwin, tbc.DrivenTests.rows

    def setUp(self):
        tbc.DrivenTests.setUp(self)
        self.args.scenarios = {"G6": ["library_grid"]}
        self.use_logs([HEADER + "10 20000 a::B\n", HEADER + "20 60000 c::D\n30 17000 e\n"])

    def use_logs(self, logs):
        self.fake_stalls = StallReady(logs)
        self.fake_stalls.steps = self.fake.steps
        patcher = patch.object(bench_collect, "ready", self.fake_stalls)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_one_row_counts_every_launch_and_observations_list_each_stall(self):
        (row,) = self.rows("G6")
        self.assertEqual((row["stalls_over_16ms"], row["stalls_over_50ms"], row["status"]), (3, 1, "captured"))
        self.assertGreaterEqual(row["duration_s"], 0)
        logs = [Path(call[1][bench_stalls.ENV]) for call in self.fake_stalls.calls]
        base = self.root / "present/G6/library_grid"
        self.assertEqual(logs, [base / "iter-1/stalls.log", base / "iter-2/stalls.log"])
        observations = (self.root / "observations/G6-stalls.csv").read_text().splitlines()
        self.assertEqual(observations[1:], ["library_grid,1,10,20.000,a::B", "library_grid,2,20,60.000,c::D",
                                            "library_grid,2,30,17.000,e"])
        self.assertEqual({call[0] for call in self.drive_calls}, {"G4"})

    def test_a_launch_that_wrote_no_log_fails_instead_of_counting_zero(self):
        self.use_logs(None)
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_MISSING"):
            self.rows("G6")

    def test_discarded_frames_do_not_stop_the_session(self):
        self.fake_stalls.extra_discards = 30  # far over MAX_DISCARD_RATE inside the window
        (row,) = self.rows("G6")
        self.assertEqual(row["status"], "captured")

    def test_the_positive_control_reaches_every_g6_launch(self):
        self.args.inject_stall_ms = 40
        self.rows("G6")
        self.assertEqual([call[1].get(bench_stalls.INJECT_ENV) for call in self.fake_stalls.calls], ["40", "40"])

    def test_g4_and_g5_launches_never_arm_the_stall_log(self):
        self.args.scenarios = {"G4": ["library"]}
        self.rows("G4")
        self.assertTrue(all(bench_stalls.ENV not in call[1] for call in self.fake_stalls.calls))

    def test_typing_and_gamepad_scenarios_run_the_g5_driver_with_their_device(self):
        self.args.scenarios = {"G6": ["library_search", "library_gamepad"]}
        self.args.trials = 2
        calls = []

        def g5_iteration(args, command_for, env, scenario, number, dev, state, session=None):
            calls.append((scenario, number, dev, state, session))
            path = bench_collect._present_dir(env, session, number, scenario) / bench_stalls.LOG_NAME
            path.write_text(HEADER)

        pads = []

        class FakePad(tbc.FakeDevice):
            def __init__(self):
                super().__init__()
                pads.append(self)
        with patch.object(bench_collect, "_g5_iteration", g5_iteration), \
                patch.object(bench_collect, "GamepadDevice", FakePad), \
                patch.object(bench_collect, "settle_gamepad", lambda pad: None):
            (row,) = self.rows("G6")
        self.assertEqual(row["stalls_over_16ms"], 0)
        keyboard = tbc.FakeDevice.instances[0]
        self.assertEqual(calls, [("library_search", 1, keyboard, None, "G6"), ("library_search", 2, keyboard, None, "G6"),
                                 ("library_gamepad", 1, pads[0], None, "G6"), ("library_gamepad", 2, pads[0], None, "G6")])
        self.assertTrue(pads[0].closed and keyboard.closed)


if __name__ == "__main__":
    unittest.main()
