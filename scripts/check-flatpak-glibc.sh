#!/usr/bin/env bash
# Reject binaries whose dynamic imports exceed the Flatpak runtime's glibc.
set -euo pipefail

if [[ $# != 2 || ! "$2" =~ ^glibc\ [0-9]+\.[0-9]+(\.[0-9]+)?$ ]]; then
  echo 'Usage: check-flatpak-glibc.sh BINARY "glibc MAJOR.MINOR[.PATCH]"' >&2
  exit 1
fi

binary="$1"
runtime="$2"
if ! symbols="$(LC_ALL=C objdump -T -- "$binary")"; then
  printf 'Error: could not inspect dynamic symbols in %s\n' "$binary" >&2
  exit 1
fi

awk -v runtime="$runtime" '
  function newer(required, available, required_parts, available_parts, i, difference) {
    split(required, required_parts, ".")
    split(available, available_parts, ".")
    for (i = 1; i <= 3; i++) {
      difference = required_parts[i] - available_parts[i]
      if (difference != 0) return difference > 0
    }
    return 0
  }

  /\*UND\*/ {
    for (i = 1; i <= NF; i++) {
      if ($i !~ /^\(GLIBC_/) continue
      tag = substr($i, 2, length($i) - 2)
      version = substr(tag, 7)
      found = 1
      if (version !~ /^[0-9]+\.[0-9]+(\.[0-9]+)?$/ || newer(version, substr(runtime, 7))) {
        if (!reported[tag]++) print "Error: " tag " is incompatible with runtime " runtime
        incompatible = 1
      }
    }
  }

  END {
    if (!found) print "Error: no versioned glibc imports found"
    if (!found || incompatible) exit 1
  }
' <<<"$symbols" >&2

printf '%s is compatible with runtime %s\n' "$binary" "$runtime"
