#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
CHECK="$ROOT_DIR/scripts/check-flatpak-glibc.sh"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

# close_range has a GLIBC_2.34 import. Keep the call so the rejection test
# exercises the dynamic symbol table in a real ELF.
cc -x c -o "$tmp_dir/host-binary" - <<'C'
#define _GNU_SOURCE
#include <unistd.h>
int main(void) { return close_range(100, 101, 0); }
C

"$CHECK" "$tmp_dir/host-binary" "$(getconf GNU_LIBC_VERSION)"

if output=$("$CHECK" "$tmp_dir/host-binary" 'glibc 2.9' 2>&1); then
  echo 'Expected a newer host-linked glibc import to be rejected' >&2
  exit 1
fi
[[ "$output" == *'GLIBC_2.34'* && "$output" == *'glibc 2.9'* ]]

printf 'GLIBC_2.34\n' > "$tmp_dir/not-elf"
if "$CHECK" "$tmp_dir/not-elf" 'glibc 2.42'; then
  echo 'Expected a non-ELF input to be rejected' >&2
  exit 1
fi
