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
sdk_version="$(sed -n 's/^runtime-version: "\([^"]*\)"$/\1/p' "$manifest")"
[[ -n "$sdk_version" ]] || die "could not read the GNOME SDK branch from $manifest"
arch="$(flatpak --default-arch)"
target_triple="${TARGET_TRIPLE:-$arch-unknown-linux-gnu}"
[[ "$target_triple" == "$arch-unknown-linux-gnu" ]] \
  || die "GNOME SDK build requires the native target $arch-unknown-linux-gnu (got $target_triple)"
runtime_glibc="$(flatpak run --arch="$arch" --command=getconf \
  "org.gnome.Platform//$sdk_version" GNU_LIBC_VERSION)" \
  || die "could not read glibc from org.gnome.Platform//$sdk_version"

crosshook_build_paths_init
# Keep SDK artifacts separate from builds that link against host libraries.
sdk_cache="$CARGO_TARGET_DIR/gnome-sdk/$sdk_version/$arch"
mkdir -p "$sdk_cache"
sdk_cache="$(realpath "$sdk_cache")"

jobs_env=()
if [[ -n "${CARGO_BUILD_JOBS:-}" ]]; then
  jobs_env=(--env="CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
fi

flatpak run --arch="$arch" --share=network \
  --filesystem="$ROOT_DIR:ro" --filesystem="$sdk_cache" \
  --env="CARGO_HOME=$sdk_cache/cargo-home" \
  --env="CARGO_TARGET_DIR=$sdk_cache/target" \
  "${jobs_env[@]}" --command=bash "org.gnome.Sdk//$sdk_version" \
  -euc '
    rust_bin=/usr/lib/sdk/rust-stable/bin
    if [[ ! -x "$rust_bin/cargo" ]]; then
      echo "Install the SDK rust-stable extension (see packaging/flatpak/README.md)." >&2
      exit 1
    fi
    export PATH="$rust_bin:$PATH"
    cd "$1/src/crosshook-native"
    exec cargo build --locked --release --package crosshook-ui --target "$2"
  ' bash "$ROOT_DIR" "$target_triple"

staged_binary="$(mktemp "$DIST_DIR/.crosshook-ui.XXXXXX")"
trap 'rm -f -- "$staged_binary"' EXIT
install -m755 "$sdk_cache/target/$target_triple/release/crosshook-ui" "$staged_binary"
"$ROOT_DIR/scripts/check-flatpak-glibc.sh" "$staged_binary" "$runtime_glibc"
mv -fT -- "$staged_binary" "$DIST_DIR/crosshook-ui-gnome-sdk"
printf 'Built Native Preview release binary at %s/crosshook-ui-gnome-sdk\n' "$DIST_DIR"
