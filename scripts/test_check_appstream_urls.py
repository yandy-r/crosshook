"""Unit tests for the AppStream URL check (scripts/check-appstream-urls.py)."""

import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import io
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import threading
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent

# The tool has a hyphenated name, so load it by path.
_spec = importlib.util.spec_from_file_location("check_appstream_urls", ROOT / "scripts/check-appstream-urls.py")
urls = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(urls)

METAINFO = """<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>dev.crosshook.CrossHook</id>
  <url type="homepage">{base}/home</url>
  <screenshots>
    <screenshot type="default"><image>{base}/shot.png</image></screenshot>
  </screenshots>
  <releases>
    <release version="9.9.9"><url>{base}/untagged-release</url></release>
  </releases>
</component>
"""


class UrlCheckTestCase(unittest.TestCase):
    """Serves scripted statuses per path; the last status of a path repeats, the default is 200."""

    def setUp(self):
        self.statuses = {}
        self.requests = []
        test = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                test.requests.append(self.path)
                script = test.statuses.get(self.path, [200])
                status = script.pop(0) if len(script) > 1 else script[0]
                if status == "drop":
                    return  # Close the connection without a response.
                body = b"" if status in ("empty", "truncated") else b"x"
                self.send_response(status if isinstance(status, int) else 200)
                self.send_header("Content-Length", "9" if status == "truncated" else str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.base = f"http://127.0.0.1:{self.server.server_port}"

        # Reach the local server directly on machines with an HTTP proxy.
        self.enterContext(mock.patch.dict(os.environ, no_proxy="127.0.0.1"))
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.metainfo = self.root / "test.metainfo.xml"
        self.metainfo.write_text(METAINFO.format(base=self.base))

    def check(self):
        self.output = io.StringIO()
        with mock.patch.object(urls.time, "sleep") as self.sleep, \
                contextlib.redirect_stdout(self.output), contextlib.redirect_stderr(self.output):
            return urls.main([str(self.metainfo)])


class CheckTest(UrlCheckTestCase):
    def test_checks_component_urls_and_screenshots_but_not_release_urls(self):
        self.assertEqual(self.check(), 0)
        self.assertEqual(sorted(self.requests), ["/home", "/shot.png"])

    def test_recovers_from_a_temporary_5xx(self):
        self.statuses["/shot.png"] = [503, 503, 200]
        self.assertEqual(self.check(), 0)
        self.assertEqual(self.requests.count("/shot.png"), 3)
        self.assertNotIn("warning", self.output.getvalue())

    def test_a_lasting_outage_warns_without_failing(self):
        for status in (503, 429, "drop", "truncated"):
            with self.subTest(status=status):
                self.requests.clear()
                self.statuses["/shot.png"] = [status]
                self.assertEqual(self.check(), 0)
                self.assertEqual(self.requests.count("/shot.png"), urls.ATTEMPTS)
                self.assertIn(f"warning: could not verify {self.base}/shot.png", self.output.getvalue())

    def test_a_missing_screenshot_fails_at_once(self):
        self.statuses["/shot.png"] = [404]
        self.assertEqual(self.check(), 1)
        self.assertEqual(self.requests.count("/shot.png"), 1)
        self.assertIn(f"error: {self.base}/shot.png: HTTP 404", self.output.getvalue())

    def test_a_missing_screenshot_behind_a_temporary_5xx_fails(self):
        self.statuses["/shot.png"] = [503, 404]
        self.assertEqual(self.check(), 1)

    def test_an_empty_screenshot_fails(self):
        self.statuses["/shot.png"] = ["empty"]
        self.assertEqual(self.check(), 1)
        self.assertIn(f"error: {self.base}/shot.png: empty response", self.output.getvalue())

    def test_an_unknown_host_fails(self):
        error = urls.urllib.error.URLError(socket.gaierror(socket.EAI_NONAME, "Name or service not known"))
        with mock.patch.object(urls.urllib.request, "urlopen", side_effect=error):
            self.assertEqual(self.check(), 1)

    def test_metainfo_without_a_screenshot_or_unreadable_fails(self):
        self.metainfo.write_text("<component/>")
        self.assertEqual(self.check(), 1)
        self.assertIn("no screenshot", self.output.getvalue())
        self.metainfo.write_text("not xml")
        self.assertEqual(self.check(), 1)


class BuildFlatpakTest(UrlCheckTestCase):
    """build-flatpak.sh --strict up to the binary build, which exits 23."""

    def build(self):
        repo = self.root / "repo"
        (repo / "scripts/lib").mkdir(parents=True)
        for name in ("build-flatpak.sh", "check-appstream-urls.py", "lib/build-paths.sh"):
            shutil.copy2(ROOT / "scripts" / name, repo / "scripts" / name)
        packaging = repo / "packaging/flatpak"
        packaging.mkdir(parents=True)
        for name in ("dev.crosshook.CrossHook.yml", "dev.crosshook.CrossHook.desktop",
                     "dev.crosshook.CrossHook.NativePreview.desktop", "crosshook-native-shim.sh"):
            (packaging / name).touch()
        shutil.copy2(self.metainfo, packaging / "dev.crosshook.CrossHook.metainfo.xml")
        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        stubs = {bin_dir / name: "exit 0" for name in ("flatpak", "flatpak-builder", "desktop-file-validate")}
        # The real validator reports a 5xx as a missing image, so it must stay offline.
        stubs[bin_dir / "appstreamcli"] = '[[ " $* " == *" --no-net "* ]]'
        stubs[repo / "scripts/build-release-binary.sh"] = "exit 23"
        for path, body in stubs.items():
            path.write_text(f"#!/usr/bin/env bash\n{body}\n")
            path.chmod(0o755)
        env = dict(os.environ, HOME=str(self.root), PATH=f"{bin_dir}:{os.environ['PATH']}",
                   DIST_DIR=str(self.root / "dist"), CARGO_TARGET_DIR=str(self.root / "target"))
        return subprocess.run([str(repo / "scripts/build-flatpak.sh"), "--rebuild", "--strict"],
                              env=env, text=True, capture_output=True)

    def test_strict_build_survives_a_temporary_5xx(self):
        self.statuses["/shot.png"] = [503, 200]
        result = self.build()
        self.assertEqual(result.returncode, 23, result.stderr)

    def test_strict_build_fails_on_a_missing_screenshot(self):
        self.statuses["/shot.png"] = [404]
        result = self.build()
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("/shot.png: HTTP 404", result.stderr)


if __name__ == "__main__":
    unittest.main()
