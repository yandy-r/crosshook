#!/usr/bin/env python3
"""Maintain the ``<releases>`` list of the Flatpak metainfo file.

    appstream-releases.py add   --version X.Y.Z --date YYYY-MM-DD --notes FILE
                                [--type stable|development] [--metainfo PATH] [--url URL]
    appstream-releases.py check [--version X.Y.Z] [--expect-type stable|development]
                                [--metainfo PATH]

``add`` inserts or replaces the ``<release>`` entry for the version with a short
description built from the release notes that ``scripts/render-release-notes.sh``
prints: a sentence with the change counts and up to ``HIGHLIGHTS`` bullets. ``check``
fails unless the list is valid for ``appstreamcli validate``: every entry is typed, the
type matches the version (``development`` for ``-alpha.N``, ``-beta.N``, ``-rc.N``),
the list is in AppStream's latest-to-oldest order without a duplicate version, and,
with ``--version``, that entry exists with the expected type.

Order. AppStream compares versions like Debian does (spec section 4.1): the part after
the last ``-`` is a revision, so ``0.7.0-alpha.1`` is *newer* than ``0.7.0``; only ``~``
sorts before the final release. The validator's ``releases-not-in-order`` warning uses
that comparison, so a final release is inserted below its own pre-releases. Software
centres hide development entries from users on a stable version (spec section 2.2.4).
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

DEFAULT_METAINFO = Path(__file__).resolve().parent.parent / "packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml"
RELEASES_URL = "https://github.com/yandy-r/crosshook/releases/tag/v{version}"
# Keep equal to RELEASE_PRERELEASE_PATTERN in scripts/lib/release-version.sh and
# `ignore_tags` in .git-cliff.toml (scripts/tests/release-pipeline/run.sh fails on drift).
PRERELEASE = re.compile(r"-(alpha|beta|rc|spike)\.[0-9]+$")
HIGHLIGHTS = 5
MAX_BULLET = 160
# Release-note sections in the order they make good highlights; "Release" (version bumps)
# is skipped.
GROUP_PHRASES = {
    "Features": ("feature", "features"),
    "Bug Fixes": ("bug fix", "bug fixes"),
    "Security": ("security fix", "security fixes"),
    "Performance": ("performance improvement", "performance improvements"),
    "Documentation": ("documentation update", "documentation updates"),
    "Refactoring": ("refactor", "refactors"),
    "Tests": ("test change", "test changes"),
    "Build": ("build change", "build changes"),
    "CI": ("CI change", "CI changes"),
    "Reverts": ("revert", "reverts"),
}

HEADING = re.compile(r"^## \[(?P<tag>[^\]]+)\](?: - \d{4}-\d{2}-\d{2})?\s*$")
SECTION = re.compile(r"^### (.+?)\s*$")
BULLET = re.compile(r"^- (.*)$")
LINK = re.compile(r"\[([^\]]*)\]\(([^)]*)\)")
RELEASES_BLOCK = re.compile(r"([ \t]*)<releases>(.*?)\n\1</releases>", re.S)
ENTRY = re.compile(r"^[ \t]*<release\b[^>]*?(?:/>|>.*?</release>)", re.S | re.M)


# ---- Version comparison (AppStream's as_vercmp) --------------------------------


def _cmp_number(a: str, b: str) -> tuple[int, str, str]:
    """Compare the leading digits of a and b numerically; return the result and rests."""
    if a == "" and b == "":
        return 0, a, b
    a, b = a.lstrip("0"), b.lstrip("0")
    result, i = 0, 0
    while i < len(a) and i < len(b) and a[i].isdigit() and b[i].isdigit():
        if result == 0 and a[i] != b[i]:
            result = -1 if a[i] < b[i] else 1
        i += 1
    a, b = a[i:], b[i:]
    if a[:1].isdigit():
        if not b[:1].isdigit():
            result = 1
    elif b[:1].isdigit():
        result = -1
    return result, a, b


def _cmp_part(a: str, b: str) -> int:
    """Compare two version parts the way as_vercmp's cmp_part does (a port)."""
    len_a, len_b = len(a), len(b)
    ia = ib = 0
    while ia < len_a or ib < len_b:
        while True:
            ca = a[ia] if ia < len_a else ""
            cb = b[ib] if ib < len_b else ""
            if ca.isdigit() and cb.isdigit():
                break
            if ca == "" and cb == "":
                return 0
            if ca == cb:
                ia += 1
                ib += 1
                continue
            # A tilde sorts first: the string with it is older.
            if ca == "~" or cb == "~":
                return -1 if ca == "~" else 1
            # One side ended where the other has a number (after its zeros).
            if (ca == "" and cb == "0") or (cb == "" and ca == "0"):
                return _cmp_number(a[ia:], b[ib:])[0]
            # One side ended: the other one is newer.
            if ca == "" or cb == "":
                return -1 if ca == "" else 1
            # Digits sort after letters.
            if ca.isdigit() != cb.isdigit():
                return -1 if ca.isdigit() else 1
            return -1 if ca < cb else 1
        result, rest_a, rest_b = _cmp_number(a[ia:], b[ib:])
        ia, ib = len_a - len(rest_a), len_b - len(rest_b)
        if result != 0 or (ia >= len_a and ib >= len_b):
            return result
    return 0


def as_vercmp(a: str, b: str) -> int:
    """Return >0 when a is newer than b, 0 when equal, <0 when older (as_vercmp)."""
    if a == b:
        return 0

    def split(version: str) -> tuple[str, str, str]:
        epoch, _, rest = version.partition(":") if ":" in version else ("", "", version)
        core, _, revision = rest.rpartition("-") if "-" in rest else (rest, "", "0")
        return epoch, core, revision or "0"

    epoch_a, core_a, revision_a = split(a)
    epoch_b, core_b, revision_b = split(b)
    if epoch_a != epoch_b:
        result = _cmp_number(epoch_a, epoch_b)[0]
        if result != 0:
            return result
    result = _cmp_part(core_a, core_b)
    if result != 0:
        return result
    return _cmp_part(revision_a, revision_b)


def vercmp_reference(a: str, b: str) -> int | None:
    """as_vercmp through ``appstreamcli vercmp``, or None when it is not installed."""
    if shutil.which("appstreamcli") is None:
        return None
    output = subprocess.run(["appstreamcli", "vercmp", a, b], capture_output=True, text=True, check=False)
    match = re.search(r"<<|>>|==", output.stdout)
    return {"<<": -1, "==": 0, ">>": 1}[match.group(0)] if match else None


# ---- Release notes -----------------------------------------------------------------


def plain(message: str) -> str:
    """Reduce a changelog bullet to plain text for a release description."""
    # Commit and issue links that git-cliff wraps in parentheses: ([`abc`](url)), ([#12](url)).
    message = re.sub(r"\s*\(\[[^\]]*\]\([^)]*\)\)", "", message)
    message = LINK.sub(r"\1", message)
    message = message.replace("**", "").replace("`", "")
    return re.sub(r"\s+", " ", message).strip()


def parse_notes(text: str) -> tuple[str, list[tuple[str, list[str]]]]:
    """Return (tag, [(section, [message, ...]), ...]) from rendered release notes."""
    tag, sections, current = "", [], None
    for line in text.splitlines():
        heading = HEADING.match(line)
        if heading:
            tag = heading.group("tag")
            continue
        section = SECTION.match(line)
        if section:
            current = (section.group(1), [])
            sections.append(current)
            continue
        bullet = BULLET.match(line)
        if bullet and current is not None:
            current[1].append(plain(bullet.group(1)))
    if not tag:
        raise ValueError("release notes do not start with a '## [tag] - date' heading")
    return tag, [(name, messages) for name, messages in sections if messages]


def _count(one: str, many: str, n: int) -> str:
    return f"{n} {one if n == 1 else many}"


def by_interest(groups: list[tuple[str, list[str]]]) -> list[tuple[str, list[str]]]:
    """Features first, then Bug Fixes, then the other sections in note order."""
    def rank(group: tuple[str, list[str]]) -> int:
        for index, name in enumerate(("Features", "Bug Fixes")):
            if group[0] == name:
                return index
        return 2

    return sorted(groups, key=rank)


def summary_sentence(groups: list[tuple[str, list[str]]]) -> str:
    parts = []
    for name, messages in by_interest(groups):
        one, many = GROUP_PHRASES.get(name, (f"{name.lower()} change", f"{name.lower()} changes"))
        parts.append(_count(one, many, len(messages)))
    if not parts:
        return "Maintenance release."
    listed = parts[0] if len(parts) == 1 else ", ".join(parts[:-1]) + " and " + parts[-1]
    return f"This release includes {listed}."


def highlight_bullets(groups: list[tuple[str, list[str]]]) -> list[str]:
    bullets: list[str] = []
    for name, messages in by_interest(groups):
        if name == "Release":  # version-bump commits
            continue
        for message in messages:
            bullets.append(message if len(message) <= MAX_BULLET else message[: MAX_BULLET - 1].rstrip() + "…")
            if len(bullets) == HIGHLIGHTS:
                return bullets
    return bullets


def release_type(version: str) -> str:
    return "development" if PRERELEASE.search(version) else "stable"


def render_entry(version: str, date: str, rtype: str, groups: list[tuple[str, list[str]]], url: str) -> str:
    lines = [
        f'    <release version="{escape(version)}" date="{escape(date)}" type="{rtype}">',
        "      <description>",
        f"        <p>{escape(summary_sentence(groups))}</p>",
    ]
    bullets = highlight_bullets(groups)
    if bullets:
        lines.append("        <ul>")
        lines += [f"          <li>{escape(bullet)}</li>" for bullet in bullets]
        lines.append("        </ul>")
    lines += ["      </description>", f"      <url>{escape(url)}</url>", "    </release>"]
    return "\n".join(lines)


def entry_version(entry: str) -> str:
    match = re.search(r'\bversion="([^"]*)"', entry)
    if match is None:
        raise ValueError(f"release entry without version: {entry[:60]!r}")
    return match.group(1)


def upsert(text: str, entry: str) -> tuple[str, int]:
    """Insert or replace entry in the <releases> block of text; return (text, position)."""
    block = RELEASES_BLOCK.search(text)
    if block is None:
        raise ValueError("no <releases> block")
    version = entry_version(entry)
    entries = list(ENTRY.finditer(block.group(0)))
    base = block.start()
    position, span = len(entries), None
    for index, match in enumerate(entries):
        order = as_vercmp(version, entry_version(match.group(0)))
        if order == 0:
            position, span = index, (base + match.start(), base + match.end())
            break
        if order > 0:  # newer than this entry: it belongs above it
            position = index
            break
    if span is not None:
        return text[: span[0]] + entry + text[span[1] :], position
    if position < len(entries):  # before the first older entry
        offset = base + entries[position].start()
        return text[:offset] + entry + "\n" + text[offset:], position
    offset = block.end(2)  # the newline before "</releases>": the oldest entry so far
    return text[:offset] + "\n" + entry + text[offset:], position


def check(text: str, version: str | None, expect_type: str | None) -> list[str]:
    """Return the problems that make the <releases> list invalid for appstreamcli."""
    problems: list[str] = []
    releases = ET.fromstring(text).find("releases")
    if releases is None:
        return ["no <releases> block"]
    previous, types = None, {}
    for index, release in enumerate(releases.findall("release")):
        found = release.get("version", "")
        rtype = release.get("type", "stable")
        label = found or f"#{index + 1}"
        if not found:
            problems.append("a release entry has no version")
        if not release.get("date"):
            problems.append(f"{label}: no date")
        if rtype not in ("stable", "development"):
            problems.append(f"{label}: unknown type {rtype}")
        elif rtype != release_type(found):
            problems.append(f"{label}: type {rtype}, expected {release_type(found)}")
        if previous is not None:
            order = as_vercmp(previous, found)
            reference = vercmp_reference(previous, found)
            if reference is not None and reference != order:
                problems.append(f"{previous} vs {found}: appstreamcli vercmp disagrees with as_vercmp")
            if order < 0:
                problems.append(f"releases not in order: {previous} << {found}")
            elif order == 0:
                problems.append(f"duplicate release {found}")
        previous, types[found] = found, rtype
    if version is not None:
        if version not in types:
            problems.append(f"no release entry for {version}")
        elif expect_type is not None and types[version] != expect_type:
            problems.append(f"{version}: type {types[version]}, expected {expect_type}")
    return problems


# ---- Commands ----------------------------------------------------------------------


def load_notes(path: str) -> list[tuple[str, list[str]]]:
    text = sys.stdin.read() if path == "-" else Path(path).read_text(encoding="utf-8")
    _, groups = parse_notes(text)
    if not groups:
        raise ValueError("the release notes contain no bullets")
    return groups


def command_add(args: argparse.Namespace) -> int:
    path = Path(args.metainfo)
    if not re.fullmatch(r"\d+\.\d+\.\d+(-(alpha|beta|rc|spike)\.\d+)?", args.version):
        raise ValueError(f"not a release version (X.Y.Z or X.Y.Z-alpha.N): {args.version}")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", args.date):
        raise ValueError(f"--date must be YYYY-MM-DD: {args.date}")
    groups = load_notes(args.notes)
    rtype = args.type or release_type(args.version)
    if rtype != release_type(args.version):
        raise ValueError(f"{args.version} is a {release_type(args.version)} release, not {rtype}")
    entry = render_entry(args.version, args.date, rtype, groups, args.url or RELEASES_URL.format(version=args.version))
    text, position = upsert(path.read_text(encoding="utf-8"), entry)
    path.write_text(text, encoding="utf-8")
    print(f"{path.name}: {rtype} release {args.version} ({args.date}) at position {position + 1}")
    return 0


def command_check(args: argparse.Namespace) -> int:
    path = Path(args.metainfo)
    problems = check(path.read_text(encoding="utf-8"), args.version, args.expect_type)
    for problem in problems:
        print(f"{path.name}: {problem}", file=sys.stderr)
    if not problems:
        print(f"{path.name}: {len(ENTRY.findall(path.read_text(encoding='utf-8')))} release entries in order")
    return 1 if problems else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)

    add = commands.add_parser("add", help="insert or replace the entry of a version")
    add.add_argument("--version", required=True)
    add.add_argument("--date", required=True, help="release date, YYYY-MM-DD")
    add.add_argument("--notes", required=True, help="rendered release notes (file, or - for stdin)")
    add.add_argument("--type", choices=("stable", "development"), help="default: from the version")
    add.add_argument("--metainfo", default=str(DEFAULT_METAINFO))
    add.add_argument("--url", help="release notes URL (default: the GitHub release)")
    add.set_defaults(run=command_add)

    verify = commands.add_parser("check", help="check the release list")
    verify.add_argument("--version", help="also require an entry for this version")
    verify.add_argument("--expect-type", choices=("stable", "development"), help="its expected type")
    verify.add_argument("--metainfo", default=str(DEFAULT_METAINFO))
    verify.set_defaults(run=command_check)

    args = parser.parse_args(argv)
    try:
        return args.run(args)
    except (OSError, ValueError, ET.ParseError) as error:
        print(f"{parser.prog}: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
