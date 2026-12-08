#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/build-paths.sh
source "$ROOT_DIR/scripts/lib/build-paths.sh"
# shellcheck source=lib/runtime-helpers.sh
source "$ROOT_DIR/scripts/lib/runtime-helpers.sh"

NATIVE_DIR="$ROOT_DIR/src/crosshook-native"
TARGET_TRIPLE="${TARGET_TRIPLE:-x86_64-unknown-linux-gnu}"
INSTALL_DEPS=0
INSTALL_DEPS_YES=0
PRINT_PATHS=0
# native builds only crosshook-ui, tauri only crosshook-native, neither both.
ONLY=""
# "<name>:<staged path>" of every binary copied into DIST_DIR, for the summary.
BUILT=()

usage() {
  cat <<'EOF'
Usage: ./scripts/build-release-binary.sh [--install-deps] [--yes] [--print-paths]
                                         [--only-native | --only-tauri]

Build the host CrossHook release binaries.

  crosshook-native  Classic (Tauri). `tauri build --no-bundle` makes Tauri
                    embed the production frontend into DIST_DIR/crosshook-native
                    without producing a distribution bundle.
  crosshook-ui      The native UI on gpui, built with `cargo build --release`
                    as DIST_DIR/crosshook-ui. Native Preview uses a separate SDK build.

Options:
  --only-native   Build only crosshook-ui and check only its dependencies
  --only-tauri    Build only crosshook-native and check only its dependencies
  --install-deps  Install missing host build dependencies first
  --yes, -y       Forward non-interactive install mode to install-native-build-deps.sh
  --print-paths   Print resolved DIST_DIR and CARGO_TARGET_DIR and exit
  --help, -h      Show this help text

Environment:
  DIST_DIR              Output directory for the release binary (default: XDG data)
  CARGO_TARGET_DIR      Cargo artifact directory (default: XDG cache)
  CROSSHOOK_BUILD_EPHEMERAL=1  Use /tmp/crosshook-$UID for outputs
  CROSSHOOK_CONTAINER_BUILD=1  Internal override for container-only path mode
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --install-deps)
      INSTALL_DEPS=1
      shift
      ;;
    --yes|-y)
      INSTALL_DEPS_YES=1
      shift
      ;;
    --print-paths)
      PRINT_PATHS=1
      shift
      ;;
    --only-native|--only-tauri)
      [[ -z "$ONLY" || "$ONLY" == "${1#--only-}" ]] || die "--only-native and --only-tauri are mutually exclusive"
      ONLY="${1#--only-}"
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1"
      ;;
  esac
done

if (( PRINT_PATHS )); then
  CROSSHOOK_SKIP_MKDIR=1 crosshook_build_paths_init || exit 1
  export CARGO_TARGET_DIR
  echo "DIST_DIR=$DIST_DIR"
  echo "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
  exit 0
fi

crosshook_build_paths_init || exit 1
export CARGO_TARGET_DIR

BUILD_TAURI=1
BUILD_NATIVE_UI=1
# install-native-build-deps.sh scope that matches what this run builds.
deps_scope_args=()
case "$ONLY" in
  native) BUILD_TAURI=0; deps_scope_args=(--only-native) ;;
  tauri) BUILD_NATIVE_UI=0; deps_scope_args=(--only-tauri) ;;
esac

if (( INSTALL_DEPS )); then
  install_args=()
  (( INSTALL_DEPS_YES )) && install_args+=(--yes)
  "$ROOT_DIR/scripts/install-native-build-deps.sh" "${install_args[@]}" "${deps_scope_args[@]}"
fi

"$ROOT_DIR/scripts/install-native-build-deps.sh" --check "${deps_scope_args[@]}"

# Copies a built binary into DIST_DIR next to its target-triple marker.
stage_binary() {
  local built="$1" name="$2"
  [[ -x "$built" ]] || die "release binary not found at $built"
  mkdir -p "$DIST_DIR"
  cp -f "$built" "$DIST_DIR/$name"
  printf '%s\n' "$TARGET_TRIPLE" > "$DIST_DIR/$name.target-triple"
  BUILT+=("$name:$DIST_DIR/$name")
}

# Size in bytes of the stripped binary, measured on a copy so the staged file is
# never modified. The workspace release profile strips, so this is what ships.
stripped_size() {
  local copy
  if command -v strip >/dev/null 2>&1; then
    copy="$(mktemp)"
    if strip -o "$copy" "$1" 2>/dev/null; then
      stat -c '%s' "$copy"
      rm -f "$copy"
      return 0
    fi
    rm -f "$copy"
  fi
  stat -c '%s' "$1"
}

echo "Building CrossHook release binaries for $TARGET_TRIPLE..."
echo "  CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
echo "  DIST_DIR=$DIST_DIR"

if (( BUILD_TAURI )); then
  cd "$NATIVE_DIR"

  if [[ ! -x "$NATIVE_DIR/node_modules/.bin/tauri" ]]; then
    echo "Installing local npm dependencies..."
    npm ci
  fi

  # Classic shares the Flatpak with Native Preview, so optimize it for installed
  # size. Keep host Native on the workspace speed profile: applying z globally
  # regressed its warm-start headless gate. SDK Native selects z independently.
  # Invoke `tauri build --no-bundle` so Tauri's generate_context!() macro
  # embeds the production frontendDist into the binary. A plain
  # `cargo build --release` does not: the resulting binary falls back
  # to the devUrl at runtime (http://localhost:5173) and fails with
  # "Could not connect to localhost: Connection refused" inside the
  # Flatpak sandbox.
  if cargo tauri --help >/dev/null 2>&1; then
    CARGO_PROFILE_RELEASE_OPT_LEVEL=z cargo tauri build --target "$TARGET_TRIPLE" --no-bundle
  elif [[ -x "$NATIVE_DIR/node_modules/.bin/tauri" ]]; then
    CARGO_PROFILE_RELEASE_OPT_LEVEL=z "$NATIVE_DIR/node_modules/.bin/tauri" build --target "$TARGET_TRIPLE" --no-bundle
  elif command -v npx >/dev/null 2>&1; then
    CARGO_PROFILE_RELEASE_OPT_LEVEL=z npx tauri build --target "$TARGET_TRIPLE" --no-bundle
  else
    die "neither cargo-tauri nor a local tauri CLI is available"
  fi

  stage_binary "$CARGO_TARGET_DIR/$TARGET_TRIPLE/release/crosshook-native" crosshook-native
fi

if (( BUILD_NATIVE_UI )); then
  cd "$NATIVE_DIR"
  command -v cargo >/dev/null 2>&1 || die "cargo is required (https://rustup.rs)"

  cargo build --release -p crosshook-ui --target "$TARGET_TRIPLE" --locked
  stage_binary "$CARGO_TARGET_DIR/$TARGET_TRIPLE/release/crosshook-ui" crosshook-ui
fi

# The binaries resolve runtime helpers next to themselves (candidate 3 in
# crosshook_core::runtime_helpers), so stage them into DIST_DIR; without them
# a release host build cannot launch steam_applaunch games or trainers.
staged_helpers="$(stage_runtime_helpers "$DIST_DIR")" || die "failed to stage runtime helpers into $DIST_DIR"

if (( ${#BUILT[@]} == 1 )); then
  echo "Built release binary (stripped size):"
else
  echo "Built release binaries (stripped size):"
fi
for entry in "${BUILT[@]}"; do
  printf '  %s  %sB  %s\n' "${entry%%:*}" "$(numfmt --to=si --format='%.1f' "$(stripped_size "${entry#*:}")")" "${entry#*:}"
done
echo "Runtime helpers:"
while IFS= read -r staged_helper; do
  printf '  %s\n' "$staged_helper"
done <<< "$staged_helpers"
