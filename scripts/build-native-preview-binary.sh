#!/usr/bin/env bash
# Build the opt-in Native Preview artifact against the Flatpak SDK's libraries.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/build-paths.sh
source "$ROOT_DIR/scripts/lib/build-paths.sh"

if [[ "${1:-}" == --help || "${1:-}" == -h ]]; then
  cat <<'USAGE'
Usage: ./scripts/build-native-preview-binary.sh

Build crosshook-ui inside the GNOME SDK and copy it to DIST_DIR/crosshook-ui-gnome-sdk.
Install the SDK and its rust-stable extension first (see packaging/flatpak/README.md).
Honors DIST_DIR, CARGO_TARGET_DIR, CARGO_BUILD_JOBS, and TARGET_TRIPLE.
USAGE
  exit 0
fi

die() {
  printf 'Error: %s\n' "$*" >&2
  exit 1
}

(( $# == 0 )) || die "unknown argument: $1"
command -v flatpak >/dev/null || die "Flatpak is required"
command -v objdump >/dev/null || die "objdump (binutils) is required"

manifest="$ROOT_DIR/packaging/flatpak/dev.crosshook.CrossHook.yml"
sdk_version="$(sed -nE "s/^runtime-version: ['\"]([0-9]+)['\"]$/\1/p" "$manifest")"
[[ -n "$sdk_version" ]] || die "could not read the GNOME SDK branch from $manifest"
arch="$(flatpak --default-arch)"
target_triple="${TARGET_TRIPLE:-$arch-unknown-linux-gnu}"
[[ "$target_triple" == "$arch-unknown-linux-gnu" ]] \
  || die "GNOME SDK build requires the native target $arch-unknown-linux-gnu (got $target_triple)"
platform_ref="org.gnome.Platform//$sdk_version"
sdk_ref="org.gnome.Sdk//$sdk_version"
# Prefer the user installation when both it and a system installation have a ref.
platform_scope=()
sdk_scope=()
if flatpak info --user --arch="$arch" "$platform_ref" >/dev/null 2>&1; then
  platform_scope=(--user)
fi
if flatpak info --user --arch="$arch" "$sdk_ref" >/dev/null 2>&1; then
  sdk_scope=(--user)
fi
runtime_glibc="$(flatpak run "${platform_scope[@]}" --arch="$arch" --command=getconf \
  "$platform_ref" GNU_LIBC_VERSION)" \
  || die "could not read glibc from $platform_ref"

crosshook_build_paths_init
# Keep SDK artifacts separate from builds that link against host libraries.
sdk_cache="$CARGO_TARGET_DIR/gnome-sdk/$sdk_version/$arch"
mkdir -p "$sdk_cache"
sdk_cache="$(realpath "$sdk_cache")"

jobs_env=()
if [[ -n "${CARGO_BUILD_JOBS:-}" ]]; then
  jobs_env=(--env="CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
fi

# The SDK artifact shares the bundle with Classic and has an installed-size budget.
flatpak run "${sdk_scope[@]}" --arch="$arch" --share=network \
  --filesystem="$ROOT_DIR:ro" --filesystem="$sdk_cache" \
  --env="CARGO_HOME=$sdk_cache/cargo-home" \
  --env="CARGO_TARGET_DIR=$sdk_cache/target" \
  --env=CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
  "${jobs_env[@]}" --command=bash "$sdk_ref" \
  -euc '
    rust_bin=/usr/lib/sdk/rust-stable/bin
    if [[ ! -x "$rust_bin/cargo" ]]; then
      echo "Install the SDK rust-stable extension (see packaging/flatpak/README.md)." >&2
      exit 1
    fi
    export PATH="$rust_bin:$PATH"
    cd "$1/src/crosshook-native"
    # GNOME 50 supports packed ELF relocations. Enable them on the x86_64
    # release target to reduce installed size without dropping unwind tables.
    link_args=()
    if [[ "$2" == x86_64-unknown-linux-gnu ]]; then
      link_args=(-C link-arg=-Wl,-z,pack-relative-relocs)
    fi
    exec cargo rustc --locked --release --package crosshook-ui --bin crosshook-ui --target "$2" -- "${link_args[@]}"
  ' bash "$ROOT_DIR" "$target_triple"

staged_binary="$(mktemp "$DIST_DIR/.crosshook-ui.XXXXXX")"
trap 'rm -f -- "$staged_binary"' EXIT
install -m755 "$sdk_cache/target/$target_triple/release/crosshook-ui" "$staged_binary"
"$ROOT_DIR/scripts/check-flatpak-glibc.sh" "$staged_binary" "$runtime_glibc"
mv -fT -- "$staged_binary" "$DIST_DIR/crosshook-ui-gnome-sdk"
printf 'Built Native Preview release binary at %s/crosshook-ui-gnome-sdk\n' "$DIST_DIR"
