#!/usr/bin/env bash
# Stages the bundled runtime helper scripts next to a host binary.
# Source after ROOT_DIR is set. The helpers are executed by the launch
# service, so staging mirrors the trust check in
# crosshook_core::runtime_helpers: a regular, executable file owned by the
# current user or root, in a directory that is not group/world-writable
# (group-write by the current egid is allowed, as in the resolver).

CROSSHOOK_RUNTIME_HELPERS=(
  steam-launch-helper.sh
  steam-launch-trainer.sh
  steam-host-trainer-runner.sh
)

runtime_helpers_source_dir() {
  printf '%s\n' "$ROOT_DIR/src/crosshook-native/runtime-helpers"
}

# Effective gid of this process, from /proc (no external `id` needed).
runtime_helper_egid() {
  local key _real effective _rest
  while read -r key _real effective _rest; do
    if [[ "$key" == "Gid:" ]]; then
      printf '%s\n' "$effective"
      return 0
    fi
  done < /proc/self/status
  return 1
}

# Mode is acceptable when it is not world-writable and not group-writable
# by a group other than the current egid.
runtime_helper_mode_ok() {
  local mode gid
  mode="$(stat -c '%a' "$1")" || return 1
  gid="$(stat -c '%g' "$1")" || return 1
  (( (8#$mode & 8#002) == 0 )) || return 1
  (( (8#$mode & 8#020) == 0 )) || [[ "$gid" == "$(runtime_helper_egid)" ]]
}

runtime_helper_owner_ok() {
  local uid
  uid="$(stat -c '%u' "$1")" || return 1
  [[ "$uid" == "$EUID" || "$uid" == "0" ]]
}

# verify_runtime_helpers DIR: every helper in DIR passes the trust check.
verify_runtime_helpers() {
  local dest="$1" name path
  runtime_helper_mode_ok "$dest" || {
    echo "Error: runtime helper directory is group/world-writable: $dest" >&2
    return 1
  }
  for name in "${CROSSHOOK_RUNTIME_HELPERS[@]}"; do
    path="$dest/$name"
    [[ -f "$path" ]] || { echo "Error: runtime helper is missing: $path" >&2; return 1; }
    [[ -x "$path" ]] || { echo "Error: runtime helper is not executable: $path" >&2; return 1; }
    runtime_helper_owner_ok "$path" || {
      echo "Error: runtime helper is not owned by the current user or root: $path" >&2
      return 1
    }
    runtime_helper_mode_ok "$path" || {
      echo "Error: runtime helper is group/world-writable: $path" >&2
      return 1
    }
  done
}

# stage_runtime_helpers DEST: copy every helper into DEST at mode 0755,
# verify the result, and print each staged path, one per line.
stage_runtime_helpers() {
  local dest="$1" source_dir name
  source_dir="$(runtime_helpers_source_dir)"
  for name in "${CROSSHOOK_RUNTIME_HELPERS[@]}"; do
    [[ -f "$source_dir/$name" ]] || {
      echo "Error: runtime helper not found at $source_dir/$name" >&2
      return 1
    }
  done
  mkdir -p "$dest"
  for name in "${CROSSHOOK_RUNTIME_HELPERS[@]}"; do
    # Remove any planted symlink first so the copy never writes through it.
    rm -f "$dest/$name"
    cp "$source_dir/$name" "$dest/$name"
    chmod 0755 "$dest/$name"
  done
  verify_runtime_helpers "$dest" || return 1
  for name in "${CROSSHOOK_RUNTIME_HELPERS[@]}"; do
    printf '%s\n' "$dest/$name"
  done
}
