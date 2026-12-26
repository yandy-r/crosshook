#!/usr/bin/env bash
# Build a CrossHook Flatpak bundle with the native UI, Classic and the CLI.
#
# Stages the pre-built binaries, runtime helper scripts, Flatpak icon inputs,
# desktop entries, and AppStream metadata into a temporary directory alongside a
# copy of the committed manifest, then runs flatpak-builder + flatpak
# build-bundle to produce an installable .flatpak file at
# $DIST_DIR/CrossHook_<arch>.flatpak.
#
# assets/icon-128.png, assets/icon-256.png, and assets/icon-512.png are
# Flatpak packaging inputs generated from SVG sources by scripts/generate-assets.sh.
#
# This is the bundle path.
# It uses the manifest's `simple` buildsystem to install the binaries.
# The native UI and the CLI compile separately in the GNOME SDK. A Flathub-ready manifest that
# builds from source with flatpak-cargo-generator is not in this repo yet.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/build-paths.sh
source "$ROOT_DIR/scripts/lib/build-paths.sh"

APP_ID="dev.crosshook.CrossHook"
MANIFEST_NAME="${APP_ID}.yml"
DESKTOP_NAME="${APP_ID}.desktop"
PREVIEW_DESKTOP_NAME="${APP_ID}.NativePreview.desktop"
METAINFO_NAME="${APP_ID}.metainfo.xml"
SHIM_NAME="crosshook-native-shim.sh"

FLATPAK_DIR="$ROOT_DIR/packaging/flatpak"
MANIFEST_SRC="$FLATPAK_DIR/$MANIFEST_NAME"
DESKTOP_SRC="$FLATPAK_DIR/$DESKTOP_NAME"
PREVIEW_DESKTOP_SRC="$FLATPAK_DIR/$PREVIEW_DESKTOP_NAME"
METAINFO_SRC="$FLATPAK_DIR/$METAINFO_NAME"
SHIM_SRC="$FLATPAK_DIR/$SHIM_NAME"

NATIVE_DIR="$ROOT_DIR/src/crosshook-native"
HELPERS_DIR="$NATIVE_DIR/runtime-helpers"
ASSETS_DIR="$ROOT_DIR/assets"
LICENSES_DIR="$ROOT_DIR/packaging/licenses"

TARGET_TRIPLE="${TARGET_TRIPLE:-x86_64-unknown-linux-gnu}"
RUNTIME_VERSION="${CROSSHOOK_FLATPAK_RUNTIME_VERSION:-50}"

REBUILD=0
SKIP_BUILD=0
INSTALL_DEPS=0
INSTALL_DEPS_YES=0
KEEP_STAGING=0
INSTALL_BUNDLE=0
VALIDATE_STRICT=0

usage() {
  cat <<'EOF'
Usage: ./scripts/build-flatpak.sh [options]

Build a Flatpak bundle for CrossHook.

By default the script reuses an existing release binary at
$DIST_DIR/crosshook-native when one is present (fast path, packaging
only). If the binary is missing it auto-runs
./scripts/build-release-binary.sh --only-tauri once. Pass --rebuild to always
refresh the Flatpak packaging input first (for the code-change → test
loop), or --skip-build to fail if the cached binary is missing (for
explicit "package what I already built" workflows).

Options:
  --rebuild         Always rebuild the Classic release binary before
                    packaging, even if a cached binary exists. Use this
                    after code changes that affect the Flatpak binary.
  --skip-build      Never auto-run build-release-binary.sh; require the
                    binary at $DIST_DIR/crosshook-native to already exist.
                    The SDK build for Native Preview still runs.
                    Mutually exclusive with --rebuild.
  --install-deps    Install native build libraries, Flatpak, icon tools,
                    metadata validators, and the GNOME runtime + SDK
                    before building.
  --yes, -y         Forward non-interactive install mode to the host package manager.
  --keep-staging    Do not delete the staging directory after the build.
  --install         After building, flatpak install --user the bundle.
  --native-preview  Compatibility flag. Every bundle includes Native Preview
                    built with the GNOME SDK, even with --skip-build.
  --strict          Fail the build if desktop-file-validate,
                    appstreamcli validate or the AppStream URL check
                    reports errors (default: warn and continue).
  --help, -h        Show this help text.

Environment:
  DIST_DIR                            Output directory for the bundle
                                      (default: XDG data via build-paths.sh)
  CARGO_TARGET_DIR                    Cargo artifact dir (default: XDG cache)
  CROSSHOOK_BUILD_EPHEMERAL=1         Use /tmp/crosshook-$UID/ for outputs
  CROSSHOOK_FLATPAK_RUNTIME_VERSION   Override the GNOME runtime version
                                      (default: 50, matches the manifest)
  CROSSHOOK_FLATPAK_VALIDATE_STRICT   If set to 1/true/yes/on, same as --strict
                                      for metadata validators
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

log() {
  echo "[build-flatpak] $*"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --rebuild) REBUILD=1; shift ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --install-deps) INSTALL_DEPS=1; shift ;;
    --yes|-y) INSTALL_DEPS_YES=1; shift ;;
    --keep-staging) KEEP_STAGING=1; shift ;;
    --install) INSTALL_BUNDLE=1; shift ;;
    --native-preview) shift ;;
    --strict) VALIDATE_STRICT=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

if (( REBUILD && SKIP_BUILD )); then
  die "--rebuild and --skip-build are mutually exclusive"
fi

case "${CROSSHOOK_FLATPAK_VALIDATE_STRICT:-}" in
  1|true|TRUE|yes|YES|on|ON) VALIDATE_STRICT=1 ;;
esac

crosshook_build_paths_init || exit 1
export CARGO_TARGET_DIR

arch_suffix_for_triple() {
  case "$1" in
    x86_64-*)        printf 'amd64\n' ;;
    aarch64-*|arm64-*) printf 'arm64\n' ;;
    armv7-*)         printf 'armv7\n' ;;
    *)               printf '%s\n' "${1%%-*}" ;;
  esac
}

flatpak_arch_for_triple() {
  case "$1" in
    x86_64-*)        printf 'x86_64\n' ;;
    aarch64-*|arm64-*) printf 'aarch64\n' ;;
    *)               printf '%s\n' "${1%%-*}" ;;
  esac
}

ARCH_SUFFIX="$(arch_suffix_for_triple "$TARGET_TRIPLE")"
FLATPAK_ARCH="$(flatpak_arch_for_triple "$TARGET_TRIPLE")"
BUNDLE_NAME="CrossHook_${ARCH_SUFFIX}.flatpak"
BUNDLE_PATH="$DIST_DIR/$BUNDLE_NAME"

# ---- Optional: install host tooling + runtime ------------------------------
if (( INSTALL_DEPS )); then
  log "installing native build dependencies, Flatpak tools, and GNOME ${RUNTIME_VERSION} runtime"
  install_args=(--flatpak --only-tauri)
  (( INSTALL_DEPS_YES )) && install_args+=(--yes)
  "$ROOT_DIR/scripts/install-native-build-deps.sh" "${install_args[@]}"

  if ! flatpak remote-list --user 2>/dev/null | grep -q '^flathub'; then
    flatpak remote-add --user --if-not-exists flathub \
      https://flathub.org/repo/flathub.flatpakrepo
  fi

  flatpak install --user --noninteractive --arch="$FLATPAK_ARCH" flathub \
    "org.gnome.Platform//${RUNTIME_VERSION}" \
    "org.gnome.Sdk//${RUNTIME_VERSION}" \
    "org.freedesktop.Sdk.Extension.rust-stable//25.08"
fi

# ---- Preflight -------------------------------------------------------------
command -v flatpak-builder >/dev/null 2>&1 \
  || die "flatpak-builder not installed (try --install-deps)"
command -v flatpak >/dev/null 2>&1 \
  || die "flatpak not installed (try --install-deps)"

[[ -f "$MANIFEST_SRC"  ]] || die "manifest not found: $MANIFEST_SRC"
[[ -f "$DESKTOP_SRC"   ]] || die "desktop entry not found: $DESKTOP_SRC"
[[ -f "$PREVIEW_DESKTOP_SRC" ]] || die "desktop entry not found: $PREVIEW_DESKTOP_SRC"
[[ -f "$METAINFO_SRC"  ]] || die "metainfo not found: $METAINFO_SRC"
[[ -f "$SHIM_SRC"      ]] || die "crosshook-native shim not found: $SHIM_SRC"

if command -v desktop-file-validate >/dev/null 2>&1; then
  if ! desktop-file-validate "$DESKTOP_SRC" "$PREVIEW_DESKTOP_SRC"; then
    if (( VALIDATE_STRICT )); then
      die "desktop-file-validate failed"
    fi
    log "warning: desktop-file-validate failed (ignored; use --strict or CROSSHOOK_FLATPAK_VALIDATE_STRICT=1 to fail)"
  fi
fi
if command -v appstreamcli >/dev/null 2>&1; then
  # Offline: with network access it reports a temporary 5xx as a missing screenshot.
  if ! appstreamcli validate --no-net "$METAINFO_SRC"; then
    if (( VALIDATE_STRICT )); then
      die "appstreamcli validate failed on $METAINFO_SRC"
    fi
    log "warning: appstreamcli validate failed on $METAINFO_SRC (ignored; use --strict or CROSSHOOK_FLATPAK_VALIDATE_STRICT=1 to fail)"
  fi
fi
# Retries temporary outages; a missing screenshot still fails.
if ! "$ROOT_DIR/scripts/check-appstream-urls.py" "$METAINFO_SRC"; then
  if (( VALIDATE_STRICT )); then
    die "AppStream URL check failed on $METAINFO_SRC"
  fi
  log "warning: AppStream URL check failed on $METAINFO_SRC (ignored; use --strict or CROSSHOOK_FLATPAK_VALIDATE_STRICT=1 to fail)"
fi

# ---- Ensure the release binary exists --------------------------------------
BINARY_PATH="$DIST_DIR/crosshook-native"
BINARY_TARGET_TRIPLE_PATH="$DIST_DIR/crosshook-native.target-triple"
CACHED_TARGET_TRIPLE=""
if [[ -f "$BINARY_TARGET_TRIPLE_PATH" ]]; then
  CACHED_TARGET_TRIPLE="$(<"$BINARY_TARGET_TRIPLE_PATH")"
fi

# Classic is built on the host. Native Preview uses the GNOME SDK below.
if (( REBUILD )); then
  log "--rebuild: refreshing Flatpak release binary input"
  "$ROOT_DIR/scripts/build-release-binary.sh" --only-tauri
elif [[ ! -x "$BINARY_PATH" || "$CACHED_TARGET_TRIPLE" != "$TARGET_TRIPLE" ]]; then
  if (( SKIP_BUILD )); then
    die "release binary for $TARGET_TRIPLE not found at $BINARY_PATH and --skip-build was set"
  fi
  log "release binary missing/stale (cached triple: ${CACHED_TARGET_TRIPLE:-none}); rebuilding for $TARGET_TRIPLE"
  "$ROOT_DIR/scripts/build-release-binary.sh" --only-tauri
else
  log "reusing cached release binary: $BINARY_PATH"
  log "(pass --rebuild to refresh the Flatpak release binary input)"
fi
[[ -x "$BINARY_PATH" ]] || die "release binary still missing at $BINARY_PATH"
[[ -f "$BINARY_TARGET_TRIPLE_PATH" ]] || die "missing target metadata at $BINARY_TARGET_TRIPLE_PATH"
[[ "$(<"$BINARY_TARGET_TRIPLE_PATH")" == "$TARGET_TRIPLE" ]] \
  || die "cached release binary target does not match $TARGET_TRIPLE"

# ---- Ensure Flatpak icon inputs exist ---------------------------------------
# These files are generated from SVG sources by scripts/generate-assets.sh and
# are staged directly into the Flatpak manifest's hicolor icon install paths.
for size in 128 256 512; do
  if [[ ! -f "$ASSETS_DIR/icon-${size}.png" ]]; then
    log "generating branding assets"
    "$ROOT_DIR/scripts/generate-assets.sh"
    break
  fi
done
for size in 128 256 512; do
  [[ -f "$ASSETS_DIR/icon-${size}.png" ]] \
    || die "expected $ASSETS_DIR/icon-${size}.png after generate-assets.sh"
done

# ---- Stage --------------------------------------------------------------
STAGE_DIR="$(mktemp -d -t crosshook-flatpak-stage.XXXXXX)"
cleanup() {
  if (( KEEP_STAGING )); then
    log "keeping staging dir: $STAGE_DIR"
  else
    rm -rf "$STAGE_DIR"
  fi
}
trap cleanup EXIT

log "staging -> $STAGE_DIR"
# Classic ships as /app/bin/crosshook-classic; /app/bin/crosshook-native is the shim (M5-06).
install -Dm755 "$BINARY_PATH"             "$STAGE_DIR/crosshook-classic"
install -Dm755 "$SHIM_SRC"                "$STAGE_DIR/$SHIM_NAME"
install -Dm755 "$HELPERS_DIR/steam-launch-helper.sh"        "$STAGE_DIR/runtime-helpers/steam-launch-helper.sh"
install -Dm755 "$HELPERS_DIR/steam-host-trainer-runner.sh"  "$STAGE_DIR/runtime-helpers/steam-host-trainer-runner.sh"
install -Dm755 "$HELPERS_DIR/steam-helper-common.sh"        "$STAGE_DIR/runtime-helpers/steam-helper-common.sh"
install -Dm644 "$ASSETS_DIR/icon-128.png" "$STAGE_DIR/icon-128.png"
install -Dm644 "$ASSETS_DIR/icon-256.png" "$STAGE_DIR/icon-256.png"
install -Dm644 "$ASSETS_DIR/icon-512.png" "$STAGE_DIR/icon-512.png"
install -Dm644 "$DESKTOP_SRC"             "$STAGE_DIR/$DESKTOP_NAME"
install -Dm644 "$PREVIEW_DESKTOP_SRC"     "$STAGE_DIR/$PREVIEW_DESKTOP_NAME"
install -Dm644 "$METAINFO_SRC"            "$STAGE_DIR/$METAINFO_NAME"
install -Dm644 "$MANIFEST_SRC"            "$STAGE_DIR/$MANIFEST_NAME"
DIST_DIR="$STAGE_DIR" TARGET_TRIPLE="$TARGET_TRIPLE" "$ROOT_DIR/scripts/build-native-preview-binary.sh"
# Third-party asset licences (Lucide, Kenney Input Prompts); see packaging/licenses/.
for licence in "$LICENSES_DIR"/*.txt; do
  install -Dm644 "$licence" "$STAGE_DIR/licenses/$(basename "$licence")"
done

# ---- Build ------------------------------------------------------------
BUILD_DIR="$STAGE_DIR/.flatpak-build"
REPO_DIR="$STAGE_DIR/.flatpak-repo"
STATE_DIR="$STAGE_DIR/.flatpak-state"
mkdir -p "$(dirname "$BUNDLE_PATH")"

log "flatpak-builder -> $BUILD_DIR"
(
  cd "$STAGE_DIR"
  flatpak-builder \
    --force-clean \
    --user \
    --arch="$FLATPAK_ARCH" \
    --state-dir="$STATE_DIR" \
    --repo="$REPO_DIR" \
    "$BUILD_DIR" \
    "$MANIFEST_NAME"
)

# The bundle must ship a CLI that starts (`flatpak run --command=crosshook`).
# `--run` mounts the SDK, not the Platform; the Platform's glibc is checked
# when the binary is staged.
log "checking the bundled CLI: crosshook --version"
(
  cd "$STAGE_DIR"
  flatpak-builder --run --state-dir="$STATE_DIR" "$BUILD_DIR" "$MANIFEST_NAME" \
    crosshook --version
) || die "the bundled crosshook CLI did not run"

# Runs a POSIX sh snippet inside the finished build (SDK mounted, like the CLI check above).
run_in_build() {
  (
    cd "$STAGE_DIR"
    flatpak-builder --run --state-dir="$STATE_DIR" "$BUILD_DIR" "$MANIFEST_NAME" sh -c "$1"
  )
}

# The default command, Classic and the crosshook-native shim (M5-06) must all be installed, and
# the shim must be the script, not a binary under the old name.
log "checking the bundled UI binaries and the crosshook-native shim"
for bin in crosshook-ui crosshook-classic crosshook-native; do
  run_in_build "test -x /app/bin/$bin" || die "the bundle lacks an executable /app/bin/$bin"
done
run_in_build 'head -n 1 /app/bin/crosshook-native | grep -qx "#!/bin/sh"' \
  || die "/app/bin/crosshook-native is not the crosshook-native shim"

log "flatpak build-bundle -> $BUNDLE_PATH"
flatpak build-bundle \
  --arch="$FLATPAK_ARCH" \
  "$REPO_DIR" \
  "$BUNDLE_PATH" \
  "$APP_ID"

[[ -f "$BUNDLE_PATH" ]] || die "bundle was not produced at $BUNDLE_PATH"

bundle_size="$(du -h "$BUNDLE_PATH" | cut -f1)"
log "bundle ready: $BUNDLE_PATH ($bundle_size)"
log "install with: flatpak install --user --reinstall $BUNDLE_PATH"
log "run with:     flatpak run $APP_ID"
log "Classic:      flatpak run --command=crosshook-classic $APP_ID"
log "CLI:          flatpak run --command=crosshook $APP_ID --help"

if (( INSTALL_BUNDLE )); then
  log "installing bundle locally"
  flatpak install --user --noninteractive --reinstall "$BUNDLE_PATH"
fi
