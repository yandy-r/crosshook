#!/usr/bin/env bash
# Audit both locked dependency graphs with the shared deny.toml.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
workspace="$(mktemp -d)"
trap 'rm -rf -- "$workspace"' EXIT
status=0

echo "=== Host dependency policy ==="
cargo deny --manifest-path "$root/src/crosshook-native/Cargo.toml" --locked check || status=1

echo "=== GNOME SDK dependency policy ==="
python3 "$root/packaging/flatpak/native/workspace.py" "$workspace"
cargo deny --manifest-path "$workspace/src/crosshook-native/Cargo.toml" --locked check || status=1
exit "$status"
