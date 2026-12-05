#!/usr/bin/env bash
# check-host-gateway.sh — lexical host-command guard (ADR-0001).
# Suppression: add `# allow: host-gateway` on the offending line, with a reason.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST_TOOL_DENYLIST=(
  proton umu-run gamescope mangohud winetricks protontricks gamemoderun
  xdg-open gio kde-open gnome-open flatpak-spawn
)
SCAN_DIRS=(
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-core/src"
  "$REPO_ROOT/src/crosshook-native/src-tauri/src"
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-app/src"
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-cli/src"
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-ui/src"
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-widgets/src"
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-view-model/src"
)
GATEWAY_FILES=(
  "$REPO_ROOT/src/crosshook-native/crates/crosshook-core/src/platform/gateway.rs"
)
# Reviewed Command::new(<expression>) call sites outside the gateway (YAN-1758):
# "<path from repo root>|<argument head>|<reason>". The argument head is the
# leading identifier path of the argument, blanks and a leading `&` removed
# (`Command::new(&exe.path())` -> `exe.path`). Add an entry only for a program
# that is not a host tool (CrossHook's own binaries, a user's native game,
# in-sandbox helpers); host tools go through the gateway.
NATIVE=src/crosshook-native
COMMAND_EXPR_ALLOWLIST=(
  "$NATIVE/crates/crosshook-core/src/launch/script_runner/native.rs|normalized_game_path.trim|native Linux game binary picked by the user"
  "$NATIVE/crates/crosshook-core/src/launch/script_runner/steam_helpers.rs|BASH_EXECUTABLE|in-sandbox /bin/bash for helper scripts (non-Flatpak branch)"
  "$NATIVE/crates/crosshook-ui/src/bridge/handoff.rs|classic|CrossHook's own Classic binary"
  "$NATIVE/crates/crosshook-ui/src/bridge/relaunch.rs|exe|CrossHook's own executable"
  "$NATIVE/crates/crosshook-ui/src/bridge/settings/host.rs|exe|CrossHook's own executable"
  "$NATIVE/crates/crosshook-ui/src/screens/onboarding/display.rs|command|view type Command::new(text, distro), not a process"
  "$NATIVE/crates/crosshook-app/src/instance_lock/tests.rs|runtime.path|test: missing binary in a temp dir"
  "$NATIVE/crates/crosshook-app/src/jobs/process/host_sweep/scope_tests.rs|shim|test: fake flatpak-spawn shim script"
)

usage() {
  cat <<'EOF'
Usage: ./scripts/check-host-gateway.sh [OPTIONS]

Flags denylisted Command::new literals, Command::new(<expression>) calls not
on the reviewed allowlist, open::that/opener::open calls and gpui's
.open_url()/.open_with_system() outside explicit platform gateway files
(ADR-0001).

Options:
  -h, --help              Print help.
  --list                  Print denylisted tool names.
  --list-allowlist        Print reviewed Command::new(<expression>) entries.
  --self-test, --selftest  Run isolated scanner fixtures.

Suppression: add `# allow: host-gateway` on the line, with a reason.
Exit codes: 0 = clean, 1 = violations or scan/self-test failure.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --list) printf '%s\n' "${HOST_TOOL_DENYLIST[@]}"; exit 0 ;;
    --list-allowlist) printf '%s\n' "${COMMAND_EXPR_ALLOWLIST[@]}"; exit 0 ;;
    --self-test|--selftest)
      exec bash "$REPO_ROOT/scripts/tests/check-host-gateway/run.sh" ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 1 ;;
  esac
done

for entry in "${COMMAND_EXPR_ALLOWLIST[@]}"; do
  if [[ "$entry" != *"|"*"|"?* ]]; then
    echo "error: allowlist entry needs path|argument|reason: $entry" >&2
    exit 1
  fi
done

for file in "${GATEWAY_FILES[@]}"; do
  if [[ ! -f "$file" || -L "$file" ]]; then
    echo "error: gateway exclusion must be a regular file: $file" >&2
    exit 1
  fi
done

# Fail-closed symlink policy (documented in ADR-0001): default find skips symlink
# roots and sources, which would report a false "clean". Reject symlinks instead.
reject_symlink() {
  echo "error: $1: symlinked scan roots and Rust sources are rejected (fail-closed; see ADR-0001)." >&2
  exit 1
}

EXISTING_DIRS=()
for dir in "${SCAN_DIRS[@]}"; do
  if [[ -L "$dir" ]]; then
    reject_symlink "$dir"
  elif [[ -d "$dir" ]]; then
    EXISTING_DIRS+=("$dir")
  elif [[ -e "$dir" ]]; then
    echo "error: scan root is not a directory: $dir" >&2
    exit 1
  fi
done
if [[ ${#EXISTING_DIRS[@]} -eq 0 ]]; then
  echo "error: no Rust source directories found." >&2
  exit 1
fi

# gpui's `App::open_url` / `open_with_system` run `xdg-open`/`gio` before the
# portal, so they are banned like `open::that`; links go through the OpenURI
# portal in crosshook-ui's bridge (M1-22).
# ponytail: single-line lexical guard, not Rust parsing. Literal plus turbofish,
# optional & and trailing comma; aliases, multiline calls, raw strings, const
# indirection and macros need review; use Rust-aware check if scope grows.
ALT="$(IFS='|'; echo "${HOST_TOOL_DENYLIST[*]}")"
SPACE='[[:blank:]]*'
PATTERN="(^|[^[:alnum:]_])(Command|StdCommand)${SPACE}::${SPACE}new${SPACE}(::${SPACE}<[^>]*>${SPACE})?\\(${SPACE}&?${SPACE}\"(${ALT})\"${SPACE},?${SPACE}\\)|(^|[^[:alnum:]_])(open${SPACE}::${SPACE}(that|that_detached|with)|opener${SPACE}::${SPACE}(open|open_browser|open_detached))${SPACE}\\(|\\.${SPACE}(open_url|open_with_system)${SPACE}\\("

# Command::new / StdCommand::new whose argument is not a plain string literal:
# the program comes from a variable or expression and could hold a host tool.
# Every call is a candidate; expression_heads decides. An argument on a later
# line (rustfmt) is followed, and a denylisted literal found there is reported
# (the single-line literal rule above cannot see it).
EXPR_PATTERN="(^|[^[:alnum:]_])(Command|StdCommand)${SPACE}::${SPACE}new${SPACE}(::${SPACE}<[^>]*>${SPACE})?\\("
EXPR_CALL_RE='(^|[^[:alnum:]_])(Command|StdCommand)[[:blank:]]*::[[:blank:]]*new[[:blank:]]*(::[[:blank:]]*<[^>]*>[[:blank:]]*)?\((.*)$'
EXPR_HEAD_RE='^[[:blank:]]*([A-Za-z_][A-Za-z0-9_]*([[:blank:]]*(\.|::)[[:blank:]]*[A-Za-z_][A-Za-z0-9_]*)*)'
LITERAL_ARG_RE='^[[:blank:]]*"([^"\\]*)"[[:blank:]]*(,[[:blank:]]*)?(\)|$)'
BLANK_RE='^[[:blank:]]*$'
MAX_ARG_LOOKAHEAD=5

is_denylisted_tool() {
  local tool
  for tool in "${HOST_TOOL_DENYLIST[@]}"; do
    if [[ "$tool" == "$1" ]]; then return 0; fi
  done
  return 1
}

# Sets STRIPPED to line $1 without a trailing `//` comment; `//` inside a
# string literal is kept. Lexical: char literals such as '"' are not parsed.
strip_line_comment() {
  local line="$1" ch i quoted=0 escaped=0
  STRIPPED=""
  for (( i = 0; i < ${#line}; i++ )); do
    ch="${line:i:1}"
    if (( quoted )); then
      if (( escaped )); then
        escaped=0
      elif [[ "$ch" == "\\" ]]; then
        escaped=1
      elif [[ "$ch" == '"' ]]; then
        quoted=0
      fi
    elif [[ "$ch" == '"' ]]; then
      quoted=1
    elif [[ "$ch" == / && "${line:i+1:1}" == / ]]; then
      break
    fi
    STRIPPED+="$ch"
  done
}

# Prints the argument head of each Command::new call on line $3 of file $1
# (content $2) that is not a plain string literal, one per line: the leading
# identifier path (blanks removed), `<expression>` when the argument starts
# with anything else, or `"<tool>"` for a denylisted literal on a later line.
expression_heads() {
  local file="$1" content="$2" lineno="$3" rest next multiline
  strip_line_comment "$content"
  content="$STRIPPED"
  while [[ "$content" =~ $EXPR_CALL_RE ]]; do
    rest="${BASH_REMATCH[4]}"
    content="$rest"
    next="$lineno"
    multiline=0
    while [[ "$rest" =~ $BLANK_RE ]] && (( next < lineno + MAX_ARG_LOOKAHEAD )); do
      next=$((next + 1))
      strip_line_comment "$(sed -n "${next}p" -- "$file")"
      rest="$STRIPPED"
      multiline=1
    done
    if [[ "$rest" =~ ^[[:blank:]]*\& ]]; then rest="${rest#*&}"; fi
    if [[ "$rest" =~ $LITERAL_ARG_RE ]]; then
      # The single-line literal rule sees only `("<tool>")` on one line; a
      # literal on a later line or before a moved `)` is checked here.
      if { (( multiline )) || [[ -z "${BASH_REMATCH[3]}" ]]; } \
        && is_denylisted_tool "${BASH_REMATCH[1]}"; then
        printf '"%s"\n' "${BASH_REMATCH[1]}"
      fi
      continue
    fi
    if [[ "$rest" =~ $EXPR_HEAD_RE ]]; then
      printf '%s\n' "${BASH_REMATCH[1]//[[:blank:]]/}"
    else
      printf '%s\n' '<expression>'
    fi
  done
}

is_allowlisted_expression() { # $1 = repo-relative path, $2 = head
  local entry
  for entry in "${COMMAND_EXPR_ALLOWLIST[@]}"; do
    if [[ "${entry%|*}" == "$1|$2" ]]; then return 0; fi
  done
  return 1
}

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
# Fail-closed symlink policy (ADR-0001): `find` follows no symlinks by default and
# would silently skip them. Outside tests/ we reject symlinked directories and
# *.rs sources (dangling included); non-Rust symlinks are allowed as assets.
if ! find "${EXISTING_DIRS[@]}" -type l -print0 >"$TMP/links" 2>"$TMP/find-err"; then
  echo "error: cannot enumerate Rust sources." >&2
  cat "$TMP/find-err" >&2
  exit 1
fi
while IFS= read -r -d '' e; do
  case "$e" in */tests|*/tests/*) continue ;; esac
  if [[ "${e##*/}" == *.rs || -d "$e" ]]; then
    reject_symlink "$e"
  fi
done <"$TMP/links"
if ! find "${EXISTING_DIRS[@]}" -type f -name '*.rs' -not -path '*/tests/*' -print0 >"$TMP/files"; then
  echo "error: cannot enumerate Rust sources." >&2
  exit 1
fi
SCANNER='grep'
if command -v rg >/dev/null 2>&1; then SCANNER='rg'; fi
VIOLATION_COUNT=0
while IFS= read -r -d '' file; do
  excluded=0
  for gateway in "${GATEWAY_FILES[@]}"; do
    if [[ "$file" == "$gateway" ]]; then excluded=1; break; fi
  done
  if (( excluded )); then continue; fi
  status=0
  if [[ "$SCANNER" == rg ]]; then
    rg --no-config --color never --no-heading -nH -e "$PATTERN" -e "$EXPR_PATTERN" -- "$file" >"$TMP/matches" || status=$?
  else
    grep -nHE -e "$PATTERN" -e "$EXPR_PATTERN" -- "$file" >"$TMP/matches" || status=$?
  fi
  if (( status > 1 )); then
    echo "error: $SCANNER failed scanning $file (status $status)." >&2
    exit 1
  fi
  relative="${file#"$REPO_ROOT"/}"
  while IFS= read -r match; do
    if [[ "$match" == *"# allow: host-gateway"* ]]; then continue; fi
    rest="${match#"$file":}"
    lineno="${rest%%:*}"
    content="${rest#*:}"
    if [[ "$content" =~ $PATTERN ]]; then
      echo "$match: bypasses platform host-command/portal contract (ADR-0001)."
      VIOLATION_COUNT=$((VIOLATION_COUNT + 1))
    fi
    [[ "$content" =~ $EXPR_PATTERN ]] || continue
    while IFS= read -r head; do
      [[ -n "$head" ]] || continue
      if is_allowlisted_expression "$relative" "$head"; then continue; fi
      echo "$file:$lineno: Command::new($head) takes its program from an expression outside the platform gateway; route host tools through platform::host_* or add a reviewed COMMAND_EXPR_ALLOWLIST entry (ADR-0001)."
      VIOLATION_COUNT=$((VIOLATION_COUNT + 1))
    done < <(expression_heads "$file" "$content" "$lineno")
  done <"$TMP/matches"
done <"$TMP/files"

if (( VIOLATION_COUNT )); then
  echo "host-gateway check FAILED: ${VIOLATION_COUNT} violation(s) found."
  exit 1
fi
echo "host-gateway check passed: no direct host-tool bypasses found."
