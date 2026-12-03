"""G6 stall log: strict parsing, counting and the observation CSV."""
from __future__ import annotations

import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_stalls as bs
from bench_capture import CaptureError

HEADER = bs.HEADER + "\n"


class ParseTests(unittest.TestCase):
    def test_a_header_only_log_is_zero_stalls(self):
        self.assertEqual(bs.parse(HEADER), bs.StallLog((), False))

    def test_stall_lines_and_the_cap(self):
        log = bs.parse(HEADER + "100 16001 crosshook_ui::Library\n200 52000 a::B<c,d>\n# cap\n")
        self.assertEqual(log.stalls, (bs.Stall(100, 16001, "crosshook_ui::Library"), bs.Stall(200, 52000, "a::B<c,d>")))
        self.assertTrue(log.capped)

    def test_anything_unexpected_is_refused(self):
        cases = {"": "STALL_LOG_MALFORMED", HEADER + "100 20000 x": "STALL_LOG_INCOMPLETE",
                 "100 20000 x\n": "STALL_LOG_MALFORMED", HEADER + "100 16000 x\n": "STALL_LOG_MALFORMED",
                 HEADER + "100 20000 has space\n": "STALL_LOG_MALFORMED", HEADER + "-1 20000 x\n": "STALL_LOG_MALFORMED",
                 HEADER + "# cap\n100 20000 x\n": "STALL_LOG_MALFORMED", HEADER + "1 2.5 x\n": "STALL_LOG_MALFORMED",
                 "# crosshook-bench-stalls/2 threshold_us=16000\n": "STALL_LOG_MALFORMED"}
        for text, code in cases.items():
            with self.subTest(text=text), self.assertRaisesRegex(CaptureError, f"^{code}"):
                bs.parse(text)


class ReadTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)

    def test_a_missing_log_is_never_zero_stalls(self):
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_MISSING"):
            bs.read(self.dir / "iter-1" / bs.LOG_NAME)

    def test_a_symlink_a_directory_or_an_oversized_log_is_refused(self):
        target = self.dir / "real.log"
        target.write_text(HEADER)
        (self.dir / "link.log").symlink_to(target)
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_UNREADABLE"):
            bs.read(self.dir / "link.log")
        (self.dir / "dir.log").mkdir()
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_UNREADABLE"):
            bs.read(self.dir / "dir.log")
        big = self.dir / "big.log"
        big.write_text(HEADER + "1 20000 x\n" * (bs.MAX_BYTES // 10 + 1))
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_TOO_LARGE"):
            bs.read(big)

    def test_a_fifo_is_refused_without_blocking(self):
        fifo = self.dir / "fifo.log"
        os.mkfifo(fifo)
        with self.assertRaisesRegex(CaptureError, "^STALL_LOG_UNREADABLE"):
            bs.read(fifo)

    def test_a_regular_log_is_read(self):
        path = self.dir / bs.LOG_NAME
        path.write_text(HEADER + "5 70000 x\n")
        self.assertEqual(bs.read(path).stalls, (bs.Stall(5, 70000, "x"),))


class SummaryTests(unittest.TestCase):
    def launch(self, *elapsed, capped=False, scenario="library_grid", iteration=1, duration=10.0):
        stalls = tuple(bs.Stall(i, us, "x") for i, us in enumerate(elapsed))
        return bs.LaunchStalls(scenario, iteration, bs.StallLog(stalls, capped), duration)

    def test_counts_over_16_and_over_50_ms_across_launches(self):
        row = bs.summarize([self.launch(17_000, 50_000), self.launch(50_001, duration=12.5)])
        self.assertEqual(row, {"stalls_over_16ms": 3, "stalls_over_50ms": 1, "duration_s": 22.5,
                               "status": "captured"})

    def test_a_capped_log_makes_the_row_partial(self):
        self.assertEqual(bs.summarize([self.launch(capped=True)])["status"], "partial")

    def test_no_stalls_is_a_captured_zero(self):
        self.assertEqual(bs.summarize([self.launch()]),
                         {"stalls_over_16ms": 0, "stalls_over_50ms": 0, "duration_s": 10.0, "status": "captured"})

    def test_observations_list_every_stall_with_its_launch(self):
        text = bs.observation_text([self.launch(20_000, scenario="library_search", iteration=2)])
        self.assertEqual(text.splitlines(), ["scenario,iteration,end_ns,elapsed_ms,label",
                                             "library_search,2,0,20.000,x"])
        with tempfile.TemporaryDirectory() as temp:
            env = {"HOME": str(Path(temp) / "home")}
            path = bs.write_observations(env, [self.launch(20_000)])
            path = bs.write_observations(env, [self.launch(20_000), self.launch(30_000)])  # rewritten
            self.assertEqual(path, Path(temp) / "observations/G6-stalls.csv")
            self.assertEqual(len(path.read_text().splitlines()), 3)
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)


if __name__ == "__main__":
    unittest.main()
