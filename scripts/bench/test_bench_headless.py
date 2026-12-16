"""Regression cases for the native headless comparison and idle samples."""
import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

import bench_headless
from bench_headless import (
    BUDGETS, compare, configure, cpu_model, describe_failures, display_context, parse_cpu, parse_wakeups,
    periodic, replay,
)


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

    def test_cold_startup_slow_mode_passes_on_its_median(self):
        # Run 49778071753 attempt 2: a slow-mode runner, median 990 ms, p95 1012 ms.
        self.baseline["cold_ready_ms"] = 905.3171605
        self.samples["cold_ready_ms"] = [972, 979, 980, 980, 982, 998, 1002, 1005, 1008, 1012]
        self.assertEqual(compare(self.samples, self.baseline)[1], [])

    def test_cold_startup_ignores_one_outlier_in_fast_mode(self):
        # Run 49731723721 attempt 1: median 552 ms with one 1517 ms sample.
        self.baseline["cold_ready_ms"] = 905.3171605
        self.samples["cold_ready_ms"] = [524, 527, 527, 533, 535, 569, 606, 616, 619, 1517]
        self.assertEqual(compare(self.samples, self.baseline)[1], [])

    def test_cold_startup_median_over_budget_fails(self):
        self.samples["cold_ready_ms"] = [990, 995, 999, 1001, 1001, 1002, 1003, 1004, 1005, 1006]
        self.assertEqual(compare(self.samples, {})[1], ["cold_ready_ms"])

    def test_cold_startup_median_over_baseline_limit_fails(self):
        self.baseline["cold_ready_ms"] = 800
        self.samples["cold_ready_ms"] = [881] * 10
        self.assertEqual(compare(self.samples, self.baseline)[1], ["cold_ready_ms"])

    def test_cold_startup_tail_guard_fails_a_median_sample_over_1500_ms(self):
        self.samples["cold_ready_ms"] = [1501] * 10
        self.assertEqual(compare(self.samples, {})[1], ["cold_ready_ms"])

    def test_other_latencies_still_fail_on_one_slow_sample(self):
        for metric in ("warm_ready_ms", "route_switch_ms", "replay_frame_ms", "console_frame_ms"):
            with self.subTest(metric=metric):
                samples = {**self.samples, metric: [BUDGETS[metric] / 2] * 9 + [BUDGETS[metric] + 1]}
                self.assertEqual(compare(samples, self.baseline)[1], [metric])

    def test_failure_description_names_median_p95_budget_and_baseline_limit(self):
        self.baseline["cold_ready_ms"] = 800
        self.samples["cold_ready_ms"] = [966, 969, 972, 976, 982, 1001, 1004, 1017, 1020, 1053]
        self.samples["idle_periodic_present"] = True
        failures = compare(self.samples, self.baseline)[1]
        self.assertEqual(failures, ["idle_periodic_present", "cold_ready_ms"])
        lines = describe_failures(self.samples, self.baseline, failures)
        self.assertEqual(lines, [
            "idle_periodic_present: detected",
            "cold_ready_ms: median 991.5, p95 1053, budget 1000 (judged on median), baseline limit 880",
        ])
        self.samples["search_ms"][-1] = 60
        line = describe_failures(self.samples, {}, ["search_ms"])[0]
        self.assertEqual(line, "search_ms: median 25, p95 60, budget 50 (judged on p95), baseline limit none")
        self.samples["idle_cpu_percent"] = [0.44]
        self.assertEqual(describe_failures(self.samples, {}, ["idle_cpu_percent"])[0],
                         "idle_cpu_percent: median 0.44, p95 0.44, budget 0.4 (judged on median), baseline limit none")
        self.samples["idle_cpu_percent"] = [0.34]
        self.assertIn("idle_cpu_percent", compare(self.samples, {**self.baseline, "idle_cpu_percent": 0.3})[1])
        self.assertEqual(describe_failures(self.samples, {"idle_cpu_percent": 0.3}, ["idle_cpu_percent"])[0],
                         "idle_cpu_percent: median 0.34, p95 0.34, budget 0.4 (judged on median), baseline limit 0.33")

    def test_cpu_model_reads_the_first_model_name(self):
        with tempfile.TemporaryDirectory() as directory:
            info = Path(directory) / "cpuinfo"
            info.write_text("processor\t: 0\nmodel name\t: AMD EPYC 7763 64-Core Processor\nmodel name\t: x\n")
            self.assertEqual(cpu_model(info), "AMD EPYC 7763 64-Core Processor")
            self.assertEqual(cpu_model(Path(directory) / "missing"), "unknown")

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


class NativeMeasurementsTests(unittest.TestCase):
    def test_idle_breakdown_uses_the_same_tree_as_rollup_pss(self):
        split = {"pss": 3.0, "private_anonymous": 1.5, "private_file": 1.0, "shared": 1.0}
        with (
            patch("bench_headless.process_tree", return_value={42, 43}) as tree,
            patch("bench_headless.read_proc_memory", return_value=SimpleNamespace(pss_kb=2048)) as rollup,
            patch("bench_headless.process_memory_breakdown_mb", return_value=split) as breakdown,
        ):
            self.assertEqual(bench_headless.idle_memory_sample(42), (4.0, split))
        tree.assert_called_once_with(42)
        self.assertEqual({call.args[0] for call in rollup.call_args_list}, {42, 43})
        breakdown.assert_called_once_with({42, 43})

    def test_unreadable_breakdown_keeps_the_pss_sample(self):
        with (
            patch("bench_headless.process_tree", return_value={42}),
            patch("bench_headless.read_proc_memory", return_value=SimpleNamespace(pss_kb=2048)),
            patch("bench_headless.process_memory_breakdown_mb", side_effect=PermissionError),
        ):
            self.assertEqual(bench_headless.idle_memory_sample(42), (2.0, None))

    def test_idle_reads_adapter_from_the_isolated_app_log_before_settling(self):
        adapter = {"name": "AMD Radeon RX", "backend": "Vulkan", "driver": "radv"}
        run = MagicMock()
        run.proc.pid = 42
        run.proc.poll.return_value = None
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            root = out / "isolated"
            with (
                patch("bench_headless.app") as app,
                patch("bench_headless.time.sleep") as sleep,
                patch("bench_headless.subprocess.Popen") as pidstat,
                patch("bench_headless.process_tree", return_value={42}),
                patch("bench_headless.idle_memory_sample", side_effect=[(4.0, None), (5.0, None)]),
                patch("bench_headless.parse_cpu", return_value=0.1),
                patch("bench_headless.parse_adapter_log", return_value=adapter) as read_adapter,
            ):
                app.return_value.__enter__.return_value = run
                pidstat.return_value.wait.return_value = 0
                sleep.side_effect = lambda _: read_adapter.assert_called_once_with(
                    root / "data/crosshook/logs/crosshook.log",
                )
                args = SimpleNamespace(binary=Path("ui"), display="headless", idle_seconds=60, skip_wakeups=True)
                samples, selected = bench_headless.idle(args, root, Path("shim"), out)
        self.assertEqual(samples["idle_pss_mb"], [4.0, 5.0])
        self.assertEqual(selected, adapter)

    def test_attempt_keeps_the_adapter_from_its_idle_launch(self):
        adapter = {"name": "AMD Radeon RX", "backend": "Vulkan", "driver": "radv"}
        with tempfile.TemporaryDirectory() as directory:
            work, out = Path(directory) / "work", Path(directory) / "out"
            with (
                patch("bench_headless.materialize"),
                patch("bench_headless.startup", return_value=[1.0, 2.0]),
                patch("bench_headless.idle", return_value=({"idle_memory_mb": [None, None]}, adapter)),
                patch("bench_headless.interactions", return_value={}),
                patch("bench_headless.replay", return_value={}),
                patch("bench_headless.console_throughput", return_value={}) as console,
                patch("bench_headless.compare", return_value=({}, [])),
            ):
                args = SimpleNamespace(generator=Path("generator"), runs=2)
                result = bench_headless.attempt(args, work, out, Path("shim"), Path("fixture"), {})
        self.assertEqual(result["adapter"], adapter)
        self.assertIs(console.call_args.args[0], bench_headless.app)
        self.assertEqual(result["samples"]["idle_memory_mb"], [None, None])


class DisplayModeTests(unittest.TestCase):
    def tearDown(self):
        bench_headless.APP_ARGS[:] = ["--renderer", "lavapipe"]

    def test_renderer_defaults_follow_the_display(self):
        headless = SimpleNamespace(display="headless", renderer=None)
        configure(headless)
        self.assertEqual((headless.renderer, bench_headless.APP_ARGS), ("lavapipe", ["--renderer", "lavapipe"]))
        host = SimpleNamespace(display="host", renderer=None)
        configure(host)
        self.assertEqual((host.renderer, bench_headless.APP_ARGS), ("auto", []))
        explicit = SimpleNamespace(display="host", renderer="vulkan")
        configure(explicit)
        self.assertEqual(bench_headless.APP_ARGS, ["--renderer", "vulkan"])

    def test_host_display_never_starts_cage(self):
        with tempfile.TemporaryDirectory() as runtime:
            import socket
            path = Path(runtime) / "wayland-test"
            server = socket.socket(socket.AF_UNIX)
            server.bind(str(path))
            try:
                with (
                    patch.dict(os.environ, {"XDG_RUNTIME_DIR": runtime, "WAYLAND_DISPLAY": "wayland-test"}),
                    patch("bench_headless.subprocess.Popen") as popen,
                ):
                    with display_context(SimpleNamespace(display="host"), Path(runtime), Path(runtime)):
                        pass
                popen.assert_not_called()
            finally:
                server.close()

    def test_host_display_requires_a_wayland_socket(self):
        with tempfile.TemporaryDirectory() as runtime:
            with patch.dict(os.environ, {"XDG_RUNTIME_DIR": runtime, "WAYLAND_DISPLAY": "missing"}):
                with self.assertRaisesRegex(RuntimeError, "does not exist"):
                    with display_context(SimpleNamespace(display="host"), Path(runtime), Path(runtime)):
                        pass
            env = {k: v for k, v in os.environ.items() if k != "WAYLAND_DISPLAY"}
            with patch.dict(os.environ, env, clear=True):
                with self.assertRaisesRegex(RuntimeError, "needs WAYLAND_DISPLAY"):
                    with display_context(SimpleNamespace(display="host"), Path(runtime), Path(runtime)):
                        pass


if __name__ == "__main__":
    unittest.main()
