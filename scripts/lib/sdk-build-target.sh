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

# Verify the dep-info names the staged workspace and that its main.rs resolves
# to the source in the checkout that is staging the binary.
crosshook_sdk_check_provenance() {
  local dep_info="$1" checkout_root="$2" workspace_root="$3" crate="$4" root main_rs
  root="$(realpath -- "$checkout_root")" || return 1
  main_rs="$workspace_root/src/crosshook-native/crates/$crate/src/main.rs"
  if [[ "$(realpath -e -- "$main_rs")" != "$root/src/crosshook-native/crates/$crate/src/main.rs" ]]; then
    printf 'Error: staged %s sources do not resolve to %s\n' "$crate" "$root" >&2
    return 1
  fi
  # Dep-info files escape spaces in paths with a backslash.
  main_rs="${main_rs// /\\ }"
  if [[ ! -f "$dep_info" ]]; then
    printf 'Error: missing Cargo dep-info %s\n' "$dep_info" >&2
    return 1
  fi
  if ! sed 's/$/ /' "$dep_info" | grep -F -- " $main_rs " >/dev/null; then
    printf 'Error: %s was not built from %s (see %s)\n' "$crate" "$root" "$dep_info" >&2
    return 1
  fi
}
