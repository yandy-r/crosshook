#!/usr/bin/env bash
# Use a fresh bus so the native preview cannot hand off to the desktop app.
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
exec dbus-run-session -- python3 "$here/bench_headless.py" "$@"
