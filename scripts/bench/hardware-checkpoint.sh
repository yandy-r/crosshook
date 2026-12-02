#!/usr/bin/env bash
# Real-hardware perf checkpoint for a pre-release; see docs/internal/perf/hardware-checkpoint.md.
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
exec python3 "$here/hardware_checkpoint.py" "$@"
