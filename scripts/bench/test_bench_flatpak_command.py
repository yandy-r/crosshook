"""Which command a Classic (--flatpak) bench run starts (M5-06)."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench  # noqa: E402
from bench_guard import GuardError  # noqa: E402

ENV = {"HOME": "/tmp/crosshook-bench-x/home", "FLATPAK_USER_DIR": "/isolated/flatpak"}


class FlatpakClassicCommandTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.location = Path(self.tmp.name)
        (self.location / "files/bin").mkdir(parents=True)

    def probe(self, stdout=None, **run):
        result = mock.Mock(stdout=f"{self.location}\n" if stdout is None else stdout)
        with mock.patch.object(bench.subprocess, "run", return_value=result, **run) as patched:
            return bench.flatpak_classic_command("master", ENV), patched

    def test_a_bundle_with_crosshook_classic_starts_it(self):
        (self.location / "files/bin/crosshook-classic").touch()
        command, patched = self.probe()
        self.assertEqual(command, ["--command=crosshook-classic"])
        self.assertIn("dev.crosshook.CrossHook//master", patched.call_args.args[0])
        self.assertIs(patched.call_args.kwargs["env"], ENV, "probes the installation the launch sees")

    def test_an_older_bundle_keeps_its_default_command(self):
        (self.location / "files/bin/crosshook-native").touch()
        self.assertEqual(self.probe()[0], [])

    def test_a_failed_probe_aborts_instead_of_guessing(self):
        for error in (FileNotFoundError("flatpak"), subprocess.CalledProcessError(1, "flatpak"),
                      subprocess.TimeoutExpired("flatpak", 30)):
            with self.subTest(error=type(error).__name__), self.assertRaises(GuardError):
                self.probe(side_effect=error)
        with self.assertRaises(GuardError):
            self.probe(stdout="\n")

    def test_launch_command_uses_the_command_resolved_for_the_run(self):
        args = SimpleNamespace(flatpak=True, branch="master", binary=None,
                               flatpak_command=["--command=crosshook-classic"])
        with mock.patch.object(bench.subprocess, "run") as run:
            command = bench.launch_command(args, dict(ENV))
        run.assert_not_called()
        self.assertEqual(command[-2:], ["--command=crosshook-classic", "dev.crosshook.CrossHook"])


if __name__ == "__main__":
    unittest.main()
