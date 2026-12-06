"""G4 `health_fast`: the native-only health scroll at the Library's 4 ms cadence. Scroll plan, scenario
prep, the runner gates, and the 33 ms cadence the Classic and Flatpak `health` baseline keeps."""
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench
import bench_cli
import bench_drivers as bd
import bench_guard
from bench_capture import CaptureError

ENV = {"HOME": "/h", "CROSSHOOK_BENCH_ROOT": "/tmp/crosshook-bench-x/root",
       "CROSSHOOK_BENCH_LOG": "/x", "CROSSHOOK_BENCH_LOG_RATE": "5000"}


class PlanTests(unittest.TestCase):
    def test_health_fast_scrolls_at_the_library_cadence(self):
        self.assertIs(bd.scroll_plan("health_fast"), bd.FAST_PLAN)
        self.assertEqual(bd.FAST_PLAN, bd.ScrollPlan(0.004, 75, 375))

    def test_the_health_baseline_keeps_the_33_ms_plan(self):
        self.assertIs(bd.scroll_plan("health"), bd.DEFAULT_PLAN)
        self.assertEqual(bd.DEFAULT_PLAN, bd.ScrollPlan(0.033, 10, 90))

    def test_health_fast_uses_the_health_window_and_cursor(self):
        self.assertEqual(bd.WINDOW_SIZE["health_fast"], bd.WINDOW_SIZE["health"])
        self.assertEqual(bd.CURSOR_OFFSET["health_fast"], bd.CURSOR_OFFSET["health"])


class PrepTests(unittest.TestCase):
    def test_both_health_scenarios_ask_the_app_for_health_scroll(self):
        with patch.object(bd, "_contained_settings_path", lambda env, flatpak: Path("/nonexistent/settings.toml")), \
                patch.object(bd, "_remove_settings", lambda path: None):
            for scenario in bd.HEALTH_SCENARIOS:
                with self.subTest(scenario=scenario):
                    updated = bd.prepare_scenario(scenario, ENV, False)
                    self.assertEqual(updated[bench_guard.ENV_SCENARIO], bd.HEALTH_SCENARIO)
                    self.assertNotIn("CROSSHOOK_BENCH_LOG", updated)


class GateTests(unittest.TestCase):
    def gate(self, *variant_args, fixtures=True):
        args = bench.arguments([*variant_args, "--env", "E1", "--collect", "presentation", "--metric", "G4",
                                "--scenario", "health_fast", *(["--fixtures", "/fixtures"] if fixtures else [])])
        with patch.object(bench.shutil, "which", return_value="/usr/bin/gdbus"), \
                patch.object(bench, "require_no_instance"):
            bench._require_gates(args, ["G4"])

    def test_health_fast_is_an_opt_in_native_only_g4_scenario(self):
        self.assertIn("health_fast", bench_cli.SUPPLEMENTAL_SCENARIOS["G4"])
        self.assertNotIn("health_fast", bench_cli.SCENARIOS["G4"])
        self.assertIn("health_fast", bench_cli.NATIVE_ONLY_SCENARIOS)
        self.assertNotIn("health", bench_cli.NATIVE_ONLY_SCENARIOS)

    def test_the_native_ui_runs_it_with_fixtures(self):
        self.gate("--variant", "C-gpui")

    def test_it_needs_the_500_profile_fixtures(self):
        with self.assertRaisesRegex(CaptureError, r"^FIXTURES_REQUIRED: the health scenarios need"):
            self.gate("--variant", "C-gpui", fixtures=False)

    def test_classic_and_flatpak_are_refused(self):
        for variant_args in (("--variant", "B"), ("--variant", "B", "--flatpak"), ("--variant", "A"),
                             ("--variant", "C-gpui", "--flatpak")):
            with self.subTest(variant=variant_args):
                with self.assertRaisesRegex(CaptureError, r"^NATIVE_ONLY: health_fast"):
                    self.gate(*variant_args)


if __name__ == "__main__":
    unittest.main()
