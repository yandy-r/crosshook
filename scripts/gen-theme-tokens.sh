#!/usr/bin/env bash
#
# gen-theme-tokens.sh — generate the native theme tokens for crosshook-widgets (M1-14).
#
# Reads Classic's design tokens from
#   src/crosshook-native/src/styles/variables.css
# and writes
#   src/crosshook-native/crates/crosshook-widgets/src/theme/tokens.rs
# (one typed enum per token kind plus the CSS blocks in cascade order). The CSS stays the
# source of truth while Classic ships; this check replaces check-legacy-palette.sh at M7.
#
# Usage: ./scripts/gen-theme-tokens.sh [--check | --selftest | --help]
#   (none)      Regenerate tokens.rs.
#   --check     Fail when tokens.rs does not match variables.css (the CSS/Rust parity check).
#   --selftest  Prove --check fails on a changed token value and on an unsupported value.
#
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NATIVE_DIR="$REPO_ROOT/src/crosshook-native"
CSS_REL="src/crosshook-native/src/styles/variables.css"
OUT_REL="src/crosshook-native/crates/crosshook-widgets/src/theme/tokens.rs"
GENERATOR="$REPO_ROOT/scripts/lib/gen_theme_tokens.py"

usage() {
  sed -n '3,16p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

# generate <variables.css> <output.rs>
generate() {
  python3 -I "$GENERATOR" "$1" "$2" "$CSS_REL"
}

# check <variables.css> <tokens.rs>: exit 0 when tokens.rs is what <variables.css> generates.
check() {
  local tmp status=0
  tmp="$(mktemp)"
  if ! generate "$1" "$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  if ! diff -u "$2" "$tmp" >/dev/null; then
    echo "gen-theme-tokens: ${OUT_REL} is out of date with ${CSS_REL}." >&2
    echo "  Run ./scripts/gen-theme-tokens.sh and commit the result." >&2
    diff -u "$2" "$tmp" | head -40 >&2 || true
    status=1
  fi
  rm -f "$tmp"
  return "$status"
}

SELFTEST_DIR=""

cleanup_selftest() {
  [[ -n "$SELFTEST_DIR" ]] && rm -rf "$SELFTEST_DIR"
}

fail() {
  echo "selftest: $*" >&2
  exit 1
}

# mutate <css> <token> <value> <fallback>: sets the first `--crosshook-<token>` declaration to
# <value> (or <fallback> if it already holds <value>) and fails unless the file changed.
mutate() {
  local css="$1" token="$2" value="$3" before
  before="$(cat "$css")"
  if grep -qE -- "--crosshook-${token}: *${value};" "$css"; then
    value="$4"
  fi
  sed -E -i "0,/--crosshook-${token}:[^;]*;/s//--crosshook-${token}: ${value};/" "$css"
  [[ "$(cat "$css")" != "$before" ]] || fail "could not change --crosshook-${token}"
}

# Runs in the main shell (not behind `||`), so `set -e` and the EXIT trap both apply.
selftest() {
  SELFTEST_DIR="$(mktemp -d)"
  trap cleanup_selftest EXIT
  local work="$SELFTEST_DIR" err
  cp "$REPO_ROOT/$CSS_REL" "$work/variables.css"
  generate "$work/variables.css" "$work/tokens.rs"
  check "$work/variables.css" "$work/tokens.rs" 2>/dev/null ||
    fail "--check failed on freshly generated tokens"

  # A deliberate value change must fail the parity check. The declaration is found by name, so
  # the test does not depend on the token's current value.
  mutate "$work/variables.css" color-bg '#010203' '#030201'
  if check "$work/variables.css" "$work/tokens.rs" 2>/dev/null; then
    fail "--check passed after a token value changed"
  fi

  # A value the generator does not understand must fail generation with its own error.
  cp "$REPO_ROOT/$CSS_REL" "$work/variables.css"
  mutate "$work/variables.css" radius-lg '1.25rem' '1.5rem'
  if err="$(generate "$work/variables.css" "$work/unsupported.rs" 2>&1)"; then
    fail "an unsupported value (rem) was accepted"
  fi
  [[ "$err" == *"unsupported value"* ]] ||
    fail "generation failed for another reason: $err"
  echo "gen-theme-tokens selftest: ok"
}

main() {
  case "${1:-}" in
    "")
      generate "$REPO_ROOT/$CSS_REL" "$REPO_ROOT/$OUT_REL"
      echo "wrote ${OUT_REL}"
      ;;
    --check)
      check "$REPO_ROOT/$CSS_REL" "$REPO_ROOT/$OUT_REL"
      echo "theme tokens: up to date"
      ;;
    --selftest) selftest ;;
    -h | --help) usage ;;
    *)
      usage >&2
      exit 2
      ;;
  esac
}

[[ -d "$NATIVE_DIR" ]] || { echo "gen-theme-tokens: $NATIVE_DIR not found" >&2; exit 1; }
main "$@"
