#!/usr/bin/env bash
# check-ui-layering.sh — crosshook-ui keeps app/core calls and blocking I/O in
# src/bridge/ (YAN-814, AGENTS.md § Native UI rules).
# Suppress one line with: // allow: ui-layering <reason>
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEFAULT_SRC_DIR="$REPO_ROOT/src/crosshook-native/crates/crosshook-ui/src"

usage() {
  cat <<'EOF_USAGE'
Usage: ./scripts/check-ui-layering.sh [OPTIONS]

Fails when a Rust file under crates/crosshook-ui/src outside src/bridge/
mentions crosshook_core::, crosshook_app::, std::fs, std::process, rusqlite or
reqwest, including grouped imports (use std::{fs, process}), also when rustfmt
spreads a group over several lines or nests it (use std::{io::{Read}, fs}).
The one exception is std::process::ExitCode (exit statuses, no process
control). Comments are scanned too: the rule is lexical and deliberately
strict.

Requires src/ and src/bridge/ as real directories and rejects symlinked Rust
sources or directories, so nothing can be hidden behind a link.

Suppression: // allow: ui-layering <non-empty reason> on the offending line.

Options:
  -h, --help               Print help.
  --self-test, --selftest  Run isolated fixture cases.

Environment:
  CROSSHOOK_UI_SRC_DIR  crosshook-ui src directory to scan (used by --self-test).
EOF_USAGE
}

# Matches an import or path that reaches the app, core or blocking I/O.
BANNED='crosshook_(core|app)::|std::(fs|process)([^[:alnum:]_]|$)|std::\{([^}]*[^[:alnum:]_])?(fs|process)([^[:alnum:]_]|$)|(^|[^[:alnum:]_])(rusqlite|reqwest)([^[:alnum:]_]|$)'
ALLOWED_PATH='std::process::ExitCode'
SUPPRESS='//[[:space:]]*allow:[[:space:]]ui-layering[[:space:]]+[^[:space:]]'

# Prints the starting line of every `use std::{...};` group (multi-line and
# nested included) that names fs or process, other than process::ExitCode.
# A group carrying a reasoned suppression anywhere is skipped.
grouped_std_imports() {
  perl -0777 -ne '
    while (/\buse\s+(?:::)?std\s*::\s*\{(.*?)\}\s*;/sg) {
      my ($body, $start) = ($1, $-[0]);
      next if $body =~ m{//\s*allow:\sui-layering\s+\S};
      $body =~ s{//[^\n]*}{}g;
      $body =~ s/process\s*::\s*ExitCode\b//g;
      if ($body =~ /(?:^|[^\w:])(fs|process)\b/) {
        print 1 + (substr($_, 0, $start) =~ tr/\n//), "\n";
      }
    }' "$1"
}

check_tree() (
  local src="$1" bridge file line number hits=0 links files tmp
  [[ -d "$src" && ! -L "$src" ]] || { echo "error: crosshook-ui src missing: $src" >&2; return 1; }
  src="$(cd "$src" && pwd -P)" || return 1
  bridge="$src/bridge"
  [[ -d "$bridge" && ! -L "$bridge" ]] || { echo "error: bridge directory missing: $bridge" >&2; return 1; }
  tmp="$(mktemp -d)" || return 1
  trap 'rm -rf "$tmp"' EXIT
  links="$tmp/links"; files="$tmp/files"
  find "$src" -type l -print0 >"$links" || return 1
  while IFS= read -r -d '' file; do
    if [[ "$file" == *.rs || -d "$file" ]]; then
      echo "error: symlinked Rust source/directory: $file" >&2; return 1
    fi
  done <"$links"
  find "$src" -type f -name '*.rs' -not -path "$bridge/*" -print0 >"$files" || return 1
  while IFS= read -r -d '' file; do
    number=0
    while IFS= read -r line || [[ -n "$line" ]]; do
      number=$((number + 1))
      [[ "$line" =~ $SUPPRESS ]] && continue
      if [[ "${line//$ALLOWED_PATH/}" =~ $BANNED ]]; then
        printf '%s:%s: app/core call or blocking I/O outside bridge/: %s\n' "${file#"$src"/}" "$number" "$line" >&2
        hits=$((hits + 1))
      fi
    done <"$file"
    while IFS= read -r number; do
      printf '%s:%s: app/core call or blocking I/O outside bridge/: grouped std import\n' "${file#"$src"/}" "$number" >&2
      hits=$((hits + 1))
    done < <(grouped_std_imports "$file")
  done <"$files"
  if (( hits > 0 )); then
    echo "ui-layering check failed: move the call into crates/crosshook-ui/src/bridge/." >&2
    return 1
  fi
  echo 'ui-layering check passed.'
)

selftest() (
  local scratch src
  scratch="$(mktemp -d)" || exit 1
  trap 'rm -rf "$scratch"' EXIT
  src="$scratch/src"
  die() { echo "selftest FAILED: $1" >&2; exit 1; }
  fresh() {
    rm -rf "$src"
    mkdir -p "$src/bridge" "$src/screens"
    printf 'use std::process::ExitCode;\nfn main() -> std::process::ExitCode { ExitCode::SUCCESS }\n' >"$src/main.rs"
    printf 'use crosshook_core::settings;\nuse std::fs;\nlet _ = std::process::Command::new("x");\n' >"$src/bridge/session.rs"
  }
  expect_pass() {
    local out
    out="$(check_tree "$src" 2>&1)" || die "$1 (rejected: $out)"
  }
  expect_fail() {
    local out
    if out="$(check_tree "$src" 2>&1)"; then die "$2 (unexpectedly passed)"; fi
    [[ "$out" == *"$1"* ]] || die "$2 (expected '$1', got: $out)"
  }

  fresh; expect_pass 'baseline: ExitCode outside bridge, anything inside bridge'

  local fixture
  for fixture in 'use crosshook_core::profile::Profile;' 'crosshook_app::App::spawn(x);' \
    'let _ = std::fs::read("x");' 'use std::fs;' 'use std::process::Command;' \
    'std::process::exit(1);' 'use std::{fs, io};' 'use std::{io, process::Command};' \
    'use rusqlite::Connection;' 'let c = reqwest::Client::new();' \
    'use std::process::{Command, ExitCode};' '/// Calls std::fs::read first.' \
    $'use std::{\n    fs,\n    io,\n};' $'use std::{\n    io,\n    process::Command,\n};' \
    'use std::{io::{self, Read}, fs};' 'use std::{io::{Read}, process::Command};'; do
    fresh; printf '%s\n' "$fixture" >"$src/screens/library.rs"
    expect_fail 'outside bridge/' "violation: $fixture"
  done

  fresh; printf 'use std::io;\nlet fsx = 1; let processed = 2;\nlet name = "reqwestish";\nuse my_fs::read;\n' >"$src/screens/clean.rs"
  expect_pass 'similar names are not violations'
  fresh; printf 'use std::{\n    io::{self, Read},\n    process::ExitCode,\n};\n' >"$src/screens/clean.rs"
  expect_pass 'a multi-line group with ExitCode only'
  fresh; printf 'use std::{\n    // allow: ui-layering fixture reason\n    fs,\n};\n' >"$src/screens/clean.rs"
  expect_pass 'reasoned suppression inside a group'
  fresh; (cd "$scratch" && CROSSHOOK_UI_SRC_DIR=src check_tree "src") >/dev/null 2>&1 || die 'relative src path scans bridge/'
  fresh; printf 'let _ = std::fs::read("x"); // allow: ui-layering\n' >"$src/screens/library.rs"
  expect_fail 'outside bridge/' 'suppression needs a reason'
  fresh; printf 'let _ = std::fs::read("x"); // allow: ui-layering fixture reason\n' >"$src/screens/library.rs"
  expect_pass 'reasoned suppression'
  fresh; mkdir -p "$src/screens/deep"; printf 'use std::fs;\n' >"$src/screens/deep/nested.rs"
  expect_fail 'outside bridge/' 'nested module'
  fresh; ln -s "$src/bridge" "$src/screens/linked"
  expect_fail 'symlinked Rust source/directory' 'directory symlink'
  fresh; ln -s /nonexistent "$src/screens/dangling.rs"
  expect_fail 'symlinked Rust source/directory' 'dangling Rust symlink'
  fresh; rm -rf "$src/bridge"
  expect_fail 'bridge directory missing' 'missing bridge'
  fresh; rm -rf "$src/bridge"; mkdir -p "$scratch/real"; ln -s "$scratch/real" "$src/bridge"
  expect_fail 'bridge directory missing' 'symlinked bridge'

  echo 'ui-layering selftest passed.'
)

case "${1:-}" in
  -h|--help) usage ;;
  --self-test|--selftest) [[ $# == 1 ]] || { usage >&2; exit 1; }; selftest ;;
  '') check_tree "${CROSSHOOK_UI_SRC_DIR:-$DEFAULT_SRC_DIR}" ;;
  *) usage >&2; exit 1 ;;
esac
