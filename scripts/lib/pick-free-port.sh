#!/usr/bin/env bash
# Pick the first free TCP port on loopback starting from a preferred port.
#
# Usage:
#   pick_free_port [start_port]
#
# Port 5173 is skipped even when free (reserved for browser dev mode). Scans up to 100 consecutive ports.
# Prints the chosen port to stdout; exits 1 if none found.

pick_free_port() {
  local start_port="${1:-1420}"
  local max_attempts=100
  local port

  if [[ ! "$start_port" =~ ^[0-9]+$ ]] || (( start_port < 1 || start_port > 65535 )); then
    echo "pick_free_port: invalid start port: $start_port" >&2
    return 1
  fi

  _pick_free_port_in_use() {
    local check_port="$1"
    if command -v ss >/dev/null 2>&1; then
      ss -ltn "sport = :$check_port" 2>/dev/null | grep -q ":$check_port"
      return $?
    fi
    # bash /dev/tcp probe (connect succeeds when something is listening)
    (echo >/dev/tcp/127.0.0.1/"$check_port") 2>/dev/null
  }

  for ((i = 0; i < max_attempts; i++)); do
    port=$((start_port + i))
    if (( port > 65535 )); then
      break
    fi
    if (( port == 5173 )); then
      continue
    fi
    if ! _pick_free_port_in_use "$port"; then
      echo "$port"
      return 0
    fi
  done

  echo "pick_free_port: no free port found in range $start_port-$((start_port + max_attempts - 1))" >&2
  return 1
}
