#!/usr/bin/env bash
#
# gen-ts-types.sh — regenerate the ts-rs TypeScript types in
# src/crosshook-native/src/types/generated/ (crosshook-core `ts-rs` feature).
#
# Usage: ./scripts/gen-ts-types.sh [--check | --help]
#   (none)   Export into a fresh directory, format with Biome and replace generated/.
#   --check  Fail when generated/ differs from a fresh export (stale, missing or extra
#            files). Changes nothing.
#
# Needs cargo and the frontend dependencies (`npm ci` in src/crosshook-native) for Biome.
# The export always goes to a fresh directory because ts-rs merges into existing files,
# so a type removed from Rust would otherwise survive in place.
#
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NATIVE_DIR="$REPO_ROOT/src/crosshook-native"
GENERATED_REL="src/types/generated"
GENERATED_DIR="$NATIVE_DIR/$GENERATED_REL"

usage() {
  sed -n '3,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

MODE="write"
case "${1:-}" in
  "") ;;
  --check) MODE=check ;;
  --help | -h) usage; exit 0 ;;
  *) echo "error: unknown argument: $1" >&2; usage >&2; exit 2 ;;
esac

BIOME="$NATIVE_DIR/node_modules/.bin/biome"
if [[ ! -x "$BIOME" ]]; then
  echo "error: Biome not found; run 'npm ci' in src/crosshook-native first" >&2
  exit 1
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT
mkdir -p "$WORK_DIR/raw" "$WORK_DIR/out"

cargo run --quiet --locked --manifest-path "$NATIVE_DIR/Cargo.toml" \
  -p crosshook-core --features ts-rs --bin ts_rs_export -- "$WORK_DIR/raw"

shopt -s nullglob
raw_files=("$WORK_DIR/raw/generated"/*.ts)
if (( ${#raw_files[@]} == 0 )); then
  echo "error: the exporter wrote no files" >&2
  exit 1
fi

# Every type annotated `ts(export, ...)` in crosshook-core must reach the output, so a newly
# annotated type cannot be left out of the exporter's hand-written list.
annotated="$(
  find "$NATIVE_DIR/crates/crosshook-core/src" -name '*.rs' -print0 |
    xargs -0 awk '
      # Track `ts(...)` attributes across lines; a bare `export` flag inside one marks
      # the next struct or enum (`export_to` alone does not).
      /(^|[^A-Za-z0-9_.:])ts\(/ { in_ts = 1 }
      in_ts && /(^|[(, \t])export([ ,)\t]|$)/ { pending = 1 }
      in_ts && /\)\]/ { in_ts = 0 }
      match($0, /pub (struct|enum) [A-Za-z0-9_]+/) {
        n = split(substr($0, RSTART, RLENGTH), w, " ")
        if (pending) print w[n]
        pending = 0; in_ts = 0
      }
    ' | sort -u
)"
exported="$(sed -n 's/^export type \([A-Za-z0-9_]*\).*/\1/p' "${raw_files[@]}" | sort -u)"
missing="$(comm -23 <(printf '%s\n' "$annotated") <(printf '%s\n' "$exported"))"
if [[ -n "$missing" ]]; then
  echo "error: types annotated ts(export) but not exported; add them to crosshook-core/src/ts_rs_exports.rs:" >&2
  printf '  %s\n' $missing >&2
  exit 1
fi

# Format through stdin under the real path so the repository's biome.json applies.
for f in "${raw_files[@]}"; do
  name="$(basename "$f")"
  (cd "$NATIVE_DIR" && "$BIOME" format --stdin-file-path="$GENERATED_REL/$name") \
    <"$f" >"$WORK_DIR/out/$name"
done

if [[ "$MODE" == write ]]; then
  mkdir -p "$GENERATED_DIR"
  rm -f "$GENERATED_DIR"/*.ts
  cp "$WORK_DIR/out"/*.ts "$GENERATED_DIR/"
  echo "Regenerated $GENERATED_REL (${#raw_files[@]} files)."
  exit 0
fi

if ! diff -ru "$GENERATED_DIR" "$WORK_DIR/out"; then
  echo "error: $GENERATED_REL is out of date; run ./scripts/gen-ts-types.sh and commit the result" >&2
  exit 1
fi
echo "$GENERATED_REL is up to date."
