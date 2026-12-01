#!/bin/sh
# Host-side Wine prefix sweep, run by CrossHook under Flatpak through
# `flatpak-spawn --host --watch-bus sh -c "<this script>" crosshook-prefix-sweep PREFIX PASSES`.
# Outside Flatpak the same script runs locally (tests).
#
# SIGKILLs every host process whose WINEPREFIX or STEAM_COMPAT_DATA_PATH
# names PREFIX, compared as canonical paths (an alias through a symlink, and
# a compat-data root whose `pfx` is PREFIX, match; sibling paths, relative
# values and other variables do not), then rescans every 50 ms, up to PASSES
# kill passes and at most PASSES/20 + 1 seconds. PASSES=0 only reports.
#
# Never signalled: this shell and its ancestors, and any process that carries
# FLATPAK_ID (a Flatpak sandbox: CrossHook itself, or another app).
#
# Output: one `killed <pid>` line per process killed, then exactly one
# verdict line: `clear` or `survivors <n>` (exit 0), or `error <reason>`
# (exit 3) when the scan could not be trusted. An error never says `clear`.
set -u

prefix=${1-}
passes=${2-0}

# Children of this shell must not carry a prefix variable themselves.
unset WINEPREFIX STEAM_COMPAT_DATA_PATH

fail() {
  echo "error $1"
  exit 3
}

case $passes in
  '' | *[!0-9]*) fail bad-passes ;;
esac
if [ -z "$prefix" ]; then
  echo clear
  exit 0
fi
for tool in grep tr sed readlink date sleep; do
  command -v "$tool" >/dev/null 2>&1 || fail "missing-$tool"
done
# The scan must be able to read environ blocks: this shell's own one always
# names PATH, so a scan that cannot see it would silently find nothing.
case $(grep -l -s -a -E 'PATH=' "/proc/$$/environ") in
  "/proc/$$/environ") ;;
  *) fail unreadable-proc ;;
esac

# Canonical form of $1, or $1 itself when it cannot be resolved.
canon() {
  resolved=$(readlink -f -- "$1" 2>/dev/null) || resolved=
  if [ -n "$resolved" ]; then
    printf '%s\n' "$resolved"
  else
    printf '%s\n' "$1"
  fi
}

target=$(canon "$prefix")
target_pfx=$(canon "$prefix/pfx")

# Parent pid of $1: the second field after the last `) ` of /proc/<pid>/stat
# (the command name before it may contain spaces and parentheses).
parent_of() {
  stat=
  read -r stat <"/proc/$1/stat" 2>/dev/null || return 0
  rest=${stat##*) }
  # shellcheck disable=SC2086 # split the numeric fields
  set -- $rest
  [ "$#" -ge 2 ] && printf '%s\n' "$2"
}

protected=' '
pid=$$
while [ -n "$pid" ] && [ "$pid" -gt 0 ] 2>/dev/null; do
  case $protected in *" $pid "*) break ;; esac
  protected="$protected$pid "
  pid=$(parent_of "$pid")
done

# Whether the env value $1 names the target prefix.
names_target() {
  case $1 in /*) ;; *) return 1 ;; esac
  value=$(canon "$1")
  value_pfx=$(canon "$1/pfx")
  [ "$value" = "$target" ] || [ "$value_pfx" = "$target" ] || [ "$value" = "$target_pfx" ]
}

NL='
'

# Sets `found` to the pids (space-separated) of unprotected, unsandboxed
# processes using the prefix. Runs in this shell, not in a `$(...)` subshell:
# a forked subshell still shows this shell's original environ and could match
# itself.
scan() {
  found=
  # One grep over all of /proc narrows the candidates to processes carrying
  # either variable at all; each is then parsed exactly. Its status is not
  # used: other users' environ files are unreadable, which always makes it 2.
  candidates=$(grep -l -s -a -E 'WINEPREFIX=|STEAM_COMPAT_DATA_PATH=' /proc/[0-9]*/environ)
  old_ifs=$IFS
  IFS=$NL
  set -f
  for environ in $candidates; do
    candidate=${environ#/proc/}
    candidate=${candidate%/environ}
    case $protected in *" $candidate "*) continue ;; esac
    # One line per environ entry: NULs become newlines and newlines inside a
    # value become \001 first, so text in a multiline value of another
    # variable can never pass for a WINEPREFIX or FLATPAK_ID entry. A process
    # that exited since the grep has nothing left to read.
    entries=$(tr '\n\000' '\001\n' <"$environ" 2>/dev/null) || continue
    case "$NL$entries" in *"${NL}FLATPAK_ID="*) continue ;; esac
    values=$(printf '%s\n' "$entries" | sed -n 's/^WINEPREFIX=//p; s/^STEAM_COMPAT_DATA_PATH=//p')
    for value in $values; do
      if names_target "$value"; then
        found="$found $candidate"
        break
      fi
    done
  done
  set +f
  IFS=$old_ifs
}

killed=' '
pass=0
stop_at=$(($(date +%s) + passes / 20 + 1))
while :; do
  scan
  # shellcheck disable=SC2086 # word splitting counts the pids
  set -- $found
  if [ "$#" -eq 0 ]; then
    echo clear
    exit 0
  fi
  if [ "$pass" -ge "$passes" ] || [ "$(date +%s)" -gt "$stop_at" ]; then
    echo "survivors $#"
    exit 0
  fi
  for victim in "$@"; do
    if kill -9 "$victim" 2>/dev/null; then
      case $killed in
        *" $victim "*) ;;
        *)
          killed="$killed$victim "
          echo "killed $victim"
          ;;
      esac
    fi
  done
  pass=$((pass + 1))
  sleep 0.05 2>/dev/null || sleep 1
done
