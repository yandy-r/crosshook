"""Regression cases for the native headless comparison and idle samples."""
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

from bench_headless import BUDGETS, compare, parse_cpu, parse_wakeups, periodic, replay


class HeadlessGateTests(unittest.TestCase):
    def setUp(self):
        self.samples = {name: [budget / 2] * 10 for name, budget in BUDGETS.items()}
        self.samples["idle_periodic_present"] = False
        self.samples["idle_sustained_wakeups"] = False
        self.baseline = {name: budget / 2 for name, budget in BUDGETS.items()}

    def test_relative_startup_regression(self):
        self.assertEqual(compare(self.samples, self.baseline)[1], [])
        self.samples["warm_ready_ms"] = [300] * 10
        self.assertEqual(compare(self.samples, self.baseline)[1], ["warm_ready_ms"])

    def test_absolute_limit_checks_latency_p95(self):
        self.samples["search_ms"][-1] = 60
        self.assertEqual(compare(self.samples, self.baseline)[1], ["search_ms"])

    def test_headless_replay_checks_absolute_p95_and_relative_median(self):
        self.baseline["replay_frame_ms"] = 43.2
        self.samples["replay_frame_ms"] = [44.51] * 10
        self.assertEqual(compare(self.samples, self.baseline)[1], [])
        self.samples["replay_frame_ms"][-1] = 50.01
        self.assertEqual(compare(self.samples, self.baseline)[1], ["replay_frame_ms"])
        self.samples["replay_frame_ms"] = [48] * 10
        self.assertEqual(compare(self.samples, self.baseline)[1], ["replay_frame_ms"])

    def test_replay_counts_frames_until_the_console_acknowledges_the_backlog(self):
        run = MagicMock()
        markers = [(), (1_000_000_000,), (2_000_000_000,), (2_500_000_000,)]
        run.wait.side_effect = markers
        run.frames.return_value = [
            SimpleNamespace(presented_ns=ms * 1_000_000)
            for ms in (1000, 1250, 1500, 1750, 2000, 2500, 2600)
        ]
        with (
            patch("bench_headless.app") as app,
            patch("bench_headless.time.sleep"),
            patch("bench_headless.memory_median", side_effect=[200, 205]),
        ):
            app.return_value.__enter__.return_value = run
            result = replay(SimpleNamespace(binary=Path("ui")), Path("root"), Path("shim"), Path("out"))
        self.assertEqual(result, {"replay_frame_ms": [250, 250, 250, 250, 500], "replay_growth_mb": [5]})

    def test_replay_rejects_a_short_capture_even_when_its_interval_is_fast(self):
        run = MagicMock()
        run.wait.side_effect = [(), (1_000_000_000,), (2_000_000_000,), (2_010_000_000,)]
        run.frames.return_value = [
            SimpleNamespace(presented_ns=1_980_000_000),
            SimpleNamespace(presented_ns=2_010_000_000),
        ]
        with (
            patch("bench_headless.app") as app,
            patch("bench_headless.time.sleep"),
            patch("bench_headless.memory_median", return_value=200) as memory,
        ):
            app.return_value.__enter__.return_value = run
            with self.assertRaisesRegex(RuntimeError, "CAPTURE_TOO_SHORT.*1 frame intervals, need 5"):
                replay(SimpleNamespace(binary=Path("ui")), Path("root"), Path("shim"), Path("out"))
        memory.assert_called_once()

    def test_periodic_idle_draws_fail_even_below_cpu_budget(self):
        duration = 60_000_000_000
        self.assertFalse(periodic([100, 200, 900], 0, duration))
        self.assertFalse(periodic([index * 16_000_000 for index in range(9)], 0, duration))
        self.samples["idle_periodic_present"] = periodic(
            [index * 100_000_000 for index in range(600)], 0, duration,
        )
        self.assertEqual(compare(self.samples, self.baseline)[1], ["idle_periodic_present"])

    def test_idle_instrumentation_requires_complete_samples(self):
        fields = "Time,2,,sched:sched_wakeup,100,100.00,,"
        self.assertEqual(parse_wakeups(fields.replace("Time", "1.001"), 1), [2])
        with self.assertRaises(RuntimeError):
            parse_wakeups("", 1)
        cpu = "Average: UID PID %usr %system %CPU CPU Command\nAverage: 1000 42 0 0 0.13 - app"
        self.assertEqual(parse_cpu(cpu, {42}), 0.13)
        with self.assertRaises(RuntimeError):
            parse_cpu(cpu, {42, 43})
        normal_header = cpu.replace("Average: UID", "15:36:49 UID")
        self.assertEqual(parse_cpu(normal_header, {42}), 0.13)


if __name__ == "__main__":
    unittest.main()
