#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/native-build-deps.sh
source "$ROOT_DIR/scripts/lib/native-build-deps.sh"

ASSUME_YES=0
WITH_FLATPAK=0
CHECK_ONLY=0
NO_RECOMMENDS=0
WITH_NODE=1
# all (both binaries), native (crosshook-ui only) or tauri (crosshook-native only).
SCOPE=all

usage() {
  cat <<'EOF'
Usage: ./scripts/install-native-build-deps.sh [--yes] [--flatpak] [--check]
                                              [--only-native | --only-tauri]
                                              [--no-recommends] [--skip-node]

Install and verify host dependencies for the host-built release binaries:
crosshook-native (Classic, Tauri) and crosshook-ui (the native UI on gpui).
Selects apt, dnf, pacman, or zypper from /etc/os-release (including ID_LIKE).
Package managers resolve transitive development dependencies such as Cairo,
GLib, Pango, ATK, and GDK alongside GTK3, libsoup3, WebKitGTK 4.1, and OpenSSL,
and the native UI's xkbcommon, Wayland, Vulkan, fontconfig, XCB and udev
libraries (the WebKit and Node dependencies stay until M7).

Options:
  --only-native   Only crosshook-ui's dependencies (the native UI)
  --only-tauri    Only crosshook-native's dependencies (Classic)
  --flatpak   Also install Flatpak, icon tools, and metadata validators
  --check     Check tools and pkg-config libraries without installing anything
  --no-recommends  Skip recommended/weak packages (apt, dnf, zypper), as CI does
  --skip-node      Neither install nor check Node.js and npm, for builds that
                   only run cargo (CI lint and test jobs)
  --yes, -y   Run package installation non-interactively (sudo may prompt)
  --help, -h  Show this help text

For the complete build/install workflow, run npm run flatpak:setup.
Immutable hosts should run builds inside a mutable development container.
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --yes|-y) ASSUME_YES=1; shift ;;
    --flatpak) WITH_FLATPAK=1; shift ;;
    --check) CHECK_ONLY=1; shift ;;
    --no-recommends) NO_RECOMMENDS=1; shift ;;
    --skip-node) WITH_NODE=0; shift ;;
    --only-native)
      [[ "$SCOPE" == all ]] || die "--only-native and --only-tauri are mutually exclusive"
      SCOPE=native
      shift
      ;;
    --only-tauri)
      [[ "$SCOPE" == all ]] || die "--only-native and --only-tauri are mutually exclusive"
      SCOPE=tauri
      shift
      ;;
    --help|-h) usage; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

if (( ! CHECK_ONLY )); then
  native_build_deps_install "$ASSUME_YES" "$WITH_FLATPAK" "$SCOPE" "$NO_RECOMMENDS" "$WITH_NODE"
fi
native_build_deps_check "$WITH_FLATPAK" "$SCOPE" "$WITH_NODE"
echo "Release-binary build dependencies are ready."
