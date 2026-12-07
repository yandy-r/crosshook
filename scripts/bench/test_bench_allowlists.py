"""The scenario and phase allowlists live in Rust, Python and TypeScript; they must never drift apart."""
import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_cli
import bench_drivers
import bench_events

NATIVE = Path(__file__).resolve().parents[2] / "src/crosshook-native"
BENCH_RS = NATIVE / "crates/crosshook-app/src/bench"
BENCH_TS = NATIVE / "src/lib/bench"

ARM = re.compile(r'^\s*Self::\w+ => "([a-z_]+)",\s*$', re.MULTILINE)
CONSTANT = re.compile(r"^export const (\w+) = '([a-z_]+)';", re.MULTILINE)
MAP_KEY = re.compile(r"^\s*\[(?:'([a-z_]+)'|([A-Z_]+)),\s*\w+\],\s*$", re.MULTILINE)
UNION_MEMBER = re.compile(r"^\s*\| '([a-z_]+)'", re.MULTILINE)
PHASE_UNION = re.compile(r"export type BenchMarkPhase =(.*?);", re.DOTALL)
FIXTURE_ROWS = NATIVE / "crates/crosshook-core/examples/bench_fixtures/tests.rs"
FIXTURE_MIN_ROWS = re.compile(r"const HEALTH_MIN_ROWS: usize = (\d+);")
NATIVE_HEALTH_PROBE = NATIVE / "crates/crosshook-ui/src/bench/health.rs"
NATIVE_MIN_ROWS = re.compile(r"const HEALTH_MIN_ROWS: usize = (\d+);")
NATIVE_WAIT = re.compile(r"const HEALTH_WAIT: Duration = Duration::from_secs\((\d+)\);")


def read(path: Path) -> str:
    if not path.is_file():
        raise AssertionError(f"allowlist source not found: {path}")
    return path.read_text(encoding="utf-8")


def rust_names(path: Path) -> set[str]:
    """The tokens of the `fn name(self)` match arms (`Self::Variant => "token",`) in `path`."""
    text = read(path)
    start = text.find("fn name(self)")
    end = text.find("\n    }\n", start)
    if start < 0 or end < 0:
        raise AssertionError(f"{path.name}: no `fn name(self)` match found; update test_bench_allowlists.py")
    names = set(ARM.findall(text[start:end]))
    if not names:
        raise AssertionError(f"{path.name}: `fn name(self)` has no `Self::X => \"token\"` arms")
    return names


def ts_constants(*files: str) -> dict[str, str]:
    return {name: token for file in files for name, token in CONSTANT.findall(read(BENCH_TS / file))}


class RustAllowlistTests(unittest.TestCase):
    def test_scenarios_match_the_runner_reader(self):
        self.assertEqual(rust_names(BENCH_RS / "scenario.rs"), set(bench_events.SCENARIOS))

    def test_phases_match_the_runner_reader(self):
        self.assertEqual(rust_names(BENCH_RS / "mark.rs"), set(bench_events.PHASES))


class TypeScriptAllowlistTests(unittest.TestCase):
    def test_phases_match_the_runner_reader(self):
        declaration = PHASE_UNION.search(read(BENCH_TS / "benchMark.ts"))
        self.assertIsNotNone(declaration, "benchMark.ts: no `export type BenchMarkPhase = ...;` found; update this test")
        members = set(UNION_MEMBER.findall(declaration.group(1)))
        self.assertTrue(members, "benchMark.ts: BenchMarkPhase has no `| 'phase'` members; update this test")
        self.assertEqual(members, set(bench_events.PHASES))

    def test_scenarios_match_the_runner_reader(self):
        constants = ts_constants("healthTable.ts", "healthScrollProbe.ts", "replayProbe.ts")
        entries = MAP_KEY.findall(read(BENCH_TS / "benchScenarios.ts"))
        self.assertTrue(entries, "benchScenarios.ts: no SCENARIOS map entries found; update this test")
        g5 = {literal or constants[name] for literal, name in entries}
        # The native-only Library scenarios run crosshook-ui's production shell, and the headless-only
        # ones run only in the native headless gate; Classic has no probe for either.
        self.assertEqual(g5, set(bench_events.G5_SCENARIOS) - bench_cli.NATIVE_SCENARIOS)
        extras = {constants["HEALTH_SCROLL_SCENARIO"], constants["REPLAY_SCENARIO"]}
        native = bench_cli.NATIVE_SCENARIOS | bench_events.HEADLESS_SCENARIOS
        self.assertEqual(g5 | extras, set(bench_events.SCENARIOS) - native)

    def test_the_health_row_threshold_and_wait_mirror_the_runner(self):
        text = read(BENCH_TS / "healthTable.ts")
        rows = re.search(r"^export const HEALTH_MIN_ROWS = (\d+);", text, re.MULTILINE)
        wait = re.search(r"^export const HEALTH_WAIT_MS = ([\d_]+);", text, re.MULTILINE)
        self.assertIsNotNone(rows, "healthTable.ts: HEALTH_MIN_ROWS not found")
        self.assertIsNotNone(wait, "healthTable.ts: HEALTH_WAIT_MS not found")
        self.assertEqual(int(rows.group(1)), bench_events.HEALTH_MIN_ROWS)
        self.assertEqual(int(wait.group(1).replace("_", "")), bench_events.HEALTH_WAIT_S * 1000)
        fixture = FIXTURE_MIN_ROWS.search(read(FIXTURE_ROWS))
        self.assertIsNotNone(fixture, "bench_fixtures/tests.rs: HEALTH_MIN_ROWS not found; update this test")
        self.assertEqual(int(fixture.group(1)), bench_events.HEALTH_MIN_ROWS)
        native = read(NATIVE_HEALTH_PROBE)
        rows, wait = NATIVE_MIN_ROWS.search(native), NATIVE_WAIT.search(native)
        self.assertIsNotNone(rows, "crosshook-ui bench/health.rs: HEALTH_MIN_ROWS not found; update this test")
        self.assertIsNotNone(wait, "crosshook-ui bench/health.rs: HEALTH_WAIT not found; update this test")
        self.assertEqual(int(rows.group(1)), bench_events.HEALTH_MIN_ROWS)
        self.assertEqual(int(wait.group(1)), bench_events.HEALTH_WAIT_S)


class RunnerAllowlistTests(unittest.TestCase):
    def test_every_cli_scenario_has_a_driver(self):
        self.assertEqual(set(bench_cli.SCENARIOS["G4"] + bench_cli.SUPPLEMENTAL_SCENARIOS["G4"]),
                         set(bench_drivers.SCENARIOS))

    def test_only_native_only_scenarios_scroll_at_the_fast_cadence(self):
        # Baseline integrity: every scenario Classic or Flatpak can run keeps the 33 ms plan, so its
        # results stay comparable with earlier captures.
        for name in bench_drivers.SCENARIOS:
            with self.subTest(scenario=name):
                fast = bench_drivers.scroll_plan(name) is bench_drivers.FAST_PLAN
                self.assertEqual(fast, name in bench_cli.NATIVE_ONLY_SCENARIOS)
        self.assertEqual(set(bench_drivers.FAST_SCENARIOS),
                         bench_cli.NATIVE_ONLY_SCENARIOS & set(bench_drivers.SCENARIOS))

    def test_the_app_scenario_of_each_opt_in_scenario_is_known_to_the_reader(self):
        self.assertIn(bench_drivers.HEALTH_SCENARIO, bench_events.SCENARIOS)
        for name in bench_cli.SUPPLEMENTAL_SCENARIOS["G5"]:
            self.assertIn(name, bench_events.G5_SCENARIOS)
        for name in bench_drivers.LIBRARY_SCENARIOS:
            self.assertIn(name, bench_events.G4_BEGIN_SCENARIOS)

    def test_the_headless_only_scenarios_have_no_hardware_driver(self):
        # They gate the native headless runner only; the hardware CLI and Classic never select them.
        cli = {name for table in (bench_cli.SCENARIOS, bench_cli.SUPPLEMENTAL_SCENARIOS)
               for names in table.values() for name in names}
        self.assertFalse(bench_events.HEADLESS_SCENARIOS & (cli | set(bench_drivers.SCENARIOS)))
        self.assertFalse(bench_events.HEADLESS_SCENARIOS & bench_events.G5_SCENARIOS)

    def test_the_native_scenarios_are_opt_in_supplementals(self):
        supplementals = {name for names in bench_cli.SUPPLEMENTAL_SCENARIOS.values() for name in names}
        self.assertLessEqual(bench_cli.NATIVE_SCENARIOS, supplementals)
        self.assertLessEqual(bench_cli.NATIVE_ONLY_SCENARIOS, supplementals)
        self.assertEqual(set(bench_drivers.LIBRARY_SCENARIOS),
                         bench_cli.NATIVE_SCENARIOS - {"library_search", "library_gamepad"})


if __name__ == "__main__":
    unittest.main()
