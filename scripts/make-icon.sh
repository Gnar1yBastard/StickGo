#!/bin/bash
# Renders assets/icon.svg into assets/icon.icns with sips and iconutil.
# Only needed after editing the SVG: the .icns is kept in assets.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SVG="$ROOT/assets/icon.svg"
ICNS="$ROOT/assets/icon.icns"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/sticker-icon.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
SET="$WORK/icon.iconset"
mkdir "$SET"

sips -s format png "$SVG" --out "$WORK/master.png" >/dev/null
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$WORK/master.png" --out "$SET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$WORK/master.png" --out "$SET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$ICNS"
echo "wrote $ICNS"
