#!/usr/bin/env bash
# Tests packaging/flatpak/crosshook-native-shim.sh (M5-06): argv is forwarded byte-for-byte,
# the exit status passes through, and CROSSHOOK_SHIM_TARGET=classic picks Classic.
#
# The shim hard-codes /app/bin; the test runs a copy pointed at stub targets in a temporary
# directory, under POSIX sh (dash when installed) as well as the system sh.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
SHIM="$ROOT_DIR/packaging/flatpak/crosshook-native-shim.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

sed "s#/app/bin/#$tmp_dir/bin/#g" "$SHIM" > "$tmp_dir/crosshook-native"
chmod 755 "$tmp_dir/crosshook-native"
grep -q '/app/bin' "$tmp_dir/crosshook-native" && { echo "a /app/bin path was not redirected" >&2; exit 1; }

# Each stub writes its name, then every argument NUL-terminated, then exits with $STUB_STATUS.
mkdir -p "$tmp_dir/bin"
for name in crosshook-ui crosshook-classic; do
  cat > "$tmp_dir/bin/$name" <<STUB
#!/bin/sh
printf '%s\\0' "$name" "\$@" > "\$STUB_OUT"
exit "\${STUB_STATUS:-0}"
STUB
  chmod 755 "$tmp_dir/bin/$name"
done

failures=0
fail() {
  echo "FAIL: $*" >&2
  failures=$((failures + 1))
}

# expect <shell> <target> <status> [args...]: runs the shim with args and checks the stub saw
# exactly <target> and args, and that the shim exited with <status>. <shell> is one string that
# may hold a command and its arguments ("busybox sh").
expect() {
  local shell="$1" target="$2" status="$3"
  shift 3
  local out="$tmp_dir/out" expected="$tmp_dir/expected" actual=0
  local -a shell_cmd
  read -ra shell_cmd <<<"$shell"
  rm -f "$out"
  STUB_OUT="$out" STUB_STATUS="$status" "${shell_cmd[@]}" "$tmp_dir/crosshook-native" "$@" || actual=$?
  [[ "$actual" == "$status" ]] || fail "$shell: exit status $actual, expected $status (args: $*)"
  printf '%s\0' "$target" "$@" > "$expected"
  cmp -s "$out" "$expected" || fail "$shell: $target did not get argv byte-for-byte (args: $*)"
}

shells=(sh)
command -v dash >/dev/null 2>&1 && shells+=(dash)
command -v busybox >/dev/null 2>&1 && busybox sh -c true 2>/dev/null && shells+=("busybox sh")

for shell in "${shells[@]}"; do
  run() { expect "$shell" "$@"; }
  run crosshook-ui 0
  run crosshook-ui 0 ''
  run crosshook-ui 0 'two words' "it's \"quoted\"" '$(id)' '`id`' '*' '\back\slash'
  run crosshook-ui 0 @@u %U @@ @@u /home/user/My\ Game.exe @@
  run crosshook-ui 0 --route=hero:Alpha:overview -bigpicture steam://rungameid/1
  run crosshook-ui 0 $'line\nbreak' $'tab\there' $'caf\xe9'
  run crosshook-ui 0 -- -h --help
  run crosshook-ui 3 --anything
  run crosshook-ui 130
  CROSSHOOK_SHIM_TARGET=classic run crosshook-classic 0 --route=hero:Alpha:trainer 'a b'
  CROSSHOOK_SHIM_TARGET=classic run crosshook-classic 7
  CROSSHOOK_SHIM_TARGET=Classic run crosshook-ui 0
  CROSSHOOK_SHIM_TARGET=ui run crosshook-ui 0
  CROSSHOOK_SHIM_TARGET='' run crosshook-ui 0
done

# exec leaves no shell in between: the target runs as the shim's own process.
for shell in "${shells[@]}"; do
  cat > "$tmp_dir/bin/crosshook-ui" <<'STUB'
#!/bin/sh
echo "$$" > "$STUB_OUT"
STUB
  read -ra shell_cmd <<<"$shell"
  STUB_OUT="$tmp_dir/pid" "${shell_cmd[@]}" "$tmp_dir/crosshook-native" &
  shim_pid=$!
  wait "$shim_pid"
  [[ "$(cat "$tmp_dir/pid")" == "$shim_pid" ]] || fail "$shell: the shim did not exec crosshook-ui"
done

# A signal to the target ends the shim's process with that signal.
cat > "$tmp_dir/bin/crosshook-ui" <<'STUB'
#!/bin/sh
kill -TERM $$
STUB
status=0
sh "$tmp_dir/crosshook-native" 2>/dev/null || status=$?
[[ "$status" == 143 ]] || fail "SIGTERM in the target gave status $status, expected 143"

if ((failures)); then
  echo "$failures crosshook-native shim check(s) failed" >&2
  exit 1
fi
echo "crosshook-native shim: all checks passed (${shells[*]})"
