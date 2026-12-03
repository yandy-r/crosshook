"""The checkpoint's input-driven collectors: run.sh invocations, failure codes and the rows they give."""
from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import checkpoint_collectors as cc
from bench_pacing import OBSERVATION_COLUMNS
from test_hardware_checkpoint import build, results_dir, validate

G4 = ("scenario,p50_ms,p95_ms,p99_ms,stddev_ms,over_interval_percent,frames,status\n"
      "library_grid,5.55,5.74,5.82,0.1,0.17,1700,captured\nconsole_fast,5.55,6.20,9.8,0.3,0.9,1600,captured\n")
PACING = (",".join(OBSERVATION_COLUMNS) + "\n"
          "library_grid,1,500,5.55,5.8,9.7,0.2,1,540,1,0.185,540,3,0.556\n"
          "console_fast,1,500,5.55,5.8,9.7,0.6,2,560,3,0.536,560,5,0.893\n")
G6 = "stalls_over_16ms,stalls_over_50ms,duration_s,status\n2,1,61.5,captured\n"
PAD = "scenario,p50_ms,p95_ms,p99_ms,measured,ambiguous,timeout,early,status\nlibrary_gamepad,9,14.5,20,40,0,0,0,captured\n"


def input_dir(root: Path, files: dict[str, str]) -> None:
    directory = root / cc.DIR
    directory.mkdir()
    for name, text in files.items():
        (directory / name).write_text(text)


class RowTests(unittest.TestCase):
    def report(self, files, tag="v0.7.0-alpha.1"):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp), extra=False)
            input_dir(root, files)
            report = build(tag, root)
        self.assertEqual(validate(report, tag), [])
        return report, {row["key"]: row for row in report["metrics"]}

    def test_every_collector_becomes_a_row(self):
        report, rows = self.report({"G4.csv": G4, "G4-pacing.csv": PACING, "G6.csv": G6, "G5-gamepad.csv": PAD})
        self.assertEqual((rows["G4"]["value"], rows["G4"]["status"], rows["G4"]["required"]), (6.2, "pass", True))
        self.assertIn("console_fast", rows["G4"]["source"])
        self.assertIn("Hyprland", rows["G4"]["source"])
        self.assertEqual((rows["G6"]["value"], rows["G6"]["status"]), (2.0, "fail"))
        self.assertIn("1 over 50 ms", rows["G6"]["source"])
        self.assertEqual(rows["frame-pacing-mangohud"]["value"], 0.4)  # frame-weighted mean of 0.2 and 0.6
        self.assertFalse(rows["frame-pacing-mangohud"]["required"])
        self.assertEqual(rows["frame-pacing-duplicates"]["value"], round(100 * 4 / 1100, 3))
        self.assertIn("recorder counted 8 of 1100", rows["frame-pacing-duplicates"]["source"])
        self.assertEqual((rows["gamepad-to-focus"]["value"], rows["gamepad-to-focus"]["status"]),
                         (14.5, "informational"))
        self.assertEqual(report["status"], "passed")  # G6 fails (2 stalls) but is not required at alpha.1
        self.assertFalse(rows["G6"]["required"])

    def test_a_failed_capture_names_its_code_and_records_no_value(self):
        _report, rows = self.report({"G4.error": "DISCARD_RATE\n", "G6.csv": G6, "gamepad.error": "MISSING_TOOL\n"})
        self.assertEqual(rows["G4"]["status"], "not_measured")
        self.assertIn("(DISCARD_RATE)", rows["G4"]["reason"])
        self.assertIn("(DISCARD_RATE)", rows["frame-pacing-mangohud"]["reason"])
        self.assertIn("(MISSING_TOOL)", rows["gamepad-to-focus"]["reason"])

    def test_empty_results_are_not_measured_instead_of_crashing(self):
        empty_pacing = ",".join(OBSERVATION_COLUMNS) + "\n"
        _report, rows = self.report({"G4.csv": G4.splitlines()[0] + "\n", "G4-pacing.csv": empty_pacing})
        self.assertEqual(rows["G4"]["status"], "not_measured")
        self.assertEqual(rows["frame-pacing-mangohud"]["reason"], "the G4 capture wrote no frame-pacing rows")

    def test_a_capped_stall_log_is_not_a_measured_count(self):
        _report, rows = self.report({"G6.csv": G6.replace("captured", "partial")})
        self.assertEqual(rows["G6"]["status"], "not_measured")
        self.assertIn("10,000-line cap", rows["G6"]["reason"])

    def test_a_partial_gamepad_capture_is_not_a_measured_percentile(self):
        _report, rows = self.report({"G5-gamepad.csv": PAD.replace("40,0,0,0,captured", "20,0,20,0,partial")})
        self.assertEqual(rows["gamepad-to-focus"]["status"], "not_measured")
        self.assertIn("20 timed out against 20 measured", rows["gamepad-to-focus"]["reason"])

    def test_pacing_skipped_off_hyprland_says_why(self):
        _report, rows = self.report({"G4.csv": G4, "G4-pacing.skipped": cc.PACING_KWIN + "\n"})
        self.assertEqual(rows["G4"]["status"], "pass")
        self.assertEqual(rows["frame-pacing-duplicates"]["reason"], cc.PACING_KWIN)

    def test_no_input_directory_keeps_the_rows_not_measured(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(cc.input_rows(Path(tmp), {}, "x"), [])


class RunTests(unittest.TestCase):
    def setUp(self):
        self.compositor = "hyprland"
        patcher = patch.object(cc.bench_compositor, "planned_name", lambda: self.compositor)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_an_unknown_refresh_rate_runs_nothing(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(cc, "_capture") as run:
            raw = Path(tmp)
            cc.run_input(raw, Path("/b"), Path("/f"), "E1", None)
            kept = {p.name: p.read_text() for p in (raw / cc.DIR).iterdir()}
        run.assert_not_called()
        self.assertEqual(kept, {f"{name}.error": "REFRESH_UNKNOWN\n" for name in cc.CAPTURES})

    def test_on_kwin_the_scroll_runs_without_frame_pacing(self):
        self.compositor = "kwin"
        calls = []

        def run(command):
            calls.append(command)
            return subprocess.CompletedProcess(command, 1, "", "X_FAILED: no\n")
        with tempfile.TemporaryDirectory() as tmp, patch.object(cc, "_capture", run):
            raw = Path(tmp)
            cc.run_input(raw, Path("/b"), Path("/f"), "E1", 60.0)
            skipped = (raw / cc.DIR / "G4-pacing.skipped").read_text()
        self.assertNotIn("--frame-pacing", calls[0])
        self.assertEqual(skipped, cc.PACING_KWIN + "\n")

    def test_a_timeout_or_a_missing_result_is_recorded_and_the_next_capture_runs(self):
        def run(command):
            if "G4" in command:
                return None  # timed out
            return subprocess.CompletedProcess(command, 0, "", "")  # exit 0 but no meta.json
        with tempfile.TemporaryDirectory() as tmp, patch.object(cc, "_capture", run):
            raw = Path(tmp)
            cc.run_input(raw, Path("/b"), Path("/f"), "E1", 60.0)
            kept = {p.name: p.read_text() for p in (raw / cc.DIR).iterdir()}
        self.assertEqual(kept, {"G4.error": "CAPTURE_TIMEOUT\n", "G6.error": "RESULT_MISSING\n",
                                "gamepad.error": "RESULT_MISSING\n"})

    def test_a_late_runner_is_terminated_and_may_clean_up_before_it_is_killed(self):
        script = ("import signal, sys, time\n"
                  "def stop(*_):\n"
                  "    open(sys.argv[1], 'w').write('cleaned')\n"
                  "    sys.exit(1)\n"
                  "signal.signal(signal.SIGTERM, stop)\n"
                  "time.sleep(30)\n")
        stubborn = "import signal, time\nsignal.signal(signal.SIGTERM, signal.SIG_IGN)\ntime.sleep(30)\n"
        with tempfile.TemporaryDirectory() as tmp, patch.object(cc, "CAPTURE_TIMEOUT_S", 0.5), \
                patch.object(cc, "TERM_GRACE_S", 0.5):
            marker = Path(tmp) / "marker"
            self.assertIsNone(cc._capture([sys.executable, "-c", script, str(marker)]))
            self.assertEqual(marker.read_text(), "cleaned")
            self.assertIsNone(cc._capture([sys.executable, "-c", stubborn]))  # killed after the grace
        done = cc._capture([sys.executable, "-c", "print('ok')"])
        self.assertEqual((done.returncode, done.stdout), (0, "ok\n"))

    def test_error_code_is_the_last_code_without_the_text(self):
        self.assertEqual(cc.error_code("x\n/home/u/a: no\nDISCARD_RATE: library_grid: more than 5%\n"), "DISCARD_RATE")
        self.assertEqual(cc.error_code("MISSING_TOOL: gpu-screen-recorder\n"), "MISSING_TOOL")
        self.assertEqual(cc.error_code("BENCH_NOTICE: injecting input\n"), "UNKNOWN_FAILURE")
        self.assertEqual(cc.error_code("BENCH_NOTICE: x\nTraceback (most recent call last):\nTypeError: y\n"),
                         "RUNNER_CRASHED")

    def test_run_input_keeps_results_and_records_failures(self):
        calls = []

        def run(command):
            calls.append(command)
            metric = command[command.index("--metric") + 1]
            out = Path(command[command.index("--output") + 1])
            if metric == "G6":
                return subprocess.CompletedProcess(command, 1, "", "STALL_LOG_MISSING: present/x\n")
            (out / "C-gpui/E1").mkdir(parents=True)
            raw = out / "raw/r1"
            (raw / "observations").mkdir(parents=True)
            (out / "C-gpui/E1/meta.json").write_text(json.dumps({"raw_dir": str(raw)}))
            (out / f"C-gpui/E1/{metric}.csv").write_text(f"{metric}\n")
            (raw / "observations/G4-pacing.csv").write_text("pacing\n")
            return subprocess.CompletedProcess(command, 0, "ok\n", "")
        with tempfile.TemporaryDirectory() as tmp, patch.object(cc, "_capture", run):
            raw = Path(tmp)
            cc.run_input(raw, Path("/b/crosshook-ui"), Path("/f"), "E1", 180.06)
            kept = {p.name: p.read_text() for p in (raw / cc.DIR).iterdir()}
        self.assertEqual(kept, {"G4.csv": "G4\n", "G4-pacing.csv": "pacing\n", "G6.error": "STALL_LOG_MISSING\n",
                                "G5-gamepad.csv": "G5\n"})
        g4, g6, pad = calls
        self.assertTrue(all("--output" in call for call in calls))
        self.assertEqual(g4[1:9], ["--variant", "C-gpui", "--env", "E1", "--metric", "G4", "--collect", "presentation"])
        self.assertIn("--frame-pacing", g4)
        self.assertEqual(g4[g4.index("--refresh-hz") + 1], "180.06")
        self.assertEqual(pad[pad.index("--scenario") + 1], "library_gamepad")


if __name__ == "__main__":
    unittest.main()
