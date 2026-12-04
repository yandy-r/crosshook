"""Which command a Classic (--flatpak) bench run starts (M5-06)."""

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench  # noqa: E402


class FlatpakClassicCommandTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.location = Path(self.tmp.name)
        (self.location / "files/bin").mkdir(parents=True)

    def probe(self, **run):
        result = mock.Mock(stdout=f"{self.location}\n")
        with mock.patch.object(bench.subprocess, "run", return_value=result, **run) as patched:
            return bench.flatpak_classic_command("master"), patched

    def test_a_bundle_with_crosshook_classic_starts_it(self):
        (self.location / "files/bin/crosshook-classic").touch()
        command, patched = self.probe()
        self.assertEqual(command, ["--command=crosshook-classic"])
        self.assertIn("dev.crosshook.CrossHook//master", patched.call_args.args[0])

    def test_an_older_bundle_keeps_its_default_command(self):
        (self.location / "files/bin/crosshook-native").touch()
        self.assertEqual(self.probe()[0], [])

    def test_a_failed_probe_adds_nothing(self):
        for error in (FileNotFoundError("flatpak"), subprocess.CalledProcessError(1, "flatpak"),
                      subprocess.TimeoutExpired("flatpak", 30)):
            with self.subTest(error=type(error).__name__):
                self.assertEqual(self.probe(side_effect=error)[0], [])


if __name__ == "__main__":
    unittest.main()
