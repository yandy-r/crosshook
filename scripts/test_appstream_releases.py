"""Unit tests for the AppStream release-list tool (scripts/appstream-releases.py)."""

import importlib.util
import sys
import tempfile
from pathlib import Path
import unittest

# The tool has a hyphenated name, so load it by path.
_spec = importlib.util.spec_from_file_location(
    "appstream_releases", Path(__file__).resolve().parent / "appstream-releases.py")
appstream = importlib.util.module_from_spec(_spec)
sys.modules["appstream_releases"] = appstream
_spec.loader.exec_module(appstream)

ROOT = Path(__file__).resolve().parent.parent

METAINFO = """<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>dev.crosshook.CrossHook</id>
  <metadata_license>CC0-1.0</metadata_license>
  <name>CrossHook</name>
  <summary>Launch Windows game trainers alongside Steam/Proton titles</summary>
  <releases>
    <release version="0.2.9" date="2026-04-09">
      <description>
        <p>Pre-Flatpak maintenance release. See the CHANGELOG for full details.</p>
      </description>
      <url>https://github.com/yandy-r/crosshook/releases/tag/v0.2.9</url>
    </release>
  </releases>
</component>
"""

NOTES = """## [v0.7.0-alpha.1] - 2027-04-14

### Bug Fixes

- **launch:** Fix a crash & a hang ([`bcceba8`](https://github.com/yandy-r/crosshook/commit/bcceba8))
- **prefix:** Recover interrupted dependency version changes ([#8](https://github.com/yandy-r/crosshook/issues/8))

### Features

- **ui:** Library shell ([#701](https://github.com/yandy-r/crosshook/issues/701))
- Add a console
- Third feature with a very long subject that keeps going and going that keeps going and going that keeps going and going that keeps going and going that keeps going and going that keeps going and going until it is far past the limit

### Build

- Pin Node.js
"""

# (a, b, expected sign of as_vercmp(a, b)); the signs come from `appstreamcli vercmp`
# (AppStream 1.1.2). Only `~` makes a version older than the final release.
VERSION_PAIRS = [
    ("0.7.0", "0.7.0-rc.1", -1),
    ("0.7.0-alpha.1", "0.7.0", 1),
    ("0.7.0-alpha.1", "0.7.0-beta.1", -1),
    ("0.7.0-alpha.2", "0.7.0-alpha.10", -1),
    ("0.7.0-rc.2", "0.7.0-rc.10", -1),
    ("0.7.0-rc.1", "0.7.1", -1),
    ("0.6.1", "0.7.0-alpha.1", -1),
    ("0.2.10-flatpak", "0.2.9", 1),
    ("0.10.0", "0.9.0", 1),
    ("1.0", "1.0.0", -1),
    ("1.0", "1.0~rc1", 1),
    ("1.0~", "1.0", -1),
    ("1.0", "1.0rc1", -1),
    ("1.0", "1.0-beta1", -1),
    ("v0.7.0", "0.7.0", 1),
    ("1:0.5", "2:0.1", -1),
    ("0.7.0", "0.7.0", 0),
    ("0.7.0-alpha.1", "0.7.0-alpha.1", 0),
]


def sign(value: int) -> int:
    return (value > 0) - (value < 0)


class VersionComparisonTest(unittest.TestCase):
    def test_matches_appstream_for_known_pairs(self):
        for a, b, expected in VERSION_PAIRS:
            with self.subTest(a=a, b=b):
                self.assertEqual(sign(appstream.as_vercmp(a, b)), expected)
                self.assertEqual(sign(appstream.as_vercmp(b, a)), -expected)

    def test_agrees_with_appstreamcli_vercmp(self):
        if appstream.vercmp_reference("1.0", "2.0") is None:
            self.skipTest("appstreamcli is not installed")
        for a, b, _ in VERSION_PAIRS:
            with self.subTest(a=a, b=b):
                self.assertEqual(appstream.vercmp_reference(a, b), sign(appstream.as_vercmp(a, b)))


class NotesTest(unittest.TestCase):
    def test_notes_are_parsed_into_plain_bullets(self):
        tag, groups = appstream.parse_notes(NOTES)
        self.assertEqual(tag, "v0.7.0-alpha.1")
        self.assertEqual([name for name, _ in groups], ["Bug Fixes", "Features", "Build"])
        fixes = dict(groups)["Bug Fixes"]
        self.assertEqual(
            fixes,
            ["launch: Fix a crash & a hang", "prefix: Recover interrupted dependency version changes"],
        )

    def test_notes_without_a_heading_are_rejected(self):
        with self.assertRaises(ValueError):
            appstream.parse_notes("### Features\n\n- Something\n")

    def test_highlights_take_features_first_and_cap_their_count(self):
        _, groups = appstream.parse_notes(NOTES)
        bullets = appstream.highlight_bullets(groups)
        self.assertEqual(len(bullets), appstream.HIGHLIGHTS)
        self.assertTrue(bullets[0].startswith("ui: Library shell"))
        self.assertEqual(bullets[1], "Add a console")
        self.assertLessEqual(len(bullets[2]), appstream.MAX_BULLET)
        self.assertTrue(bullets[2].endswith("…"))

    def test_summary_counts_come_in_reading_order(self):
        _, groups = appstream.parse_notes(NOTES)
        self.assertEqual(
            appstream.summary_sentence(groups),
            "This release includes 3 features, 2 bug fixes and 1 build change.",
        )

    def test_release_type_follows_the_version(self):
        self.assertEqual(appstream.release_type("0.7.0-alpha.1"), "development")
        self.assertEqual(appstream.release_type("0.7.0-rc.2"), "development")
        self.assertEqual(appstream.release_type("0.7.0"), "stable")

    def test_entry_is_escaped_and_linked(self):
        _, groups = appstream.parse_notes(NOTES)
        entry = appstream.render_entry("0.7.0-alpha.1", "2027-04-14", "development", groups, "https://x/y?t=1&v=2")
        self.assertIn('<release version="0.7.0-alpha.1" date="2027-04-14" type="development">', entry)
        self.assertIn("<li>launch: Fix a crash &amp; a hang</li>", entry)
        self.assertIn("<url>https://x/y?t=1&amp;v=2</url>", entry)
        self.assertNotIn("`", entry)

    def test_prerelease_pattern_matches_git_cliff_ignore_tags(self):
        ignore_tags = (ROOT / ".git-cliff.toml").read_text(encoding="utf-8").split('ignore_tags = "', 1)[1]
        self.assertEqual(ignore_tags.split('"', 1)[0].replace("\\\\", "\\"), appstream.PRERELEASE.pattern)


class UpsertTest(unittest.TestCase):
    def entry(self, version: str) -> str:
        return appstream.render_entry(version, "2027-01-01", appstream.release_type(version), [("Features", ["x"])], "u")

    def versions(self, text: str) -> list[str]:
        return [appstream.entry_version(m.group(0)) for m in appstream.ENTRY.finditer(text)]

    def test_newest_release_goes_on_top(self):
        text, position = appstream.upsert(METAINFO, self.entry("0.6.1"))
        self.assertEqual((position, self.versions(text)), (0, ["0.6.1", "0.2.9"]))
        self.assertEqual(text.count("<releases>"), 1)
        self.assertTrue(text.rstrip().endswith("</component>"))

    def test_oldest_release_goes_last(self):
        text, position = appstream.upsert(METAINFO, self.entry("0.1.0"))
        self.assertEqual((position, self.versions(text)), (1, ["0.2.9", "0.1.0"]))

    def test_final_release_lands_under_its_own_prereleases(self):
        text, _ = appstream.upsert(METAINFO, self.entry("0.7.0-alpha.1"))
        text, _ = appstream.upsert(text, self.entry("0.7.0-beta.1"))
        text, position = appstream.upsert(text, self.entry("0.7.0"))
        self.assertEqual(position, 2)
        self.assertEqual(self.versions(text), ["0.7.0-beta.1", "0.7.0-alpha.1", "0.7.0", "0.2.9"])

    def test_existing_entry_is_replaced_in_place(self):
        text, _ = appstream.upsert(METAINFO, self.entry("0.6.1"))
        replaced, position = appstream.upsert(text, self.entry("0.6.1").replace("x", "y"))
        self.assertEqual((position, self.versions(replaced)), (0, ["0.6.1", "0.2.9"]))
        self.assertIn("<li>y</li>", replaced)
        self.assertNotIn("<li>x</li>", replaced)


class CheckTest(unittest.TestCase):
    def metainfo(self, *versions: str) -> str:
        entries = "\n".join(
            f'    <release version="{v}" date="2027-01-01" type="{appstream.release_type(v)}">\n'
            f"      <description><p>Notes for {v}.</p></description>\n    </release>"
            for v in versions
        )
        return METAINFO[: METAINFO.index("  <releases>")] + "  <releases>\n" + entries + "\n  </releases>\n</component>\n"

    def test_valid_list_has_no_problems(self):
        text = self.metainfo("0.7.0-rc.1", "0.7.0-alpha.1", "0.7.0", "0.6.1")
        self.assertEqual(appstream.check(text, "0.7.0", "stable"), [])

    def test_out_of_order_and_duplicates_are_reported(self):
        text = self.metainfo("0.7.0", "0.7.0-alpha.1", "0.7.0-alpha.1")
        problems = appstream.check(text, None, None)
        self.assertIn("releases not in order: 0.7.0 << 0.7.0-alpha.1", problems)
        self.assertIn("duplicate release 0.7.0-alpha.1", problems)

    def test_type_must_follow_the_version(self):
        text = self.metainfo("0.7.0-alpha.1").replace('type="development"', 'type="stable"')
        self.assertIn("0.7.0-alpha.1: type stable, expected development", appstream.check(text, None, None))

    def test_missing_entry_and_wrong_expected_type(self):
        text = self.metainfo("0.7.0-alpha.1")
        self.assertIn("no release entry for 0.7.0", appstream.check(text, "0.7.0", "stable"))
        self.assertIn("0.7.0-alpha.1: type development, expected stable", appstream.check(text, "0.7.0-alpha.1", "stable"))

    def test_missing_date_and_unknown_type(self):
        text = self.metainfo("0.7.0").replace(' date="2027-01-01" type="stable"', ' type="snapshot"')
        self.assertIn("0.7.0: no date", appstream.check(text, None, None))
        self.assertIn("0.7.0: unknown type snapshot", appstream.check(text, None, None))


class CommandTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "metainfo.xml"
        self.path.write_text(METAINFO, encoding="utf-8")
        self.notes = Path(self.temp.name) / "notes.md"
        self.notes.write_text(NOTES, encoding="utf-8")

    def add(self, *extra: str) -> int:
        return appstream.main(
            ["add", "--metainfo", str(self.path), "--notes", str(self.notes), "--version", "0.7.0-alpha.1",
             "--date", "2027-04-14", *extra]
        )

    def test_add_then_check(self):
        self.assertEqual(self.add(), 0)
        self.assertEqual(
            appstream.main(["check", "--metainfo", str(self.path), "--version", "0.7.0-alpha.1",
                            "--expect-type", "development"]),
            0,
        )
        self.assertIn('type="development"', self.path.read_text(encoding="utf-8"))

    def test_add_refuses_a_type_that_contradicts_the_version(self):
        self.assertEqual(self.add("--type", "stable"), 1)
        self.assertEqual(self.path.read_text(encoding="utf-8"), METAINFO)

    def test_add_rejects_a_malformed_version_or_date(self):
        self.assertEqual(self.add("--date", "2027-04-14"), 0)  # baseline: the valid call
        self.path.write_text(METAINFO, encoding="utf-8")
        for args in (("0.7.0-test", "2027-04-14"), ("0.7.0", "14/04/2027")):
            with self.subTest(args=args):
                self.assertEqual(
                    appstream.main(["add", "--metainfo", str(self.path), "--notes", str(self.notes),
                                    "--version", args[0], "--date", args[1]]),
                    1,
                )
                self.assertEqual(self.path.read_text(encoding="utf-8"), METAINFO)

    def test_check_fails_without_the_entry(self):
        self.assertEqual(appstream.main(["check", "--metainfo", str(self.path), "--version", "0.7.0-alpha.1"]), 1)


if __name__ == "__main__":
    unittest.main()
