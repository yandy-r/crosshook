#!/usr/bin/env bash
# Native alert and status regions must share the naming and audit-recording path.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

check_tree() {
  local src="$1" matches offenders
  # Skip headless test modules, which also use the roles to assert the rendered tree.
  if matches=$(grep -rEn --include='*.rs' --exclude='tests.rs' --exclude='*_tests.rs' \
    --exclude='tests_*.rs' --exclude-dir=tests --exclude-dir=sim_tests \
    '\bRole[[:space:]]*::[[:space:]]*(Alert|Status)\b' "$src"); then
    # Inline test assertions can refer to roles directly with an explicit marker.
    if offenders=$(printf '%s\n' "$matches" | grep -vF '// allow: ui-region test assertion'); then
      printf '%s\n' "$offenders" >&2
      echo 'Use crosshook_widgets::a11y::Region::named for native alert and status regions.' >&2
      return 1
    fi
  elif [[ $? -ne 1 ]]; then
    return 1
  fi
}

self_test() (
  fixture=$(mktemp -d)
  trap 'rm -rf "$fixture"' EXIT
  printf '%s\n' 'let expected = Role::Alert;' > "$fixture/tests_a11y.rs"
  printf '%s\n' 'assert_eq!(actual, Role::Status); // allow: ui-region test assertion' > "$fixture/view.rs"
  check_tree "$fixture"

  printf '%s\n' 'div().role(gpui::Role::Alert);' 'div().role(Role::Status);' >> "$fixture/view.rs"
  if output=$(check_tree "$fixture" 2>&1); then
    echo 'Named UI regions check accepted bare roles.' >&2
    return 1
  fi
  [[ "$output" == *'view.rs:2:'* && "$output" == *'view.rs:3:'* ]]
)

case "${1:-}" in
  --self-test) self_test ;;
  "") check_tree "$root/src/crosshook-native/crates/crosshook-ui/src" ;;
  *) echo 'Usage: check-ui-regions.sh [--self-test]' >&2; exit 2 ;;
esac

echo 'Named UI regions check passed.'
