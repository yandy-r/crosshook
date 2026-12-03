"""MangoHud frame pacing and recorded duplicate frames."""
from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_pacing as bp
from bench_capture import CaptureError

PERIOD = 1000 / 180
LOG = ("os,cpu,gpu,ram,kernel,driver,cpuscheduler\nArch,Ryzen,RTX,64,7.2,615,\n"
       "fps,frametime,cpu_load,gpu_load,elapsed\n")


def log(*times):
    return LOG + "".join(f"180,{t},1,1,{i * 1000}\n" for i, t in enumerate(times))


def frames(*times):
    return bp.parse_mangohud(log(*times))


class MangoHudTests(unittest.TestCase):
    def test_env_loads_logging_only(self):
        env = bp.mangohud_env(Path("/tmp/x"), 1, 30)
        self.assertEqual(env["MANGOHUD"], "1")
        self.assertEqual(env["MANGOHUD_CONFIG"],
                         "alpha=0,background_alpha=0,log_interval=0,autostart_log=1,log_duration=30,"
                         "output_folder=/tmp/x")
        for bad in (Path("rel"), Path("/a,b"), Path("/a=b")):
            with self.subTest(bad=bad), self.assertRaisesRegex(CaptureError, "^FRAME_PACING_SETUP"):
                bp.mangohud_env(bad, 1, 30)
        with self.assertRaises(ValueError):
            bp.mangohud_env(Path("/tmp/x"), 0, 30)

    def test_parse_reads_frametimes_after_the_header(self):
        self.assertEqual(bp.parse_mangohud(log(5.5, 11.1, 250)),
                         [bp.MangoFrame(5.5, 0), bp.MangoFrame(11.1, 1000), bp.MangoFrame(250.0, 2000)])
        for text in ("fps,elapsed\n1,2\n", LOG + "180,x,1,1,0\n", LOG + "180,-1,1,1,0\n", LOG + "180,nan,1,1,0\n",
                     LOG + "180,5,1,1,x\n", LOG + "180,5,1,1,10\n180,5,1,1,9\n"):
            with self.subTest(text=text), self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_MALFORMED"):
                bp.parse_mangohud(text)

    def test_read_takes_the_one_frame_log_and_ignores_the_summary(self):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp)
            with self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_MISSING"):
                bp.read_mangohud(out)
            (out / "app_2026-12-02_17-00-00.csv").write_text(log(5.5))
            (out / "app_2026-12-02_17-00-00_summary.csv").write_text("x")
            self.assertEqual(bp.read_mangohud(out), [bp.MangoFrame(5.5, 0)])

    def test_the_scroll_is_the_frames_inside_the_window_on_the_runner_clock(self):
        ms = 1_000_000
        log_frames = [bp.MangoFrame(9.0, t * ms) for t in range(9, 1000, 9)]  # a replay before the scroll
        log_frames += [bp.MangoFrame(2000.0, 3000 * ms)]  # the first scroll frame ends the idle gap
        log_frames += [bp.MangoFrame(5.0, (3000 + t) * ms) for t in range(5, 505, 5)]  # the scroll
        log_frames += [bp.MangoFrame(400.0, 3900 * ms)]  # a hitch inside the scroll still counts
        log_frames += [bp.MangoFrame(30000.0, 40000 * ms)]  # the closing poke, presented at 50 s
        selected = bp.scroll_frames(log_frames, anchor_ns=50_000 * ms, start_ns=12_999 * ms, end_ns=13_900 * ms)
        self.assertEqual(len(selected), 101)
        self.assertIn(400.0, selected)
        self.assertNotIn(9.0, selected)
        self.assertNotIn(2000.0, selected)
        with self.assertRaisesRegex(CaptureError, "^MANGOHUD_LOG_MALFORMED"):
            bp.scroll_frames([], 0, 0, 1)

    def test_summary_counts_slow_frames_and_hidden_duplicates(self):
        times = [PERIOD] * 97 + [2 * PERIOD, 3 * PERIOD]
        row = bp.pacing_summary(times, 180)
        self.assertEqual(row["mangohud_frames"], 99)
        self.assertEqual(row["mangohud_duplicates"], 3)
        self.assertAlmostEqual(row["over_interval_percent"], 100 * 2 / 99, places=3)
        self.assertAlmostEqual(row["p50_ms"], PERIOD, places=3)
        with self.assertRaisesRegex(CaptureError, "^FRAME_PACING_TOO_SHORT"):
            bp.pacing_summary([PERIOD] * 10, 180)


class AlignmentTests(unittest.TestCase):
    def test_the_anchor_is_the_last_frame_presented_before_the_log_was_seen(self):
        from types import SimpleNamespace as F
        frames = [F(presented_ns=t) for t in (10, 20, 30, 99)]
        self.assertEqual(bp.log_anchor_ns(frames, 50), 30)
        with self.assertRaisesRegex(CaptureError, "^MANGOHUD_ALIGNMENT"):
            bp.log_anchor_ns(frames, 5)

    def test_the_window_must_hold_about_the_shim_frame_count(self):
        from types import SimpleNamespace as F
        frames = [F(presented_ns=t) for t in range(100)]
        bp.require_aligned(98, frames, 0, 99)  # 100 presented, a few frames off at the edges
        bp.require_aligned(103, frames, 0, 99)
        for wrong in (90, 110):
            with self.subTest(wrong=wrong), self.assertRaisesRegex(CaptureError, "^MANGOHUD_ALIGNMENT"):
                bp.require_aligned(wrong, frames, 0, 99)


class RefreshCounterTests(unittest.TestCase):
    def test_msc_gaps_inside_the_window_are_repeated_refreshes(self):
        from types import SimpleNamespace as F
        frames = [F(presented_ns=t, msc=m) for t, m in ((5, 1), (10, 10), (20, 11), (30, 13), (40, 14), (99, 40))]
        self.assertEqual(bp.repeated_refreshes(frames, 10, 40),
                         {"refreshes": 4, "repeated_refreshes": 1, "repeated_percent": 25.0})
        with self.assertRaisesRegex(CaptureError, "^FRAME_PACING_TOO_SHORT"):
            bp.repeated_refreshes(frames, 41, 50)
        for broken in ([F(presented_ns=1, msc=5), F(presented_ns=2, msc=5)],
                       [F(presented_ns=1, msc=5), F(presented_ns=2, msc=4)]):
            with self.subTest(broken=broken), self.assertRaisesRegex(CaptureError, "^PRESENT_LOG_MALFORMED"):
                bp.repeated_refreshes(broken, 0, 10)


class RecordingTests(unittest.TestCase):
    def test_record_command_is_a_constant_rate_region_capture(self):
        command = bp.record_command(bp.Region(1120, 580, 1600, 1000), 180, Path("/tmp/r.mkv"))
        self.assertEqual(command[:5], ["gpu-screen-recorder", "-w", "1600x1000+1120+580", "-f", "180"])
        self.assertIn("cfr", command)
        self.assertEqual(command[-2:], ["-o", "/tmp/r.mkv"])
        with self.assertRaises(TypeError):
            bp.record_command(bp.Region(0, 0, 10.5, 10), 180, Path("/x"))  # type: ignore[arg-type]

    def test_duplicates_are_counted_inside_the_changing_span(self):
        a, b, c = bytes([0]) * 100, bytes([10]) * 100, bytes([20]) * 100
        frames = [a, a, a, b, b, c, a, a, a]  # idle, change, duplicate, change, change, idle
        row = bp.video_duplicates(frames)
        self.assertEqual(row, {"video_frames": 4, "video_duplicates": 1, "duplicate_percent": 25.0})

    def test_encoder_noise_below_the_threshold_is_a_duplicate(self):
        a = bytes([100]) * 100
        noisy = bytes([100] * 70 + [101] * 30)  # MAD 0.3
        b = bytes([150]) * 100
        self.assertEqual(bp.video_duplicates([a, b, noisy[:0] + b, a])["video_duplicates"], 1)
        self.assertLess(bp.mean_abs_diff(a, noisy), bp.SAME_MAD)

    def test_a_static_recording_is_refused(self):
        with self.assertRaisesRegex(CaptureError, "^RECORDING_STATIC"):
            bp.video_duplicates([bytes(10)] * 5)

    def test_observations_have_one_row_per_iteration(self):
        text = bp.observation_text([{"scenario": "library_grid", "iteration": 1, "mangohud_frames": 500}])
        self.assertEqual(text.splitlines()[0], ",".join(bp.OBSERVATION_COLUMNS))
        self.assertTrue(text.splitlines()[1].startswith("library_grid,1,500,"))


if __name__ == "__main__":
    unittest.main()
