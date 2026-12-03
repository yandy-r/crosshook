"""Hyprland window control and compositor selection, against a fake hyprctl."""
from __future__ import annotations

import json
import subprocess
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_compositor
import bench_hyprland as hy
from bench_capture import CaptureError
from bench_kwin import WindowInfo

ADDRESS = "0x55aa00"
CLIENT = {"address": ADDRESS, "mapped": True, "hidden": False, "at": [1280, 630], "size": [1280, 900],
          "pid": 7, "floating": True}
MONITORS = [{"name": "HDMI-A-1", "x": -3840, "y": 0, "width": 3840, "height": 2160, "scale": 1.0,
             "transform": 0, "focused": False},
            {"name": "DP-3", "x": 0, "y": 0, "width": 3840, "height": 2160, "scale": 1.0, "transform": 0,
             "focused": True}]


class FakeHyprctl:
    """Answers `hyprctl [-j] <what>`; dispatches are recorded and applied to the one client."""

    def __init__(self):
        self.clients = [dict(CLIENT)]
        self.cursor = {"x": 100, "y": 100}
        self.active = {"address": ADDRESS}
        self.devices = {"keyboards": [{"name": "crosshook-bench"}], "mice": []}
        self.natural = False
        self.dispatches: list[str] = []
        self.reply = "ok"
        self.apply = True

    def __call__(self, argv, timeout):
        self.timeout = timeout
        assert argv[0] == "hyprctl"
        args = argv[1:]
        if args[0] == "dispatch":
            self.dispatches.append(args[1])
            if self.apply:
                self._apply(args[1])
            return subprocess.CompletedProcess(argv, 0, self.reply + "\n", "")
        assert args[0] == "-j", args
        answer = {"clients": self.clients, "cursorpos": self.cursor, "activewindow": self.active,
                  "devices": self.devices, "monitors": MONITORS, "version": {"tag": "v0.56.2"},
                  "getoption": {"option": "input:natural_scroll", "bool": self.natural, "set": True}}[args[1]]
        return subprocess.CompletedProcess(argv, 0, json.dumps(answer), "")

    def _apply(self, lua: str) -> None:
        import re
        numbers = dict(re.findall(r"\b([xy]) = (-?\d+)", lua))
        client = self.clients[0]
        if lua.startswith("hl.dsp.window.resize"):
            client["size"] = [int(numbers["x"]), int(numbers["y"])]
        elif lua.startswith("hl.dsp.window.move"):
            client["at"] = [int(numbers["x"]), int(numbers["y"])]
        elif lua.startswith("hl.dsp.cursor.move"):
            self.cursor = {"x": int(numbers["x"]), "y": int(numbers["y"])}


class Clock:
    def __init__(self):
        self.now = 0.0

    def __call__(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class HyprlandTestCase(unittest.TestCase):
    def setUp(self):
        self.fake, self.clock = FakeHyprctl(), Clock()
        for target, value in (("_run", self.fake), ("_clock", self.clock), ("_sleep", self.clock.sleep)):
            patcher = patch.object(hy, target, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def win(self):
        return hy.parse_client(CLIENT)


class ParseTests(HyprlandTestCase):
    def test_a_client_becomes_a_window_info(self):
        self.assertEqual(self.win(), WindowInfo(ADDRESS, 7, 1280, 630, 1280, 900, False))

    def test_malformed_clients_are_refused(self):
        for broken in ({**CLIENT, "address": "0x12; rm"}, {**CLIENT, "at": [1]}, {**CLIENT, "pid": "7"},
                       {**CLIENT, "size": [1.5, 2]}, {**CLIENT, "hidden": "no"}, []):
            with self.subTest(broken=broken), self.assertRaisesRegex(CaptureError, "^HYPRLAND_PROTOCOL"):
                hy.parse_client(broken)

    def test_a_reply_that_is_not_json_is_a_protocol_error(self):
        with patch.object(hy, "_run", lambda argv, timeout: subprocess.CompletedProcess(argv, 0, "oops", "")):
            with self.assertRaisesRegex(CaptureError, "^HYPRLAND_PROTOCOL: clients reply is not JSON"):
                hy.find_window({7})

    def test_a_failing_hyprctl_is_a_call_failure(self):
        def fail(argv, timeout):
            raise subprocess.TimeoutExpired(argv, timeout)
        with patch.object(hy, "_run", fail), self.assertRaisesRegex(CaptureError, "^HYPRLAND_CALL_FAILED: -j"):
            hy.find_window({7})
        with patch.object(hy, "_run", lambda argv, t: subprocess.CompletedProcess(argv, 1, "", "no socket")):
            with self.assertRaisesRegex(CaptureError, "no socket"):
                hy.find_window({7})


class FindWindowTests(HyprlandTestCase):
    def test_matches_by_pid_and_skips_unmapped_clients(self):
        self.fake.clients.append({**CLIENT, "address": "0x1", "pid": 8})
        self.fake.clients.append({**CLIENT, "address": "0x2", "pid": 7, "mapped": False})
        self.assertEqual(hy.find_window({7}).uuid, ADDRESS)

    def test_two_windows_of_the_app_are_ambiguous(self):
        self.fake.clients.append({**CLIENT, "address": "0x1", "pid": 9})
        with self.assertRaisesRegex(CaptureError, "^WINDOW_AMBIGUOUS"):
            hy.find_window({7, 9})

    def test_no_window_within_the_timeout(self):
        with self.assertRaisesRegex(CaptureError, "^WINDOW_NOT_FOUND"):
            hy.find_window({99}, timeout_s=1)
        self.assertGreaterEqual(self.clock.now, 1)


class PlaceTests(HyprlandTestCase):
    def test_place_floats_sizes_centres_focuses_and_aims_the_cursor(self):
        info = hy.Windows().place(self.win(), 1600, 1000, 800, 860)
        self.assertEqual((info.x, info.y, info.width, info.height), (1120, 580, 1600, 1000))
        self.assertEqual(self.fake.cursor, {"x": 1920, "y": 1440})
        target = f'window = "address:{ADDRESS}"'
        self.assertEqual(self.fake.dispatches, [
            f'hl.dsp.window.float({{ action = "set", {target} }})',
            f"hl.dsp.window.resize({{ x = 1600, y = 1000, {target} }})",
            f"hl.dsp.window.move({{ x = 1120, y = 580, {target} }})",
            f"hl.dsp.focus({{ {target} }})",
            "hl.dsp.cursor.move({ x = 1920, y = 1440 })"])

    def test_the_monitor_under_the_cursor_is_used(self):
        self.fake.cursor = {"x": -100, "y": 50}
        info = hy.Windows().place(self.win(), 1280, 900, 640, 450)
        self.assertEqual((info.x, info.y), (-3840 + 1280, 630))

    def test_a_dispatch_that_is_not_ok_fails(self):
        self.fake.reply = "error: no window"
        with self.assertRaisesRegex(CaptureError, "^HYPRLAND_CALL_FAILED: dispatch: error: no window"):
            hy.Windows().place(self.win(), 1280, 900, 640, 450)

    def test_geometry_that_never_applies_fails_after_the_timeout(self):
        self.fake.apply = False
        self.fake.clients[0]["size"] = [800, 600]
        with self.assertRaisesRegex(CaptureError, "^HYPRLAND_GEOMETRY_NOT_APPLIED: wanted 1280x900"):
            hy.Windows().place(self.win(), 1280, 900, 640, 450)
        self.assertGreaterEqual(self.clock.now, hy.GEOMETRY_TIMEOUT_S)

    def test_arguments_must_be_ints_and_addresses_hex(self):
        with self.assertRaises(TypeError):
            hy.Windows().place(self.win(), 1280.0, 900, 640, 450)  # type: ignore[arg-type]
        bad = WindowInfo('0x1" }) hl.dsp.exit() --', 7, 0, 0, 1, 1, False)
        with self.assertRaisesRegex(CaptureError, "^HYPRLAND_PROTOCOL: window address"):
            hy.Windows().resize_unverified(bad, 640, 480)
        self.assertEqual(self.fake.dispatches, [])

    def test_resize_keeps_the_origin_and_is_verified(self):
        info = hy.Windows().resize_to(self.win(), 1120, 780)
        self.assertEqual((info.x, info.y, info.width, info.height), (1280, 630, 1120, 780))


class ArmTests(HyprlandTestCase):
    def test_an_active_window_under_the_cursor_is_raised(self):
        self.fake.cursor = {"x": 1300, "y": 700}
        hy.Windows().arm_under_cursor(self.win())
        self.assertEqual(self.fake.dispatches,
                         [f'hl.dsp.window.alter_zorder({{ mode = "top", window = "address:{ADDRESS}" }})'])

    def test_an_inactive_window_or_a_cursor_outside_fails_without_raising(self):
        for cursor, active in (({"x": 1300, "y": 700}, {"address": "0x1"}), ({"x": 10, "y": 10}, {"address": ADDRESS}),
                               ({"x": 1300, "y": 700}, {})):
            with self.subTest(cursor=cursor, active=active):
                self.fake.cursor, self.fake.active, self.clock.now = cursor, active, 0.0
                with self.assertRaisesRegex(CaptureError, "^POINTER_NOT_OVER_WINDOW"):
                    hy.Windows().arm_under_cursor(self.win())
                self.assertGreaterEqual(self.clock.now, hy.ARM_TIMEOUT_S)
        self.assertEqual(self.fake.dispatches, [])


class DeviceAndScrollTests(HyprlandTestCase):
    def test_the_bench_device_is_listed_by_name(self):
        self.assertTrue(hy.device_listed(None))
        self.fake.devices = {"keyboards": [], "mice": [{"name": "crosshook-bench-2"}]}
        self.assertTrue(hy.device_listed(None))
        self.fake.devices = {"keyboards": [{"name": "crosshook-bench-pad"}], "mice": [{"name": "mouse"}]}
        self.assertFalse(hy.device_listed(None))

    def test_natural_scrolling_inverts_the_wheel(self):
        self.assertEqual(hy.Windows.wheel_sign(), 1)
        self.fake.natural = True
        self.assertEqual(hy.Windows.wheel_sign(), -1)

    def test_require_needs_hyprctl_and_an_instance(self):
        with patch.object(hy.shutil, "which", return_value=None), \
                self.assertRaisesRegex(CaptureError, "^MISSING_TOOL: hyprctl"):
            hy.require()
        with patch.object(hy.shutil, "which", return_value="/usr/bin/hyprctl"), \
                patch.dict(hy.os.environ, {"HYPRLAND_INSTANCE_SIGNATURE": ""}), \
                self.assertRaisesRegex(CaptureError, "^UNSUPPORTED_COMPOSITOR"):
            hy.require()
        with patch.object(hy.shutil, "which", return_value="/usr/bin/hyprctl"), \
                patch.dict(hy.os.environ, {"HYPRLAND_INSTANCE_SIGNATURE": "abc"}):
            hy.require()


class CompositorSelectionTests(unittest.TestCase):
    def setUp(self):
        bench_compositor.reset()
        self.addCleanup(bench_compositor.reset)

    def pick(self, kwin_owned, hyprland):
        with patch.object(bench_compositor, "name_has_owner", return_value=kwin_owned), \
                patch.object(bench_compositor.shutil, "which", return_value="/usr/bin/gdbus"), \
                patch.object(bench_compositor.bench_hyprland, "available", return_value=hyprland):
            return bench_compositor.detect()

    def test_kwin_wins_over_hyprland_and_hyprland_is_the_fallback(self):
        self.assertIs(self.pick(True, True), bench_compositor.KWIN)
        self.assertIs(self.pick(False, True), bench_compositor.HYPRLAND)
        self.assertIs(self.pick(None, True), bench_compositor.HYPRLAND)
        with self.assertRaisesRegex(CaptureError, "^UNSUPPORTED_COMPOSITOR"):
            self.pick(False, False)

    def test_select_checks_once_and_planned_name_never_raises(self):
        with patch.object(bench_compositor, "detect", side_effect=CaptureError("UNSUPPORTED_COMPOSITOR: x")):
            self.assertEqual(bench_compositor.planned_name(), "kwin")
        calls = []
        fake = bench_compositor.Backend("fake", lambda: calls.append(1), None, None, None)
        with patch.object(bench_compositor, "detect", return_value=fake):
            self.assertIs(bench_compositor.select(), fake)
            self.assertIs(bench_compositor.select(), fake)
            self.assertEqual(bench_compositor.planned_name(), "fake")
        self.assertEqual(calls, [1])

    def test_kwin_lists_a_device_by_its_exact_event_node(self):
        class Dev:
            @staticmethod
            def event_node():
                return "event9"
        with patch.object(bench_compositor.bench_kwin, "input_device_sysnames", lambda: "(<['event3', 'event9']>,)"):
            self.assertTrue(bench_compositor.KWIN.device_listed(Dev()))
        with patch.object(bench_compositor.bench_kwin, "input_device_sysnames", lambda: "(<['event90']>,)"):
            self.assertFalse(bench_compositor.KWIN.device_listed(Dev()))


if __name__ == "__main__":
    unittest.main()
