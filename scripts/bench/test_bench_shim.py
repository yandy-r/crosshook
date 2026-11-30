"""Presentation shim build regression checks; stdlib only."""
from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_shim
from bench_capture import CaptureError


def done(argv, code=0, stdout="", stderr=""):
    return subprocess.CompletedProcess(argv, code, stdout, stderr)


class Runner:
    """Fake subprocess.run: records argv, fakes pkg-config, and writes the .so on cc/flatpak run."""

    def __init__(self, out: Path, fail=None):
        self.out, self.fail, self.calls = out, fail, []

    def __call__(self, argv, **kwargs):
        self.calls.append((list(argv), kwargs))
        if self.fail:
            result = self.fail(argv)
            if result is not None:
                return result
        if argv[0] == "pkg-config":
            return done(argv, stdout="-I/usr/include/x -lwayland-client\n")
        if argv[0] in ("cc", "flatpak") and argv[1] != "info":
            (self.out / "libwlpresent.so").write_bytes(b"\x7fELF")
        return done(argv)


class BuildTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.out = Path(self.temp.name)

    def build(self, target, runner, which=lambda tool: f"/usr/bin/{tool}"):
        with patch.object(bench_shim.subprocess, "run", runner), patch.object(bench_shim.shutil, "which", which):
            return bench_shim.build(self.out, target)

    def test_native_argv(self):
        runner = Runner(self.out)
        result = self.build("native", runner)
        argv = [call[0] for call in runner.calls]
        self.assertEqual(argv[0], ["pkg-config", "--atleast-version=1.24", "wayland-client"])
        self.assertEqual(argv[1][:2], ["wayland-scanner", "client-header"])
        self.assertEqual(argv[2][:2], ["wayland-scanner", "private-code"])
        self.assertEqual(argv[3], ["pkg-config", "--cflags", "--libs", "wayland-client"])
        cc = argv[4]
        self.assertEqual(cc[0], "cc")
        for flag in ("-shared", "-fPIC", "-pthread", f"-I{self.out}", "-I/usr/include/x", "-lwayland-client",
                     *bench_shim.CFLAGS):
            self.assertIn(flag, cc)
        self.assertNotIn("-Werror", cc)  # a new compiler warning must not break a measurement
        for source in bench_shim.SOURCES:
            self.assertIn(str(source), cc)
        self.assertEqual([path.name for path in bench_shim.SOURCES], ["wlpresent.c", "wlfocus.c", "wldlsym.c"])
        self.assertEqual(cc[-1], "-ldl")
        self.assertTrue(all(call[1]["timeout"] == 120 for call in runner.calls))
        self.assertEqual((result.built_in, result.path), ("host", self.out / "libwlpresent.so"))

    def test_flatpak_argv(self):
        runner = Runner(self.out)
        result = self.build("flatpak", runner)
        argv = [call[0] for call in runner.calls]
        self.assertEqual(argv[0], ["flatpak", "info", bench_shim.SDK])
        self.assertEqual(len(argv), 2)
        run = argv[1]
        self.assertEqual(run[:3], ["flatpak", "run", "--command=sh"])
        self.assertIn(f"--filesystem={self.out}", run)
        self.assertIn(f"--filesystem={bench_shim.SOURCE_DIR}:ro", run)
        self.assertEqual(run[run.index("-c") + 1], bench_shim.SCRIPT)
        self.assertEqual(run[run.index("sh", run.index("-c")):],
                         ["sh", str(bench_shim.PROTOCOL_XML), *map(str, bench_shim.SOURCES), str(self.out),
                          *bench_shim.CFLAGS])
        self.assertNotIn("-Werror", run)
        self.assertNotIn(str(self.out), bench_shim.SCRIPT)
        self.assertEqual(result.built_in, "org.gnome.Sdk//50")

    def test_unsupported_out_dir_refused_before_any_command(self):
        for name in ("a:b", "a,b"):
            with self.subTest(name=name):
                runner = Runner(self.out)
                with patch.object(bench_shim.subprocess, "run", runner):
                    with self.assertRaisesRegex(CaptureError, "^SHIM_BUILD_FAILED: unsupported path$"):
                        bench_shim.build(self.out / name, "flatpak")
                self.assertEqual(runner.calls, [])

    def _check(self, runner):
        with patch.object(bench_shim.subprocess, "run", runner), \
                patch.object(bench_shim.shutil, "which", lambda tool: f"/usr/bin/{tool}"), \
                patch("sys.stderr") as stderr:
            code = bench_shim.check()
        return code, "".join(call.args[0] for call in stderr.write.call_args_list)

    def test_check_builds_the_shim_strictly_and_runs_both_selftests(self):
        runner = Runner(self.out)
        with patch.dict(os.environ, {"CROSSHOOK_BENCH": "1", "CROSSHOOK_BENCH_PRESENT_DIR": "/x"}):
            self.assertEqual(self._check(runner)[0], 0)
        argv = [call[0] for call in runner.calls]
        shim = next(call for call in argv if call[0] == "cc" and "-o" in call
                    and Path(call[call.index("-o") + 1]).name == "libwlpresent.so")
        for flag in ("-Werror", *bench_shim.CFLAGS, *map(str, bench_shim.SOURCES), "-lwayland-client", "-ldl"):
            self.assertIn(flag, shim)
        self.assertNotIn("-fsyntax-only", shim)
        so = shim[shim.index("-o") + 1]
        self.assertEqual(Path(so).name, "libwlpresent.so")
        # The focus self-test is compiled against libwayland, then run.
        focus = argv.index(next(call for call in argv if str(bench_shim.SELFTEST) in call))
        for flag in ("-Werror", "-o", "-I/usr/include/x", "-lwayland-client", *bench_shim.CFLAGS):
            self.assertIn(flag, argv[focus])
        self.assertEqual(argv[focus + 1], [argv[focus][argv[focus].index("-o") + 1]])
        self.assertEqual(Path(argv[focus + 1][0]).name, "wlfocus_selftest")
        # Three probe libraries ('a' then 'b' linked in that order, 'c' only dlopened), then the dlsym self-test.
        probes = [call for call in argv if str(bench_shim.DLSYM_PROBE) in call]
        self.assertEqual([Path(call[call.index("-o") + 1]).name for call in probes],
                         ["libwldlsym_probe_a.so", "libwldlsym_probe_b.so", "libwldlsym_probe_c.so"])
        self.assertIn("-DPROBE_DEFINES_DESTROY", probes[2])
        self.assertNotIn("-lwldlsym_probe_c", next(call for call in argv if str(bench_shim.DLSYM_SELFTEST) in call))
        self.assertIn("-DPROBE_FIRST", probes[0])
        self.assertNotIn("-DPROBE_FIRST", probes[1])
        link = next(call for call in argv if str(bench_shim.DLSYM_SELFTEST) in call)
        self.assertLess(link.index("-lwldlsym_probe_a"), link.index("-lwldlsym_probe_b"))
        self.assertLess(link.index("-Wl,--no-as-needed"), link.index("-lwldlsym_probe_a"))
        run, kwargs = runner.calls[-1]
        self.assertEqual(run, [link[link.index("-o") + 1]])
        self.assertEqual(kwargs["env"]["LD_PRELOAD"], so)  # the shim under test, not the host's
        self.assertFalse([key for key in kwargs["env"] if key.startswith("CROSSHOOK_BENCH")])
        for path in (bench_shim.SELFTEST, bench_shim.DLSYM_SELFTEST, bench_shim.DLSYM_PROBE):
            self.assertNotIn(path, bench_shim.SOURCES)

    def test_check_fails_when_the_selftest_fails(self):
        def selftest_fails(argv):
            if argv[0].endswith("wlfocus_selftest"):
                return done(argv, 1, stderr="wlfocus_selftest: 2 check(s) failed\n")
        code, written = self._check(Runner(self.out, fail=selftest_fails))
        self.assertEqual(code, 1)
        self.assertIn("wlfocus_selftest: 2 check(s) failed", written)

    def test_check_fails_when_the_dlsym_selftest_fails(self):
        def selftest_fails(argv):
            if argv[0].endswith("wldlsym_selftest"):
                return done(argv, 1, stderr="wldlsym_selftest: line 39: x\nwldlsym_selftest: 1 check(s) failed\n")
        code, written = self._check(Runner(self.out, fail=selftest_fails))
        self.assertEqual(code, 1)
        self.assertIn("SHIM_SELFTEST_FAILED: wldlsym_selftest: line 39: x | wldlsym_selftest: 1 check(s) failed",
                      written)

    def test_missing_tool(self):
        with self.assertRaisesRegex(CaptureError, "^MISSING_TOOL: cc$"):
            self.build("native", Runner(self.out), which=lambda tool: None if tool == "cc" else "/x")

    def test_old_libwayland_is_refused_before_compiling(self):
        def old(argv):
            return done(argv, 1) if "--atleast-version=1.24" in argv else None
        runner = Runner(self.out, fail=old)
        with self.assertRaisesRegex(CaptureError, r"^MISSING_TOOL: libwayland-client >= 1\.24$"):
            self.build("native", runner)
        self.assertEqual([call[0][0] for call in runner.calls], ["pkg-config"])
        runner = Runner(self.out, fail=old)
        with patch.object(bench_shim.subprocess, "run", runner), \
                patch.object(bench_shim.shutil, "which", lambda tool: f"/usr/bin/{tool}"), \
                patch("sys.stderr") as stderr:
            self.assertEqual(bench_shim.check(), 1)
        written = "".join(call.args[0] for call in stderr.write.call_args_list)
        self.assertIn("MISSING_TOOL: libwayland-client >= 1.24", written)

    def test_flatpak_script_checks_libwayland_and_reports_it(self):
        self.assertIn("pkg-config --atleast-version=1.24 wayland-client", bench_shim.SCRIPT)
        runner = Runner(self.out, fail=lambda argv: done(
            argv, 1, stderr="noise\nMISSING_TOOL: libwayland-client >= 1.24\n") if argv[1] == "run" else None)
        with self.assertRaisesRegex(CaptureError, r"^MISSING_TOOL: libwayland-client >= 1\.24$"):
            self.build("flatpak", runner)

    def test_missing_sdk(self):
        runner = Runner(self.out, fail=lambda argv: done(argv, 1, stderr="not installed") if argv[1] == "info" else None)
        with self.assertRaisesRegex(CaptureError, r"^MISSING_TOOL: org\.gnome\.Sdk//50$"):
            self.build("flatpak", runner)
        self.assertEqual(len(runner.calls), 1)

    def test_compile_failure_uses_last_stderr_line(self):
        def fail(argv):
            return done(argv, 1, stderr="first\nerror: bad thing\n\n") if argv[0] == "cc" else None
        with self.assertRaisesRegex(CaptureError, "^SHIM_BUILD_FAILED: error: bad thing$"):
            self.build("native", Runner(self.out, fail=fail))

    def test_timeout(self):
        def fail(argv):
            if argv[0] == "cc":
                raise subprocess.TimeoutExpired(argv, 120)
        with self.assertRaisesRegex(CaptureError, "^SHIM_BUILD_FAILED: timeout$"):
            self.build("native", Runner(self.out, fail=fail))


def _native_toolchain() -> bool:
    if not (shutil.which("cc") and shutil.which("wayland-scanner") and shutil.which("pkg-config")):
        return False
    try:
        return subprocess.run(["pkg-config", "--atleast-version=1.24", "wayland-client"],
                              capture_output=True, timeout=5).returncode == 0
    except (subprocess.SubprocessError, OSError):
        return False


@unittest.skipUnless(os.environ.get("CROSSHOOK_BENCH_HW_TESTS") == "1",
                     "set CROSSHOOK_BENCH_HW_TESTS=1 (the bench-shim CI job covers the real build)")
class RealBuildTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not _native_toolchain():
            raise unittest.SkipTest("native toolchain with libwayland-client >= 1.24 unavailable")

    def test_native_build(self):
        # build() has no -Werror, so warnings from a newer compiler never fail this test.
        with tempfile.TemporaryDirectory() as tmp:
            result = bench_shim.build(Path(tmp), "native")
            self.assertTrue(result.path.is_file())
            self.assertRegex(result.so_sha256, r"^[0-9a-f]{64}$")
            self.assertRegex(result.source_sha256, r"^[0-9a-f]{64}$")
            self.assertEqual(result.built_in, "host")


class SourceDigestTests(unittest.TestCase):
    def test_digest_covers_every_source_and_header(self):
        baseline = bench_shim.source_sha256()
        self.assertRegex(baseline, r"^[0-9a-f]{64}$")
        with tempfile.TemporaryDirectory() as tmp:
            for path in (*bench_shim.SOURCES, *bench_shim.HEADERS):
                (Path(tmp) / path.name).write_bytes(path.read_bytes())
            sources = tuple(Path(tmp) / path.name for path in bench_shim.SOURCES)
            headers = tuple(Path(tmp) / path.name for path in bench_shim.HEADERS)
            self.assertEqual([path.name for path in headers], ["wlpresent.h", "wlfocus_slots.h", "wlfocus_dispatch.h"])
            with patch.object(bench_shim, "SOURCES", sources), patch.object(bench_shim, "HEADERS", headers):
                self.assertEqual(bench_shim.source_sha256(), baseline)
                for path in (*sources, *headers):
                    with self.subTest(path=path.name):
                        original = path.read_bytes()
                        path.write_bytes(original + b"\n/* edit */\n")
                        self.assertNotEqual(bench_shim.source_sha256(), baseline)
                        path.write_bytes(original)


class ShippingGuardTests(unittest.TestCase):
    def test_nothing_that_ships_references_the_shim(self):
        root = Path(__file__).resolve().parents[2]
        shipped = [path for path in (root / "packaging").rglob("*") if path.is_file()]
        shipped += (root / "scripts").glob("build-*.sh")
        shipped.append(root / "scripts" / "prepare-release.sh")
        self.assertTrue(any(path.parent.name == "scripts" for path in shipped))
        for path in shipped:
            if not path.is_file():
                continue
            text = path.read_text(errors="replace")
            for needle in ("wlpresent", "scripts/bench/presentation"):
                with self.subTest(path=str(path.relative_to(root)), needle=needle):
                    self.assertNotIn(needle, text)


if __name__ == "__main__":
    unittest.main()
