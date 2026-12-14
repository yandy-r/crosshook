#!/usr/bin/env bash
# Regenerates the branding PNGs from SVG sources.
# Requires: rsvg-convert (librsvg2-bin).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ASSETS="$ROOT_DIR/assets"
STEAM="$ASSETS/steam"

# --- Monogram icon PNGs ---
# 128px is required for Flatpak hicolor theme (see packaging/flatpak/).
for size in 128 256 512; do
  rsvg-convert -w "$size" -h "$size" "$ASSETS/logo-monogram.svg" \
    -o "$ASSETS/icon-${size}.png"
done

# --- Steam artwork PNGs ---
rsvg-convert -w 600  -h 900  "$STEAM/cover.svg"      -o "$STEAM/steam-cover.png"
rsvg-convert -w 3840 -h 1240 "$STEAM/background.svg" -o "$STEAM/steam-background.png"
rsvg-convert -w 1280 -h 720  "$STEAM/logo.svg"        -o "$STEAM/steam-logo.png"
rsvg-convert -w 920  -h 430  "$STEAM/wide-cover.svg"  -o "$STEAM/steam-wide-cover.png"

echo "All branding assets generated from SVG sources."
