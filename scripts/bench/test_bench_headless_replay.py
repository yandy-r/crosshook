"""The headless gate's console throughput step and the replay frame window it shares with G8."""
import json
import sys
import unittest
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_headless
from bench_headless_replay import CONSOLE_MAX_LINES, console_throughput, replay_window

FRAMES_MS = (1000, 1250, 1500, 1750, 2000, 2500, 2600)


def capture(*markers):
    run = MagicMock()
    run.wait.side_effect = list(markers)
    run.frames.return_value = [SimpleNamespace(presented_ns=ms * 1_000_000) for ms in FRAMES_MS]
    return run


def launcher(run, calls):
    @contextmanager
    def launch(binary, root, shim, out, env):
        calls.append((binary, root, shim, out, env))
        yield run
    return launch


REPLAY = [(1_000_000_000,), (2_000_000_000,), (2_500_000_000,)]


class ConsoleThroughputTests(unittest.TestCase):
    def run_step(self, ring):
        run = capture((), *REPLAY, ring)
        calls = []
        with patch("bench_headless_replay.time.sleep"):
            result = console_throughput(launcher(run, calls), SimpleNamespace(binary=Path("ui")),
                                        Path("/fixture"), Path("shim"), Path("out"))
        return result, run, calls

    def test_reports_the_frames_until_the_console_drew_the_last_lines_and_the_ring_it_kept(self):
        result, run, calls = self.run_step((3_000_000_000, 10_000, 3 * 1024 * 1024, 50_000))
        self.assertEqual(result, {"console_frame_ms": [250, 250, 250, 250, 500],
                                  "console_retained_mb": [3.0], "console_retained_lines": [10_000]})
        run.ready.assert_called_once()
        run.send.assert_called_once_with("GO")
        self.assertEqual(run.wait.call_args_list[0].args[0], r"BENCH_BEGIN (\d+) console_throughput")

    def test_launches_the_native_scenario_at_the_acceptance_rate_on_the_seed_fixture(self):
        _, _, calls = self.run_step((3_000_000_000, 10_000, 1024, 50_000))
        (_, _, _, _, env), = calls
        self.assertEqual(env, {"CROSSHOOK_BENCH_SCENARIO": "console_throughput",
                               "CROSSHOOK_BENCH_LOG": "/fixture/logs/launch-50k.log",
                               "CROSSHOOK_BENCH_LOG_RATE": "5000"})

    def test_a_ring_past_its_line_bound_or_empty_fails_the_capture(self):
        for lines in (CONSOLE_MAX_LINES + 1, 0):
            with self.subTest(lines=lines), self.assertRaisesRegex(RuntimeError, "kept .* lines"):
                self.run_step((3_000_000_000, lines, 1024, 50_000))

    def test_a_line_the_console_never_took_fails_the_capture(self):
        # The ring keeps 10,000 lines either way; only the appended total shows a loss.
        for appended in (49_999, 20_000):
            with self.subTest(appended=appended), self.assertRaisesRegex(RuntimeError, "took .* of 50000"):
                self.run_step((3_000_000_000, 10_000, 1024, appended))


class ReplayWindowTests(unittest.TestCase):
    def test_a_final_frame_before_the_last_line_fails(self):
        run = capture((1_000_000_000,), (2_000_000_000,), (1_900_000_000,))
        with self.assertRaisesRegex(RuntimeError, "console_throughput: final console frame precedes"):
            replay_window(run, "console_throughput")

    def test_a_short_capture_names_its_scenario(self):
        run = capture((1_000_000_000,), (2_000_000_000,), (2_010_000_000,))
        run.frames.return_value = [SimpleNamespace(presented_ns=ns) for ns in (1_980_000_000, 2_010_000_000)]
        with self.assertRaisesRegex(RuntimeError, "CAPTURE_TOO_SHORT: console_throughput: 1 frame"):
            replay_window(run, "console_throughput")


class ConsoleBudgetTests(unittest.TestCase):
    def setUp(self):
        self.samples = {name: [budget / 2] * 10 for name, budget in bench_headless.BUDGETS.items()}
        self.samples.update(idle_periodic_present=False, idle_sustained_wakeups=False)

    def test_the_console_frame_gate_checks_the_p95_against_the_software_cap(self):
        self.assertEqual(bench_headless.compare(self.samples, {})[1], [])
        self.samples["console_frame_ms"][-1] = 50.01
        self.assertEqual(bench_headless.compare(self.samples, {})[1], ["console_frame_ms"])

    def test_the_ring_gates_hold_the_per_session_bound(self):
        self.samples["console_retained_mb"] = [15.01]
        self.samples["console_retained_lines"] = [10_001]
        self.assertEqual(bench_headless.compare(self.samples, {})[1],
                         ["console_retained_mb", "console_retained_lines"])

    def test_an_uncalibrated_zero_reference_uses_only_the_absolute_budget(self):
        baseline = {name: 0 for name in bench_headless.BUDGETS}
        self.assertEqual(bench_headless.compare(self.samples, baseline)[1], [])

    def test_the_committed_baseline_names_every_gate_metric(self):
        baseline = Path(__file__).resolve().parent / "baselines/github-ubuntu-26.04-x64.json"
        medians = json.loads(baseline.read_text())["medians"]
        self.assertEqual(medians.keys(), bench_headless.BUDGETS.keys())


if __name__ == "__main__":
    unittest.main()
