"""The virtual bench gamepad: what it advertises, what it may press and how it settles."""
from __future__ import annotations

import struct
import sys
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_gamepad as bg
import bench_input as bi
from bench_capture import CaptureError
from test_bench_input import FakeKernel


class GamepadDeviceTests(unittest.TestCase):
    def setUp(self):
        self.kernel = FakeKernel()
        for name in ("_open", "_ioctl", "_write", "_close"):
            patcher = unittest.mock.patch.object(bi, name, getattr(self.kernel, name.lstrip("_")))
            patcher.start()
            self.addCleanup(patcher.stop)

    def pad(self):
        pad = bg.GamepadDevice()
        pad.open()
        self.addCleanup(pad.close)
        return pad

    def test_it_advertises_a_standard_pad_with_a_left_stick(self):
        self.pad()
        args = lambda request: [a for _f, r, a in self.kernel.ioctls if r == request]  # noqa: E731
        self.assertEqual(args(bi.UI_SET_EVBIT), [bi.EV_KEY, bg.EV_ABS])
        self.assertEqual(args(bi.UI_SET_KEYBIT), list(bg.PAD_BUTTONS))
        self.assertIn(bg.BTN_SOUTH, args(bi.UI_SET_KEYBIT))  # what udev needs for ID_INPUT_JOYSTICK
        self.assertEqual(args(bg.UI_SET_ABSBIT), [bg.ABS_X, bg.ABS_Y])
        self.assertEqual([struct.unpack("HHiiiiii", a)[:5] for a in args(bg.UI_ABS_SETUP)],
                         [(bg.ABS_X, 0, 0, -32768, 32767), (bg.ABS_Y, 0, 0, -32768, 32767)])
        self.assertEqual(args(bi.UI_SET_RELBIT), [])  # no wheel
        (setup,) = args(bi.UI_DEV_SETUP)
        self.assertEqual(setup, struct.pack("HHHH80sI", 6, 0x1209, 0x0001, 1, b"crosshook-bench-pad", 0))
        self.assertEqual(self.kernel.requests()[-2:], [bi.UI_DEV_CREATE, bi.UI_GET_SYSNAME_80])

    def test_the_abs_setup_ioctl_matches_its_struct_size(self):
        self.assertEqual(struct.calcsize("HHiiiiii"), 28)
        self.assertEqual(bg.UI_ABS_SETUP, 0x40000000 | (28 << 16) | (ord("U") << 8) | 4)
        self.assertEqual(bg.UI_SET_ABSBIT, 0x40045567)

    def test_only_the_d_pad_left_and_right_can_be_pressed(self):
        pad = self.pad()
        stamp = pad.key_stamped(bg.BTN_DPAD_RIGHT)
        self.assertGreater(stamp, 0)
        self.assertEqual(self.kernel.events(), [(bi.EV_KEY, bg.BTN_DPAD_RIGHT, 1), (0, 0, 0),
                                                (bi.EV_KEY, bg.BTN_DPAD_RIGHT, 0), (0, 0, 0)])
        for code in (bg.BTN_SOUTH, bg.BTN_DPAD_UP, bi.KEY_ENTER):
            with self.subTest(code=code), self.assertRaises(ValueError):
                pad.key_stamped(code)
        with self.assertRaises(ValueError):
            pad.wheel(1)


class SettleTests(unittest.TestCase):
    class Pad:
        @staticmethod
        def event_node():
            return "event28"

    def test_returns_once_the_node_is_readable(self):
        answers = iter([False, False, True])
        sleeps = []
        bg.settle_gamepad(self.Pad(), clock=lambda: 0.0, sleep=sleeps.append, readable=lambda p: next(answers))
        self.assertEqual(sleeps, [bg.READABLE_POLL_S] * 2)

    def test_a_node_that_never_becomes_readable_is_denied(self):
        now = [0.0]

        def sleep(seconds):
            now[0] += seconds
        paths = []
        with self.assertRaisesRegex(CaptureError, "^INPUT_DEVICE_DENIED: event28 of the bench gamepad"):
            bg.settle_gamepad(self.Pad(), clock=lambda: now[0], sleep=sleep,
                              readable=lambda p: paths.append(p) or False)
        self.assertEqual(paths[0], "/dev/input/event28")
        self.assertGreaterEqual(now[0], bg.READABLE_TIMEOUT_S)



class SettingsTests(unittest.TestCase):
    def test_a_gamepad_launch_turns_controller_mode_on_and_others_start_clean(self):
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "crosshook-bench-x"
            (root / "config").mkdir(parents=True)
            env = {"XDG_CONFIG_HOME": str(root / "config"), "CROSSHOOK_BENCH_ROOT": str(root), "HOME": str(root / "home")}
            path = root / "config/crosshook/settings.toml"
            bg.prepare_settings("library_gamepad", env, False, True)
            self.assertEqual(path.read_text(), '[ui]\ncontroller_mode = "on"\n')
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            bg.prepare_settings("library_search", env, False, False)
            self.assertFalse(path.exists())


if __name__ == "__main__":
    unittest.main()
