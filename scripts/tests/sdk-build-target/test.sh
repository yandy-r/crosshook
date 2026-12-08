#!/usr/bin/env bash
# Tests for scripts/lib/sdk-build-target.sh (per-checkout GNOME SDK builds).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
# shellcheck source=../../lib/sdk-build-target.sh
source "$ROOT_DIR/scripts/lib/sdk-build-target.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  exit 1
}

make_checkout() {
  mkdir -p "$1/src/crosshook-native/crates/crosshook-ui/src"
  touch "$1/src/crosshook-native/crates/crosshook-ui/src/main.rs"
}

make_workspace() {
  mkdir -p "$1/src/crosshook-native/crates/crosshook-ui"
  ln -s "$2/src/crosshook-native/crates/crosshook-ui/src" "$1/src/crosshook-native/crates/crosshook-ui/src"
}

# Cargo dep-info: "<binary>: <source> <source> ..." with spaces escaped.
write_dep_info() {
  local escaped="${2// /\\ }"
  printf '%s/crosshook-ui: %s/src/crosshook-native/crates/crosshook-ui/src/main.rs %s/src/crosshook-native/crates/crosshook-ui/src/app.rs\n' \
    "$tmp_dir/target" "$escaped" "$escaped" >"$1"
}

checkout_a="$tmp_dir/worktree a"
checkout_b="$tmp_dir/worktree-b"
workspace_a="$tmp_dir/staged a"
workspace_b="$tmp_dir/staged-b"
make_checkout "$checkout_a"
make_checkout "$checkout_b"
make_workspace "$workspace_a" "$checkout_a"
make_workspace "$workspace_b" "$checkout_b"

# Keys are stable, path-canonical and distinct per checkout.
key_a="$(crosshook_sdk_checkout_key "$checkout_a")"
[[ "$key_a" =~ ^[0-9a-f]{16}$ ]] || fail "unexpected key format: $key_a"
[[ "$(crosshook_sdk_checkout_key "$checkout_a")" == "$key_a" ]] || fail 'key is not stable'
[[ "$(crosshook_sdk_checkout_key "$checkout_a/src/..")" == "$key_a" ]] || fail 'key is not canonical'
[[ "$(crosshook_sdk_checkout_key "$checkout_b")" != "$key_a" ]] || fail 'checkouts share a key'

# Provenance accepts this checkout's build, including a path with a space.
write_dep_info "$tmp_dir/a.d" "$workspace_a"
crosshook_sdk_check_provenance "$tmp_dir/a.d" "$checkout_a" "$workspace_a" crosshook-ui \
  || fail 'rejected a binary built from its own checkout'

# ...and rejects another checkout's build, a missing file and a prefix match.
write_dep_info "$tmp_dir/b.d" "$workspace_b"
if output="$(crosshook_sdk_check_provenance "$tmp_dir/b.d" "$checkout_a" "$workspace_a" crosshook-ui 2>&1)"; then
  fail "accepted a binary built from another checkout"
fi
[[ "$output" == *'was not built from'* ]] || fail "unexpected error: $output"
if crosshook_sdk_check_provenance "$tmp_dir/missing.d" "$checkout_a" "$workspace_a" crosshook-ui 2>/dev/null; then
  fail 'accepted a missing dep-info file'
fi
if crosshook_sdk_check_provenance "$tmp_dir/b.d" "$checkout_a" "$workspace_b" crosshook-ui 2>/dev/null; then
  fail 'accepted a workspace linked to the wrong source checkout'
fi
sed 's@main.rs @main.rs.old @' "$tmp_dir/a.d" >"$tmp_dir/prefix.d"
if crosshook_sdk_check_provenance "$tmp_dir/prefix.d" "$checkout_a" "$workspace_a" crosshook-ui 2>/dev/null; then
  fail 'accepted a source path that has only a prefix match'
fi

echo 'sdk-build-target tests passed'
