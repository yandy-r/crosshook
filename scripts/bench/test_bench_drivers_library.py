"""Native Library scenarios: the faster-than-refresh scroll plan, `await_library_page` as the G4
`before_prime` hook, the scenario prep, the background lock gate and the runner gates; fakes for the
clock, app and shim log."""
import sys
import threading
import time
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench
import bench_drivers as bd
import bench_drivers_g5 as g5
import bench_drivers_library as library
import bench_guard
import bench_input as bi
from bench_capture import CaptureError
from bench_events import Begin
from bench_lockgate import BackgroundLockGate
from test_bench_drivers import DriverTestCase


class LibraryEvents:
    """The app's side: BENCH_BEGIN after `begin_after` timed-out slices."""

    def __init__(self, world, begin_after: int = 0):
        self.world, self.begin_after = world, begin_after
        self.begin_calls: list[float] = []

    def wait_begin(self, timeout_s):
        self.begin_calls.append(timeout_s)
        if len(self.begin_calls) <= self.begin_after:
            self.world.sleep(timeout_s)
            raise CaptureError("BEGIN_TIMEOUT: no BENCH_BEGIN")
        self.world.events.append(("begin",))
        return Begin(1, "library_grid")

    def check(self):
        pass


class FastScrollTests(DriverTestCase):
    def g4_library(self, scenario="library_grid", events=None):
        events = events or LibraryEvents(self.world)
        hook = lambda: library.await_library_page(self.proc, events, self.log_dir, 1.0,  # noqa: E731
                                                  self.world.clock, self.world.sleep)
        return bd.drive_g4(self.proc, scenario, self.log_dir, self.kwin, self.dev, self.world.clock,
                           self.world.sleep, before_prime=hook, events=events)

    def test_library_scenarios_scroll_faster_than_any_refresh_in_long_legs(self):
        for scenario in bd.LIBRARY_SCENARIOS:
            with self.subTest(scenario=scenario):
                self.world.events.clear()
                result = self.g4_library(scenario)
                _priming, *timed = self.wheels()
                leg = [-1] * bd.FAST_SCROLL_LEG + [1] * bd.FAST_SCROLL_LEG
                self.assertEqual([event[1] for event in timed],
                                 leg * (bd.FAST_SCROLL_NOTCHES // bd.FAST_SCROLL_LEG))
                stamps = [event[2] for event in timed]
                self.assertEqual({b - a for a, b in zip(stamps, stamps[1:])}, {int(bd.FAST_NOTCH_S * 1e9)})
                self.assertLess(bd.FAST_NOTCH_S, 1 / 240)  # above E1's 180 Hz and any 240 Hz panel
                self.assertEqual(result.injected, 2 * bd.FAST_SCROLL_NOTCHES)
                self.assertEqual(self.kwin.placed[-1], (1280, 900, 640, 450))

    def test_the_scroll_never_goes_above_the_top(self):
        position = 0
        for direction in bd._scroll_pattern(bd.FAST_PLAN):
            position -= direction  # -1 scrolls down
            self.assertGreaterEqual(position, 0)
        self.assertEqual(position, 0)

    def test_the_other_scenarios_keep_the_33_ms_plan(self):
        for scenario in ("library", "console", "settings", "health"):
            self.assertIs(bd.scroll_plan(scenario), bd.DEFAULT_PLAN)
        self.assertEqual(bd._scroll_pattern(), bd._scroll_pattern(bd.DEFAULT_PLAN))

    def test_begin_comes_before_the_priming_notch(self):
        events = LibraryEvents(self.world, begin_after=2)
        self.g4_library(events=events)
        begin = self.world.events.index(("begin",))
        first_wheel = next(i for i, event in enumerate(self.world.events) if event[0] == "wheel")
        self.assertLess(begin, first_wheel)
        self.assertEqual(len(events.begin_calls), 3)

    def test_no_begin_fails_before_any_notch(self):
        events = LibraryEvents(self.world, begin_after=10_000)
        with self.assertRaisesRegex(CaptureError, "^BEGIN_TIMEOUT"):
            self.g4_library(events=events)
        self.assertEqual(self.wheels(), [])

    def test_a_page_that_keeps_presenting_fails_with_not_settled(self):
        self.last_frame = lambda: self.world.now
        with self.assertRaisesRegex(CaptureError, "^LIBRARY_NOT_SETTLED"):
            self.g4_library()
        self.assertEqual(self.wheels(), [])

    def test_a_locked_session_stops_the_fast_scroll(self):
        self.world.locked = True
        with self.assertRaisesRegex(CaptureError, "^SESSION_LOCKED"):
            self.g4_library()


class BackgroundLockGateTests(unittest.TestCase):
    def test_the_first_answer_is_taken_before_it_returns(self):
        gate = BackgroundLockGate(60, lambda: True)
        self.addCleanup(gate.close)
        with self.assertRaisesRegex(CaptureError, "^SESSION_LOCKED"):
            gate.check("during the scroll")

    def test_a_later_lock_is_seen_without_blocking_check(self):
        answers = iter([False, False, True])
        locked = threading.Event()

        def probe():
            answer = next(answers, True)
            if answer:
                locked.set()
            return answer

        gate = BackgroundLockGate(0.01, probe)
        self.addCleanup(gate.close)
        gate.check("before")
        self.assertTrue(locked.wait(5))
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            try:
                gate.check("after")
            except CaptureError as error:
                self.assertTrue(str(error).startswith("SESSION_LOCKED"))
                return
            time.sleep(0.01)
        self.fail("the background lock was never reported")

    def test_close_stops_the_thread(self):
        gate = BackgroundLockGate(0.01, lambda: False)
        gate.close()
        self.assertFalse(gate._thread.is_alive())


class ScenarioPrepTests(unittest.TestCase):
    def test_library_scenarios_pass_their_own_app_scenario(self):
        env = {"HOME": "/h", "CROSSHOOK_BENCH_ROOT": "/tmp/crosshook-bench-x/root",
               "CROSSHOOK_BENCH_LOG": "/x", "CROSSHOOK_BENCH_LOG_RATE": "5000"}
        with patch.object(bd, "_contained_settings_path", lambda env, flatpak: Path("/nonexistent/settings.toml")), \
                patch.object(bd, "_remove_settings", lambda path: None):
            for scenario in bd.LIBRARY_SCENARIOS:
                updated = bd.prepare_scenario(scenario, env, False)
                self.assertEqual(updated[bench_guard.ENV_SCENARIO], scenario)
                self.assertNotIn("CROSSHOOK_BENCH_LOG", updated)
                self.assertNotIn("CROSSHOOK_BENCH_LOG_RATE", updated)

    def test_library_search_types_q_then_backspace(self):
        self.assertEqual(g5.G5_KEYS["library_search"], (bi.LETTER_KEYS[bi.ALLOWED_SEARCH], bi.KEY_BACKSPACE))


class RunnerGateTests(unittest.TestCase):
    PRESENT = ["--variant", "C-gpui", "--env", "E1", "--collect", "presentation"]

    def test_library_scenarios_are_opt_in_and_parse_per_metric(self):
        args = bench.arguments([*self.PRESENT, "--metrics", "G4,G5",
                                "--scenario", "library_grid,library_list,library_search"])
        self.assertEqual(args.scenarios, {"G4": ["library_grid", "library_list"], "G5": ["library_search"]})
        default = bench.arguments([*self.PRESENT, "--metrics", "G4,G5"])
        self.assertNotIn("library_grid", default.scenarios["G4"])
        self.assertNotIn("library_search", default.scenarios["G5"])

    def gate(self, metric, scenario, *, fixtures):
        args = bench.arguments([*self.PRESENT, "--metric", metric, "--scenario", scenario,
                                *(["--fixtures", "/fixtures"] if fixtures else [])])
        with patch.object(bench.shutil, "which", return_value="/usr/bin/gdbus"), \
                patch.object(bench, "require_no_instance"):
            bench._require_gates(args, [metric])

    def test_library_scenarios_need_the_500_profile_fixtures(self):
        for metric, scenario in (("G4", "library_grid"), ("G4", "library_list"), ("G5", "library_search")):
            with self.subTest(scenario=scenario):
                with self.assertRaisesRegex(CaptureError, rf"^FIXTURES_REQUIRED: {scenario} need"):
                    self.gate(metric, scenario, fixtures=False)
                self.gate(metric, scenario, fixtures=True)

    def test_library_scenarios_refuse_a_non_native_variant(self):
        args = bench.arguments(["--variant", "B", "--env", "E1", "--collect", "presentation", "--metric", "G4",
                                "--scenario", "library_grid", "--fixtures", "/fixtures"])
        with patch.object(bench.shutil, "which", return_value="/usr/bin/gdbus"), \
                patch.object(bench, "require_no_instance"):
            with self.assertRaisesRegex(CaptureError, r"^NATIVE_ONLY: library_grid"):
                bench._require_gates(args, ["G4"])


if __name__ == "__main__":
    unittest.main()
