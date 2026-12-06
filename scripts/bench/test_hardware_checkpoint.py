"""Tests for the real-hardware checkpoint: tag stages, verdicts, assembly and the validator."""
import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import check_checkpoint
import hardware_checkpoint
from checkpoint_metrics import metric, overall, policy
from checkpoint_samplers import summarize_gpu

HOST = {"kernel": "7.2", "architecture": "x86_64", "compositor": "Hyprland", "session_type": "wayland",
        "gpus": [], "nvidia_driver": None, "refresh_hz": 60.0}


def samples(scale=1.0):
    """Native runner samples at `scale` × the E1 targets (60 Hz, so one frame is 16.667 ms)."""
    ten = lambda value: [value * scale] * 10  # noqa: E731
    return {
        "cold_ready_ms": ten(500), "warm_ready_ms": ten(250), "idle_pss_mb": [120 * scale] * 2,
        "idle_memory_mb": [
            {"pss": 120 * scale, "private_anonymous": 40 * scale,
             "private_file": 70 * scale, "shared": 10 * scale},
            {"pss": 120 * scale, "private_anonymous": 42 * scale,
             "private_file": 68 * scale, "shared": 10 * scale},
        ],
        "idle_cpu_percent": [0.2 * scale], "idle_wakeups_per_s": [2 * scale],
        "search_ms": ten(25), "toggle_favorite_ms": ten(20), "toggle_optimization_ms": ten(20),
        "dpad_ms": ten(16.6), "route_switch_ms": ten(50), "replay_frame_ms": ten(16.6),
        "replay_growth_mb": [15 * scale], "idle_periodic_present": False, "idle_sustained_wakeups": False,
        "idle_host": {"gpu_wake": [{"card": "card1", "vendor": "amd", "busy_max_percent": 0}],
                      "power": {"status": "not_applicable", "reason": "no discharging battery"}},
    }


def results_dir(root: Path, scale=1.0, size=True, extra=True) -> Path:
    (root / "native").mkdir(parents=True)
    (root / "native/results.json").write_text(json.dumps(
        {"display": "host", "renderer": "auto", "attempts": [{
            "adapter": {"name": "AMD Radeon 890M", "backend": "Vulkan", "driver": "radv"},
            "samples": samples(scale),
        }]}))
    if size:
        (root / "size").mkdir()
        (root / "size/G10.csv").write_text(
            "binary_mb,bundle_mb,installed_mb,runtime_delta_mb,status\n20,10,40,0,measured\n")
    (root / "classic").mkdir()
    (root / "classic/G2.csv").write_text("iteration,ready_ms,p50_ms,p95_ms,status\n1,700,,,measured\n"
                                         "summary,,700,750,measured\n")
    if extra:
        (root / "extra.json").write_text(json.dumps({"metrics": [
            {"key": "G4", "value": 8.0, "source": "test"}, {"key": "G6", "value": 0, "source": "test"}]}))
    return root


def build(tag, root):
    args = SimpleNamespace(tag=tag, env="E1", refresh_hz=None, native_binary=None, classic_binary=None,
                           bundle=None)
    with patch("hardware_checkpoint.git_commit", return_value="abc"):
        return hardware_checkpoint.assemble(root, args, dict(HOST))


def validate(report, tag, env="E1"):
    return check_checkpoint.validate(json.loads(json.dumps(report)), tag, env)


class StageTests(unittest.TestCase):
    def test_tags_and_environments_follow_plan_section_9_4(self):
        alpha1 = policy("v0.7.0-alpha.1", "E1")
        self.assertEqual((alpha1["ratio_limit"], alpha1["required_gates"]),
                         (2.0, ["G1", "G10-delta", "G2", "G3", "G4", "G7"]))
        self.assertEqual(policy("v0.7.0-alpha.1", "E2-D")["required_gates"], [])
        self.assertEqual(policy("v0.7.0-alpha.2", "E2-D")["ratio_limit"], 1.5)
        beta1 = policy("v0.7.0-beta.1", "E1")
        self.assertEqual(beta1["ratio_limit"], 1.0)
        self.assertIn("G8", beta1["required_gates"])
        self.assertNotIn("G5", beta1["required_gates"])
        self.assertEqual(policy("v0.7.0-beta.1", "E2-D")["ratio_limit"], 1.25)
        self.assertEqual(policy("v0.7.0-beta.1", "E2-G")["required_gates"], [])
        self.assertIn("G5", policy("v0.7.0-beta.2", "E1")["required_gates"])
        self.assertEqual(policy("v0.7.0-beta.2", "E2-G")["ratio_limit"], 1.25)
        rc = policy("v0.7.0-rc.1", "E2-G")
        self.assertEqual((rc["stage"], rc["ratio_limit"]), ("rc", 1.0))
        self.assertIn("G6", rc["required_gates"])
        self.assertEqual(policy("v0.7.0", "E1")["stage"], "final")
        for bad in ("0.7.0-alpha.1", "v0.7.0-spike.1"):
            with self.assertRaises(ValueError):
                policy(bad, "E1")

    def test_verdict_scales_with_the_stage_but_the_delta_budget_does_not(self):
        alpha = {"env": "E1", "refresh_hz": 60.0, "stage": policy("v0.7.0-alpha.1", "E1")}
        self.assertEqual(metric("G2", "native", 499, source="t", **alpha)["status"], "pass")
        self.assertEqual(metric("G2", "native", 501, source="t", **alpha)["status"], "fail")
        self.assertEqual(metric("G10-delta", "bundle", 31, source="t", **alpha)["status"], "fail")
        rc = {**alpha, "stage": policy("v0.7.0-rc.1", "E1")}
        self.assertEqual(metric("G2", "native", 251, source="t", **rc)["status"], "fail")
        self.assertFalse(metric("G2", "classic", 251, source="t", **rc)["required"])
        self.assertEqual(metric("G5-dpad", "native", 16, source="t", **{**rc, "refresh_hz": None})["status"],
                         "informational")

    def test_overall_is_incomplete_while_a_required_gate_is_unmeasured(self):
        ctx = {"env": "E1", "refresh_hz": 60.0, "stage": policy("v0.7.0-alpha.1", "E1")}
        rows = [metric("G1", "native", 100, source="t", **ctx), metric("G2", "native", None, source="t", **ctx)]
        self.assertEqual(overall(rows), "incomplete")
        rows.append(metric("G3", "native", 900, source="t", **ctx))
        self.assertEqual(overall(rows), "failed")

    def test_gpu_summary(self):
        series = [[{"card": "card1", "vendor": "amd", "busy_percent": 0, "runtime_status": "suspended"}],
                  [{"card": "card1", "vendor": "amd", "busy_percent": 4, "runtime_status": "active"}]]
        (card,) = summarize_gpu(series)
        self.assertEqual((card["busy_max_percent"], card["busy_mean_percent"]), (4, 2.0))
        self.assertEqual(card["runtime_status"], {"suspended": 1, "active": 1})


class AssemblyTests(unittest.TestCase):
    def test_live_flatpak_classic_plan_keeps_the_existing_g2_and_g3_captures(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            args = SimpleNamespace(
                fixtures=directory / "fixtures", generator=Path("generator"),
                native_binary=Path("crosshook-ui"), perf_sudo=False, skip_input=True,
                env="E1", refresh_hz=60, skip_classic=False, classic_flatpak=True,
                classic_binary=None, bundle=None,
            )
            with patch("hardware_checkpoint.subprocess.run") as run, \
                    patch("hardware_checkpoint.shutil.copy"):
                hardware_checkpoint.run_live(args, directory / "raw")
        commands = [call.args[0] for call in run.call_args_list]
        classic = [command for command in commands if command[0].endswith("run.sh")]
        self.assertEqual([command[command.index("--metric") + 1] for command in classic], ["G2", "G3"])
        self.assertTrue(all("--flatpak" in command and "--branch" in command and "master" in command
                            for command in classic))

    def test_native_adapter_and_g3_memory_composition_are_published(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = build("v0.7.0-alpha.1", results_dir(Path(tmp)))
        self.assertEqual(report["native"]["adapter"],
                         {"name": "AMD Radeon 890M", "backend": "Vulkan", "driver": "radv"})
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertEqual(rows["G3-private-anonymous"]["value"], 41)
        self.assertEqual(rows["G3-private-file-backed"]["value"], 69)
        self.assertEqual(rows["G3-shared"]["value"], 10)
        self.assertTrue(all(rows[key]["status"] == "informational"
                            for key in hardware_checkpoint.G3_MEMORY_ROWS.values()))
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])

    def test_missing_memory_breakdown_is_explicit_and_malformed_data_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            del data["attempts"][0]["samples"]["idle_memory_mb"]
            (root / "native/results.json").write_text(json.dumps(data))
            report = build("v0.7.0-alpha.1", root)
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertTrue(all(rows[key]["status"] == "not_measured"
                            for key in hardware_checkpoint.G3_MEMORY_ROWS.values()))
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])
        forged = json.loads(json.dumps(report))
        rows = {row["key"]: row for row in forged["metrics"]}
        rows["G3-shared"]["subject"] = "host"
        self.assertTrue(any("malformed informational G3" in error
                            for error in validate(forged, "v0.7.0-alpha.1")))

    def test_memory_breakdown_requires_both_sampling_points(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            data["attempts"][0]["samples"]["idle_memory_mb"].pop()
            (root / "native/results.json").write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "both G3 PSS sampling points"):
                build("v0.7.0-alpha.1", root)

    def test_new_runner_result_requires_a_selected_adapter_name(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            for adapter in (None, {"name": None, "backend": "Vulkan", "driver": "radv"}):
                with self.subTest(adapter=adapter):
                    data["attempts"][0]["adapter"] = adapter
                    (root / "native/results.json").write_text(json.dumps(data))
                    with self.assertRaisesRegex(ValueError, "selected adapter name"):
                        build("v0.7.0-alpha.1", root)

    def test_legacy_raw_results_can_be_assembled_without_new_fields(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            del data["attempts"][0]["adapter"]
            del data["attempts"][0]["samples"]["idle_memory_mb"]
            (root / "native/results.json").write_text(json.dumps(data))
            report = build("v0.7.0-alpha.1", root)
        self.assertIsNone(report.get("native"))
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertEqual(rows["G3"]["value"], 120)
        self.assertEqual(rows["G3-shared"]["status"], "not_measured")
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])

    def test_partial_adapter_fields_remain_explicit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            data["attempts"][0]["adapter"]["driver"] = None
            (root / "native/results.json").write_text(json.dumps(data))
            report = build("v0.7.0-alpha.1", root)
        self.assertIsNone(report["native"]["adapter"]["driver"])
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])
        report["native"]["adapter"]["name"] = "/home/capture/private-gpu"
        self.assertTrue(any("local path" in error
                            for error in validate(report, "v0.7.0-alpha.1")))

    def test_validator_requires_the_complete_g3_composition_set(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = build("v0.7.0-alpha.1", results_dir(Path(tmp)))
        report["metrics"] = [row for row in report["metrics"] if row["key"] != "G3-shared"]
        self.assertTrue(any("exactly one G3-shared" in error
                            for error in validate(report, "v0.7.0-alpha.1")))
        report["metrics"].append({
            "key": "G3-shared", "gate": "G3", "subject": "native", "unit": "MB",
            "value": -1, "target": None, "ratio": None, "required": False, "source": "test",
            "status": "informational",
        })
        self.assertTrue(any("nonnegative value" in error
                            for error in validate(report, "v0.7.0-alpha.1")))

    def test_rc_passes_only_when_every_required_gate_is_measured_and_within_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = build("v0.7.0-rc.1", results_dir(Path(tmp)))
        self.assertEqual(report["status"], "passed")
        self.assertEqual(validate(report, "v0.7.0-rc.1"), [])

    def test_missing_collectors_are_recorded_not_invented(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = build("v0.7.0-alpha.1", results_dir(Path(tmp), size=False, extra=False))
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertEqual(rows["G4"]["status"], "not_measured")
        self.assertIsNone(rows["G4"]["value"])
        self.assertEqual(rows["G10-delta"]["status"], "not_measured")
        for key in ("gamepad-to-focus", "frame-pacing-mangohud", "frame-pacing-duplicates"):
            self.assertEqual((rows[key]["status"], rows[key]["required"]), ("not_measured", False))
        self.assertIn("native input collectors did not run", rows["G4"]["reason"])
        self.assertEqual(report["status"], "incomplete")
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])
        self.assertTrue(validate(report, "v0.7.0-alpha.2"))

    def test_results_without_a_native_run_still_carry_every_gated_row(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "native-input").mkdir()  # only the input collectors ran
            report = build("v0.7.0-alpha.1", root)
        rows = {row["key"]: row for row in report["metrics"]}
        for key in ("G1", "G7-cpu", "G7-idle-activity", "G7-gpu-busy"):
            self.assertEqual(rows[key]["status"], "not_measured", key)
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])

    def test_validator_blocks_an_rc_without_a_pass_and_catches_tampering(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp), scale=1.1)
            rc = build("v0.7.0-rc.1", root)
            alpha = build("v0.7.0-alpha.1", root)
        self.assertEqual(rc["status"], "failed")
        self.assertTrue(any("needs a passing checkpoint" in e for e in validate(rc, "v0.7.0-rc.1")))
        self.assertEqual(validate(alpha, "v0.7.0-alpha.1"), [])
        tampered = json.loads(json.dumps(rc))
        tampered["status"] = "passed"
        for row in tampered["metrics"]:
            if row["status"] == "fail":
                row["status"] = "pass"
        self.assertTrue(any("contradicts" in e for e in validate(tampered, "v0.7.0-rc.1")))

    def test_builds_record_file_names_never_local_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp) / "raw")
            binary = Path(tmp) / "home" / "user" / "crosshook-ui"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"x")
            out = Path(tmp) / "v0.7.0-alpha.1"
            with (patch("hardware_checkpoint.host_inventory", return_value=dict(HOST)),
                  patch("hardware_checkpoint.git_commit", return_value="abc")):
                hardware_checkpoint.main(["--env", "E1", "--tag", "v0.7.0-alpha.1", "--out", str(out),
                                          "--from-results", str(root), "--native-binary", str(binary)])
            report = json.loads((out / "E1.json").read_text())
        self.assertEqual(report["builds"]["native"]["file"], "crosshook-ui")
        self.assertNotIn(tmp, json.dumps(report))
        leaked = json.loads(json.dumps(report))
        leaked["builds"]["native"]["file"] = str(binary)
        self.assertTrue(any("bare file name" in e for e in validate(leaked, "v0.7.0-alpha.1")))

    def test_validator_rejects_deleted_forged_and_misfiled_rows(self):
        with tempfile.TemporaryDirectory() as tmp:
            failing = build("v0.7.0-rc.1", results_dir(Path(tmp), scale=1.1))
        deleted = json.loads(json.dumps(failing))
        deleted["metrics"] = [row for row in deleted["metrics"] if not (row["required"] and row["status"] == "fail")]
        deleted["status"] = overall(deleted["metrics"])
        self.assertTrue(any("has no row" in e for e in validate(deleted, "v0.7.0-rc.1")))
        forged = json.loads(json.dumps(failing))
        for row in forged["metrics"]:
            if row["key"] == "G2":
                row["target"], row["limit"], row["status"] = 1000, 1000, "pass"
        forged["status"] = overall(forged["metrics"])
        self.assertTrue(any("canonical" in e for e in validate(forged, "v0.7.0-rc.1")))
        regated = json.loads(json.dumps(failing))
        for row in regated["metrics"]:
            if row["key"] == "G2":
                row["gate"], row["required"] = "G9", False
        self.assertTrue(any("gate 'G9'" in e for e in validate(regated, "v0.7.0-rc.1")))
        self.assertTrue(any("but the file is for 'E2-D'" in e for e in validate(failing, "v0.7.0-rc.1", "E2-D")))

    def test_validator_rejects_local_paths_anywhere(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = build("v0.7.0-alpha.1", results_dir(Path(tmp)))
        for field, value in (("reason", "native runner failed: see /tmp/crosshook-bench-x/app.log"),
                             ("source", "run in /home/someone/raw")):
            leaked = json.loads(json.dumps(report))
            leaked["metrics"][0][field] = value
            self.assertTrue(any("local path" in e for e in validate(leaked, "v0.7.0-alpha.1")), field)
        leaked = json.loads(json.dumps(report))
        leaked["host"]["compositor"] = "/run/user/1000/wayland-1"
        self.assertTrue(any("local path" in e for e in validate(leaked, "v0.7.0-alpha.1")))
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])

    def test_a_failed_native_run_publishes_no_runner_error_text(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            (root / "native/results.json").write_text(json.dumps(
                {"status": "failed", "error": "READY missing; see /tmp/crosshook-bench-1/app.log",
                 "attempts": [{"error": "socket /run/user/1000/wayland-0", "failures": ["capture"]}]}))
            report = build("v0.7.0-alpha.1", root)
        self.assertNotIn("/tmp/", json.dumps(report))
        self.assertNotIn("/run/", json.dumps(report))
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertEqual(rows["G1"]["reason"], "native runner failed (see the raw capture)")
        self.assertEqual(validate(report, "v0.7.0-alpha.1"), [])

    def test_a_headless_capture_cannot_stand_in_for_the_host_display(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            data["display"] = "headless"
            (root / "native/results.json").write_text(json.dumps(data))
            report = build("v0.7.0-rc.1", root)
        native = [row for row in report["metrics"] if row["subject"] == "native"
                  and row["key"] in hardware_checkpoint.NATIVE_KEYS]
        self.assertTrue(native)
        self.assertTrue(all(row["status"] == "not_measured" and "host display" in row["reason"]
                            for row in native))
        self.assertNotEqual(report["status"], "passed")

    def test_idle_activity_fails_g7_even_within_the_cpu_and_wakeup_budgets(self):
        for signal in hardware_checkpoint.IDLE_SIGNALS:
            with tempfile.TemporaryDirectory() as tmp:
                root = results_dir(Path(tmp))
                data = json.loads((root / "native/results.json").read_text())
                data["attempts"][0]["samples"][signal] = True
                (root / "native/results.json").write_text(json.dumps(data))
                report = build("v0.7.0-rc.1", root)
            rows = {row["key"]: row for row in report["metrics"] if row["subject"] == "native"}
            self.assertEqual(rows["G7-idle-activity"]["status"], "fail", signal)
            self.assertEqual(report["status"], "failed", signal)
            self.assertTrue(validate(report, "v0.7.0-rc.1"), signal)

    def test_an_unknown_refresh_rate_is_an_error_not_an_optional_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            args = SimpleNamespace(tag="v0.7.0-rc.1", env="E1", refresh_hz=None, native_binary=None,
                                   classic_binary=None, bundle=None)
            with patch("hardware_checkpoint.git_commit", return_value="abc"), \
                    self.assertRaisesRegex(ValueError, "refresh rate unknown"):
                hardware_checkpoint.assemble(root, args, {**HOST, "refresh_hz": None})
            report = build("v0.7.0-rc.1", root)
        for bad in (None, 0, -60.0, True):
            forged = json.loads(json.dumps(report))
            forged["host"]["refresh_hz"] = bad
            forged["metrics"] = [row for row in forged["metrics"] if row["key"] not in ("G5-dpad", "G8-frame")]
            self.assertTrue(any("refresh_hz" in e for e in validate(forged, "v0.7.0-rc.1")), bad)

    def test_empty_series_are_not_measured(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp))
            data = json.loads((root / "native/results.json").read_text())
            data["attempts"][0]["samples"]["dpad_ms"] = []
            data["attempts"][0]["samples"]["cold_ready_ms"] = []
            (root / "native/results.json").write_text(json.dumps(data))
            report = build("v0.7.0-alpha.1", root)
        rows = {row["key"]: row for row in report["metrics"]}
        self.assertEqual((rows["G1"]["status"], rows["G5-dpad"]["status"]), ("not_measured", "not_measured"))
        self.assertIn("synthetic stdin", rows["G5-route"]["source"])

    def test_cli_rejects_a_malformed_file_cleanly(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "E1.json"
            path.write_text(json.dumps({"schema": 1}))
            self.assertEqual(check_checkpoint.main(["--tag", "v0.7.0-alpha.1", str(path)]), 1)
            other = Path(tmp) / "notes.json"
            other.write_text("{}")
            self.assertEqual(check_checkpoint.main(["--tag", "v0.7.0-alpha.1", str(other)]), 1)

    def test_cli_writes_json_and_summary(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = results_dir(Path(tmp) / "raw")
            out = Path(tmp) / "v0.7.0-alpha.1"
            with (patch("hardware_checkpoint.host_inventory", return_value=dict(HOST)),
                  patch("hardware_checkpoint.git_commit", return_value="abc")):
                code = hardware_checkpoint.main(["--env", "E1", "--tag", "v0.7.0-alpha.1", "--out", str(out),
                                                 "--from-results", str(root)])
            self.assertEqual(code, 0)
            self.assertEqual(check_checkpoint.main(["--tag", "v0.7.0-alpha.1", str(out / "E1.json")]), 0)
            self.assertIn("| G1 | native |", (out / "E1.md").read_text())


if __name__ == "__main__":
    unittest.main()
