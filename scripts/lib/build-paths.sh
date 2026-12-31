#!/usr/bin/env bash
# Shared defaults for CrossHook release build output locations.
# Source after ROOT_DIR is set. Pre-set DIST_DIR / CARGO_TARGET_DIR always win.
#
# Modes:
# - Default (host): XDG data for artifacts, XDG cache for Cargo target dir.
# - CROSSHOOK_BUILD_EPHEMERAL=1: everything under /tmp/crosshook-$UID/

crosshook_build_paths_init() {
  if [[ -z "${ROOT_DIR:-}" ]]; then
    echo "crosshook_build_paths_init: ROOT_DIR must be set" >&2
    return 1
  fi

  local skip_mkdir="${CROSSHOOK_SKIP_MKDIR:-0}"

  if [[ "${CROSSHOOK_BUILD_EPHEMERAL:-0}" == "1" ]]; then
    local ebase="/tmp/crosshook-${UID}"
    if [[ -z "${DIST_DIR:-}" ]]; then
      export DIST_DIR="$ebase/artifacts"
    fi
    if [[ -z "${CARGO_TARGET_DIR:-}" ]]; then
      export CARGO_TARGET_DIR="$ebase/build/cargo-target"
    fi
    if [[ "$skip_mkdir" != "1" ]]; then
      mkdir -p "$DIST_DIR" "$CARGO_TARGET_DIR"
    fi
    return 0
  fi

  local data_home="${XDG_DATA_HOME:-$HOME/.local/share}/crosshook"
  local cache_home="${XDG_CACHE_HOME:-$HOME/.cache}/crosshook"
  if [[ -z "${DIST_DIR:-}" ]]; then
    export DIST_DIR="$data_home/artifacts"
  fi
  if [[ -z "${CARGO_TARGET_DIR:-}" ]]; then
    export CARGO_TARGET_DIR="$cache_home/build/cargo-target"
  fi
  if [[ "$skip_mkdir" != "1" ]]; then
    mkdir -p "$DIST_DIR" "$CARGO_TARGET_DIR"
  fi
  return 0
}
