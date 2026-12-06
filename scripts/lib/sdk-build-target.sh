#!/usr/bin/env bash
# Per-checkout GNOME SDK build directories for build-native-preview-binary.sh.
#
# Every checkout (main or worktree) builds into its own Cargo target directory
# keyed by its path, so a build from another checkout can never replace this
# checkout's binary between `cargo rustc` and the copy into DIST_DIR.

# Print a stable key for a checkout path: the first 16 hex digits of the
# SHA-256 of its canonical path.
crosshook_sdk_checkout_key() {
  local root
  root="$(realpath -- "$1")" || return 1
  printf '%s' "$root" | sha256sum | cut -c1-16
}

# Succeed when Cargo's dep-info file DEP_INFO records that the binary was
# compiled from CRATE's main.rs inside CHECKOUT_ROOT. Cargo rewrites the file
# on every build of the binary, so a build from another checkout names its
# own sources there instead.
crosshook_sdk_check_provenance() {
  local dep_info="$1" checkout_root="$2" crate="$3" root main_rs
  root="$(realpath -- "$checkout_root")" || return 1
  # Dep-info files escape spaces in paths with a backslash.
  main_rs="$root/src/crosshook-native/crates/$crate/src/main.rs"
  main_rs="${main_rs// /\\ }"
  if [[ ! -f "$dep_info" ]]; then
    printf 'Error: missing Cargo dep-info %s\n' "$dep_info" >&2
    return 1
  fi
  if ! grep -qF -- " $main_rs" "$dep_info"; then
    printf 'Error: %s was not built from %s (see %s)\n' "$crate" "$root" "$dep_info" >&2
    return 1
  fi
}
