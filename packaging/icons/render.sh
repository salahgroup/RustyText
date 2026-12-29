#!/bin/sh
# Rebuilds the PNG, ICO and ICNS files from the SVG sources. Needs resvg; run after editing src/.
set -eu
cd "$(dirname "$0")"
resvg=${RESVG:-resvg}
for app in rustytext; do
  mkdir -p "png/$app"
  for size in 16 24 32 48 64 128 256 512 1024; do
    source="src/$app.svg"
    if [ "$size" -le 32 ] && [ -f "src/$app-small.svg" ]; then source="src/$app-small.svg"; fi
    "$resvg" -w "$size" -h "$size" "$source" "png/$app/$size.png"
  done
  python3 -I pack.py "png/$app" "$app.ico" "$app.icns"
done
