#!/usr/bin/env python3
"""Check that the web and screenshot URLs of an AppStream metainfo file exist.

    check-appstream-urls.py METAINFO

``appstreamcli validate`` reports every unsuccessful response as a missing file, so a short
outage of the screenshot host fails it. ``scripts/build-flatpak.sh`` therefore validates with
``--no-net`` and checks the same URLs here: the component's ``<url>`` entries and screenshot
images (not release URLs, whose tags do not exist before the release).

A temporary problem (HTTP 408, 429 or 5xx, a timeout or a dropped connection) is retried; if
it lasts, the URL is reported as a warning and does not fail the check. Anything else, such
as HTTP 404, an empty file or an unknown host, fails it.
"""

from __future__ import annotations

import argparse
import http.client
import os
import socket
import ssl
import sys
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

ATTEMPTS = 4
FIRST_DELAY = 2  # Seconds; doubles after each attempt.
TIMEOUT = 20


def is_temporary(error: Exception) -> bool:
    if isinstance(error, urllib.error.HTTPError):
        return error.code in (408, 429) or error.code >= 500
    cause = error.reason if isinstance(error, urllib.error.URLError) else error
    if isinstance(cause, socket.gaierror):
        return cause.errno == socket.EAI_AGAIN
    if isinstance(cause, ssl.SSLCertVerificationError):
        return False
    return isinstance(cause, (OSError, http.client.HTTPException)) and not isinstance(cause, http.client.InvalidURL)


def describe(error: Exception) -> str:
    return f"HTTP {error.code}" if isinstance(error, urllib.error.HTTPError) else str(error) or type(error).__name__


def fetch(url: str) -> None:
    request = urllib.request.Request(url, headers={"User-Agent": "appstream-url-check"})
    with urllib.request.urlopen(request, timeout=TIMEOUT) as response:
        if not response.read(1):
            if response.length:  # The connection dropped before the announced body.
                raise http.client.IncompleteRead(b"", response.length)
            raise ValueError("empty response")


def check(url: str) -> bool:
    """Return False when the URL is broken; warn and return True when its host stays unavailable."""
    for attempt in range(1, ATTEMPTS + 1):
        try:
            fetch(url)
        except (OSError, http.client.HTTPException, ValueError) as error:
            if not is_temporary(error):
                print(f"error: {url}: {describe(error)}", file=sys.stderr)
                return False
            problem = describe(error)
        else:
            print(f"ok: {url}")
            return True
        if attempt < ATTEMPTS:
            delay = FIRST_DELAY * 2 ** (attempt - 1)
            print(f"{url}: {problem}; retrying in {delay} s", file=sys.stderr)
            time.sleep(delay)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        print(f"::warning title=AppStream URL not verified::{url}: {problem}")
    print(f"warning: could not verify {url} after {ATTEMPTS} attempts: {problem}", file=sys.stderr)
    return True


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Check the web and screenshot URLs of a metainfo file.")
    parser.add_argument("metainfo", type=Path)
    path = parser.parse_args(argv).metainfo
    try:
        component = ET.parse(path).getroot()
    except (OSError, ET.ParseError) as error:
        print(f"error: {path}: {error}", file=sys.stderr)
        return 1
    images = [(node.text or "").strip() for node in component.iterfind("./screenshots/screenshot/image")]
    if not images:
        print(f"error: {path}: no screenshot image", file=sys.stderr)
        return 1
    links = [(node.text or "").strip() for node in component.iterfind("./url")]
    results = [check(url) for url in dict.fromkeys(links + images)]
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
