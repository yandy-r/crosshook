"""`--frame-pacing`: the per-iteration MangoHud and recorder capture, and its CLI and runner gates."""
from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_collect_pacing as bcp
import bench_pacing
from bench_capture import CaptureError
from bench_kwin import WindowInfo
from test_bench_cli import PRESENT, parse

WIN = WindowInfo("0x1", 7, 1120, 580, 1600, 1000, False)


class Clock:
    def __init__(self):
        self.now = 0.0

    def __call__(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class FakeRecorder:
    instances: list["FakeRecorder"] = []

    def __init__(self, region, fps, out, log):
        self.region, self.fps, self.out, self.stopped, self.alive = region, fps, out, 0, True
        FakeRecorder.instances.append(self)

    def running(self):
        return self.alive

    def stop(self):
        self.stopped += 1
        self.alive = False


class PacingCaptureTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.present = Path(temp.name)
        self.clock = Clock()
        FakeRecorder.instances = []
        patcher = patch.object(bench_pacing, "Recorder", FakeRecorder)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.windows = []
        self.scale = 1.0
        self.capture = bcp.PacingCapture(self.present, 180.0, self.find, lambda x, y: self.scale, self.clock,
                                         self.clock.sleep, lambda: round(self.clock.now * 1e9))

    def find(self, pids):
        self.windows.append(pids)
        return WIN

    def test_env_points_mangohud_into_the_iteration(self):
        self.assertIn(f"output_folder={self.present}/pacing/mangohud", self.capture.env["MANGOHUD_CONFIG"])
        self.assertEqual((self.present / "pacing").stat().st_mode & 0o777, 0o700)

    def test_start_records_the_window_region_at_the_refresh_rate(self):
        self.capture.start(SimpleNamespace(pid=os_pid()))
        (recorder,) = FakeRecorder.instances
        self.assertEqual((recorder.region, recorder.fps), (bench_pacing.Region(1120, 580, 1600, 1000), 180))
        self.assertGreaterEqual(self.clock.now, bench_pacing.RECORD_START_S)

    def test_a_scaled_monitor_is_refused_before_recording(self):
        self.scale = 1.5
        with self.assertRaisesRegex(CaptureError, "^FRAME_PACING_SETUP"):
            self.capture.start(SimpleNamespace(pid=os_pid()))
        self.assertEqual(FakeRecorder.instances, [])

    def test_a_recorder_that_dies_at_once_fails_the_iteration(self):
        with patch.object(FakeRecorder, "running", lambda self: False), \
                self.assertRaisesRegex(CaptureError, "^RECORDER_FAILED"):
            self.capture.start(SimpleNamespace(pid=os_pid()))

    def test_finish_stops_the_recorder_and_waits_for_a_stable_log(self):
        self.capture.start(SimpleNamespace(pid=os_pid()))
        log = self.present / "pacing/mangohud/app_1.csv"
        pokes = []

        def poke():
            pokes.append(self.clock.now)
            if len(pokes) == 2:  # the first poke came before MangoHud's duration ended
                log.write_text("x")

        self.capture.finish(poke)
        self.assertEqual(FakeRecorder.instances[0].stopped, 1)
        self.assertEqual(len(pokes), 2)
        self.assertAlmostEqual(pokes[1] - pokes[0], bcp.POKE_EVERY_S, delta=bcp.LOG_POLL_S)
        self.assertAlmostEqual(self.capture.log_seen_ns / 1e9, pokes[1], delta=2 * bcp.LOG_POLL_S)
        self.assertGreaterEqual(pokes[0], bcp.MANGOHUD_AUTOSTART_S + bcp.MANGOHUD_DURATION_S)
        self.assertGreaterEqual(self.clock.now - pokes[0], bcp.LOG_SETTLE_S)

    def test_a_log_the_app_wrote_itself_needs_no_poke(self):
        self.capture.start(SimpleNamespace(pid=os_pid()))
        (self.present / "pacing/mangohud/app_1.csv").write_text("x")
        pokes = []
        self.capture.finish(lambda: pokes.append(1))
        self.assertEqual(pokes, [])
        self.assertIsNotNone(self.capture.log_seen_ns)

    def test_a_log_that_ended_before_the_scroll_is_refused(self):
        self.capture.log_seen_ns = 100
        frames = [SimpleNamespace(presented_ns=50, msc=1)]
        with patch.object(bench_pacing, "decode_grey", lambda path: []), \
                self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_SHORT"):
            self.capture.summary("console_fast", 1, frames, 10, 80)

    def test_the_duration_is_per_capture(self):
        (self.present / "console").mkdir()
        capture = bcp.PacingCapture(self.present / "console", 180.0, self.find, lambda x, y: 1, self.clock,
                                    self.clock.sleep, duration_s=bcp.MANGOHUD_CONSOLE_DURATION_S)
        self.assertIn(f"log_duration={bcp.MANGOHUD_CONSOLE_DURATION_S},", capture.env["MANGOHUD_CONFIG"])

    def test_summary_needs_a_seen_log(self):
        with self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_MISSING"):
            self.capture.summary("library_grid", 1, [], 0, 1)

    def test_finish_without_a_log_times_out(self):
        (self.present / "pacing/mangohud/app_1_summary.csv").write_text("x")  # a summary is not the log
        with self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_MISSING"):
            self.capture.finish(lambda: 1)
        self.assertGreaterEqual(self.clock.now, bcp.MANGOHUD_DURATION_S + bcp.LOG_WAIT_S)

    def test_close_stops_only_a_running_recorder(self):
        self.capture.close()  # nothing started
        self.capture.start(SimpleNamespace(pid=os_pid()))
        self.capture.close()
        self.capture.close()
        self.assertEqual(FakeRecorder.instances[0].stopped, 1)


def os_pid():
    import os
    return os.getpid()


class GateTests(unittest.TestCase):
    def test_inject_stall_ms_is_a_g6_presentation_control(self):
        self.assertEqual(parse([*PRESENT, "--metric", "G6", "--inject-stall-ms", "40"])[0].inject_stall_ms, 40)
        for extra in (["--metric", "G4", "--inject-stall-ms", "40"], ["--metric", "G6", "--inject-stall-ms", "0"],
                      ["--metric", "G6", "--inject-stall-ms", "1001"]):
            with self.subTest(extra=extra):
                args, error = parse([*PRESENT, *extra])
                self.assertIsNone(args)
                self.assertIn("--inject-stall-ms requires", error)

    def test_frame_pacing_is_refused_off_hyprland_before_launch(self):
        import bench
        args = bench.arguments(["--variant", "C-gpui", "--env", "E1", "--collect", "presentation",
                                "--binary", "/b/crosshook-ui", "--metric", "G4", "--frame-pacing",
                                "--scenario", "library_grid", "--fixtures", "/fixtures"])
        with patch.object(bench.shutil, "which", return_value="/usr/bin/tool"), \
                patch.object(bench, "require_no_instance"), \
                patch.object(bench.bench_compositor, "planned_name", lambda: "kwin"), \
                self.assertRaisesRegex(CaptureError, "^FRAME_PACING_SETUP"):
            bench._require_gates(args, ["G4"])
        with patch.object(bench.shutil, "which", return_value="/usr/bin/tool"), \
                patch.object(bench, "require_no_instance"), \
                patch.object(bench.bench_compositor, "planned_name", lambda: "hyprland"):
            bench._require_gates(args, ["G4"])

    def test_frame_pacing_needs_a_g4_presentation_run(self):
        self.assertTrue(parse([*PRESENT, "--metric", "G4", "--frame-pacing"])[0].frame_pacing)
        for extra in (["--metric", "G5"], ["--metric", "G4", "--collect", "csv"]):
            args, error = parse([*PRESENT, *extra, "--frame-pacing"])
            self.assertIsNone(args)
            self.assertIn("--frame-pacing requires --collect presentation with G4", error)



class PokeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.wheels = []
        self.dev = SimpleNamespace(wheel=lambda n: self.wheels.append(n) or 1000 + len(self.wheels))
        self.proc = SimpleNamespace(poll=lambda: None, returncode=None)
        for target, value in (("_require_unlocked", lambda context: None),):
            patcher = patch.object(bcp, target, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def log(self, *records):
        (self.dir / "wlpresent-1.log").write_text("".join(f"{r}\n" for r in ("H\tclock_id=1", "S\t1\t7\ttoplevel",
                                                                              *records)))

    def test_a_poke_needs_the_pointer_on_the_window(self):
        self.log("M\t5\tenter\t7")
        bcp.poke(self.proc, self.dir, self.dev)
        self.assertEqual(self.wheels, [-1, 1])
        self.log("M\t5\tenter\t7", "M\t9\tleave\t7")
        with self.assertRaisesRegex(CaptureError, "^FOCUS_LOST"):
            bcp.poke(self.proc, self.dir, self.dev)
        self.assertEqual(self.wheels, [-1, 1])

    def test_frame_pacing_is_refused_on_kwin(self):
        with patch.object(bcp.bench_compositor, "active", lambda: SimpleNamespace(name="kwin")), \
                self.assertRaisesRegex(CaptureError, "^FRAME_PACING_SETUP"):
            bcp.pacing_scale_at(0, 0)
        with patch.object(bcp.bench_compositor, "active", lambda: SimpleNamespace(name="hyprland")), \
                patch.object(bcp.bench_hyprland, "scale_at", lambda x, y: 1.25):
            self.assertEqual(bcp.pacing_scale_at(0, 0), 1.25)


if __name__ == "__main__":
    unittest.main()
