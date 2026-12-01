#!/usr/bin/env bash
#
# gen-theme-fonts.sh — rebuild the native UI's embedded fonts (M1-14).
#
# Downloads the pinned Inter and JetBrains Mono releases, verifies their SHA-256, and subsets the
# static faces the theme uses with fontTools (pyftsubset) into
#   src/crosshook-native/crates/crosshook-widgets/assets/fonts/
# Both fonts are SIL OFL 1.1 without Reserved Font Names, so subsets keep their names. Licence
# texts live in packaging/licenses/. Not run in CI (it needs the network and fontTools); the
# `theme::fonts` tests check the committed files.
#
# Usage: ./scripts/gen-theme-fonts.sh [--help]
#   Needs curl, unzip, sha256sum and python3 with fontTools 4.69.1
#   (`python3 -m pip install fonttools==4.69.1` in a virtual environment).
#
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="$REPO_ROOT/src/crosshook-native/crates/crosshook-widgets/assets/fonts"
FONTTOOLS_VERSION="4.69.1"

INTER_URL="https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip"
INTER_SHA256="9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e"
INTER_FACES=(Regular Medium SemiBold Bold)

MONO_URL="https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip"
MONO_SHA256="6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf"
MONO_FACES=(Regular Bold)

# Latin (with extensions and combining marks), Greek, Cyrillic, punctuation, currency, letterlike
# symbols, arrows, maths, technical, box drawing, shapes, misc symbols. CJK and emoji come from
# the system's fontconfig fallback.
UNICODES="U+0000-00FF,U+0100-024F,U+0300-036F,U+0370-03FF,U+0400-04FF,U+1E00-1EFF,U+2000-206F,\
U+20A0-20CF,U+2100-214F,U+2190-21FF,U+2200-22FF,U+2300-23FF,U+2500-259F,U+25A0-25FF,U+2600-26FF,\
U+FFFD"

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  sed -n '3,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
  exit 0
fi

for tool in curl unzip sha256sum python3 install; do
  command -v "$tool" >/dev/null || { echo "gen-theme-fonts: $tool not found" >&2; exit 1; }
done
python3 -I - "$FONTTOOLS_VERSION" <<'PY'
import sys

try:
    import fontTools
except ImportError:
    raise SystemExit(
        f"gen-theme-fonts: fontTools {sys.argv[1]} not found "
        f"(python3 -m pip install fonttools=={sys.argv[1]} in a virtual environment)"
    )
if fontTools.__version__ != sys.argv[1]:
    raise SystemExit(
        f"gen-theme-fonts: need fontTools {sys.argv[1]}, found {fontTools.__version__}; "
        f"run python3 -m pip install fonttools=={sys.argv[1]} in a virtual environment"
    )
PY

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# fetch <url> <sha256> <name>: downloads into its own directory and verifies the checksum.
fetch() {
  mkdir -p "$work/$3"
  curl -sSfL --retry 3 --proto '=https' --proto-redir '=https' --max-time 120 \
    --max-filesize 50000000 -o "$work/$3/release.zip" "$1"
  echo "$2  $work/$3/release.zip" | sha256sum -c --quiet -
}

# subset <ttf> <output name>: into the scratch directory; nothing in OUT_DIR changes until every
# face has been built.
subset() {
  python3 -I -m fontTools.subset "$1" --unicodes="$UNICODES" --layout-features+=tnum,case --name-IDs="*" \
    --no-hinting --desubroutinize --output-file="$work/out/$2"
}

fetch "$INTER_URL" "$INTER_SHA256" inter
fetch "$MONO_URL" "$MONO_SHA256" mono
mkdir -p "$work/out"
output_faces=()
for face in "${INTER_FACES[@]}"; do
  output="Inter-$face.ttf"
  unzip -oq "$work/inter/release.zip" "extras/ttf/Inter-$face.ttf" -d "$work/inter"
  subset "$work/inter/extras/ttf/Inter-$face.ttf" "$output"
  output_faces+=("$output")
done
for face in "${MONO_FACES[@]}"; do
  output="JetBrainsMono-$face.ttf"
  unzip -oq "$work/mono/release.zip" "fonts/ttf/JetBrainsMono-$face.ttf" -d "$work/mono"
  subset "$work/mono/fonts/ttf/JetBrainsMono-$face.ttf" "$output"
  output_faces+=("$output")
done

# Replace every expected face and its manifest before removing stale faces. A failed install can
# leave a mixture of old and new files (which the hash test rejects), but never an empty directory.
mkdir -p "$OUT_DIR"
install -m 0644 -t "$OUT_DIR" "${output_faces[@]/#/$work/out/}"
(
  cd "$work/out"
  sha256sum "${output_faces[@]}"
) >"$work/SHA256SUMS"
install -m 0644 "$work/SHA256SUMS" "$OUT_DIR/SHA256SUMS"
for old in "$OUT_DIR"/*.ttf; do
  [[ -e "$old" ]] || continue
  stale=1
  for face in "${output_faces[@]}"; do
    if [[ "$old" == "$OUT_DIR/$face" ]]; then
      stale=0
      break
    fi
  done
  if ((stale)); then
    rm -f -- "$old"
  fi
done
du -b "${output_faces[@]/#/$OUT_DIR/}"
