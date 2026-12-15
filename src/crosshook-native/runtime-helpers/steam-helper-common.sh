#!/usr/bin/env bash
# Functions shared by steam-launch-helper.sh and steam-host-trainer-runner.sh.
# Sourced, never executed. Each helper defines its own `log` (with its own
# prefix) before sourcing this file. The file ships and is trust-checked with
# the helpers (crosshook_core::runtime_helpers, scripts/lib/runtime-helpers.sh).

fail() {
  log "$*" >&2
  exit 1
}

ensure_standard_path() {
  local current_path="${PATH:-}"
  if [[ -z "$current_path" ]]; then
    export PATH="/usr/bin:/bin"
    return
  fi

  case ":$current_path:" in
    *:/usr/bin:*|*:/bin:*)
      ;;
    *)
      export PATH="/usr/bin:/bin:$current_path"
      ;;
  esac
}

# Host-only executables (steam, pgrep, proton) must run on the host when CrossHook is sandboxed.
run_host() {
  if [[ -n "${FLATPAK_ID:-}" ]]; then
    flatpak-spawn --host "$@"
  else
    "$@"
  fi
}

host_test() {
  local flag="$1"
  local path="$2"

  if [[ -n "${FLATPAK_ID:-}" ]]; then
    run_host test "$flag" "$path"
  else
    test "$flag" "$path"
  fi
}

host_realpath() {
  local path="$1"

  if [[ -n "${FLATPAK_ID:-}" ]]; then
    run_host realpath "$path"
  else
    realpath "$path"
  fi
}

log_shell_process() {
  if [[ -x /usr/bin/ps ]]; then
    log "shell_process=$(/usr/bin/ps -o pid=,ppid=,comm=,args= -p $$)"
  elif command -v ps >/dev/null 2>&1; then
    log "shell_process=$(ps -o pid=,ppid=,comm=,args= -p $$)"
  else
    log "shell_process=unavailable (ps not found)"
  fi
}
