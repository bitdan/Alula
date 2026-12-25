#!/bin/bash
# Draws the app icons in App/Assets.xcassets again after a change of the SVG files next to this script.
# Usage: render.sh <Chrome or another Chromium>
set -euo pipefail
chrome="$1"
cd "$(dirname "$0")"
icons=../../App/Assets.xcassets/AppIcon.appiconset
# Chrome on Windows wants Windows paths.
here="$(pwd -W 2> /dev/null || pwd)"

for svg in *.svg; do
  # Only the dark one is transparent: iOS puts its own background behind it.
  background=000000ff
  if [[ "$svg" == *-dark.svg ]]; then background=00000000; fi
  "$chrome" --headless --hide-scrollbars --force-device-scale-factor=1 --window-size=1024,1024 \
    --default-background-color="$background" --screenshot="$here/$icons/${svg%.svg}.png" "file:///${here#/}/$svg"
done
